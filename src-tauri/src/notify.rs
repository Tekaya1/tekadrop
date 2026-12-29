//! Passes engine events to the interface, and to the system's notifications
//! when the window is not in front.

use tauri::{AppHandle, Emitter, Manager, UserAttentionType};
use tauri_plugin_notification::NotificationExt;
use tekadrop_core::net::transfer::{State, View};
use tekadrop_core::net::Event;
use tekadrop_core::notice;
use tekadrop_core::settings::Language;

use crate::state::AppState;

pub fn on_event(app: &AppHandle, event: Event) {
    let name = match event {
        Event::Devices => "devices-changed",
        Event::Nearby => "nearby-changed",
        Event::Pairing => "pairing-changed",
        Event::Transfers => "transfers-changed",
        Event::Clipboard => "clipboard-changed",
        Event::ClipboardHeld => "clipboard-held",
        Event::Inbox => "inbox-changed",
        Event::ClipboardArrived(text) => {
            return paste(app, move |state| state.write_clipboard(text))
        }
        Event::PictureArrived(picture, _) => {
            return paste(app, move |state| state.write_picture(&picture))
        }
        Event::Message { peer_name } => return message(app, peer_name),
        Event::Offer(view) => return notify(app, *view),
        Event::Finished(view) => {
            let _ = app.emit("transfer-finished", &*view);
            return notify(app, *view);
        }
    };
    let _ = app.emit(name, ());
}

fn notify(app: &AppHandle, view: View) {
    if view.state == State::Asking {
        if let Some(window) = app.get_webview_window("main") {
            // Someone is waiting for an answer that only the window can give.
            if !window.is_visible().unwrap_or(true) {
                let _ = window.show();
            }
            let _ = window.request_user_attention(Some(UserAttentionType::Informational));
        }
    }
    in_background(app, move |language| notice::transfer(&view, language));
}

fn message(app: &AppHandle, peer: String) {
    in_background(app, move |language| Some(notice::message(&peer, language)));
}

/// Shows a notification, unless the window is in front or they are off.
fn in_background(app: &AppHandle, text: impl FnOnce(Language) -> Option<String> + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let focused = app
            .get_webview_window("main")
            .is_some_and(|w| w.is_focused().unwrap_or(false));
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let Ok(settings) = state.db.settings().await else {
            return;
        };
        if focused || !settings.notifications {
            return;
        }
        let Some(body) = text(settings.language) else {
            return;
        };
        if crate::store::is_package() {
            if let Err(error) = crate::store::notify("TekaDrop", &body) {
                tracing::warn!(detail = %error, "a notification could not be shown");
            }
            return;
        }
        if let Err(error) = app
            .notification()
            .builder()
            .title("TekaDrop")
            .body(body)
            .show()
        {
            tracing::warn!(%error, "a notification could not be shown");
        }
    });
}

/// Puts what arrived from another device on the clipboard.
fn paste(
    app: &AppHandle,
    write: impl FnOnce(&AppState) -> tekadrop_core::Result<()> + Send + 'static,
) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        if let Err(error) = write(&state) {
            tracing::warn!(code = error.code(), detail = %error, "what arrived could not be put on the clipboard");
        }
    });
}
