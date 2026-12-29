use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};
use tekadrop_core::net::{Config, Node};
use tekadrop_core::picture::Picture;
use tekadrop_core::settings::Settings;
use tekadrop_core::{outbox::Outbox, Database, Error, Result};

use crate::clipboard_watch::Watch;
use crate::tray::Tray;

pub struct AppState {
    pub db: Database,
    pub outbox: Outbox,
    pub data_dir: PathBuf,
    /// `None` when the network part could not start; the rest still works.
    node: Option<Arc<Node>>,
    closing: AtomicBool,
    pub tray: Tray,
    watch: Watch,
    clipboard: Mutex<Option<arboard::Clipboard>>,
}

impl AppState {
    pub async fn open(app: AppHandle, data_dir: PathBuf) -> Result<Self> {
        let file = data_dir.join("tekadrop.db");
        // Until version 0.10 the app was called NEXUS.
        let old = data_dir
            .with_file_name("app.nexus.desktop")
            .join("nexus.db");
        match Database::adopt(&old, &file).await {
            Ok(true) => tracing::info!("the data of NEXUS was taken over"),
            Ok(false) => {}
            // Starting empty is better than not starting.
            Err(error) => {
                tracing::error!(code = error.code(), detail = %error, "the data of NEXUS could not be taken over")
            }
        }
        let db = Database::open(&file).await?;
        let settings = db.settings().await?;
        if let Some(window) = app.get_webview_window("main") {
            if let Err(error) = window.set_theme(crate::window_theme(settings.theme)) {
                tracing::warn!(%error, "the title bar theme could not be set");
            }
        }
        let downloads = app.path().download_dir().or_else(|_| app.path().home_dir());
        let node = match downloads {
            Ok(downloads) => {
                let config = Config::new(crate::keys::store(&data_dir), downloads);
                let app = app.clone();
                Node::start(db.clone(), config, move |event| {
                    crate::notify::on_event(&app, event)
                })
                .await
            }
            Err(error) => Err(Error::System(error.to_string())),
        };
        let node = node
            .inspect_err(|error| tracing::error!(code = error.code(), detail = %error, "the network part could not start"))
            .ok();
        let outbox = Outbox::new(move || {
            let _ = app.emit("outbox-changed", ());
        });
        Ok(Self {
            db,
            outbox,
            data_dir,
            node,
            closing: AtomicBool::new(false),
            tray: Tray::default(),
            watch: Watch::default(),
            clipboard: Mutex::new(None),
        })
    }

    /// Brings everything outside the database in line with the settings.
    pub fn apply(&self, app: &AppHandle, settings: &Settings) {
        self.tray.apply(settings);
        self.watch.apply(app, settings);
    }

    pub fn node(&self) -> Result<&Arc<Node>> {
        self.node
            .as_ref()
            .ok_or_else(|| Error::Network("not running".into()))
    }

    pub fn may_close(&self) -> bool {
        self.closing.load(Ordering::Relaxed)
            || !self.node.as_ref().is_some_and(|n| n.transfers_active())
    }

    pub fn allow_close(&self) {
        self.closing.store(true, Ordering::Relaxed);
    }

    /// One long-lived handle: on Linux the text disappears with its owner.
    fn with_clipboard<T>(
        &self,
        work: impl FnOnce(&mut arboard::Clipboard) -> std::result::Result<T, arboard::Error>,
    ) -> Result<T> {
        let failed = |e: arboard::Error| Error::Clipboard(e.to_string());
        let mut slot = self.clipboard.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(arboard::Clipboard::new().map_err(failed)?);
        }
        let clipboard = slot.as_mut().ok_or(Error::Clipboard("not open".into()))?;
        work(clipboard).map_err(failed)
    }

    /// `None` when the clipboard is empty or holds something that is not text.
    pub fn read_clipboard(&self) -> Result<Option<String>> {
        self.with_clipboard(|c| match c.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(error),
        })
    }

    /// `None` when there is no picture.
    pub fn read_picture(&self) -> Result<Option<Picture>> {
        let found = self.with_clipboard(|c| match c.get_image() {
            Ok(image) => Ok(Some(image)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(error),
        })?;
        let Some(image) = found else { return Ok(None) };
        let side = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Picture::new(
            side(image.width),
            side(image.height),
            image.bytes.into_owned(),
        )
        .map(Some)
    }

    pub fn write_picture(&self, picture: &Picture) -> Result<()> {
        self.with_clipboard(|c| {
            c.set_image(arboard::ImageData {
                width: picture.width() as usize,
                height: picture.height() as usize,
                bytes: picture.rgba().into(),
            })
        })
    }

    pub fn write_clipboard(&self, text: String) -> Result<()> {
        self.with_clipboard(|c| c.set_text(text))
    }
}
