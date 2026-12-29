//! Notices what is copied on this computer. It runs only while sharing or
//! recording is on. Windows reports each change; nothing is polled there.

use std::sync::Mutex;
use std::time::Duration;

use clipboard_rs::{
    Clipboard, ClipboardContext, ClipboardHandler, ClipboardWatcher, ClipboardWatcherContext,
    ContentFormat, WatcherShutdown,
};
use tauri::{AppHandle, Manager};
use tekadrop_core::picture::Picture;
use tekadrop_core::settings::Settings;
use tekadrop_core::Error;

use crate::state::AppState;

/// Password managers put these next to what must not be recorded or shared.
const MARKS: [&str; 3] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "Clipboard Viewer Ignore",
    "org.nspasteboard.ConcealedType",
];
/// Here the content decides: zero means "no".
const PERMISSIONS: [&str; 2] = ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"];
const KDE_HINT: &str = "x-kde-passwordManagerHint";

#[derive(Default)]
pub struct Watch(Mutex<Option<WatcherShutdown>>);

impl Watch {
    pub fn apply(&self, app: &AppHandle, settings: &Settings) {
        let wanted = settings.clipboard_sync || settings.clipboard_record;
        let mut running = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if wanted == running.is_some() {
            return;
        }
        if let Some(stop) = running.take() {
            stop.stop();
        } else {
            match start(app.clone()) {
                Ok(stop) => *running = Some(stop),
                Err(error) => tracing::warn!(%error, "the clipboard cannot be watched"),
            }
        }
    }
}

type Failed = Box<dyn std::error::Error + Send + Sync>;

fn start(app: AppHandle) -> Result<WatcherShutdown, Failed> {
    let reader = ClipboardContext::new()?;
    let mut watcher = ClipboardWatcherContext::new_with_interval(Duration::from_millis(250))?;
    watcher.add_handler(Handler { app, reader });
    let stop = watcher.get_shutdown_channel();
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || watcher.start_watch())?;
    Ok(stop)
}

struct Handler {
    app: AppHandle,
    reader: ClipboardContext,
}

fn marked_secret(reader: &ClipboardContext) -> bool {
    let has = |name: &str| reader.has(ContentFormat::Other(name.into()));
    let content = |name: &str| reader.get_buffer(name).unwrap_or_default();
    MARKS.iter().any(|m| has(m))
        || PERMISSIONS
            .iter()
            .any(|p| has(p) && content(p).iter().all(|b| *b == 0))
        || (has(KDE_HINT) && content(KDE_HINT).starts_with(b"secret"))
}

async fn picture(app: AppHandle) -> tekadrop_core::Result<Option<Picture>> {
    tauri::async_runtime::spawn_blocking(move || app.state::<AppState>().read_picture())
        .await
        .map_err(|e| Error::System(e.to_string()))?
}

impl ClipboardHandler for Handler {
    fn on_clipboard_change(&mut self) {
        // The program that copied may still be busy with the clipboard.
        std::thread::sleep(Duration::from_millis(40));
        // Look for marks first: with a mark the text does not matter, and
        // when it is unclear, the text is not read at all.
        let secret = marked_secret(&self.reader);
        // Office programs offer a picture next to every text; the text counts.
        let text = self.reader.get_text().ok().filter(|t| !t.trim().is_empty());
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            let Some(state) = app.try_state::<AppState>() else {
                return;
            };
            let Ok(node) = state.node() else { return };
            let done = match text {
                Some(text) => node.copied(text, secret).await,
                None => match picture(app.clone()).await {
                    Ok(Some(picture)) => node.copied_picture(picture, None, secret).await,
                    Ok(None) => return,
                    Err(error) => Err(error),
                },
            };
            if let Err(error) = done {
                tracing::warn!(code = error.code(), detail = %error, "what was copied could not be handled");
            }
        });
    }
}

/// Needs a real clipboard, so it runs only on request:
/// `cargo test -p tekadrop -- --ignored --test-threads=1`
#[cfg(test)]
mod tests {
    use clipboard_rs::ClipboardContent as Content;

    use super::*;

    #[test]
    #[ignore = "replaces what is on the clipboard"]
    fn marks_of_password_managers_are_seen() {
        let clipboard = ClipboardContext::new().unwrap();
        let mut cases = vec![
            (None, false),
            (Some((MARKS[0], vec![1])), true),
            (Some((PERMISSIONS[0], vec![0, 0, 0, 0])), true),
            (Some((PERMISSIONS[0], vec![1, 0, 0, 0])), false),
        ];
        if cfg!(target_os = "linux") {
            cases.push((Some((KDE_HINT, b"secret".to_vec())), true));
        }
        for (mark, secret) in cases {
            let mut content = vec![Content::Text("hunter2".into())];
            if let Some((name, value)) = mark.clone() {
                content.push(Content::Other(name.into(), value));
            }
            clipboard.set(content).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(
                marked_secret(&ClipboardContext::new().unwrap()),
                secret,
                "{mark:?}"
            );
        }
    }

    /// What the clipboard gives back must be recognized as the same picture.
    #[test]
    #[ignore = "replaces what is on the clipboard"]
    fn pictures_pass_the_clipboard() {
        for opacity in [255u8, 128, 0] {
            let rgba = (0..640 * 360u32)
                .flat_map(|i| {
                    [
                        i as u8,
                        (i >> 8) as u8,
                        90,
                        if i % 5 == 0 { opacity } else { 255 },
                    ]
                })
                .collect();
            let picture = Picture::new(640, 360, rgba).unwrap();
            let mut clipboard = arboard::Clipboard::new().unwrap();
            clipboard
                .set_image(arboard::ImageData {
                    width: 640,
                    height: 360,
                    bytes: picture.rgba().into(),
                })
                .unwrap();
            assert!(!marked_secret(&ClipboardContext::new().unwrap()));
            let text = ClipboardContext::new().unwrap().get_text();
            assert!(text.unwrap_or_default().trim().is_empty());
            let back = clipboard.get_image().unwrap();
            let back = Picture::new(
                back.width as u32,
                back.height as u32,
                back.bytes.into_owned(),
            )
            .unwrap();
            assert_eq!(back.hash(), picture.hash(), "opacity {opacity}");
        }
    }
}
