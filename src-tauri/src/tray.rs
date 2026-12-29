//! The icon next to the clock, and what closing the window means.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_notification::NotificationExt;
use tekadrop_core::settings::{Language, Settings, SettingsPatch};

use crate::state::AppState;

struct Items {
    open: MenuItem<Wry>,
    share: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
}

#[derive(Default)]
pub struct Tray {
    items: OnceLock<Items>,
    background: AtomicBool,
}

struct Texts {
    open: &'static str,
    share: &'static str,
    quit: &'static str,
    still_running: &'static str,
}

fn texts(language: Language) -> Texts {
    match language {
        Language::En => Texts {
            open: "Open TekaDrop",
            share: "Share what I copy",
            quit: "Quit",
            still_running: "TekaDrop keeps running, so files can arrive. Quit it from the icon next to the clock.",
        },
        Language::Fr => Texts {
            open: "Ouvrir TekaDrop",
            share: "Partager ce que je copie",
            quit: "Quitter",
            still_running: "TekaDrop reste actif pour recevoir des fichiers. Quittez-le depuis l’icône près de l’horloge.",
        },
    }
}

impl Tray {
    pub fn create(&self, app: &AppHandle, settings: &Settings) -> tauri::Result<()> {
        let t = texts(settings.language);
        let open = MenuItem::with_id(app, "open", t.open, true, None::<&str>)?;
        let share = CheckMenuItem::with_id(
            app,
            "share",
            t.share,
            true,
            settings.clipboard_sync,
            None::<&str>,
        )?;
        let quit = MenuItem::with_id(app, "quit", t.quit, true, None::<&str>)?;
        let menu = Menu::with_items(
            app,
            &[&open, &share, &PredefinedMenuItem::separator(app)?, &quit],
        )?;
        let mut tray = TrayIconBuilder::with_id("tekadrop")
            .tooltip("TekaDrop")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id.as_ref() {
                "open" => show(app),
                "share" => toggle_sharing(app),
                "quit" => quit_politely(app),
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    show(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
        tray.build(app)?;
        let _ = self.items.set(Items { open, share, quit });
        Ok(())
    }

    pub fn apply(&self, settings: &Settings) {
        // Without an icon there would be no way back to a hidden window.
        self.background.store(
            settings.background && self.items.get().is_some(),
            Ordering::Relaxed,
        );
        if let Some(items) = self.items.get() {
            let t = texts(settings.language);
            let done = items
                .open
                .set_text(t.open)
                .and_then(|()| items.share.set_text(t.share))
                .and_then(|()| items.share.set_checked(settings.clipboard_sync))
                .and_then(|()| items.quit.set_text(t.quit));
            if let Err(error) = done {
                tracing::warn!(%error, "the tray menu could not be updated");
            }
        }
    }

    pub fn keeps_running(&self) -> bool {
        self.background.load(Ordering::Relaxed)
    }
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Hides the window, and says once where TekaDrop went.
pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let Ok(settings) = state.db.settings().await else {
            return;
        };
        if settings.background_told {
            return;
        }
        let told = SettingsPatch {
            background_told: Some(true),
            ..Default::default()
        };
        if let Err(error) = state.db.update_settings(told).await {
            tracing::warn!(code = error.code(), detail = %error, "a setting could not be saved");
        }
        let text = texts(settings.language).still_running;
        if let Err(error) = app
            .notification()
            .builder()
            .title("TekaDrop")
            .body(text)
            .show()
        {
            tracing::warn!(%error, "a notification could not be shown");
        }
    });
}

/// Quits, or asks first while transfers are running.
pub fn quit_politely(app: &AppHandle) {
    if app.state::<AppState>().may_close() {
        app.exit(0);
    } else {
        show(app);
        let _ = app.emit("close-asked", ());
    }
}

fn toggle_sharing(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let changed = async {
            let on = state.db.settings().await?.clipboard_sync;
            state
                .db
                .update_settings(SettingsPatch {
                    clipboard_sync: Some(!on),
                    ..Default::default()
                })
                .await
        };
        match changed.await {
            Ok(settings) => {
                state.apply(&app, &settings);
                let _ = app.emit("settings-changed", ());
            }
            Err(error) => {
                tracing::warn!(code = error.code(), detail = %error, "sharing could not be switched")
            }
        }
    });
}
