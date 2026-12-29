//! Sending and receiving files.
//!
//! One stream per transfer. The receiver says where to continue, so a lost
//! connection only means asking again. Files are written next to their
//! destination under a temporary name and appear there only after their
//! SHA-256 was checked.

use std::collections::HashMap;
use std::future::Future;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use data_encoding::HEXLOWER;
use quinn::{Connection, RecvStream, SendStream};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot, watch, Notify};
use tokio::task::{spawn_blocking, JoinHandle};
use tokio_util::sync::CancellationToken;

use super::names;
use super::node::{Event, Node};
use super::wire::{
    self, receive, send, send_data, Entry, Frame, FromReceiver, FromSender, Offer, Open,
};
use crate::outbox::Picked;
use crate::transfers::{Direction, Record, Status as Stored, Verification};
use crate::{Error, Result};

const ENTRIES_MAX: usize = 100_000;
/// Space left free on the disk whatever happens.
pub const DISK_RESERVE: u64 = 100 << 20;
/// How long a transfer waits for a lost device.
const PATIENCE: Duration = Duration::from_secs(15 * 60);
const ANSWER_TIME: Duration = Duration::from_secs(10 * 60);
const STAGING: &str = ".tekadrop-partial-";
const TICK: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Listing the chosen files.
    Preparing,
    /// Other transfers to the same device go first.
    Queued,
    /// Someone has to accept: here for received files, there for sent ones.
    Asking,
    /// The other device is not connected.
    Waiting,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl State {
    pub fn ended(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: String,
    pub direction: Direction,
    pub peer_id: String,
    pub peer_name: String,
    /// The first chosen file or folder.
    pub name: String,
    pub roots: u32,
    pub files: u64,
    pub bytes: u64,
    pub done: u64,
    /// Bytes per second.
    pub speed: u64,
    pub seconds_left: Option<u64>,
    pub state: State,
    /// Paused here; otherwise paused by the other device.
    pub paused_here: bool,
    pub error: Option<String>,
}

#[derive(Default, Clone, Copy)]
struct Flow {
    here: bool,
    there: bool,
}

struct Live {
    name: String,
    roots: u32,
    files: u64,
    bytes: u64,
    state: State,
    error: Option<String>,
    speed: f64,
    sample: Option<(Instant, u64)>,
}

struct Job {
    id: String,
    direction: Direction,
    peer: String,
    peer_name: String,
    done: AtomicU64,
    live: Mutex<Live>,
    flow: watch::Sender<Flow>,
    cancel: CancellationToken,
    answer: Mutex<Option<oneshot::Sender<bool>>>,
    accepted: AtomicBool,
}

impl Job {
    fn new(
        id: String,
        direction: Direction,
        peer: &str,
        peer_name: &str,
        state: State,
    ) -> Arc<Self> {
        Arc::new(Self {
            id,
            direction,
            peer: peer.to_string(),
            peer_name: peer_name.to_string(),
            done: AtomicU64::new(0),
            live: Mutex::new(Live {
                name: String::new(),
                roots: 0,
                files: 0,
                bytes: 0,
                state,
                error: None,
                speed: 0.0,
                sample: None,
            }),
            flow: watch::Sender::new(Flow::default()),
            cancel: CancellationToken::new(),
            answer: Mutex::new(None),
            accepted: AtomicBool::new(false),
        })
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn describe(&self, entries: &[Entry]) {
        let mut live = self.live();
        live.name = entries
            .first()
            .map(|e| names::safe(&e.path[0]))
            .unwrap_or_default();
        let mut last: Option<&String> = None;
        live.roots = 0;
        for entry in entries {
            // A file on its own is always a root; a folder's entries share one.
            if entry.path.len() == 1 || last != Some(&entry.path[0]) {
                live.roots += 1;
            }
            last = Some(&entry.path[0]);
        }
        live.files = entries.iter().filter(|e| !e.folder).count() as u64;
        live.bytes = entries.iter().map(|e| e.size).sum();
    }

    fn view(&self) -> View {
        let done = self.done.load(Ordering::Relaxed);
        let flow = *self.flow.borrow();
        let live = self.live();
        let running = live.state == State::Running;
        View {
            id: self.id.clone(),
            direction: self.direction,
            peer_id: self.peer.clone(),
            peer_name: self.peer_name.clone(),
            name: live.name.clone(),
            roots: live.roots,
            files: live.files,
            bytes: live.bytes,
            done: done.min(live.bytes),
            speed: if running { live.speed as u64 } else { 0 },
            seconds_left: (running && live.speed > 1.0)
                .then(|| (live.bytes.saturating_sub(done) as f64 / live.speed).ceil() as u64),
            state: live.state,
            paused_here: flow.here,
            error: live.error.clone(),
        }
    }

    /// Running or paused, whichever the two pause buttons say.
    fn moving(&self) -> State {
        let flow = *self.flow.borrow();
        if flow.here || flow.there {
            State::Paused
        } else {
            State::Running
        }
    }

    fn sample(&self) -> bool {
        let done = self.done.load(Ordering::Relaxed);
        let mut live = self.live();
        if live.state != State::Running {
            live.sample = None;
            live.speed = 0.0;
            return false;
        }
        let now = Instant::now();
        if let Some((at, before)) = live.sample {
            let seconds = now.duration_since(at).as_secs_f64();
            if seconds > 0.05 {
                let current = done.saturating_sub(before) as f64 / seconds;
                // Smoothed over about two seconds, so the numbers stay readable.
                live.speed = if live.speed == 0.0 {
                    current
                } else {
                    live.speed * 0.85 + current * 0.15
                };
                live.sample = Some((now, done));
            }
        } else {
            live.sample = Some((now, done));
        }
        true
    }
}

/// A transfer being received. It outlives its connection.
struct Incoming {
    job: Arc<Job>,
    offer: Offer,
    entries: Vec<Entry>,
    /// Ends the session of an older connection when a new one takes over.
    session: Mutex<CancellationToken>,
    progress: tokio::sync::Mutex<Progress>,
}

struct Progress {
    /// Next entry to handle.
    index: usize,
    part: Option<Part>,
    staging: PathBuf,
    target: PathBuf,
    roots: HashMap<String, PathBuf>,
    first: Option<PathBuf>,
    failed: u32,
    mismatch: bool,
    finished: bool,
    sessions: u64,
}

/// An unfinished file with the hash of what is in it.
struct Part {
    path: PathBuf,
    file: std::fs::File,
    hash: Sha256,
    length: u64,
}

#[derive(Default)]
pub(crate) struct Transfers {
    jobs: Mutex<Vec<Arc<Job>>>,
    incoming: Mutex<HashMap<(String, String), Arc<Incoming>>>,
    queues: Mutex<HashMap<String, Arc<tokio::sync::Semaphore>>>,
    wake: Notify,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

struct Source {
    picked: Picked,
    entry: Entry,
}

fn milliseconds(time: std::io::Result<SystemTime>) -> Option<i64> {
    Some(time.ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// A name as it goes over the wire. `\` is allowed in names on Linux only.
fn wire_name(name: &std::ffi::OsStr) -> String {
    name.to_string_lossy().replace(['\\', '/'], "_")
}

/// Lists what will be sent. Links inside folders are left out: they could
/// lead outside of what was chosen.
fn list(picked: Vec<Picked>, cancel: &CancellationToken) -> Result<Vec<Source>> {
    let mut sources = Vec::new();
    for picked in picked {
        let root = match picked {
            Picked::Path(root) => root,
            Picked::Opened { ref name, ref file } => {
                let meta = file.metadata()?;
                sources.push(Source {
                    entry: Entry {
                        path: vec![names::safe(name)],
                        folder: false,
                        size: meta.len(),
                        modified: milliseconds(meta.modified()),
                    },
                    picked,
                });
                continue;
            }
            Picked::Folder {
                ref name,
                ref inside,
                ref open,
            } => {
                let top = names::safe(name);
                sources.push(Source {
                    entry: Entry {
                        path: vec![top.clone()],
                        folder: true,
                        size: 0,
                        modified: None,
                    },
                    picked: picked.clone(),
                });
                for item in inside.iter() {
                    let mut path = vec![top.clone()];
                    path.extend(item.path.iter().map(|part| names::safe(part)));
                    sources.push(Source {
                        entry: Entry {
                            path,
                            folder: item.folder,
                            size: if item.folder { 0 } else { item.size },
                            modified: item.modified,
                        },
                        picked: Picked::Remote {
                            key: item.key.clone(),
                            open: open.clone(),
                        },
                    });
                }
                if sources.len() > ENTRIES_MAX {
                    return Err(Error::Invalid("too many files"));
                }
                continue;
            }
            // Only comes out of a folder.
            Picked::Remote { .. } => continue,
        };
        let top = match root.file_name() {
            Some(name) => wire_name(name),
            None => names::safe(&root.to_string_lossy()),
        };
        for found in walkdir::WalkDir::new(&root)
            .follow_links(false)
            .sort_by_file_name()
        {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let found = match found {
                Ok(found) => found,
                Err(e) if e.depth() == 0 => return Err(Error::NotFound),
                Err(_) => continue,
            };
            let folder = found.file_type().is_dir();
            if !folder && !found.file_type().is_file() {
                continue;
            }
            let Ok(meta) = found.metadata() else { continue };
            let mut path = vec![top.clone()];
            if let Ok(inner) = found.path().strip_prefix(&root) {
                path.extend(inner.components().map(|c| wire_name(c.as_os_str())));
            }
            sources.push(Source {
                picked: Picked::Path(found.path().to_path_buf()),
                entry: Entry {
                    path,
                    folder,
                    size: if folder { 0 } else { meta.len() },
                    modified: milliseconds(meta.modified()),
                },
            });
            if sources.len() > ENTRIES_MAX {
                return Err(Error::Invalid("too many files"));
            }
        }
    }
    if sources.is_empty() {
        Err(Error::NotFound)
    } else {
        Ok(sources)
    }
}

/// Reads at a position of its own: an opened file is shared by its handles.
fn read_at(file: &std::fs::File, buffer: &mut [u8], at: u64) -> std::io::Result<usize> {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::read_at(file, buffer, at);
    #[cfg(windows)]
    return std::os::windows::fs::FileExt::seek_read(file, buffer, at);
}

/// Reads and hashes a file on a blocking thread, a few chunks ahead. The hash
/// covers the whole file, also when sending starts in the middle. `None`
/// means that the file changed or could not be read.
fn read_file(
    picked: Picked,
    entry: Entry,
    offset: u64,
    chunk: usize,
) -> (mpsc::Receiver<Bytes>, JoinHandle<Option<String>>) {
    let (tx, rx) = mpsc::channel(4);
    let task = spawn_blocking(move || {
        let mut modified = entry.modified;
        let file = match picked {
            Picked::Path(path) => Arc::new(std::fs::File::open(path).ok()?),
            Picked::Opened { file, .. } => file,
            Picked::Remote { key, open } => {
                let file = open(&key).ok()?;
                // The list and the file system may round times differently.
                modified = milliseconds(file.metadata().ok()?.modified());
                Arc::new(file)
            }
            Picked::Folder { .. } => return None,
        };
        let unchanged = |file: &std::fs::File| {
            file.metadata()
                .is_ok_and(|m| m.len() == entry.size && milliseconds(m.modified()) == modified)
        };
        if !unchanged(&file) {
            return None;
        }
        let mut hash = Sha256::new();
        let mut at = 0u64;
        while at < entry.size {
            let border = if at < offset { offset } else { entry.size };
            let mut buffer = vec![0u8; chunk.min((border - at).min(chunk as u64) as usize)];
            let n = read_at(&file, &mut buffer, at).ok()?;
            if n == 0 {
                return None;
            }
            buffer.truncate(n);
            hash.update(&buffer);
            at += n as u64;
            if at > offset {
                tx.blocking_send(buffer.into()).ok()?;
            }
        }
        unchanged(&file).then(|| HEXLOWER.encode(&hash.finalize()))
    });
    (rx, task)
}

/// Writes and hashes on a blocking thread and gives the file back at the end.
fn write_file(mut part: Part) -> (mpsc::Sender<Bytes>, JoinHandle<(Part, Result<()>)>) {
    let (tx, mut rx) = mpsc::channel::<Bytes>(8);
    let task = spawn_blocking(move || {
        while let Some(data) = rx.blocking_recv() {
            if let Err(error) = part.file.write_all(&data) {
                // Whatever was half written is cut off, so length and hash
                // always describe the file.
                let _ = part.file.set_len(part.length);
                let _ = part.file.seek(SeekFrom::Start(part.length));
                return (part, Err(error.into()));
            }
            part.hash.update(&data);
            part.length += data.len() as u64;
        }
        (part, Ok(()))
    });
    (tx, task)
}

impl Node {
    pub fn transfers(&self) -> Vec<View> {
        lock(&self.transfers.jobs)
            .iter()
            .map(|j| j.view())
            .collect()
    }

    pub fn transfers_active(&self) -> bool {
        lock(&self.transfers.jobs)
            .iter()
            .any(|j| !j.live().state.ended())
    }

    fn job(&self, id: &str) -> Result<Arc<Job>> {
        lock(&self.transfers.jobs)
            .iter()
            .find(|j| j.id == id)
            .cloned()
            .ok_or(Error::NotFound)
    }

    fn set_state(&self, job: &Job, state: State) {
        {
            let mut live = job.live();
            if live.state == state || live.state.ended() {
                return;
            }
            live.state = state;
        }
        self.transfers.wake.notify_one();
        self.emit(Event::Transfers);
    }

    pub fn transfer_answer(&self, id: &str, accept: bool) -> Result<()> {
        let answer = lock(&self.job(id)?.answer).take().ok_or(Error::NotFound)?;
        answer.send(accept).map_err(|_| Error::NotFound)
    }

    pub fn transfer_pause(&self, id: &str, paused: bool) -> Result<()> {
        let job = self.job(id)?;
        job.flow.send_modify(|f| f.here = paused);
        let state = job.live().state;
        if matches!(state, State::Running | State::Paused) {
            self.set_state(&job, job.moving());
        }
        Ok(())
    }

    pub fn transfer_cancel(&self, id: &str) -> Result<()> {
        self.job(id)?.cancel.cancel();
        Ok(())
    }

    /// Removes an ended transfer from the list. History keeps it.
    pub fn transfer_dismiss(&self, id: &str) -> Result<()> {
        lock(&self.transfers.jobs).retain(|j| j.id != id || !j.live().state.ended());
        self.emit(Event::Transfers);
        Ok(())
    }

    pub(crate) fn cancel_transfers_with(&self, peer: &str) {
        for job in lock(&self.transfers.jobs).iter().filter(|j| j.peer == peer) {
            job.cancel.cancel();
        }
    }

    /// Measures speed while something moves, and sleeps otherwise.
    pub(crate) async fn watch_progress(self: Arc<Self>) {
        loop {
            let jobs = lock(&self.transfers.jobs).clone();
            if jobs.iter().filter(|j| j.sample()).count() > 0 {
                self.emit(Event::Transfers);
                tokio::time::sleep(TICK).await;
            } else {
                self.transfers.wake.notified().await;
            }
        }
    }

    /// Sends files and folders to a trusted device. Returns at once.
    pub async fn send_files(
        self: &Arc<Self>,
        peer: &str,
        picked: Vec<impl Into<Picked>>,
    ) -> Result<String> {
        let picked: Vec<Picked> = picked.into_iter().map(Into::into).collect();
        let device = self.db.device(peer).await?.ok_or(Error::NotTrusted)?;
        let Some(first) = picked.first() else {
            return Err(Error::Empty);
        };
        let name = match first {
            Picked::Path(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Picked::Opened { name, .. } | Picked::Folder { name, .. } => name.clone(),
            Picked::Remote { .. } => String::new(),
        };
        let job = Job::new(
            crate::database::new_id(),
            Direction::Sent,
            peer,
            &device.name,
            State::Preparing,
        );
        job.live().name = name;
        let id = job.id.clone();
        lock(&self.transfers.jobs).push(job.clone());
        self.emit(Event::Transfers);
        let node = self.clone();
        tokio::spawn(async move {
            let result = node.send_job(&job, picked).await;
            node.end(&job, result, None).await;
        });
        Ok(id)
    }

    async fn end(&self, job: &Job, result: Result<(u32, bool)>, folder: Option<&Path>) {
        let (state, stored, verification, error) = match result {
            Ok((0, _)) => (
                State::Completed,
                Stored::Completed,
                Verification::Verified,
                None,
            ),
            Ok((_, true)) => (
                State::Failed,
                Stored::Failed,
                Verification::Mismatch,
                Some("mismatch"),
            ),
            Ok(_) => (
                State::Failed,
                Stored::Failed,
                Verification::Pending,
                Some("changed"),
            ),
            Err(Error::Cancelled) => (
                State::Cancelled,
                Stored::Cancelled,
                Verification::Pending,
                None,
            ),
            Err(Error::Declined(reason)) => (
                State::Failed,
                Stored::Failed,
                Verification::Pending,
                Some(reason),
            ),
            Err(error) => {
                tracing::warn!(code = error.code(), detail = %error, "a transfer failed");
                (
                    State::Failed,
                    Stored::Failed,
                    Verification::Pending,
                    Some(error.code()),
                )
            }
        };
        job.live().error = error.map(str::to_string);
        if let Err(error) = self
            .db
            .transfer_end(&job.id, stored, verification, error, folder)
            .await
        {
            tracing::warn!(code = error.code(), detail = %error, "history could not be written");
        }
        self.set_state(job, state);
        self.emit(Event::Finished(Box::new(job.view())));
    }

    async fn record(&self, job: &Job) -> Result<()> {
        let own = self.db.settings().await?.device_name;
        let (source, destination) = match job.direction {
            Direction::Sent => (own.as_str(), job.peer_name.as_str()),
            Direction::Received => (job.peer_name.as_str(), own.as_str()),
        };
        let view = job.view();
        self.db
            .transfer_start(&Record {
                id: &job.id,
                direction: job.direction,
                peer_id: &job.peer,
                source_name: source,
                destination_name: destination,
                item_name: &view.name,
                root_count: view.roots,
                file_count: view.files as i64,
                total_bytes: i64::try_from(view.bytes).map_err(|_| Error::Invalid("size"))?,
            })
            .await
    }

    async fn send_job(
        self: &Arc<Self>,
        job: &Arc<Job>,
        picked: Vec<Picked>,
    ) -> Result<(u32, bool)> {
        let cancel = job.cancel.clone();
        let sources = spawn_blocking(move || list(picked, &cancel))
            .await
            .map_err(|e| Error::System(e.to_string()))??;
        job.describe(&sources.iter().map(|s| s.entry.clone()).collect::<Vec<_>>());
        self.record(job).await?;
        let sources = Arc::new(sources);

        let queue = lock(&self.transfers.queues)
            .entry(job.peer.clone())
            .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(2)))
            .clone();
        self.set_state(job, State::Queued);
        let _turn = tokio::select! {
            turn = queue.acquire() => turn.map_err(|_| Error::Cancelled)?,
            () = job.cancel.cancelled() => return Err(Error::Cancelled),
        };
        let mut lost = Instant::now();
        loop {
            if self.connection(&job.peer).is_none() {
                self.set_state(job, State::Waiting);
            }
            let left = PATIENCE.saturating_sub(lost.elapsed());
            let connection = tokio::select! {
                found = tokio::time::timeout(left, self.connected(&job.peer)) => found.map_err(|_| Error::Unreachable)??,
                () = job.cancel.cancelled() => return Err(Error::Cancelled),
            };
            match self.send_session(job, &connection, &sources).await {
                Err(error) if !job.cancel.is_cancelled() && connection.close_reason().is_some() => {
                    tracing::info!(detail = %error, "connection lost during a transfer");
                    self.set_state(job, State::Waiting);
                    lost = Instant::now();
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                other => return other,
            }
        }
    }

    async fn send_session(
        &self,
        job: &Arc<Job>,
        connection: &Connection,
        sources: &Arc<Vec<Source>>,
    ) -> Result<(u32, bool)> {
        let (mut tx, mut rx) = connection.open_bi().await?;
        let work = async {
            let offer = Offer {
                id: job.id.clone(),
                files: sources.iter().filter(|s| !s.entry.folder).count() as u64,
                bytes: sources.iter().map(|s| s.entry.size).sum(),
                entries: sources.len() as u32,
            };
            send(&mut tx, &Open::Transfer(offer)).await?;
            let mut batch = Vec::new();
            let mut size = 0;
            for source in sources.iter() {
                // Escaping can make text longer, so stay far below the limit.
                let length = source
                    .entry
                    .path
                    .iter()
                    .map(|p| p.len() * 6 + 3)
                    .sum::<usize>()
                    + 100;
                if size + length > wire::MESSAGE_MAX - 1024 {
                    send(
                        &mut tx,
                        &FromSender::Entries {
                            entries: std::mem::take(&mut batch),
                        },
                    )
                    .await?;
                    size = 0;
                }
                size += length;
                batch.push(source.entry.clone());
            }
            send(&mut tx, &FromSender::Entries { entries: batch }).await?;

            // After a lost connection nobody is asked again.
            if !job.accepted.load(Ordering::Relaxed) {
                self.set_state(job, State::Asking);
            }
            let (index, offset) = match wire::receive_message(&mut rx).await? {
                FromReceiver::Accept { index, offset } => (index as usize, offset),
                FromReceiver::Decline { reason } => {
                    return Err(Error::Declined(match reason.as_str() {
                        "diskFull" => "peerDiskFull",
                        "notAllowed" => "notAllowed",
                        _ => "declined",
                    }))
                }
                _ => return Err(Error::Protocol("answer")),
            };
            if index > sources.len()
                || (offset > 0 && sources.get(index).is_none_or(|s| offset > s.entry.size))
            {
                return Err(Error::Protocol("position"));
            }
            job.accepted.store(true, Ordering::Relaxed);
            let before: u64 = sources[..index].iter().map(|s| s.entry.size).sum();
            job.done.store(before + offset, Ordering::Relaxed);
            // A pause pressed there belongs to the old connection; it is
            // announced again if it still holds.
            job.flow.send_modify(|f| f.there = false);
            self.set_state(job, job.moving());

            // Messages from the receiver arrive while data flows.
            let mut listen = std::pin::pin!(async {
                loop {
                    match wire::receive_message(&mut rx).await? {
                        FromReceiver::Pause => self.paused_there(job, true),
                        FromReceiver::Resume => self.paused_there(job, false),
                        FromReceiver::Done { failed, mismatch } => return Ok((failed, mismatch)),
                        _ => return Err(Error::Protocol("message")),
                    }
                }
            });
            let push = async {
                let mut told = false;
                for (i, source) in sources.iter().enumerate().skip(index) {
                    if source.entry.folder {
                        continue;
                    }
                    let offset = if i == index { offset } else { 0 };
                    self.gate(job, &mut tx, &mut told).await?;
                    send(
                        &mut tx,
                        &FromSender::File {
                            index: i as u32,
                            offset,
                        },
                    )
                    .await?;
                    let (mut data, hash) = read_file(
                        source.picked.clone(),
                        source.entry.clone(),
                        offset,
                        self.config.chunk_size,
                    );
                    while let Some(chunk) = data.recv().await {
                        self.gate(job, &mut tx, &mut told).await?;
                        let length = chunk.len() as u64;
                        send_data(&mut tx, chunk).await?;
                        job.done.fetch_add(length, Ordering::Relaxed);
                    }
                    let sha256 = hash.await.ok().flatten();
                    send(&mut tx, &FromSender::FileEnd { sha256 }).await?;
                }
                tx.finish()?;
                Ok::<_, Error>(())
            };
            let early = tokio::select! {
                pushed = push => { pushed?; None }
                heard = &mut listen => Some(heard),
            };
            match early {
                Some(heard) => heard,
                None => listen.await,
            }
        };
        let result = tokio::select! {
            result = work => result,
            () = job.cancel.cancelled() => Err(Error::Cancelled),
        };
        if result.is_err() {
            let _ = tx.reset(wire::CANCELLED.into());
            let _ = rx.stop(wire::CANCELLED.into());
        }
        result
    }

    fn paused_there(&self, job: &Job, paused: bool) {
        job.flow.send_modify(|f| f.there = paused);
        self.set_state(job, job.moving());
    }

    /// Holds the sender while either side paused, and tells the other side.
    async fn gate(&self, job: &Job, tx: &mut SendStream, told: &mut bool) -> Result<()> {
        let mut flow = job.flow.subscribe();
        loop {
            let now = *flow.borrow_and_update();
            if now.here != *told {
                *told = now.here;
                send(
                    tx,
                    &if now.here {
                        FromSender::Pause
                    } else {
                        FromSender::Resume
                    },
                )
                .await?;
            }
            if !now.here && !now.there {
                return Ok(());
            }
            self.set_state(job, State::Paused);
            flow.changed().await.map_err(|_| Error::Cancelled)?;
        }
    }

    /// Handles an offer from a trusted device.
    pub(crate) async fn receive_offer(
        self: &Arc<Self>,
        peer: &str,
        connection: &Connection,
        offer: Offer,
        mut tx: SendStream,
        mut rx: RecvStream,
    ) -> Result<()> {
        let entries = tokio::time::timeout(Duration::from_secs(60), read_entries(&offer, &mut rx))
            .await
            .map_err(|_| Error::Unreachable)??;
        let key = (peer.to_string(), offer.id.clone());
        let known = lock(&self.transfers.incoming).get(&key).cloned();
        let incoming = match known {
            Some(known) if known.offer == offer && known.entries == entries => known,
            Some(_) => return Err(Error::Protocol("offer changed")),
            None => match self.ask(peer, connection, &offer, entries, &mut rx).await {
                Ok(incoming) => {
                    lock(&self.transfers.incoming).insert(key, incoming.clone());
                    incoming
                }
                Err(Error::Declined(reason)) => {
                    send(
                        &mut tx,
                        &FromReceiver::Decline {
                            reason: reason.into(),
                        },
                    )
                    .await?;
                    return delivered(tx).await.map(drop);
                }
                Err(error) => return Err(error),
            },
        };
        self.receive_session(&incoming, tx, rx).await
    }

    /// Everything that must be true before the first byte is accepted.
    async fn ask(
        self: &Arc<Self>,
        peer: &str,
        connection: &Connection,
        offer: &Offer,
        entries: Vec<Entry>,
        rx: &mut RecvStream,
    ) -> Result<Arc<Incoming>> {
        let device = self.db.device(peer).await?.ok_or(Error::NotTrusted)?;
        if !device.allow_files {
            return Err(Error::Declined("notAllowed"));
        }
        let target = self.download_dir().await?;
        let room = |target: PathBuf, bytes: u64, reserve: u64| async move {
            let free = spawn_blocking(move || {
                std::fs::create_dir_all(&target)?;
                fs4::available_space(&target)
            })
            .await
            .map_err(|e| Error::System(e.to_string()))??;
            if bytes.saturating_add(reserve) > free {
                Err(Error::Declined("diskFull"))
            } else {
                Ok(())
            }
        };
        room(target.clone(), offer.bytes, self.config.disk_reserve).await?;

        let state = if device.auto_accept {
            State::Queued
        } else {
            State::Asking
        };
        let job = Job::new(
            offer.id.clone(),
            Direction::Received,
            peer,
            &device.name,
            state,
        );
        job.describe(&entries);
        {
            let mut jobs = lock(&self.transfers.jobs);
            let asking = jobs
                .iter()
                .filter(|j| j.peer == peer && j.live().state == State::Asking);
            if asking.count() >= 4 || jobs.iter().any(|j| j.id == job.id) {
                return Err(Error::Declined("busy"));
            }
            jobs.push(job.clone());
        }
        let answer = async {
            if device.auto_accept {
                return Ok(());
            }
            let (yes, answer) = oneshot::channel();
            *lock(&job.answer) = Some(yes);
            self.emit(Event::Transfers);
            self.emit(Event::Offer(Box::new(job.view())));
            tokio::select! {
                answer = tokio::time::timeout(ANSWER_TIME, answer) => match answer {
                    Ok(Ok(true)) => Ok(()),
                    _ => Err(Error::Declined("declined")),
                },
                () = job.cancel.cancelled() => Err(Error::Declined("declined")),
                // The sender gave up or left: the question disappears.
                _ = rx.received_reset() => Err(Error::Cancelled),
                _ = connection.closed() => Err(Error::Cancelled),
            }
        };
        let prepared = async {
            answer.await?;
            // Time may have passed since the first look.
            room(target.clone(), offer.bytes, self.config.disk_reserve).await?;
            let staging = target.join(format!("{STAGING}{}", offer.id));
            std::fs::create_dir(&staging)?;
            self.record(&job).await?;
            Ok(staging)
        };
        match prepared.await {
            Ok(staging) => Ok(Arc::new(Incoming {
                job,
                offer: offer.clone(),
                entries,
                session: Mutex::default(),
                progress: tokio::sync::Mutex::new(Progress {
                    index: 0,
                    part: None,
                    staging,
                    target,
                    roots: HashMap::new(),
                    first: None,
                    failed: 0,
                    mismatch: false,
                    finished: false,
                    sessions: 0,
                }),
            })),
            Err(error) => {
                lock(&self.transfers.jobs).retain(|j| !Arc::ptr_eq(j, &job));
                self.emit(Event::Transfers);
                Err(error)
            }
        }
    }

    async fn receive_session(
        self: &Arc<Self>,
        incoming: &Arc<Incoming>,
        mut tx: SendStream,
        mut rx: RecvStream,
    ) -> Result<()> {
        let session = CancellationToken::new();
        std::mem::replace(&mut *lock(&incoming.session), session.clone()).cancel();
        let mut progress = incoming.progress.lock().await;
        progress.sessions += 1;
        let job = &incoming.job;
        if progress.finished {
            // The last answer got lost with the connection.
            if job.live().state == State::Cancelled {
                return Err(Error::Cancelled);
            }
            send(
                &mut tx,
                &FromReceiver::Accept {
                    index: incoming.entries.len() as u32,
                    offset: 0,
                },
            )
            .await?;
            send(
                &mut tx,
                &FromReceiver::Done {
                    failed: progress.failed,
                    mismatch: progress.mismatch,
                },
            )
            .await?;
            return delivered(tx).await.map(drop);
        }
        let result = self
            .pull(incoming, &mut progress, &mut tx, &mut rx, &session)
            .await;
        let lost = matches!(result, Err(Error::Network(_)));
        if lost && !job.cancel.is_cancelled() {
            self.set_state(job, State::Waiting);
            let (node, incoming, sessions) = (self.clone(), incoming.clone(), progress.sessions);
            tokio::spawn(async move {
                tokio::select! {
                    () = tokio::time::sleep(PATIENCE) => {}
                    () = incoming.job.cancel.cancelled() => {}
                }
                let mut progress = incoming.progress.lock().await;
                if progress.sessions == sessions && !progress.finished {
                    let cancelled = incoming.job.cancel.is_cancelled();
                    let error = if cancelled {
                        Error::Cancelled
                    } else {
                        Error::Unreachable
                    };
                    node.close_incoming(&incoming, &mut progress, Err(error))
                        .await;
                }
            });
            return result.map(drop);
        }
        match &result {
            Ok((failed, mismatch)) => {
                // Close first: "done" must be true when the sender hears it.
                let answer = FromReceiver::Done {
                    failed: *failed,
                    mismatch: *mismatch,
                };
                self.close_incoming(incoming, &mut progress, result).await;
                send(&mut tx, &answer).await?;
                if delivered(tx).await? {
                    lock(&self.transfers.incoming).retain(|_, i| !Arc::ptr_eq(i, incoming));
                }
                Ok(())
            }
            Err(_) => {
                let _ = tx.reset(wire::CANCELLED.into());
                let _ = rx.stop(wire::CANCELLED.into());
                self.close_incoming(incoming, &mut progress, result).await;
                Ok(())
            }
        }
    }

    async fn close_incoming(
        &self,
        incoming: &Incoming,
        progress: &mut Progress,
        result: Result<(u32, bool)>,
    ) {
        progress.finished = true;
        progress.part = None;
        if let Err(error) = std::fs::remove_dir_all(&progress.staging) {
            tracing::warn!(kind = ?error.kind(), "temporary files could not be removed");
        }
        let complete = matches!(result, Ok((0, _)));
        self.end(&incoming.job, result, progress.first.as_deref())
            .await;
        if complete {
            let view = incoming.job.view();
            let name = if view.roots > 1 {
                format!("{} (+{})", view.name, view.roots - 1)
            } else {
                view.name
            };
            match self.db.inbox_add_file(name, &view.peer_id, &view.id).await {
                Ok(()) => self.emit(Event::Inbox),
                Err(error) => {
                    tracing::warn!(code = error.code(), detail = %error, "the inbox could not be written")
                }
            }
        }
    }

    /// Nothing in here may simply be dropped: the unfinished file has to come
    /// back from its writer. Waiting is therefore done in `unless_ended`.
    async fn pull(
        &self,
        incoming: &Incoming,
        progress: &mut Progress,
        tx: &mut SendStream,
        rx: &mut RecvStream,
        session: &CancellationToken,
    ) -> Result<(u32, bool)> {
        let job = &incoming.job;
        let entries = &incoming.entries;
        let offset = progress.part.as_ref().map_or(0, |p| p.length);
        let before: u64 = entries[..progress.index].iter().map(|e| e.size).sum();
        job.done.store(before + offset, Ordering::Relaxed);
        send(
            tx,
            &FromReceiver::Accept {
                index: progress.index as u32,
                offset,
            },
        )
        .await?;
        // A pause pressed there belongs to the old connection.
        job.flow.send_modify(|f| f.there = false);
        self.set_state(job, job.moving());

        let mut told = false;
        loop {
            // Folders carry no data; create them when their turn comes.
            while progress.index < entries.len() && entries[progress.index].folder {
                progress.make_folder(&entries[progress.index].path)?;
                progress.index += 1;
            }
            if progress.index == entries.len() {
                return Ok((progress.failed, progress.mismatch));
            }
            let entry = &entries[progress.index];
            let start = unless_ended(job, session, async {
                loop {
                    self.hold(job, tx, rx, &mut told).await?;
                    match wire::receive_message(rx).await? {
                        FromSender::Pause => self.paused_there(job, true),
                        FromSender::Resume => self.paused_there(job, false),
                        FromSender::File { index, offset } => return Ok((index as usize, offset)),
                        _ => return Err(Error::Protocol("file expected")),
                    }
                }
            })
            .await?;
            let part = match progress.part.take() {
                Some(part) => part,
                None => Part::create(progress.staging.join(progress.index.to_string()))?,
            };
            if start != (progress.index, part.length) {
                progress.part = Some(part);
                return Err(Error::Protocol("position"));
            }
            // From here the part must come back whatever happens: a lost
            // connection continues with it.
            let (data, writer) = write_file(part);
            let work = self.pull_file(job, entry, start.1, data, tx, rx, &mut told);
            let outcome = unless_ended(job, session, work).await;
            let (part, written) = writer.await.map_err(|e| Error::System(e.to_string()))?;
            written?;
            match outcome {
                Err(error) => {
                    progress.part = Some(part);
                    return Err(error);
                }
                Ok(sha256) => {
                    let whole = part.length == entry.size;
                    let hash = HEXLOWER.encode(&part.hash.clone().finalize());
                    match sha256 {
                        Some(expected) if whole && expected == hash => {
                            progress.place(part, entry)?
                        }
                        sent => {
                            progress.failed += 1;
                            progress.mismatch |= sent.is_some();
                            drop(part.file);
                            std::fs::remove_file(part.path)?;
                            // Count it as handled, so progress reaches the end.
                            let after: u64 =
                                entries[..=progress.index].iter().map(|e| e.size).sum();
                            job.done.store(after, Ordering::Relaxed);
                        }
                    }
                    progress.index += 1;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn pull_file(
        &self,
        job: &Job,
        entry: &Entry,
        mut length: u64,
        data: mpsc::Sender<Bytes>,
        tx: &mut SendStream,
        rx: &mut RecvStream,
        told: &mut bool,
    ) -> Result<Option<String>> {
        loop {
            self.hold(job, tx, rx, told).await?;
            match receive(rx).await? {
                Frame::Data(bytes) => {
                    length += bytes.len() as u64;
                    if length > entry.size {
                        return Err(Error::Protocol("more data than announced"));
                    }
                    let n = bytes.len() as u64;
                    if data.send(bytes).await.is_err() {
                        // The writer stopped; its error is reported by the caller.
                        return Err(Error::Cancelled);
                    }
                    job.done.fetch_add(n, Ordering::Relaxed);
                }
                Frame::Message(FromSender::Pause) => self.paused_there(job, true),
                Frame::Message(FromSender::Resume) => self.paused_there(job, false),
                Frame::Message(FromSender::FileEnd { sha256 }) => return Ok(sha256),
                Frame::Message(_) => return Err(Error::Protocol("message")),
            }
        }
    }

    /// Stops reading while paused here. The sender is told, and flow control
    /// stops it in any case.
    async fn hold(
        &self,
        job: &Job,
        tx: &mut SendStream,
        rx: &mut RecvStream,
        told: &mut bool,
    ) -> Result<()> {
        let mut flow = job.flow.subscribe();
        loop {
            let here = flow.borrow_and_update().here;
            if here != *told {
                *told = here;
                send(
                    tx,
                    &if here {
                        FromReceiver::Pause
                    } else {
                        FromReceiver::Resume
                    },
                )
                .await?;
                self.set_state(job, job.moving());
            }
            if !here {
                return Ok(());
            }
            tokio::select! {
                changed = flow.changed() => changed.map_err(|_| Error::Cancelled)?,
                reset = rx.received_reset() => return Err(match reset {
                    Ok(_) => Error::Cancelled,
                    Err(error) => Error::Network(error.to_string()),
                }),
            }
        }
    }

    /// Removes what a crash or a closed app left behind.
    pub(crate) async fn clean_up(&self) -> Result<()> {
        self.db.transfers_interrupted().await?;
        let folder = self.download_dir().await?;
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let ours = name
                .to_str()
                .and_then(|n| n.strip_prefix(STAGING))
                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok());
            if ours && entry.file_type().is_ok_and(|t| t.is_dir()) {
                std::fs::remove_dir_all(entry.path())?;
            }
        }
        Ok(())
    }
}

/// Lets the last message arrive before the stream goes away. True when the
/// other side confirmed it.
async fn delivered(mut tx: SendStream) -> Result<bool> {
    tx.finish()?;
    Ok(matches!(
        tokio::time::timeout(Duration::from_secs(5), tx.stopped()).await,
        Ok(Ok(None))
    ))
}

/// Runs `work` until this transfer is cancelled or a newer connection takes
/// it over.
async fn unless_ended<T>(
    job: &Job,
    session: &CancellationToken,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::select! {
        result = work => result,
        () = job.cancel.cancelled() => Err(Error::Cancelled),
        () = session.cancelled() => Err(Error::Network("replaced by a newer connection".into())),
    }
}

async fn read_entries(offer: &Offer, rx: &mut RecvStream) -> Result<Vec<Entry>> {
    let bad = |what| Err(Error::Protocol(what));
    if uuid::Uuid::parse_str(&offer.id).is_err() || offer.id.len() != 36 {
        return bad("id");
    }
    let count = offer.entries as usize;
    if count == 0 || count > ENTRIES_MAX {
        return bad("number of entries");
    }
    let mut entries: Vec<Entry> = Vec::new();
    while entries.len() < count {
        let FromSender::Entries { entries: more } = wire::receive_message(rx).await? else {
            return bad("entries expected");
        };
        if more.is_empty() || entries.len() + more.len() > count {
            return bad("number of entries");
        }
        entries.extend(more);
    }
    let mut bytes = 0u64;
    for entry in &entries {
        names::check(entry)?;
        bytes = bytes
            .checked_add(entry.size)
            .ok_or(Error::Protocol("size"))?;
    }
    let files = entries.iter().filter(|e| !e.folder).count() as u64;
    if bytes != offer.bytes || files != offer.files || i64::try_from(bytes).is_err() {
        return bad("totals");
    }
    Ok(entries)
}

impl Part {
    fn create(path: PathBuf) -> Result<Self> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        Ok(Self {
            path,
            file,
            hash: Sha256::new(),
            length: 0,
        })
    }
}

/// Tells Windows that a file came from elsewhere, as browsers do, so that it
/// warns before running an unknown program. Must come before the date is set.
#[cfg(windows)]
fn mark_foreign(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    // Drives without NTFS, such as most USB sticks, have no place for it.
    if let Err(error) = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        tracing::debug!(%error, "a received file could not be marked");
    }
}
#[cfg(not(windows))]
fn mark_foreign(_path: &Path) {}

impl Progress {
    /// The folder for `path`, created if needed. A chosen folder never merges
    /// with an existing one: it gets a free name of its own.
    fn make_folder(&mut self, path: &[String]) -> Result<PathBuf> {
        let Some((root, inner)) = path.split_first() else {
            return Ok(self.target.clone());
        };
        let mut folder = match self.roots.get(root) {
            Some(known) => known.clone(),
            None => {
                let made = names::reserve_folder(&self.target, &names::safe(root))?;
                self.roots.insert(root.clone(), made.clone());
                self.first.get_or_insert_with(|| made.clone());
                made
            }
        };
        for name in inner {
            folder.push(names::safe(name));
        }
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    /// Moves a checked file to its place.
    fn place(&mut self, part: Part, entry: &Entry) -> Result<()> {
        mark_foreign(&part.path);
        if let Some(time) = entry
            .modified
            .and_then(|ms| UNIX_EPOCH.checked_add(Duration::from_millis(ms.try_into().ok()?)))
        {
            // Only a nicety; some file systems refuse old dates.
            let _ = part.file.set_modified(time);
        }
        drop(part.file);
        let (name, folder) = entry.path.split_last().ok_or(Error::Protocol("path"))?;
        let folder = self.make_folder(folder)?;
        // The empty file holds the name, and is replaced by the real one.
        let place = names::reserve_file(&folder, &names::safe(name))?;
        if let Err(error) = std::fs::rename(&part.path, &place) {
            let _ = std::fs::remove_file(&place);
            return Err(error.into());
        }
        self.first.get_or_insert(place);
        Ok(())
    }
}
