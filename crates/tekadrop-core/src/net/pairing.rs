//! Making two devices trust each other.
//!
//! **Digits.** Both sides mix the secret of their TLS connection with one
//! random number each and show six digits of the result. The answering side
//! first commits to its number, so nobody in the middle can try numbers until
//! the digits match: one blind guess in a million. This is the numeric
//! comparison of Bluetooth Secure Simple Pairing, bound to TLS.
//!
//! **Link.** A link (or its QR code) carries the key fingerprint and a secret
//! that works once, for two minutes. The one who opens the link knows whom it
//! reaches; the secret proves to the other that the link was really seen.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use data_encoding::{BASE64URL_NOPAD, HEXLOWER};
use quinn::{Connection, RecvStream, SendStream};
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

use super::identity::is_fingerprint;
use super::wire::{receive_message, send, Open, Profile};
use crate::{Error, Result};

pub const LINK_LIFE: Duration = Duration::from_secs(120);
/// Time to look at both screens and decide.
pub const DECISION_TIME: Duration = Duration::from_secs(120);
const STEP: Duration = Duration::from_secs(10);

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Message {
    Refuse {
        reason: Refusal,
    },
    Ready {
        profile: Profile,
        commitment: Option<String>,
    },
    Nonce {
        nonce: String,
    },
    Reveal {
        nonce: String,
    },
    Decision {
        accept: bool,
    },
    Stored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    /// The pairing window is not open there.
    NotReady,
    Busy,
    BadLink,
}

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0; N];
    SystemRandom::new()
        .fill(&mut out)
        .map_err(|_| Error::System("no random numbers".into()))?;
    Ok(out)
}

/// A secret only the two ends of this very connection share.
fn channel(connection: &Connection) -> Result<[u8; 32]> {
    let mut out = [0; 32];
    connection
        .export_keying_material(&mut out, b"EXPORTER-tekadrop-pairing-1", b"")
        .map_err(|_| Error::Protocol("exporter"))?;
    Ok(out)
}

fn commitment(channel: &[u8; 32], nonce: &[u8; 32]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"tekadrop/1 commitment");
    hash.update(channel);
    hash.update(nonce);
    HEXLOWER.encode(&hash.finalize())
}

fn digits(channel: &[u8; 32], starter: &[u8; 32], answerer: &[u8; 32]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"tekadrop/1 digits");
    hash.update(channel);
    hash.update(starter);
    hash.update(answerer);
    let out: [u8; 32] = hash.finalize().into();
    let number = u64::from_be_bytes([
        out[0], out[1], out[2], out[3], out[4], out[5], out[6], out[7],
    ]);
    format!("{:06}", number % 1_000_000)
}

fn nonce(text: &str) -> Result<[u8; 32]> {
    HEXLOWER
        .decode(text.as_bytes())
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or(Error::Protocol("nonce"))
}

fn link_key(secret: &[u8; 32]) -> hmac::Key {
    hmac::Key::new(hmac::HMAC_SHA256, secret)
}

fn link_message(channel: &[u8; 32]) -> Vec<u8> {
    [b"tekadrop/1 link".as_slice(), channel].concat()
}

/// What a pairing link contains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub fingerprint: String,
    pub secret: [u8; 32],
    pub addresses: Vec<SocketAddr>,
}

impl Link {
    pub fn encode(&self) -> String {
        let addresses: Vec<String> = self.addresses.iter().map(SocketAddr::to_string).collect();
        format!(
            "tekadrop://pair/1/{}/{}/{}",
            self.fingerprint,
            BASE64URL_NOPAD.encode(&self.secret),
            addresses.join(",")
        )
    }

    pub fn decode(text: &str) -> Option<Self> {
        let mut parts = text.trim().strip_prefix("tekadrop://pair/1/")?.split('/');
        let (fingerprint, secret, addresses) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || !is_fingerprint(fingerprint) {
            return None;
        }
        let addresses: Vec<SocketAddr> = addresses
            .split(',')
            .map(|a| a.parse().ok())
            .collect::<Option<_>>()?;
        if addresses.is_empty() || addresses.len() > 8 {
            return None;
        }
        Some(Self {
            fingerprint: fingerprint.to_string(),
            secret: BASE64URL_NOPAD
                .decode(secret.as_bytes())
                .ok()?
                .try_into()
                .ok()?,
            addresses,
        })
    }
}

/// The link shown on this device.
#[derive(Clone)]
pub struct Shown {
    pub link: Link,
    pub until: Instant,
}

/// What the person has to decide on.
pub struct Question {
    pub profile: Profile,
    /// `None` when a link already identified both sides.
    pub digits: Option<String>,
}

type Ask<'a> = &'a (dyn Fn(Question) -> oneshot::Receiver<bool> + Send + Sync);

async fn within<T>(work: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(STEP, work)
        .await
        .map_err(|_| Error::Unreachable)?
}

/// The side that starts. Returns the other device's profile once both people
/// agreed; `store` saves the trust before the other side is told.
pub(crate) async fn start<F: std::future::Future<Output = Result<()>>>(
    connection: &Connection,
    profile: Profile,
    link_secret: Option<&[u8; 32]>,
    ask: Ask<'_>,
    store: impl FnOnce(Profile) -> F,
) -> Result<()> {
    let channel = channel(connection)?;
    let (mut tx, mut rx) = within(async { Ok(connection.open_bi().await?) }).await?;
    let link_proof = link_secret
        .map(|s| HEXLOWER.encode(hmac::sign(&link_key(s), &link_message(&channel)).as_ref()));
    send(
        &mut tx,
        &Open::Pair {
            profile,
            link_proof,
        },
    )
    .await?;
    let (peer, commitment_seen) = match within(receive_message(&mut rx)).await? {
        Message::Ready {
            profile,
            commitment,
        } => (profile.cleaned(), commitment),
        Message::Refuse { reason } => return Err(Error::PairingRefused(reason)),
        _ => return Err(Error::Protocol("pairing")),
    };
    let shown = match (link_secret, commitment_seen) {
        (Some(_), None) => None,
        (None, Some(seen)) => {
            let own: [u8; 32] = random()?;
            send(
                &mut tx,
                &Message::Nonce {
                    nonce: HEXLOWER.encode(&own),
                },
            )
            .await?;
            let Message::Reveal { nonce: theirs } = within(receive_message(&mut rx)).await? else {
                return Err(Error::Protocol("pairing"));
            };
            let theirs = nonce(&theirs)?;
            if commitment(&channel, &theirs) != seen {
                return Err(Error::Protocol("commitment"));
            }
            Some(digits(&channel, &own, &theirs))
        }
        _ => return Err(Error::Protocol("pairing")),
    };
    decide(
        tx,
        rx,
        Question {
            profile: peer.clone(),
            digits: shown,
        },
        ask,
        || store(peer),
    )
    .await
}

/// The side that answers. `shown` is the link on screen, if any.
pub(crate) async fn answer<F: std::future::Future<Output = Result<()>>>(
    connection: &Connection,
    (mut tx, mut rx): (SendStream, RecvStream),
    profile: Profile,
    (peer, link_proof): (Profile, Option<String>),
    shown: Option<Shown>,
    ask: Ask<'_>,
    store: impl FnOnce(Profile) -> F,
) -> Result<()> {
    let channel = channel(connection)?;
    let peer = peer.cleaned();
    let code = if let Some(proof) = link_proof {
        let valid = shown.filter(|s| s.until > Instant::now()).is_some_and(|s| {
            // `verify` compares in constant time.
            HEXLOWER.decode(proof.as_bytes()).is_ok_and(|proof| {
                hmac::verify(&link_key(&s.link.secret), &link_message(&channel), &proof).is_ok()
            })
        });
        if !valid {
            refuse(tx, Refusal::BadLink).await;
            return Err(Error::PairingRefused(Refusal::BadLink));
        }
        send(
            &mut tx,
            &Message::Ready {
                profile,
                commitment: None,
            },
        )
        .await?;
        None
    } else {
        let own: [u8; 32] = random()?;
        send(
            &mut tx,
            &Message::Ready {
                profile,
                commitment: Some(commitment(&channel, &own)),
            },
        )
        .await?;
        let Message::Nonce { nonce: theirs } = within(receive_message(&mut rx)).await? else {
            return Err(Error::Protocol("pairing"));
        };
        let theirs = nonce(&theirs)?;
        send(
            &mut tx,
            &Message::Reveal {
                nonce: HEXLOWER.encode(&own),
            },
        )
        .await?;
        Some(digits(&channel, &theirs, &own))
    };
    decide(
        tx,
        rx,
        Question {
            profile: peer.clone(),
            digits: code,
        },
        ask,
        || store(peer),
    )
    .await
}

pub(crate) async fn refuse(mut tx: SendStream, reason: Refusal) {
    if send(&mut tx, &Message::Refuse { reason }).await.is_ok() && tx.finish().is_ok() {
        // Wait until it arrived, or closing the connection would swallow it.
        let _ = tokio::time::timeout(Duration::from_secs(2), tx.stopped()).await;
    }
}

/// Both people answer; only two times "yes" makes trust.
async fn decide<F: std::future::Future<Output = Result<()>>>(
    mut tx: SendStream,
    mut rx: RecvStream,
    question: Question,
    ask: Ask<'_>,
    store: impl FnOnce() -> F,
) -> Result<()> {
    let own = ask(question);
    // Read in a task of its own: a half-read message must not be dropped.
    let (their_tx, mut theirs) = oneshot::channel();
    let reader = tokio::spawn(async move {
        let decision = matches!(
            receive_message(&mut rx).await,
            Ok(Message::Decision { accept: true })
        );
        let _ = their_tx.send(decision);
        rx
    });
    let both = async {
        tokio::pin!(own);
        let mine = tokio::select! {
            mine = &mut own => mine.unwrap_or(false),
            // A "no" or a lost connection there ends it here at once.
            theirs = &mut theirs => {
                if !theirs.unwrap_or(false) {
                    return Err(Error::PairingDeclined);
                }
                let mine = own.await.unwrap_or(false);
                send(&mut tx, &Message::Decision { accept: mine }).await?;
                return if mine { Ok(()) } else { Err(Error::Cancelled) };
            }
        };
        let told = send(&mut tx, &Message::Decision { accept: mine }).await;
        if !mine {
            return Err(Error::Cancelled);
        }
        if let Err(error) = told {
            // Both answered at the same moment, and a "no" there has already
            // closed the way back. The person should read that, not an error.
            return Err(if theirs.await.unwrap_or(false) {
                error
            } else {
                Error::PairingDeclined
            });
        }
        if theirs.await.unwrap_or(false) {
            Ok(())
        } else {
            Err(Error::PairingDeclined)
        }
    };
    let outcome = tokio::time::timeout(DECISION_TIME, both)
        .await
        .unwrap_or(Err(Error::Cancelled));
    if outcome.is_err() {
        let _ = tx.finish();
        let _ = tokio::time::timeout(Duration::from_secs(1), tx.stopped()).await;
        reader.abort();
        return outcome;
    }
    store().await?;
    send(&mut tx, &Message::Stored).await?;
    let _ = tx.finish();
    // If this gets lost the other side may not have stored. It then answers
    // "not trusted" and the devices can simply be paired again.
    if let Ok(mut rx) = reader.await {
        let _ = within(receive_message::<Message>(&mut rx)).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixed examples for other implementations. `docs/protocol-examples.json`
    /// must be changed together with the protocol, never alone.
    #[test]
    fn published_examples_are_right() {
        let text = include_str!("../../../../docs/protocol-examples.json");
        let e: serde_json::Value = serde_json::from_str(text).unwrap();
        let bytes = |v: &serde_json::Value| nonce(v.as_str().unwrap()).unwrap();
        let p = &e["pairing"];
        let (channel, starter, answerer) = (
            bytes(&p["channel"]),
            bytes(&p["nonceA"]),
            bytes(&p["nonceB"]),
        );
        assert_eq!(p["commitment"], commitment(&channel, &answerer));
        assert_eq!(p["digits"], digits(&channel, &starter, &answerer));
        let secret = bytes(&p["linkSecret"]);
        assert_eq!(
            p["linkProof"],
            HEXLOWER.encode(hmac::sign(&link_key(&secret), &link_message(&channel)).as_ref())
        );
        let key = HEXLOWER
            .decode(
                e["fingerprint"]["subjectPublicKeyInfo"]
                    .as_str()
                    .unwrap()
                    .as_bytes(),
            )
            .unwrap();
        assert_eq!(
            e["fingerprint"]["fingerprint"],
            crate::net::identity::fingerprint(&key)
        );
        assert!(Link::decode(p["link"].as_str().unwrap()).is_some());
        for example in e["messages"].as_array().unwrap() {
            serde_json::from_value::<Open>(example.clone()).unwrap();
        }
    }

    #[test]
    fn digits_change_with_every_part() {
        let base = digits(&[1; 32], &[2; 32], &[3; 32]);
        assert_eq!(base.len(), 6);
        assert_eq!(base, digits(&[1; 32], &[2; 32], &[3; 32]));
        assert_ne!(
            base,
            digits(&[9; 32], &[2; 32], &[3; 32]),
            "another connection"
        );
        assert_ne!(base, digits(&[1; 32], &[3; 32], &[2; 32]), "swapped sides");
        assert_ne!(
            commitment(&[1; 32], &[2; 32]),
            commitment(&[9; 32], &[2; 32])
        );
    }

    #[test]
    fn links_survive_the_round_trip_and_nothing_else_passes() {
        let link = Link {
            fingerprint: "ab".repeat(32),
            secret: [7; 32],
            addresses: vec![
                "192.168.1.5:47823".parse().unwrap(),
                "10.0.0.2:47823".parse().unwrap(),
            ],
        };
        let text = link.encode();
        assert_eq!(Link::decode(&format!(" {text}\n")), Some(link));
        for bad in [
            "",
            "https://example.com",
            "tekadrop://pair/1/x/y/z",
            &text.replace("/1/", "/2/"),
            &format!("{text}/more"),
            &text[..text.len() - 40],
        ] {
            assert_eq!(Link::decode(bad), None, "{bad}");
        }
    }
}
