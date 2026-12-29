//! Clipboard text, pictures and inbox items between devices.
//!
//! **No loops.** A device sends only what was copied on it. Text that arrived
//! is remembered by its hash, so putting it on the clipboard here is not
//! mistaken for a new copy, and nothing is ever passed on to a third device.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bytes::Bytes;
use quinn::{Connection, RecvStream, SendStream};
use sha2::{Digest, Sha256};

use super::node::{Event, Node};
use super::wire::{self, receive, receive_message, send, send_data, Frame, Open, ShareReply};
use crate::clipboard::TEXT_MAX;
use crate::database::now;
use crate::inbox::{Delivery, Item, Kind, BODY_MAX};
use crate::picture::{Picture, PNG_MAX};
use crate::{secrets, Error, Result};

const TIME: Duration = Duration::from_secs(30);
/// A picture can be large and the Wi-Fi weak.
const PICTURE_TIME: Duration = Duration::from_secs(180);

/// What a device must announce before it is sent these messages. Older
/// versions would take them for a fault.
pub const CLIPBOARD: &str = "clipboard";
pub const INBOX: &str = "inbox";
pub const PICTURES: &str = "pictures";

/// What goes from one clipboard to another.
#[derive(Clone)]
enum Content {
    Text(Bytes),
    Png(Bytes),
}

#[derive(Default)]
pub(crate) struct Sharing {
    /// Hash of the text that is on the clipboard of this device.
    current: Mutex<Option<[u8; 32]>>,
    /// What arrived in the last seconds. When texts follow each other quickly,
    /// the clipboard may still show the one before when it is looked at.
    arrived: Mutex<VecDeque<(Instant, [u8; 32])>>,
    /// Number of the newest text copied here: the clock, but never the same
    /// twice and never backwards.
    latest: Mutex<i64>,
    /// Newest clipboard text of each device, so an older one that was
    /// delayed cannot replace it.
    newest: Mutex<HashMap<String, i64>>,
    /// One clipboard text per device at a time.
    sending: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// One delivery run per device at a time.
    delivering: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Sharing {
    /// The clock of a device may have been set back while it was away.
    pub(crate) fn forget_order(&self, device: &str) {
        lock(&self.newest).remove(device);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The same text has other line ends on another system.
fn hash(text: &str) -> [u8; 32] {
    Sha256::digest(text.replace("\r\n", "\n").trim_end_matches('\0').as_bytes()).into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    /// Sharing and recording are off, or this text just arrived from a device.
    Ignored,
    /// It is marked or looks like a secret, and stays here.
    Held,
    Handled,
}

impl Node {
    /// Call when something was copied on this device. `secret` says that the
    /// source program marked it as confidential.
    pub async fn copied(self: &Arc<Self>, text: String, secret: bool) -> Result<Copied> {
        let settings = self.db.settings().await?;
        if !settings.clipboard_sync && !settings.clipboard_record {
            return Ok(Copied::Ignored);
        }
        if text.trim().is_empty() || text.len() > TEXT_MAX {
            return Ok(Copied::Ignored);
        }
        if !self.is_new(&[hash(&text)]) {
            return Ok(Copied::Ignored);
        }
        if secret || secrets::looks_secret(&text) {
            self.emit(Event::ClipboardHeld);
            return Ok(Copied::Held);
        }
        if settings.clipboard_record {
            self.db.clipboard_add(&text, None).await?;
            self.emit(Event::Clipboard);
        }
        if settings.clipboard_sync {
            self.share(Content::Text(text.into_bytes().into())).await?;
        }
        Ok(Copied::Handled)
    }

    /// The same for a picture. `png` saves work if the picture came as one.
    pub async fn copied_picture(
        self: &Arc<Self>,
        picture: Picture,
        png: Option<Bytes>,
        secret: bool,
    ) -> Result<Copied> {
        let settings = self.db.settings().await?;
        if !settings.clipboard_sync && !settings.clipboard_record {
            return Ok(Copied::Ignored);
        }
        // A system may give a picture back slightly changed. One of the same
        // size, seconds after it arrived, is taken for the same.
        let (picture, hashes) = work(move || {
            let hashes = [picture.hash(), picture.size_hash()];
            Ok((picture, hashes))
        })
        .await?;
        if !self.is_new(&hashes) {
            return Ok(Copied::Ignored);
        }
        if secret {
            self.emit(Event::ClipboardHeld);
            return Ok(Copied::Held);
        }
        let (picture, png) = work(move || {
            let png = png.map_or_else(|| picture.to_png(), Ok)?;
            Ok((picture, png))
        })
        .await?;
        if settings.clipboard_record {
            self.db
                .clipboard_add_picture(Arc::new(picture), png.clone(), None)
                .await?;
            self.emit(Event::Clipboard);
        }
        if settings.clipboard_sync {
            self.share(Content::Png(png)).await?;
        }
        Ok(Copied::Handled)
    }

    /// False if it is on the clipboard already or just arrived. The first hash
    /// is remembered as what is there now.
    fn is_new(&self, hashes: &[[u8; 32]]) -> bool {
        if lock(&self.sharing.current).replace(hashes[0]) == Some(hashes[0]) {
            return false;
        }
        let mut arrived = lock(&self.sharing.arrived);
        arrived.retain(|(at, _)| at.elapsed() < Duration::from_secs(5));
        !arrived.iter().any(|(_, known)| hashes.contains(known))
    }

    fn has_arrived(&self, hashes: &[[u8; 32]]) {
        *lock(&self.sharing.current) = Some(hashes[0]);
        let mut arrived = lock(&self.sharing.arrived);
        for hash in hashes {
            arrived.push_back((Instant::now(), *hash));
        }
        while arrived.len() > 64 {
            arrived.pop_front();
        }
    }

    /// To every device that was allowed, each at its own speed.
    async fn share(self: &Arc<Self>, content: Content) -> Result<()> {
        let at = self.next_number();
        for device in self
            .db
            .devices()
            .await?
            .into_iter()
            .filter(|d| d.allow_clipboard)
        {
            let (node, content) = (self.clone(), content.clone());
            tokio::spawn(async move {
                if let Err(error) = node.send_newest(&device.id, at, content).await {
                    tracing::debug!(code = error.code(), detail = %error, "the clipboard was not delivered");
                }
            });
        }
        Ok(())
    }

    fn next_number(&self) -> i64 {
        let mut latest = lock(&self.sharing.latest);
        *latest = now().max(*latest + 1);
        *latest
    }

    /// Waits for the one before it, and gives up if there is a newer one.
    async fn send_newest(&self, id: &str, at: i64, content: Content) -> Result<()> {
        let turn = lock(&self.sharing.sending)
            .entry(id.to_string())
            .or_default()
            .clone();
        let _turn = turn.lock().await;
        if *lock(&self.sharing.latest) > at {
            return Ok(());
        }
        self.send_clipboard(id, at, content).await
    }

    async fn send_clipboard(&self, id: &str, at: i64, content: Content) -> Result<()> {
        // Yesterday's clipboard is of no use, so nothing waits for a device.
        let connection = self.connection(id).ok_or(Error::Unreachable)?;
        let (feature, open, data) = match content {
            Content::Text(text) => {
                let bytes = text.len() as u32;
                (CLIPBOARD, Open::Clipboard { at, bytes }, text)
            }
            Content::Png(png) => {
                let bytes = png.len() as u32;
                (PICTURES, Open::Picture { at, bytes }, png)
            }
        };
        if !self.supports(id, feature) {
            return Err(Error::Declined("peerOld"));
        }
        let accepted = self.exchange_with(id, &connection, &open, data).await?;
        self.set_clipboard_refused(id, !accepted);
        if accepted {
            Ok(())
        } else {
            Err(Error::Declined("notAllowed"))
        }
    }

    /// Sends one saved text or picture because the person asked for it.
    pub async fn clipboard_send(&self, id: &str, device: &str) -> Result<()> {
        let entry = self.db.clipboard_get(id).await?;
        let content = match self.db.clipboard_picture(id).await? {
            Some(png) => Content::Png(png),
            None => Content::Text(entry.body.into_bytes().into()),
        };
        self.send_clipboard(device, self.next_number(), content)
            .await
    }

    /// Sends copies of an inbox item. Devices that are away get theirs when
    /// they connect.
    pub async fn inbox_send(self: &Arc<Self>, item: &str, devices: &[String]) -> Result<()> {
        if self.db.inbox_get(item).await?.kind == Kind::File {
            return Err(Error::Invalid("kind"));
        }
        for device in devices {
            self.db.device(device).await?.ok_or(Error::NotTrusted)?;
            self.db.delivery_add(item, device).await?;
        }
        self.emit(Event::Inbox);
        for device in devices {
            self.deliver(device);
        }
        Ok(())
    }

    /// Delivers everything that waits for a device, oldest first.
    pub(crate) fn deliver(self: &Arc<Self>, device: &str) {
        let (node, device) = (self.clone(), device.to_string());
        tokio::spawn(async move {
            let turn = lock(&node.sharing.delivering)
                .entry(device.clone())
                .or_default()
                .clone();
            let _turn = turn.lock().await;
            if let Err(error) = node.deliver_waiting(&device).await {
                tracing::info!(code = error.code(), detail = %error, "inbox items are still waiting");
            }
        });
    }

    async fn deliver_waiting(&self, device: &str) -> Result<()> {
        while let Some(item) = self.db.delivery_next(device).await? {
            let connection = self.connection(device).ok_or(Error::Unreachable)?;
            if !self.supports(device, INBOX) {
                return Err(Error::Declined("peerOld"));
            }
            let body: Bytes = item.body.into_bytes().into();
            let open = Open::Item {
                id: item.id.clone(),
                snippet: item.kind == Kind::Snippet,
                tags: item.tags,
                created_at: item.created_at,
                bytes: body.len() as u32,
            };
            let state = if self.exchange_with(device, &connection, &open, body).await? {
                Delivery::Delivered
            } else {
                Delivery::Refused
            };
            self.db.delivery_set(&item.id, device, state).await?;
            self.emit(Event::Inbox);
        }
        Ok(())
    }

    /// Gives up early when the device came back over a new connection.
    async fn exchange_with(
        &self,
        id: &str,
        connection: &Connection,
        open: &Open,
        text: Bytes,
    ) -> Result<bool> {
        tokio::select! {
            answer = exchange(connection, open, text) => answer,
            () = self.replaced(id, connection) => Err(Error::Unreachable),
        }
    }

    pub(crate) async fn receive_clipboard(
        &self,
        peer: &str,
        at: i64,
        bytes: u32,
        tx: SendStream,
        rx: RecvStream,
    ) -> Result<()> {
        let settings = self.db.settings().await?;
        let device = self.db.device(peer).await?.ok_or(Error::NotTrusted)?;
        if !settings.clipboard_sync || !device.allow_clipboard {
            return reply(tx, ShareReply::Refused).await;
        }
        let text = read_text(rx, bytes, TEXT_MAX).await?;
        if self.is_newest(peer, at) {
            self.has_arrived(&[hash(&text)]);
            if settings.clipboard_record {
                self.db.clipboard_add(&text, Some(peer)).await?;
                self.emit(Event::Clipboard);
            }
            self.emit(Event::ClipboardArrived(text));
        }
        reply(tx, ShareReply::Accepted).await
    }

    pub(crate) async fn receive_picture(
        &self,
        peer: &str,
        at: i64,
        bytes: u32,
        tx: SendStream,
        rx: RecvStream,
    ) -> Result<()> {
        let settings = self.db.settings().await?;
        let device = self.db.device(peer).await?.ok_or(Error::NotTrusted)?;
        if !settings.clipboard_sync || !device.allow_clipboard {
            return reply(tx, ShareReply::Refused).await;
        }
        let png: Bytes = read_data(rx, bytes, PNG_MAX, PICTURE_TIME).await?.into();
        let file = png.clone();
        let (picture, hashes) = work(move || {
            let picture = Picture::from_png(&file).map_err(|_| Error::Protocol("picture"))?;
            let hashes = [picture.hash(), picture.size_hash()];
            Ok((Arc::new(picture), hashes))
        })
        .await?;
        if self.is_newest(peer, at) {
            self.has_arrived(&hashes);
            if settings.clipboard_record {
                self.db
                    .clipboard_add_picture(picture.clone(), png.clone(), Some(peer))
                    .await?;
                self.emit(Event::Clipboard);
            }
            self.emit(Event::PictureArrived(picture, png));
        }
        reply(tx, ShareReply::Accepted).await
    }

    fn is_newest(&self, peer: &str, at: i64) -> bool {
        let mut newest = lock(&self.sharing.newest);
        let last = newest.entry(peer.to_string()).or_insert(i64::MIN);
        let newer = at > *last;
        *last = at.max(*last);
        newer
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn receive_item(
        &self,
        peer: &str,
        id: String,
        snippet: bool,
        tags: Vec<String>,
        created_at: i64,
        bytes: u32,
        tx: SendStream,
        rx: RecvStream,
    ) -> Result<()> {
        if uuid::Uuid::parse_str(&id).is_err() || id.len() != 36 {
            return Err(Error::Protocol("id"));
        }
        let device = self.db.device(peer).await?.ok_or(Error::NotTrusted)?;
        if !device.allow_inbox {
            return reply(tx, ShareReply::Refused).await;
        }
        let body = read_text(rx, bytes, BODY_MAX).await?;
        // A date from the future would stay on top of the list for ever.
        let created_at = created_at.clamp(0, now());
        let new: Option<Item> = match self
            .db
            .inbox_receive(&id, &body, snippet, tags, created_at, peer)
            .await
        {
            Ok(new) => new,
            Err(Error::Empty | Error::TooLong | Error::Invalid(_)) => {
                return Err(Error::Protocol("inbox item"))
            }
            Err(error) => return Err(error),
        };
        if new.is_some() {
            self.emit(Event::Inbox);
            self.emit(Event::Message {
                peer_name: device.name,
            });
        }
        reply(tx, ShareReply::Accepted).await
    }
}

/// Pictures take a moment, which must not hold up everything else.
async fn work<T: Send + 'static>(job: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(job)
        .await
        .map_err(|e| Error::System(e.to_string()))?
}

/// Sends a message with its text and waits for the answer. True: accepted.
async fn exchange(connection: &Connection, open: &Open, text: Bytes) -> Result<bool> {
    let time = match open {
        Open::Picture { .. } => PICTURE_TIME,
        _ => TIME,
    };
    let work = async {
        let (mut tx, mut rx) = connection.open_bi().await?;
        let write = async {
            send(&mut tx, open).await?;
            let mut rest = text;
            while !rest.is_empty() {
                let piece = rest.split_to(rest.len().min(wire::DATA_MAX));
                send_data(&mut tx, piece).await?;
            }
            tx.finish()?;
            Ok::<_, Error>(())
        };
        // A refusal can come before everything was sent, and stops it.
        let sent = write.await;
        match receive_message(&mut rx).await {
            Ok(ShareReply::Accepted) => sent.map(|()| true),
            Ok(ShareReply::Refused) => Ok(false),
            Err(error) => Err(sent.err().unwrap_or(error)),
        }
    };
    tokio::time::timeout(time, work)
        .await
        .map_err(|_| Error::Unreachable)?
}

async fn read_text(rx: RecvStream, bytes: u32, max: usize) -> Result<String> {
    let body = read_data(rx, bytes, max, TIME).await?;
    String::from_utf8(body).map_err(|_| Error::Protocol("text"))
}

async fn read_data(mut rx: RecvStream, bytes: u32, max: usize, time: Duration) -> Result<Vec<u8>> {
    let bytes = bytes as usize;
    if bytes == 0 || bytes > max {
        return Err(Error::Protocol("length"));
    }
    let read = async {
        let mut body = Vec::new();
        while body.len() < bytes {
            match receive::<ShareReply>(&mut rx).await? {
                Frame::Data(data) if body.len() + data.len() <= bytes => {
                    body.extend_from_slice(&data)
                }
                _ => return Err(Error::Protocol("data expected")),
            }
        }
        Ok(body)
    };
    tokio::time::timeout(time, read)
        .await
        .map_err(|_| Error::Unreachable)?
}

async fn reply(mut tx: SendStream, answer: ShareReply) -> Result<()> {
    send(&mut tx, &answer).await?;
    tx.finish()?;
    let _ = tokio::time::timeout(Duration::from_secs(5), tx.stopped()).await;
    Ok(())
}
