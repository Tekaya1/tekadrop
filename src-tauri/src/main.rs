// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard_watch;
mod commands;
mod keys;
mod logging;
mod notify;
mod state;
mod store;
mod tray;

use tauri::{DragDropEvent, Emitter, Manager, RunEvent, WindowEvent};
use tekadrop_core::settings::Theme;

use state::AppState;

fn main() {
    let app = tauri::Builder::default()
        // Must be the first plugin: a second start only brings the window back.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args([HIDDEN])
                .build(),
        )
        .setup(|app| {
            let data_dir = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            if let Some(guard) = logging::start(&data_dir) {
                app.manage(guard);
            }
            let state =
                tauri::async_runtime::block_on(AppState::open(app.handle().clone(), data_dir))?;
            app.manage(state);
            let state = app.state::<AppState>();
            let settings = tauri::async_runtime::block_on(state.db.settings())?;
            if let Err(error) = state.tray.create(app.handle(), &settings) {
                tracing::warn!(%error, "there is no icon next to the clock");
            }
            state.apply(app.handle(), &settings);
            // Started with the computer: stay out of the way.
            if !(state.tray.keeps_running() && std::env::args().any(|a| a == HIDDEN)) {
                tray::show(app.handle());
            }
            refresh_autostart(app.handle());
            tracing::info!(version = env!("CARGO_PKG_VERSION"), "started");
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.tray.keeps_running() {
                    api.prevent_close();
                    tray::hide(window.app_handle());
                } else if !state.may_close() {
                    // Closing would cut running transfers off, so ask first.
                    api.prevent_close();
                    let _ = window.emit("close-asked", ());
                }
            }
            // Dropped paths go straight to the outbox. The interface only
            // learns that something is being dragged.
            if let WindowEvent::DragDrop(event) = event {
                let dragging = match event {
                    DragDropEvent::Enter { paths, .. } => !paths.is_empty(),
                    DragDropEvent::Drop { paths, .. } => {
                        let outbox = window.state::<AppState>().outbox.clone();
                        let paths = paths.clone();
                        tauri::async_runtime::spawn(async move { outbox.add(paths) });
                        let _ = window.emit("files-dropped", ());
                        false
                    }
                    DragDropEvent::Leave => false,
                    _ => return,
                };
                let _ = window.emit("dragging", dragging);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::app_info,
            commands::app::settings_update,
            commands::app::download_dir_choose,
            commands::app::download_dir_open,
            commands::app::data_dir_open,
            commands::app::storage,
            commands::app::autostart_get,
            commands::app::autostart_set,
            commands::clipboard::clipboard_save_current,
            commands::clipboard::clipboard_list,
            commands::clipboard::clipboard_copy,
            commands::clipboard::clipboard_pin,
            commands::clipboard::clipboard_delete,
            commands::clipboard::clipboard_clear,
            commands::inbox::inbox_add,
            commands::inbox::inbox_update,
            commands::inbox::inbox_list,
            commands::inbox::inbox_tags,
            commands::inbox::inbox_favorite,
            commands::inbox::inbox_delete,
            commands::inbox::inbox_clear,
            commands::inbox::inbox_copy,
            commands::inbox::inbox_open,
            commands::inbox::inbox_export,
            commands::app::app_quit,
            commands::app::app_ask_quit,
            commands::clipboard::clipboard_send,
            commands::inbox::inbox_send,
            commands::devices::devices_list,
            commands::devices::device_update,
            commands::devices::device_retry,
            commands::devices::device_forget,
            commands::devices::nearby_list,
            commands::devices::network_status,
            commands::devices::pairing_get,
            commands::devices::pairing_open,
            commands::devices::pairing_close,
            commands::devices::pairing_decide,
            commands::devices::pair_nearby,
            commands::devices::pair_manually,
            commands::devices::pairing_copy_link,
            commands::transfer::outbox_list,
            commands::transfer::outbox_pick,
            commands::transfer::outbox_remove,
            commands::transfer::outbox_clear,
            commands::transfer::transfers_list,
            commands::transfer::transfer_totals,
            commands::transfer::transfers_clear,
            commands::transfer::transfer_send,
            commands::transfer::transfer_live,
            commands::transfer::transfer_answer,
            commands::transfer::transfer_pause,
            commands::transfer::transfer_cancel,
            commands::transfer::transfer_dismiss,
            commands::transfer::transfer_show,
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| {
            if let RunEvent::Exit = event {
                // Say goodbye, so other devices show this one offline at once.
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(node) = state.node() {
                        tauri::async_runtime::block_on(node.shutdown());
                    }
                }
            }
        }),
        Err(error) => {
            tracing::error!(%error, "TekaDrop could not start");
            eprintln!("TekaDrop could not start: {error}");
            std::process::exit(1);
        }
    }
}

/// Start option of the entry that starts TekaDrop with the computer.
const HIDDEN: &str = "--hidden";

/// Older versions wrote that entry without the option.
fn refresh_autostart(app: &tauri::AppHandle) {
    use tauri_plugin_autostart::ManagerExt;
    if store::is_package() {
        return;
    }
    let auto = app.autolaunch();
    if auto.is_enabled().unwrap_or(false) {
        if let Err(error) = auto.enable() {
            tracing::warn!(%error, "the start-up entry could not be renewed");
        }
    }
}

/// Makes the title bar follow the theme of the interface.
pub(crate) fn window_theme(theme: Theme) -> Option<tauri::Theme> {
    match theme {
        Theme::Dark => Some(tauri::Theme::Dark),
        Theme::Light => Some(tauri::Theme::Light),
        Theme::System => None,
    }
}
