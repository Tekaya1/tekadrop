use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;
use tekadrop_core::settings::{Settings, SettingsPatch};
use tekadrop_core::system::{self, Disk, SystemInfo};
use tekadrop_core::Error;

use crate::store;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use super::Reply;
use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    settings: Settings,
    system: SystemInfo,
    /// The folder in use, chosen or default.
    download_dir: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Storage {
    disk: Disk,
    database_bytes: u64,
}

fn download_dir(app: &AppHandle, settings: &Settings) -> Result<PathBuf, Error> {
    match &settings.download_dir {
        Some(folder) => Ok(folder.clone()),
        None => app
            .path()
            .download_dir()
            .or_else(|_| app.path().home_dir())
            .map_err(|e| Error::System(e.to_string())),
    }
}

fn open_folder(app: &AppHandle, folder: &Path) -> Reply<()> {
    if !folder.is_dir() {
        return Err(Error::NotFound.into());
    }
    app.opener()
        .open_path(folder.to_string_lossy(), None::<&str>)
        .map_err(|e| Error::System(e.to_string()))?;
    Ok(())
}

#[tauri::command]
pub async fn app_info(app: AppHandle, state: State<'_, AppState>) -> Reply<AppInfo> {
    let settings = state.db.settings().await?;
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        download_dir: download_dir(&app, &settings)?,
        system: system::info(),
        settings,
    })
}

#[tauri::command]
pub async fn settings_update(
    window: WebviewWindow,
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> Reply<Settings> {
    let announced =
        patch.device_name.is_some() || patch.device_color.is_some() || patch.discoverable.is_some();
    let settings = state.db.update_settings(patch).await?;
    if announced {
        if let Ok(node) = state.node() {
            node.settings_changed().await?;
        }
    }
    state.apply(window.app_handle(), &settings);
    window
        .set_theme(crate::window_theme(settings.theme))
        .map_err(|e| Error::System(e.to_string()))?;
    Ok(settings)
}

/// Returns false when the person closed the dialog.
#[tauri::command]
pub async fn download_dir_choose(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Reply<bool> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let current = download_dir(&app, &state.db.settings().await?)?;
    app.dialog()
        .file()
        .set_parent(&window)
        .set_directory(current)
        .pick_folder(move |folder| {
            let _ = tx.send(folder);
        });
    let Some(folder) = rx.await.ok().flatten() else {
        return Ok(false);
    };
    let folder = folder.into_path().map_err(|_| Error::Invalid("folder"))?;
    state.db.set_download_dir(&folder).await?;
    Ok(true)
}

#[tauri::command]
pub async fn download_dir_open(app: AppHandle, state: State<'_, AppState>) -> Reply<()> {
    let settings = state.db.settings().await?;
    open_folder(&app, &download_dir(&app, &settings)?)
}

#[tauri::command]
pub async fn data_dir_open(app: AppHandle, state: State<'_, AppState>) -> Reply<()> {
    open_folder(&app, &state.data_dir)
}

#[tauri::command]
pub async fn storage(app: AppHandle, state: State<'_, AppState>) -> Reply<Storage> {
    let settings = state.db.settings().await?;
    let folder = download_dir(&app, &settings)?;
    let database_bytes = ["tekadrop.db", "tekadrop.db-wal"]
        .iter()
        .filter_map(|name| std::fs::metadata(state.data_dir.join(name)).ok())
        .map(|m| m.len())
        .sum();
    Ok(Storage {
        disk: system::disk(&folder)?,
        database_bytes,
    })
}

#[tauri::command]
pub async fn autostart_get(app: AppHandle) -> Reply<bool> {
    if store::is_package() {
        return Ok(store::autostart()?);
    }
    Ok(app
        .autolaunch()
        .is_enabled()
        .map_err(|e| Error::System(e.to_string()))?)
}

#[tauri::command]
pub async fn autostart_set(app: AppHandle, enabled: bool) -> Reply<()> {
    if store::is_package() {
        return Ok(store::set_autostart(enabled)?);
    }
    let auto = app.autolaunch();
    let done = if enabled {
        auto.enable()
    } else {
        auto.disable()
    };
    done.map_err(|e| Error::System(e.to_string()))?;
    Ok(())
}

/// Closes the app although transfers are running.
#[tauri::command]
pub async fn app_quit(app: AppHandle, state: State<'_, AppState>) -> Reply<()> {
    state.allow_close();
    app.exit(0);
    Ok(())
}

/// Quits, or asks first while transfers are running.
#[tauri::command]
pub async fn app_ask_quit(app: AppHandle) -> Reply<()> {
    crate::tray::quit_politely(&app);
    Ok(())
}
