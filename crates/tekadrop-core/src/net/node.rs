//! This device on the network: one UDP port, the trusted devices, and the
//! connections to them.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use bytes::Bytes;
use quinn::{Connection, Endpoint, Incoming, RecvStream, SendStream};
use serde::Serialize;
use tokio::sync::{oneshot, watch, Notify, Semaphore};
use tokio_util::sync::CancellationToken;

use super::discovery::{Change, Discovery, Found};
use super::identity::{fingerprint, peer_key, Identity, KeyStore, MAX_STREAMS};
use super::pairing::{self, Link, Question, Refusal, Shown, LINK_LIFE};
use super::share::{Sharing, CLIPBOARD, INBOX, PICTURES};
use super::transfer::{Transfers, View, DISK_RESERVE};
use super::wire::{self, close, receive_message, send, Open, Profile};
use super::DEFAULT_PORT;
use crate::devices::{Device, DevicePatch};
use crate::picture::Picture;
use crate::{system, Database, Error, Result};

/// Waiting times between attempts to reach a device that went away. After
/// the last one the device itself connects when it comes back; the slow
/// repeat only covers networks where that fails.
const RETRY: [u64; 6] = [0, 1, 3, 10, 30, 60];
const RETRY_SLOW: u64 = 300;
const HANDSHAKES_MAX: usize = 32;
const NEARBY_MAX: usize = 64;
/// Connection attempts per address and minute.
const RATE_MAX: u32 = 60;

pub struct Config {
    pub key_store: Box<dyn KeyStore>,
    /// Used until the person chooses a folder.
    pub default_download_dir: PathBuf,
    /// 0 takes any free port.
    pub port: u16,
    pub discovery: bool,
    /// Bytes read and sent at a time. At most 1 MiB.
    pub chunk_size: usize,
    pub disk_reserve: u64,
}

impl Config {
    pub fn new(key_store: Box<dyn KeyStore>, default_download_dir: PathBuf) -> Self {
        Self {
            key_store,
            default_download_dir,
            port: DEFAULT_PORT,
            discovery: true,
            chunk_size: 256 * 1024,
            disk_reserve: DISK_RESERVE,
        }
    }
}

/// Tells the shell what to look at again. Never log it: it can carry text.
#[derive(Clone)]
pub enum Event {
    Devices,
    Nearby,
    Pairing,
    Transfers,
    /// Someone has to accept or decline.
    Offer(Box<View>),
    Finished(Box<View>),
    /// The clipboard history changed.
    Clipboard,
    /// Text from another device, to be put on the clipboard.
    ClipboardArrived(String),
    /// The same with a picture, also as the PNG file it came as.
    PictureArrived(Arc<Picture>, Bytes),
    /// Something copied here was held back because it seems secret.
    ClipboardHeld,
    /// The inbox changed.
    Inbox,
    /// A device sent something to the inbox.
    Message {
        peer_name: String,
    },
}

/// A trusted device with its connection.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    #[serde(flatten)]
    pub device: Device,
    pub online: bool,
    pub address: Option<String>,
    /// Round trip in milliseconds.
    pub latency: Option<u64>,
    /// It removed this device from its own list.
    pub forgot_us: bool,
    /// It does not accept clipboard text from here.
    pub clipboard_refused: bool,
    /// Its TekaDrop is too old to share clipboard and inbox. Unknown while away.
    pub outdated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NearbyView {
    pub id: String,
    pub name: String,
    pub os: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    pub text: String,
    /// The QR code row by row, true is dark.
    pub qr: Vec<bool>,
    pub seconds_left: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum Step {
    Connecting,
    /// Waiting for this person. Without digits, a link was used.
    Confirm {
        digits: Option<String>,
    },
    /// Waiting for the person at the other device.
    Waiting {
        digits: Option<String>,
    },
    Done,
    Failed {
        error: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingView {
    pub link: Option<LinkView>,
    pub peer: Option<Profile>,
    pub step: Option<Step>,
}

#[derive(Default)]
struct Window {
    link: Option<Shown>,
    peer: Option<Profile>,
    step: Option<Step>,
    decide: Option<oneshot::Sender<bool>>,
    cancel: CancellationToken,
    /// Tells a session whether it is still the current one.
    session: u64,
}

impl Window {
    fn busy(&self) -> bool {
        matches!(
            self.step,
            Some(Step::Connecting | Step::Confirm { .. } | Step::Waiting { .. })
        )
    }
}

#[derive(Default)]
struct Peer {
    connections: Vec<Connection>,
    addresses: Vec<SocketAddr>,
    allowed: bool,
    paused: bool,
    forgot_us: bool,
    clipboard_refused: bool,
    features: Vec<String>,
    wake: Arc<Notify>,
    stop: CancellationToken,
}

pub struct Node {
    pub(crate) db: Database,
    pub(crate) config: Config,
    pub(crate) transfers: Transfers,
    pub(crate) sharing: Sharing,
    identity: Identity,
    endpoint: Endpoint,
    peers: Mutex<HashMap<String, Peer>>,
    nearby: Mutex<HashMap<String, Found>>,
    window: Mutex<Option<Window>>,
    discovery: Mutex<Option<Discovery>>,
    discovery_failed: Mutex<bool>,
    rate: Mutex<HashMap<IpAddr, (Instant, u32)>>,
    handshakes: Arc<Semaphore>,
    changes: watch::Sender<u64>,
    on_event: Box<dyn Fn(Event) + Send + Sync>,
    stop: CancellationToken,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Node {
    pub async fn start(
        db: Database,
        config: Config,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Arc<Self>> {
        let identity = Identity::load(config.key_store.as_ref())?;
        db.set_device_id(&identity.fingerprint).await?;
        let bind = |port| {
            Endpoint::server(
                identity.server()?,
                SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
            )
            .map_err(Error::from)
        };
        let endpoint = match bind(config.port) {
            Ok(endpoint) => endpoint,
            Err(error) => {
                tracing::info!(%error, "the usual port is taken, using another one");
                bind(0)?
            }
        };
        let node = Arc::new(Self {
            db,
            config,
            transfers: Transfers::default(),
            sharing: Sharing::default(),
            identity,
            endpoint,
            peers: Mutex::default(),
            nearby: Mutex::default(),
            window: Mutex::default(),
            discovery: Mutex::default(),
            discovery_failed: Mutex::default(),
            rate: Mutex::default(),
            handshakes: Arc::new(Semaphore::new(HANDSHAKES_MAX)),
            changes: watch::Sender::new(0),
            on_event: Box::new(on_event),
            stop: CancellationToken::new(),
        });
        if let Err(error) = node.clean_up().await {
            tracing::warn!(code = error.code(), detail = %error, "old temporary files could not be removed");
        }
        for device in node.db.devices().await? {
            node.keep(&device, Duration::ZERO);
        }
        node.background(node.clone().accept());
        node.background(node.clone().watch_progress());
        if node.config.discovery {
            node.start_discovery();
            node.announce().await?;
        }
        tracing::info!(port = node.port(), "listening");
        Ok(node)
    }

    fn background(&self, work: impl std::future::Future<Output = ()> + Send + 'static) {
        let stop = self.stop.clone();
        tokio::spawn(async move { stop.run_until_cancelled(work).await });
    }

    pub(crate) fn emit(&self, event: Event) {
        (self.on_event)(event);
    }

    /// Closes every connection properly, so others see it at once.
    pub async fn shutdown(&self) {
        self.stop.cancel();
        lock(&self.discovery).take();
        self.endpoint.close(close::BYE.into(), b"");
        let _ = tokio::time::timeout(Duration::from_secs(2), self.endpoint.wait_idle()).await;
    }

    pub fn fingerprint(&self) -> &str {
        &self.identity.fingerprint
    }

    pub fn port(&self) -> u16 {
        self.endpoint.local_addr().map(|a| a.port()).unwrap_or(0)
    }

    /// False when mDNS could not start; pairing by address still works.
    pub fn discovery_works(&self) -> bool {
        !*lock(&self.discovery_failed)
    }

    pub(crate) async fn download_dir(&self) -> Result<PathBuf> {
        Ok(self
            .db
            .settings()
            .await?
            .download_dir
            .unwrap_or_else(|| self.config.default_download_dir.clone()))
    }

    async fn profile(&self) -> Result<Profile> {
        let s = self.db.settings().await?;
        Ok(Profile {
            name: s.device_name,
            os: system::os_name(),
            color: s.device_color.name().into(),
            version: env!("CARGO_PKG_VERSION").into(),
            features: vec![CLIPBOARD.into(), INBOX.into(), PICTURES.into()],
        })
    }

    // ---- discovery

    fn start_discovery(self: &Arc<Self>) {
        let node = Arc::downgrade(self);
        let started = Discovery::start(self.fingerprint(), self.port(), move |change| {
            if let Some(node) = node.upgrade() {
                node.seen(change);
            }
        });
        match started {
            Ok(discovery) => *lock(&self.discovery) = Some(discovery),
            Err(error) => {
                tracing::warn!(detail = %error, "discovery could not start");
                *lock(&self.discovery_failed) = true;
            }
        }
    }

    fn seen(&self, change: Change) {
        match change {
            Change::Found(found) => {
                if let Some(peer) = lock(&self.peers).get_mut(&found.fingerprint) {
                    peer.addresses.clone_from(&found.addresses);
                    peer.wake.notify_one();
                }
                let mut nearby = lock(&self.nearby);
                if nearby.len() < NEARBY_MAX || nearby.contains_key(&found.fingerprint) {
                    nearby.insert(found.fingerprint.clone(), found);
                }
            }
            Change::Lost(prefix) => {
                lock(&self.nearby).retain(|id, _| !id.starts_with(&prefix) || prefix.is_empty())
            }
        }
        self.emit(Event::Nearby);
    }

    /// Announces the current name and colour, or hides, as the settings say.
    async fn announce(&self) -> Result<()> {
        let visible = self.db.settings().await?.discoverable;
        let profile = self.profile().await?;
        if let Some(discovery) = lock(&self.discovery).as_ref() {
            if visible {
                discovery.announce(self.fingerprint(), &profile)?;
            } else {
                discovery.hide();
            }
        }
        Ok(())
    }

    /// Call after the name, colour or visibility changed.
    pub async fn settings_changed(self: &Arc<Self>) -> Result<()> {
        self.announce().await?;
        let profile = self.profile().await?;
        let connections: Vec<Connection> = lock(&self.peers)
            .values()
            .filter_map(|p| p.connections.first().cloned())
            .collect();
        for connection in connections {
            let profile = profile.clone();
            tokio::spawn(async move { greet(&connection, profile).await.map(drop) });
        }
        Ok(())
    }

    pub fn nearby(&self) -> Vec<NearbyView> {
        let trusted: HashSet<String> = lock(&self.peers).keys().cloned().collect();
        let mut found: Vec<NearbyView> = lock(&self.nearby)
            .values()
            .filter(|f| !trusted.contains(&f.fingerprint))
            .map(|f| NearbyView {
                id: f.fingerprint.clone(),
                name: f.profile.name.clone(),
                os: f.profile.os.clone(),
                color: f.profile.color.clone(),
            })
            .collect();
        found.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        found
    }

    // ---- connections

    async fn accept(self: Arc<Self>) {
        while let Some(incoming) = self.endpoint.accept().await {
            if !self.within_rate(incoming.remote_address().ip()) {
                incoming.refuse();
                continue;
            }
            // Proves the sender's address before any work is done for it.
            if !incoming.remote_address_validated()
                && incoming.may_retry()
                && self.handshakes.available_permits() < HANDSHAKES_MAX / 2
            {
                let _ = incoming.retry();
                continue;
            }
            let Ok(slot) = self.handshakes.clone().try_acquire_owned() else {
                incoming.refuse();
                continue;
            };
            let node = self.clone();
            tokio::spawn(async move {
                if let Err(error) = node.welcome(incoming, slot).await {
                    tracing::debug!(code = error.code(), detail = %error, "an incoming connection ended");
                }
            });
        }
    }

    fn within_rate(&self, ip: IpAddr) -> bool {
        let mut rate = lock(&self.rate);
        let now = Instant::now();
        rate.retain(|_, (since, _)| now.duration_since(*since) < Duration::from_secs(60));
        let (_, count) = rate.entry(ip).or_insert((now, 0));
        *count += 1;
        *count <= RATE_MAX
    }

    /// The first stream says why someone connected. Without trust the only
    /// accepted answer is pairing.
    async fn welcome(
        self: &Arc<Self>,
        incoming: Incoming,
        slot: tokio::sync::OwnedSemaphorePermit,
    ) -> Result<()> {
        let first = async {
            let connection = incoming.await?;
            let key = peer_key(&connection)?;
            let (tx, mut rx) = connection.accept_bi().await?;
            let open = receive_message::<Open>(&mut rx).await?;
            Ok::<_, Error>((connection, key, open, tx, rx))
        };
        let (connection, key, open, mut tx, rx) =
            tokio::time::timeout(Duration::from_secs(10), first)
                .await
                .map_err(|_| Error::Unreachable)??;
        let id = fingerprint(&key);
        match open {
            Open::Hello { profile } => {
                let (known, paused) = match lock(&self.peers).get(&id) {
                    Some(peer) => (peer.allowed, peer.paused),
                    None => (false, false),
                };
                if !known || paused {
                    connection.close(
                        (if known {
                            close::PAUSED
                        } else {
                            close::NOT_TRUSTED
                        })
                        .into(),
                        b"",
                    );
                    return Err(Error::NotTrusted);
                }
                send(
                    &mut tx,
                    &Open::Hello {
                        profile: self.profile().await?,
                    },
                )
                .await?;
                let _ = tx.finish();
                drop(slot);
                self.register(&id, connection, profile.cleaned()).await
            }
            Open::Pair {
                profile,
                link_proof,
            } => {
                self.answer_pairing(connection, key, (tx, rx), profile, link_proof)
                    .await
            }
            _ => {
                connection.close(close::PROTOCOL.into(), b"");
                Err(Error::Protocol("greeting expected"))
            }
        }
    }

    /// Trusts a device from now on and keeps it connected, starting after
    /// `first`.
    fn keep(self: &Arc<Self>, device: &Device, first: Duration) {
        let mut peers = lock(&self.peers);
        let peer = peers.entry(device.id.clone()).or_default();
        peer.paused = device.paused;
        peer.forgot_us = false;
        if let Some(address) = device.last_address.as_deref().and_then(|a| a.parse().ok()) {
            if peer.addresses.is_empty() {
                peer.addresses.push(address);
            }
        }
        if let Some(found) = lock(&self.nearby).get(&device.id) {
            peer.addresses.clone_from(&found.addresses);
        }
        if !peer.allowed {
            peer.allowed = true;
            let (node, id, wake, stop) = (
                self.clone(),
                device.id.clone(),
                peer.wake.clone(),
                peer.stop.clone(),
            );
            self.background(async move {
                stop.run_until_cancelled(node.keep_connected(&id, &wake, first))
                    .await;
            });
        }
    }

    async fn keep_connected(self: &Arc<Self>, id: &str, wake: &Notify, mut first: Duration) {
        let mut tries = 0;
        loop {
            let (connection, addresses, idle) = {
                let peers = lock(&self.peers);
                let Some(peer) = peers.get(id) else { return };
                (
                    peer.connections.first().cloned(),
                    peer.addresses.clone(),
                    peer.paused || peer.forgot_us,
                )
            };
            if let Some(connection) = connection {
                connection.closed().await;
                tries = 0;
                // `serve` removes it; do not find it again meanwhile.
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
            if idle {
                wake.notified().await;
                tries = 0;
                continue;
            }
            let wait = Duration::from_secs(RETRY.get(tries).copied().unwrap_or(RETRY_SLOW))
                + std::mem::take(&mut first);
            tokio::select! {
                () = tokio::time::sleep(wait) => tries += 1,
                () = wake.notified() => tries = 1,
            }
            // Things may have changed while waiting.
            if self.connection(id).is_some()
                || lock(&self.peers)
                    .get(id)
                    .is_none_or(|p| p.paused || p.forgot_us)
            {
                continue;
            }
            for address in addresses {
                match self.dial(id, address).await {
                    Ok(()) => break,
                    Err(Error::NotTrusted) => {
                        if let Some(peer) = lock(&self.peers).get_mut(id) {
                            peer.forgot_us = true;
                        }
                        self.emit(Event::Devices);
                        break;
                    }
                    Err(error) => tracing::debug!(detail = %error, "a device could not be reached"),
                }
            }
        }
    }

    pub(super) async fn dial(self: &Arc<Self>, id: &str, address: SocketAddr) -> Result<()> {
        let config = self.identity.client(Some(id.to_string()))?;
        let attempt = async {
            let connection = self
                .endpoint
                .connect_with(config, address, "tekadrop")
                .map_err(Error::from)?
                .await?;
            let greeted = greet(&connection, self.profile().await?).await;
            match greeted {
                Ok(profile) => Ok((connection, profile)),
                Err(error) => Err(match connection.close_reason() {
                    Some(quinn::ConnectionError::ApplicationClosed(c))
                        if c.error_code == close::NOT_TRUSTED.into() =>
                    {
                        Error::NotTrusted
                    }
                    _ => error,
                }),
            }
        };
        let (connection, profile) = tokio::time::timeout(Duration::from_secs(6), attempt)
            .await
            .map_err(|_| Error::Unreachable)??;
        self.register(id, connection, profile).await
    }

    /// Adds a connection whose key is trusted and serves it.
    async fn register(
        self: &Arc<Self>,
        id: &str,
        connection: Connection,
        profile: Profile,
    ) -> Result<()> {
        connection.set_max_concurrent_bi_streams(MAX_STREAMS.into());
        let address = connection.remote_address();
        {
            let mut peers = lock(&self.peers);
            let peer = match peers.get_mut(id) {
                Some(peer) if peer.allowed && !peer.paused => peer,
                // Paused while the connection was being made. That is not an
                // end of trust, on either side.
                Some(peer) if peer.allowed => {
                    connection.close(close::PAUSED.into(), b"");
                    return Err(Error::Unreachable);
                }
                _ => {
                    connection.close(close::NOT_TRUSTED.into(), b"");
                    return Err(Error::NotTrusted);
                }
            };
            // Both sides may call at the same moment; that is harmless. A
            // flood is not.
            if peer.connections.len() >= 4 {
                connection.close(close::BUSY.into(), b"");
                return Err(Error::Unreachable);
            }
            peer.forgot_us = false;
            peer.clipboard_refused = false;
            if peer.connections.is_empty() {
                self.sharing.forget_order(id);
            }
            peer.features.clone_from(&profile.features);
            peer.connections.push(connection.clone());
            peer.wake.notify_one();
        }
        self.db
            .device_seen(
                id,
                &profile.name,
                &profile.os,
                &profile.color,
                &address.to_string(),
            )
            .await?;
        self.connections_changed();
        self.deliver(id);
        let (node, id) = (self.clone(), id.to_string());
        tokio::spawn(async move { node.serve(&id, connection).await });
        Ok(())
    }

    fn connections_changed(&self) {
        self.changes.send_modify(|n| *n += 1);
        self.emit(Event::Devices);
    }

    async fn serve(self: &Arc<Self>, id: &str, connection: Connection) {
        while let Ok((tx, rx)) = connection.accept_bi().await {
            let (node, id, connection) = (self.clone(), id.to_string(), connection.clone());
            tokio::spawn(async move {
                if let Err(error) = node.stream(&id, &connection, tx, rx).await {
                    tracing::debug!(code = error.code(), detail = %error, "a stream ended");
                    if matches!(error, Error::Protocol(_)) {
                        tracing::warn!(detail = %error, "a device broke the protocol");
                        connection.close(close::PROTOCOL.into(), b"");
                    }
                }
            });
        }
        let gone = {
            let mut peers = lock(&self.peers);
            peers.get_mut(id).is_some_and(|peer| {
                peer.connections
                    .retain(|c| c.stable_id() != connection.stable_id());
                peer.connections.is_empty()
            })
        };
        if gone {
            if let Err(error) = self.db.device_left(id).await {
                tracing::warn!(code = error.code(), detail = %error, "the last contact could not be saved");
            }
        }
        self.connections_changed();
    }

    async fn stream(
        self: &Arc<Self>,
        id: &str,
        connection: &Connection,
        mut tx: SendStream,
        mut rx: RecvStream,
    ) -> Result<()> {
        let open = tokio::time::timeout(Duration::from_secs(10), receive_message(&mut rx))
            .await
            .map_err(|_| Error::Unreachable)??;
        match open {
            Open::Hello { profile } => {
                let p = profile.cleaned();
                self.db
                    .device_seen(
                        id,
                        &p.name,
                        &p.os,
                        &p.color,
                        &connection.remote_address().to_string(),
                    )
                    .await?;
                self.emit(Event::Devices);
                send(
                    &mut tx,
                    &Open::Hello {
                        profile: self.profile().await?,
                    },
                )
                .await?;
                tx.finish()?;
                Ok(())
            }
            Open::Transfer(offer) => self.receive_offer(id, connection, offer, tx, rx).await,
            Open::Clipboard { at, bytes } => self.receive_clipboard(id, at, bytes, tx, rx).await,
            Open::Picture { at, bytes } => self.receive_picture(id, at, bytes, tx, rx).await,
            Open::Item {
                id: item,
                snippet,
                tags,
                created_at,
                bytes,
            } => {
                self.receive_item(id, item, snippet, tags, created_at, bytes, tx, rx)
                    .await
            }
            Open::Pair { .. } => Err(Error::Protocol("already paired")),
        }
    }

    pub(crate) fn supports(&self, id: &str, feature: &str) -> bool {
        lock(&self.peers)
            .get(id)
            .is_some_and(|p| p.features.iter().any(|f| f == feature))
    }

    pub(crate) fn set_clipboard_refused(&self, id: &str, refused: bool) {
        let changed = lock(&self.peers)
            .get_mut(id)
            .is_some_and(|p| std::mem::replace(&mut p.clipboard_refused, refused) != refused);
        if changed {
            self.emit(Event::Devices);
        }
    }

    /// The newest connection: after a crash there, the one before is dead but
    /// has not been noticed yet.
    pub(crate) fn connection(&self, id: &str) -> Option<Connection> {
        lock(&self.peers)
            .get(id)?
            .connections
            .iter()
            .rev()
            .find(|c| c.close_reason().is_none())
            .cloned()
    }

    /// Returns a moment after a newer connection took the place of this one.
    pub(crate) async fn replaced(&self, id: &str, connection: &Connection) {
        let mut changes = self.changes.subscribe();
        loop {
            changes.borrow_and_update();
            if self
                .connection(id)
                .is_some_and(|c| c.stable_id() != connection.stable_id())
            {
                tokio::time::sleep(Duration::from_secs(1)).await;
                return;
            }
            if changes.changed().await.is_err() {
                return;
            }
        }
    }

    /// Waits until the device is connected. Fails when it is not trusted.
    pub(crate) async fn connected(&self, id: &str) -> Result<Connection> {
        let mut changes = self.changes.subscribe();
        loop {
            changes.borrow_and_update();
            if let Some(connection) = self.connection(id) {
                return Ok(connection);
            }
            if !lock(&self.peers).contains_key(id) {
                return Err(Error::NotTrusted);
            }
            changes.changed().await.map_err(|_| Error::Cancelled)?;
        }
    }

    // ---- trusted devices

    pub async fn devices(&self) -> Result<Vec<DeviceView>> {
        let devices = self.db.devices().await?;
        let peers = lock(&self.peers);
        Ok(devices
            .into_iter()
            .map(|device| {
                let peer = peers.get(&device.id);
                let live =
                    peer.and_then(|p| p.connections.iter().find(|c| c.close_reason().is_none()));
                DeviceView {
                    online: live.is_some(),
                    address: live.map(|c| c.remote_address().ip().to_string()),
                    latency: live.map(|c| c.rtt().as_millis() as u64),
                    forgot_us: peer.is_some_and(|p| p.forgot_us),
                    clipboard_refused: peer.is_some_and(|p| p.clipboard_refused),
                    outdated: live.is_some()
                        && peer.is_some_and(|p| !p.features.iter().any(|f| f == INBOX)),
                    device,
                }
            })
            .collect())
    }

    pub async fn device_update(self: &Arc<Self>, id: &str, patch: DevicePatch) -> Result<()> {
        let paused = patch.paused;
        self.db.device_update(id, patch).await?;
        if let Some(paused) = paused {
            let closing = {
                let mut peers = lock(&self.peers);
                let peer = peers.get_mut(id).ok_or(Error::NotFound)?;
                peer.paused = paused;
                peer.wake.notify_one();
                if paused {
                    std::mem::take(&mut peer.connections)
                } else {
                    Vec::new()
                }
            };
            for connection in closing {
                connection.close(close::PAUSED.into(), b"");
            }
            self.connections_changed();
        }
        self.emit(Event::Devices);
        Ok(())
    }

    /// The network of this device changed: look for everyone again.
    pub fn network_changed(&self) {
        for peer in lock(&self.peers).values() {
            peer.wake.notify_one();
        }
    }

    /// Tries to reach a device now instead of at the next attempt.
    pub fn device_retry(&self, id: &str) -> Result<()> {
        let mut peers = lock(&self.peers);
        let peer = peers.get_mut(id).ok_or(Error::NotFound)?;
        peer.forgot_us = false;
        peer.wake.notify_one();
        Ok(())
    }

    /// Ends the trust. Running transfers stop, and the key is refused from
    /// this moment on.
    pub async fn device_forget(&self, id: &str) -> Result<()> {
        self.db.device_forget(id).await?;
        let peer = lock(&self.peers).remove(id);
        self.cancel_transfers_with(id);
        if let Some(peer) = peer {
            peer.stop.cancel();
            for connection in peer.connections {
                connection.close(close::NOT_TRUSTED.into(), b"");
            }
        }
        self.connections_changed();
        self.emit(Event::Nearby);
        Ok(())
    }

    // ---- pairing

    /// Opens the pairing window: shows a fresh link and lets others ask.
    /// While it is closed, every request to pair is turned away.
    pub fn pairing_open(&self) -> Result<()> {
        let port = self.port();
        let addresses: Vec<SocketAddr> = system::addresses()
            .into_iter()
            .take(6)
            .map(|ip| SocketAddr::from((ip, port)))
            .collect();
        let link = if addresses.is_empty() {
            None
        } else {
            let secret = pairing::random()?;
            let link = Link {
                fingerprint: self.fingerprint().to_string(),
                secret,
                addresses,
            };
            Some(Shown {
                link,
                until: Instant::now() + LINK_LIFE,
            })
        };
        {
            let mut window = lock(&self.window);
            let session = window.as_ref().map_or(0, |w| w.session) + 1;
            if let Some(old) = window.take() {
                old.cancel.cancel();
            }
            *window = Some(Window {
                link,
                session,
                ..Window::default()
            });
        }
        self.emit(Event::Pairing);
        Ok(())
    }

    pub fn pairing_close(&self) {
        if let Some(window) = lock(&self.window).take() {
            window.cancel.cancel();
        }
        self.emit(Event::Pairing);
    }

    /// `None` when the window is closed.
    pub fn pairing(&self) -> Option<PairingView> {
        let window = lock(&self.window);
        let window = window.as_ref()?;
        let link = window.link.as_ref().and_then(|shown| {
            let left = shown.until.checked_duration_since(Instant::now())?;
            let text = shown.link.encode();
            let qr = qrcode::QrCode::with_error_correction_level(&text, qrcode::EcLevel::L).ok()?;
            Some(LinkView {
                qr: qr
                    .to_colors()
                    .into_iter()
                    .map(|c| c == qrcode::Color::Dark)
                    .collect(),
                seconds_left: left.as_secs(),
                text,
            })
        });
        Some(PairingView {
            link,
            peer: window.peer.clone(),
            step: window.step.clone(),
        })
    }

    pub fn pairing_decide(&self, accept: bool) -> Result<()> {
        {
            let mut window = lock(&self.window);
            let window = window.as_mut().ok_or(Error::NotFound)?;
            window
                .decide
                .take()
                .ok_or(Error::NotFound)?
                .send(accept)
                .map_err(|_| Error::NotFound)?;
            if accept {
                if let Some(Step::Confirm { digits }) = window.step.take() {
                    window.step = Some(Step::Waiting { digits });
                }
            }
        }
        self.emit(Event::Pairing);
        Ok(())
    }

    /// Pairs with a device from the nearby list.
    pub fn pair_nearby(self: &Arc<Self>, id: &str) -> Result<()> {
        let addresses = lock(&self.nearby)
            .get(id)
            .ok_or(Error::NotFound)?
            .addresses
            .clone();
        self.start_pairing(addresses, Some(id.to_string()), None)
    }

    /// Pairs with a link, or with an address such as `192.168.1.20`.
    pub fn pair_manually(self: &Arc<Self>, text: &str) -> Result<()> {
        if let Some(link) = Link::decode(text) {
            if link.fingerprint == self.fingerprint() {
                return Err(Error::Invalid("own link"));
            }
            return self.start_pairing(link.addresses, Some(link.fingerprint), Some(link.secret));
        }
        let text = text.trim();
        let address: SocketAddr = text
            .parse()
            .or_else(|_| {
                text.parse::<Ipv4Addr>()
                    .map(|ip| SocketAddr::from((ip, DEFAULT_PORT)))
            })
            .map_err(|_| Error::Invalid("address"))?;
        self.start_pairing(vec![address], None, None)
    }

    fn begin(&self, step: Step, peer: Option<Profile>) -> Result<(u64, CancellationToken)> {
        let mut window = lock(&self.window);
        let window = window
            .as_mut()
            .ok_or(Error::PairingRefused(Refusal::NotReady))?;
        if window.busy() {
            return Err(Error::PairingRefused(Refusal::Busy));
        }
        window.session += 1;
        window.step = Some(step);
        window.peer = peer;
        Ok((window.session, window.cancel.clone()))
    }

    fn update(&self, session: u64, change: impl FnOnce(&mut Window)) {
        if let Some(window) = lock(&self.window).as_mut().filter(|w| w.session == session) {
            change(window);
        }
        self.emit(Event::Pairing);
    }

    /// Puts the question on screen. `sure` skips it for the person who just
    /// opened a link on purpose.
    fn question(&self, session: u64, question: Question, sure: bool) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        self.update(session, |window| {
            window.peer = Some(question.profile);
            if sure {
                window.step = Some(Step::Waiting { digits: None });
                let _ = tx.send(true);
            } else {
                window.step = Some(Step::Confirm {
                    digits: question.digits,
                });
                window.decide = Some(tx);
            }
        });
        rx
    }

    fn start_pairing(
        self: &Arc<Self>,
        addresses: Vec<SocketAddr>,
        expected: Option<String>,
        secret: Option<[u8; 32]>,
    ) -> Result<()> {
        let known = expected
            .as_ref()
            .and_then(|id| lock(&self.nearby).get(id).map(|f| f.profile.clone()));
        let (session, cancel) = self.begin(Step::Connecting, known)?;
        self.emit(Event::Pairing);
        let node = self.clone();
        tokio::spawn(async move {
            let work = async {
                let connection = node.reach(&addresses, expected).await?;
                let key = peer_key(&connection)?;
                if fingerprint(&key) == node.fingerprint() {
                    return Err(Error::Invalid("own address"));
                }
                let sure = secret.is_some();
                let ask = |q| node.question(session, q, sure);
                let result = pairing::start(
                    &connection,
                    node.profile().await?,
                    secret.as_ref(),
                    &ask,
                    |p| node.trust(key.clone(), p),
                )
                .await;
                node.paired(&key, connection, result, true).await
            };
            let result = cancel
                .run_until_cancelled(work)
                .await
                .unwrap_or(Err(Error::Cancelled));
            node.pairing_ended(session, result);
        });
        Ok(())
    }

    async fn reach(
        &self,
        addresses: &[SocketAddr],
        expected: Option<String>,
    ) -> Result<Connection> {
        let mut last = Error::Unreachable;
        for address in addresses {
            let connecting = self.endpoint.connect_with(
                self.identity.client(expected.clone())?,
                *address,
                "tekadrop",
            )?;
            match tokio::time::timeout(Duration::from_secs(4), connecting).await {
                Ok(Ok(connection)) => return Ok(connection),
                Ok(Err(error)) => {
                    tracing::info!(detail = %error, "pairing could not connect");
                    last = Error::Unreachable;
                }
                Err(_) => {}
            }
        }
        Err(last)
    }

    async fn answer_pairing(
        self: &Arc<Self>,
        connection: Connection,
        key: Vec<u8>,
        streams: (SendStream, RecvStream),
        profile: Profile,
        link_proof: Option<String>,
    ) -> Result<()> {
        let (session, cancel) = match self.begin(Step::Connecting, Some(profile.clone().cleaned()))
        {
            Ok(begun) => begun,
            Err(Error::PairingRefused(reason)) => {
                pairing::refuse(streams.0, reason).await;
                connection.close(close::BYE.into(), b"");
                return Err(Error::PairingRefused(reason));
            }
            Err(error) => return Err(error),
        };
        self.emit(Event::Pairing);
        let mut shown = None;
        if link_proof.is_some() {
            self.update(session, |w| shown.clone_from(&w.link));
        }
        let work = async {
            let ask = |q| self.question(session, q, false);
            let store = |p| self.trust(key.clone(), p);
            let result = pairing::answer(
                &connection,
                streams,
                self.profile().await?,
                (profile, link_proof),
                shown,
                &ask,
                store,
            )
            .await;
            // One use only. A wrong secret does not use it up, or anybody
            // could take the link off the screen.
            if !matches!(result, Err(Error::PairingRefused(Refusal::BadLink))) {
                self.update(session, |w| w.link = None);
            }
            self.paired(&key, connection.clone(), result, false).await
        };
        let result = cancel
            .run_until_cancelled(work)
            .await
            .unwrap_or(Err(Error::Cancelled));
        self.pairing_ended(session, result);
        Ok(())
    }

    /// Runs on both sides before either hears that the other is done, so the
    /// first call afterwards always finds its key accepted. The delay leaves
    /// that call to the side that started.
    async fn trust(self: &Arc<Self>, key: Vec<u8>, profile: Profile) -> Result<()> {
        self.db
            .device_trust(&key, &profile.name, &profile.os, &profile.color)
            .await?;
        let device = self
            .db
            .device(&fingerprint(&key))
            .await?
            .ok_or(Error::NotFound)?;
        self.keep(&device, Duration::from_secs(3));
        Ok(())
    }

    /// After pairing, the side that started keeps the connection and greets
    /// again as a trusted device.
    async fn paired(
        self: &Arc<Self>,
        key: &[u8],
        connection: Connection,
        result: Result<()>,
        starter: bool,
    ) -> Result<()> {
        if let Err(error) = result {
            connection.close(close::BYE.into(), b"");
            return Err(error);
        }
        let id = fingerprint(key);
        let address = connection.remote_address();
        if starter {
            connection.close(close::BYE.into(), b"");
        } else {
            // Let the other side read the last message, then hang up.
            let _ = tokio::time::timeout(Duration::from_secs(3), connection.closed()).await;
        }
        if starter {
            self.db.device_address(&id, &address.to_string()).await?;
            if let Some(peer) = lock(&self.peers).get_mut(&id) {
                peer.addresses = vec![address];
                peer.wake.notify_one();
            }
        }
        tracing::info!("a device was paired");
        self.connections_changed();
        self.emit(Event::Nearby);
        Ok(())
    }

    fn pairing_ended(&self, session: u64, result: Result<()>) {
        self.update(session, |window| {
            window.decide = None;
            window.step = match &result {
                Ok(()) => Some(Step::Done),
                Err(Error::Cancelled) => None,
                Err(error) => {
                    tracing::info!(code = error.code(), detail = %error, "pairing did not succeed");
                    Some(Step::Failed {
                        error: error.code().into(),
                    })
                }
            };
        });
    }
}

async fn greet(connection: &Connection, profile: Profile) -> Result<Profile> {
    let (mut tx, mut rx) = connection.open_bi().await?;
    send(&mut tx, &Open::Hello { profile }).await?;
    tx.finish()?;
    match wire::receive_message(&mut rx).await? {
        Open::Hello { profile } => Ok(profile.cleaned()),
        _ => Err(Error::Protocol("greeting")),
    }
}
