//! The key of this device, and the TLS rules built on it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use data_encoding::HEXLOWER;
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{CertificateError, DigitallySignedStruct, DistinguishedName, SignatureScheme};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

const ALPN: &[u8] = b"tekadrop/1";
/// A connection without any sign of life for this long is lost.
const IDLE: Duration = Duration::from_secs(12);
const KEEP_ALIVE: Duration = Duration::from_secs(4);

/// Where the private key lives. The desktop app uses the system's credential
/// store where there is one.
pub trait KeyStore: Send + Sync {
    fn load(&self) -> Result<Option<Vec<u8>>>;
    fn save(&self, key: &[u8]) -> Result<()>;
}

/// A file only its owner can read.
pub struct FileKeyStore(pub PathBuf);

impl KeyStore for FileKeyStore {
    fn load(&self) -> Result<Option<Vec<u8>>> {
        match std::fs::read(&self.0) {
            Ok(key) => Ok(Some(key)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, key: &[u8]) -> Result<()> {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&self.0)?;
        file.write_all(key)?;
        file.sync_all()?;
        Ok(())
    }
}

/// SHA-256 of a public key, in hex. It names a device everywhere in TekaDrop.
pub type Fingerprint = String;

pub fn fingerprint(public_key: &[u8]) -> Fingerprint {
    HEXLOWER.encode(&Sha256::digest(public_key))
}

pub fn is_fingerprint(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub struct Identity {
    certificate: CertificateDer<'static>,
    key: PrivatePkcs8KeyDer<'static>,
    pub fingerprint: Fingerprint,
}

fn tls(error: impl std::fmt::Display) -> Error {
    Error::Network(error.to_string())
}

impl Identity {
    /// Loads the key, or makes one on first start. A store that fails to
    /// answer is an error: making a new key then would silently break every
    /// existing pairing.
    pub fn load(store: &dyn KeyStore) -> Result<Self> {
        let key = match store.load()? {
            Some(der) => rcgen::KeyPair::try_from(der.as_slice()).map_err(tls)?,
            None => {
                let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ED25519).map_err(tls)?;
                store.save(&key.serialize_der())?;
                tracing::info!("a new device key was created");
                key
            }
        };
        // The certificate only carries the key. Nothing else in it is trusted.
        let certificate = rcgen::CertificateParams::new(vec!["tekadrop".to_string()])
            .and_then(|params| params.self_signed(&key))
            .map_err(tls)?;
        let certificate = certificate.der().clone();
        let fingerprint = fingerprint(&public_key(&certificate).map_err(tls)?);
        Ok(Self {
            certificate,
            key: PrivatePkcs8KeyDer::from(key.serialize_der()),
            fingerprint,
        })
    }

    pub(crate) fn server(&self) -> Result<quinn::ServerConfig> {
        let provider = provider();
        let mut config = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(tls)?
            .with_client_cert_verifier(Arc::new(PeerKey {
                provider,
                expected: None,
            }))
            .with_single_cert(vec![self.certificate.clone()], self.key.clone_key().into())
            .map_err(tls)?;
        config.alpn_protocols = vec![ALPN.to_vec()];
        // Every connection proves its key again.
        config.send_tls13_tickets = 0;
        let crypto = QuicServerConfig::try_from(config).map_err(tls)?;
        let mut server = quinn::ServerConfig::with_crypto(Arc::new(crypto));
        server.transport_config(transport(1));
        server.migration(true);
        Ok(server)
    }

    /// With `expected`, any other key ends the handshake.
    pub(crate) fn client(&self, expected: Option<Fingerprint>) -> Result<quinn::ClientConfig> {
        let provider = provider();
        let mut config = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(tls)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PeerKey { provider, expected }))
            .with_client_auth_cert(vec![self.certificate.clone()], self.key.clone_key().into())
            .map_err(tls)?;
        config.alpn_protocols = vec![ALPN.to_vec()];
        config.resumption = rustls::client::Resumption::disabled();
        let crypto = QuicClientConfig::try_from(config).map_err(tls)?;
        let mut client = quinn::ClientConfig::new(Arc::new(crypto));
        client.transport_config(transport(MAX_STREAMS));
        Ok(client)
    }
}

/// Streams a trusted device may have open at once.
pub(crate) const MAX_STREAMS: u32 = 16;

fn transport(streams: u32) -> Arc<quinn::TransportConfig> {
    let mut config = quinn::TransportConfig::default();
    // The usual method takes every lost packet for a full network. On weak
    // Wi-Fi that made transfers 45 times slower (see `endurance_a_bad_network`).
    config.congestion_controller_factory(Arc::new(quinn::congestion::BbrConfig::default()));
    config
        .max_idle_timeout(IDLE.try_into().ok())
        .keep_alive_interval(Some(KEEP_ALIVE))
        .max_concurrent_bidi_streams(streams.into())
        .max_concurrent_uni_streams(0u32.into())
        .datagram_receive_buffer_size(None)
        .stream_receive_window((8u32 << 20).into())
        .receive_window((16u32 << 20).into())
        .send_window(16 << 20);
    Arc::new(config)
}

// `ring` instead of the default library: it builds everywhere without extra
// tools. The price is no post-quantum key exchange, which `docs/SECURITY.md`
// records.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn public_key(certificate: &CertificateDer<'_>) -> std::result::Result<Vec<u8>, webpki::Error> {
    Ok(webpki::EndEntityCert::try_from(certificate)?
        .subject_public_key_info()
        .to_vec())
}

/// The key the other side proved to hold during the handshake.
pub(crate) fn peer_key(connection: &quinn::Connection) -> Result<Vec<u8>> {
    let identity = connection.peer_identity().ok_or(Error::NotTrusted)?;
    let chain = identity
        .downcast::<Vec<CertificateDer<'static>>>()
        .map_err(|_| Error::NotTrusted)?;
    public_key(chain.first().ok_or(Error::NotTrusted)?).map_err(tls)
}

/// Checks that the other side holds the private key of the certificate it
/// shows (TLS 1.3 signature). Whether that key is *trusted* is decided right
/// after the handshake, before anything else is read.
#[derive(Debug)]
struct PeerKey {
    provider: Arc<CryptoProvider>,
    expected: Option<Fingerprint>,
}

impl PeerKey {
    fn check(&self, certificate: &CertificateDer<'_>) -> std::result::Result<(), rustls::Error> {
        let bad = |e| rustls::Error::InvalidCertificate(e);
        let key = public_key(certificate).map_err(|_| bad(CertificateError::BadEncoding))?;
        match &self.expected {
            Some(expected) if *expected != fingerprint(&key) => {
                Err(bad(CertificateError::ApplicationVerificationFailure))
            }
            _ => Ok(()),
        }
    }

    fn signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            certificate,
            signed,
            &self.provider.signature_verification_algorithms,
        )
    }
}

fn no_tls12() -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
    Err(rustls::Error::General("TLS 1.2 is not used".into()))
}

impl ServerCertVerifier for PeerKey {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        self.check(end_entity)
            .map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        no_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

impl ClientCertVerifier for PeerKey {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> std::result::Result<ClientCertVerified, rustls::Error> {
        self.check(end_entity)
            .map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        no_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
