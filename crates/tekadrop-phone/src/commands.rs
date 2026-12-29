//! The same commands as `src-tauri/src/commands`, for the same interface.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tekadrop_core::devices::DevicePatch;
use tekadrop_core::inbox::{ExportFormat, Filter as InboxFilter, Kind};
use tekadrop_core::net::transfer::State;
use tekadrop_core::net::{Config, Event, FileKeyStore, Node};
use tekadrop_core::outbox::{Listed, Opener, Outbox};
use tekadrop_core::picture::{Picture, PNG_MAX};
use tekadrop_core::settings::{Settings, SettingsPatch};
use tekadrop_core::transfers::Filter as TransferFilter;
use tekadrop_core::{notice, system, text, Database, Error, Result};

use crate::line::{Reader, Writer};

/// Pictures for the Android clipboard. Other apps read them from there, so a
/// few stay while newer ones come.
const CLIP_FOLDER: &str = "clip";
const CLIPS_KEEP: usize = 3;
/// A file may have to come from an online drive first.
const OPEN_TIME: Duration = Duration::from_secs(60);
const LISTED_MAX: usize = 100_000;

/// Files the app was asked to open, by number.
#[derive(Default)]
struct Asked {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, mpsc::SyncSender<Option<File>>>>,
}

impl Asked {
    fn waiting(&self) -> MutexGuard<'_, HashMap<u64, mpsc::SyncSender<Option<File>>>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn open(&self, out: &Writer, uri: &str) -> std::io::Result<File> {
        let (tx, rx) = mpsc::sync_channel(1);
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        self.waiting().insert(number, tx);
        out.send(&json!({"shell": "open_file", "number": number, "uri": uri}));
        let answer = rx.recv_timeout(OPEN_TIME);
        self.waiting().remove(&number);
        answer
            .ok()
            .flatten()
            .ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }
}

/// A line of the list that the app makes of a folder.
#[derive(Deserialize)]
struct Line {
    path: Vec<String>,
    #[serde(default)]
    folder: bool,
    #[serde(default)]
    size: u64,
    modified: Option<i64>,
    #[serde(default)]
    uri: String,
}

fn read_list(file: File) -> Result<Vec<Listed>> {
    let mut inside = Vec::new();
    for line in BufReader::new(file).lines() {
        let line: Line = serde_json::from_str(&line?)?;
        inside.push(Listed {
            path: line.path,
            folder: line.folder,
            size: line.size,
            modified: line.modified,
            key: line.uri,
        });
        if inside.len() > LISTED_MAX {
            return Err(Error::Invalid("too many files"));
        }
    }
    Ok(inside)
}

fn read_picture(file: File) -> Result<(Picture, bytes::Bytes)> {
    let mut data = Vec::new();
    file.take(PNG_MAX as u64 + 1).read_to_end(&mut data)?;
    Ok((Picture::from_png(&data)?, data.into()))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| Error::System(e.to_string()))?
}

fn first(files: Vec<OwnedFd>) -> Result<File> {
    files
        .into_iter()
        .next()
        .map(File::from)
        .ok_or(Error::NotFound)
}

struct Phone {
    asked: Arc<Asked>,
    db: Database,
    outbox: Outbox,
    data: PathBuf,
    downloads: PathBuf,
    node: OnceLock<Arc<Node>>,
    out: Arc<Writer>,
    busy: AtomicBool,
}

#[derive(Deserialize)]
struct Request {
    id: u64,
    cmd: String,
    #[serde(default)]
    args: Value,
}

pub async fn run(stream: UnixStream, data: PathBuf, downloads: PathBuf) -> Result<()> {
    let out = Arc::new(Writer::new(stream.try_clone()?));
    let mut reader = Reader::new(stream);
    let db = Database::open(&data.join("tekadrop.db")).await?;
    let changed = out.clone();
    let phone = Arc::new(Phone {
        outbox: Outbox::new(move || {
            changed.send(&json!({"event": "outbox-changed", "payload": null}))
        }),
        node: OnceLock::new(),
        busy: AtomicBool::new(false),
        asked: Arc::default(),
        db,
        data,
        downloads,
        out,
    });
    let config = Config::new(
        Box::new(FileKeyStore(phone.data.join("device.key"))),
        phone.downloads.clone(),
    );
    let to = phone.clone();
    match Node::start(phone.db.clone(), config, move |event| to.on_event(event)).await {
        Ok(node) => drop(phone.node.set(node)),
        // Notes still work without the network; the interface explains.
        Err(error) => {
            tracing::error!(code = error.code(), detail = %error, "the network part could not start")
        }
    }
    phone.settings_applied(&phone.db.settings().await?);
    phone.out.send(&json!({"shell": "ready"}));

    let (tx, mut lines) = tokio::sync::mpsc::channel(64);
    std::thread::spawn(move || {
        while let Ok(Some(line)) = reader.next() {
            if tx.blocking_send(line).is_err() {
                break;
            }
        }
    });
    while let Some((line, files)) = lines.recv().await {
        let Ok(request) = serde_json::from_slice::<Request>(&line) else {
            tracing::warn!("a message from the app was not understood");
            continue;
        };
        let phone = phone.clone();
        tokio::spawn(async move {
            let answer = match phone.answer(&request.cmd, request.args, files).await {
                Ok(value) => json!({"id": request.id, "ok": value}),
                Err(error) => {
                    tracing::warn!(code = error.code(), detail = %error, "command failed");
                    json!({"id": request.id, "error": error})
                }
            };
            phone.out.send(&answer);
        });
    }
    if let Some(node) = phone.node.get() {
        node.shutdown().await;
    }
    Ok(())
}

/// One argument by its name.
fn arg<T: DeserializeOwned>(args: &mut Value, name: &'static str) -> Result<T> {
    let value = args.get_mut(name).map(Value::take).unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|_| Error::Invalid(name))
}

fn value(from: impl Serialize) -> Result<Value> {
    Ok(serde_json::to_value(from)?)
}

impl Phone {
    fn node(&self) -> Result<&Arc<Node>> {
        self.node
            .get()
            .ok_or_else(|| Error::Network("not running".into()))
    }

    fn on_event(self: &Arc<Self>, event: Event) {
        let name = match event {
            Event::Devices => "devices-changed",
            Event::Nearby => "nearby-changed",
            Event::Pairing => "pairing-changed",
            Event::Transfers => {
                self.report_busy();
                "transfers-changed"
            }
            Event::Clipboard => "clipboard-changed",
            Event::ClipboardHeld => "clipboard-held",
            Event::Inbox => "inbox-changed",
            Event::ClipboardArrived(text) => {
                return self.out.send(&json!({"shell": "clipboard", "text": text}))
            }
            Event::PictureArrived(_, png) => {
                let phone = self.clone();
                tokio::task::spawn_blocking(move || {
                    if let Err(error) = phone.picture_to_clipboard(&png) {
                        tracing::warn!(code = error.code(), detail = %error, "a picture could not be put on the clipboard");
                    }
                });
                return;
            }
            Event::Message { peer_name } => {
                return self.notify("message", move |language| {
                    Some(notice::message(&peer_name, language))
                })
            }
            Event::Offer(view) => {
                return self.notify("offer", move |language| notice::transfer(&view, language))
            }
            Event::Finished(view) => {
                self.report_busy();
                self.out
                    .send(&json!({"event": "transfer-finished", "payload": *view}));
                if view.state == State::Completed
                    && view.direction == tekadrop_core::transfers::Direction::Received
                {
                    self.announce_file(view.id.clone());
                }
                return self.notify("done", move |language| notice::transfer(&view, language));
            }
        };
        self.out.send(&json!({"event": name, "payload": null}));
    }

    /// While something moves, the app keeps processor and Wi-Fi awake.
    fn report_busy(&self) {
        let busy = self.node.get().is_some_and(|n| n.transfers_active());
        if self.busy.swap(busy, Ordering::Relaxed) != busy {
            self.out.send(&json!({"shell": "busy", "on": busy}));
        }
    }

    /// The app decides whether to show it: only when it is not in front.
    fn notify(
        self: &Arc<Self>,
        kind: &'static str,
        text: impl FnOnce(tekadrop_core::settings::Language) -> Option<String> + Send + 'static,
    ) {
        let phone = self.clone();
        tokio::spawn(async move {
            let Ok(settings) = phone.db.settings().await else {
                return;
            };
            // A question from another device is shown in any case: without an
            // answer nothing happens.
            if !settings.notifications && kind != "offer" {
                return;
            }
            if let Some(text) = text(settings.language) {
                phone
                    .out
                    .send(&json!({"shell": "notify", "kind": kind, "text": text}));
            }
        });
    }

    /// Lets the gallery and other apps know about a received file.
    fn announce_file(self: &Arc<Self>, transfer: String) {
        let phone = self.clone();
        tokio::spawn(async move {
            if let Ok(place) = phone.db.transfer_place(&transfer).await {
                phone.out.send(&json!({"shell": "received", "path": place}));
            }
        });
    }

    fn settings_applied(&self, settings: &Settings) {
        self.out.send(&json!({
            "shell": "settings",
            "sharing": settings.clipboard_sync || settings.clipboard_record,
            "language": settings.language,
            "color": settings.device_color,
            "dark": settings.theme != tekadrop_core::settings::Theme::Light,
        }));
    }

    fn to_clipboard(&self, text: String) -> Result<Value> {
        self.out.send(&json!({"shell": "clipboard", "text": text}));
        Ok(Value::Null)
    }

    /// Android does not take pictures themselves, only the address of one.
    fn picture_to_clipboard(&self, png: &[u8]) -> Result<Value> {
        let folder = self.data.join(CLIP_FOLDER);
        std::fs::create_dir_all(&folder)?;
        let mut old: Vec<_> = std::fs::read_dir(&folder)?
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        old.sort();
        for (_, path) in old.iter().rev().skip(CLIPS_KEEP - 1) {
            let _ = std::fs::remove_file(path);
        }
        let name = format!("{}.png", uuid::Uuid::new_v4());
        std::fs::write(folder.join(&name), png)?;
        self.out
            .send(&json!({"shell": "clipboard_picture", "name": name}));
        Ok(Value::Null)
    }

    #[allow(clippy::too_many_lines)]
    async fn answer(&self, cmd: &str, mut args: Value, files: Vec<OwnedFd>) -> Result<Value> {
        let a = &mut args;
        let db = &self.db;
        match cmd {
            // ---- only from the app itself
            "shell_add_file" => value(
                self.outbox
                    .add_opened(&arg::<String>(a, "name")?, first(files)?)?,
            ),
            "shell_add_folder" => {
                let list = first(files)?;
                let inside = blocking(move || read_list(list)).await?;
                let (asked, out) = (self.asked.clone(), self.out.clone());
                let open: Opener = Arc::new(move |uri| asked.open(&out, uri));
                self.outbox.add_listed(
                    &arg::<String>(a, "name")?,
                    inside,
                    arg(a, "skipped")?,
                    open,
                );
                Ok(Value::Null)
            }
            "shell_opened" => {
                let waiting = self.asked.waiting().remove(&arg::<u64>(a, "number")?);
                if let Some(waiting) = waiting {
                    let _ = waiting.send(first(files).ok());
                }
                Ok(Value::Null)
            }
            "shell_add_path" => {
                // A copy the app made in its own cache, for sources without a real file.
                self.outbox.add([arg::<PathBuf>(a, "path")?]);
                Ok(Value::Null)
            }
            "shell_copied" => {
                self.node()?
                    .copied(arg(a, "text")?, arg(a, "secret")?)
                    .await?;
                Ok(Value::Null)
            }
            "shell_copied_picture" => {
                let file = first(files)?;
                let (picture, png) = blocking(move || read_picture(file)).await?;
                self.node()?
                    .copied_picture(picture, Some(png), arg(a, "secret")?)
                    .await?;
                Ok(Value::Null)
            }
            "shell_save_picture" => {
                let file = first(files)?;
                let (picture, png) = blocking(move || read_picture(file)).await?;
                value(
                    db.clipboard_add_picture(Arc::new(picture), png, None)
                        .await?,
                )
            }
            "shell_save_clipboard" => {
                value(db.clipboard_add(&arg::<String>(a, "text")?, None).await?)
            }
            "shell_network" => {
                if let Some(node) = self.node.get() {
                    node.network_changed();
                }
                Ok(Value::Null)
            }

            // ---- app
            "app_info" => {
                let settings = db.settings().await?;
                Ok(json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "system": system::info(),
                    "downloadDir": self.downloads,
                    "settings": settings,
                }))
            }
            "settings_update" => {
                let patch: SettingsPatch = arg(a, "patch")?;
                let announced = patch.device_name.is_some()
                    || patch.device_color.is_some()
                    || patch.discoverable.is_some();
                let settings = db.update_settings(patch).await?;
                if let (true, Some(node)) = (announced, self.node.get()) {
                    node.settings_changed().await?;
                }
                self.settings_applied(&settings);
                value(settings)
            }
            "storage" => {
                let size =
                    |name: &str| std::fs::metadata(self.data.join(name)).map_or(0, |m| m.len());
                // The folder appears with the first file.
                let folder = self
                    .downloads
                    .ancestors()
                    .find(|p| p.is_dir())
                    .unwrap_or(Path::new("/"));
                Ok(
                    json!({"disk": system::disk(folder)?, "databaseBytes": size("tekadrop.db") + size("tekadrop.db-wal")}),
                )
            }

            // ---- clipboard
            "clipboard_list" => value(db.clipboard_list(&arg::<String>(a, "query")?).await?),
            "clipboard_copy" => {
                let id: String = arg(a, "id")?;
                if let Some(png) = db.clipboard_picture(&id).await? {
                    return self.picture_to_clipboard(&png);
                }
                self.to_clipboard(db.clipboard_get(&id).await?.body)
            }
            "clipboard_pin" => value(
                db.clipboard_set_pinned(&arg::<String>(a, "id")?, arg(a, "pinned")?)
                    .await?,
            ),
            "clipboard_delete" => value(db.clipboard_delete(&arg::<String>(a, "id")?).await?),
            "clipboard_clear" => value(db.clipboard_clear().await?),
            "clipboard_send" => value(
                self.node()?
                    .clipboard_send(&arg::<String>(a, "id")?, &arg::<String>(a, "device")?)
                    .await?,
            ),

            // ---- inbox
            "inbox_add" => value(
                db.inbox_add(
                    &arg::<String>(a, "body")?,
                    arg(a, "snippet")?,
                    arg(a, "tags")?,
                )
                .await?,
            ),
            "inbox_update" => value(
                db.inbox_update(
                    &arg::<String>(a, "id")?,
                    &arg::<String>(a, "body")?,
                    arg(a, "tags")?,
                )
                .await?,
            ),
            "inbox_list" => value(db.inbox_list(&arg::<InboxFilter>(a, "filter")?).await?),
            "inbox_tags" => value(db.inbox_tags().await?),
            "inbox_favorite" => value(
                db.inbox_set_favorite(&arg::<String>(a, "id")?, arg(a, "favorite")?)
                    .await?,
            ),
            "inbox_delete" => value(db.inbox_delete(&arg::<String>(a, "id")?).await?),
            "inbox_clear" => value(db.inbox_clear().await?),
            "inbox_send" => value(
                self.node()?
                    .inbox_send(&arg::<String>(a, "id")?, &arg::<Vec<String>>(a, "devices")?)
                    .await?,
            ),
            "inbox_copy" => {
                let item = db.inbox_get(&arg::<String>(a, "id")?).await?;
                self.to_clipboard(item.body)
            }
            "inbox_open" => {
                let item = db.inbox_get(&arg::<String>(a, "id")?).await?;
                if item.kind != Kind::Link || !text::is_web_link(&item.body) {
                    return Err(Error::Invalid("link"));
                }
                self.out.send(&json!({"shell": "open", "url": item.body}));
                Ok(Value::Null)
            }
            "inbox_export" => {
                let format: ExportFormat = arg(a, "format")?;
                let extension = if format == ExportFormat::Json {
                    "json"
                } else {
                    "md"
                };
                let content = db.inbox_export(format).await?;
                std::fs::create_dir_all(&self.downloads)?;
                let path = tekadrop_core::net::names::reserve_file(
                    &self.downloads,
                    &format!("tekadrop-inbox.{extension}"),
                )?;
                std::fs::write(&path, content)?;
                self.out.send(&json!({"shell": "received", "path": path}));
                Ok(Value::Bool(true))
            }

            // ---- devices
            "network_status" => Ok(match self.node.get() {
                Some(node) => {
                    json!({"running": true, "discovery": node.discovery_works(), "port": node.port()})
                }
                None => json!({"running": false, "discovery": false, "port": 0}),
            }),
            "devices_list" => value(self.node()?.devices().await?),
            "device_update" => value(
                self.node()?
                    .device_update(&arg::<String>(a, "id")?, arg::<DevicePatch>(a, "patch")?)
                    .await?,
            ),
            "device_retry" => value(self.node()?.device_retry(&arg::<String>(a, "id")?)?),
            "device_forget" => value(self.node()?.device_forget(&arg::<String>(a, "id")?).await?),
            "nearby_list" => value(self.node()?.nearby()),
            "pairing_get" => value(self.node()?.pairing()),
            "pairing_open" => value(self.node()?.pairing_open()?),
            "pairing_close" => {
                self.node()?.pairing_close();
                Ok(Value::Null)
            }
            "pairing_decide" => value(self.node()?.pairing_decide(arg(a, "accept")?)?),
            "pair_nearby" => value(self.node()?.pair_nearby(&arg::<String>(a, "id")?)?),
            "pair_manually" => value(self.node()?.pair_manually(&arg::<String>(a, "text")?)?),
            "pairing_copy_link" => {
                let link = self
                    .node()?
                    .pairing()
                    .and_then(|p| p.link)
                    .ok_or(Error::NotFound)?;
                self.to_clipboard(link.text)
            }

            // ---- transfers
            "outbox_list" => value(self.outbox.list()),
            "outbox_remove" => value(self.outbox.remove(&arg::<String>(a, "id")?)?),
            "outbox_clear" => {
                self.outbox.clear();
                Ok(Value::Null)
            }
            "transfers_list" => value(db.transfers(&arg::<TransferFilter>(a, "filter")?).await?),
            "transfer_totals" => value(db.transfer_totals().await?),
            "transfers_clear" => value(db.transfers_clear().await?),
            "transfer_send" => {
                let device: String = arg(a, "device")?;
                db.device(&device).await?.ok_or(Error::NotTrusted)?;
                let picked = self.outbox.take()?;
                value(self.node()?.send_files(&device, picked).await?)
            }
            "transfer_live" => value(self.node()?.transfers()),
            "transfer_answer" => value(
                self.node()?
                    .transfer_answer(&arg::<String>(a, "id")?, arg(a, "accept")?)?,
            ),
            "transfer_pause" => value(
                self.node()?
                    .transfer_pause(&arg::<String>(a, "id")?, arg(a, "paused")?)?,
            ),
            "transfer_cancel" => value(self.node()?.transfer_cancel(&arg::<String>(a, "id")?)?),
            "transfer_dismiss" => value(self.node()?.transfer_dismiss(&arg::<String>(a, "id")?)?),
            "transfer_show" => {
                let place = db.transfer_place(&arg::<String>(a, "id")?).await?;
                if !place.exists() {
                    return Err(Error::NotFound);
                }
                self.out
                    .send(&json!({"shell": "show", "path": place, "folder": place.is_dir()}));
                Ok(Value::Null)
            }
            _ => Err(Error::Invalid("command")),
        }
    }
}
