use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;
use tekadrop_core::net::transfer::View;
use tekadrop_core::outbox::Entry;
use tekadrop_core::transfers::{Filter, Totals, Transfer};
use tekadrop_core::Error;

use super::Reply;
use crate::state::AppState;

#[tauri::command]
pub async fn outbox_list(state: State<'_, AppState>) -> Reply<Vec<Entry>> {
    Ok(state.outbox.list())
}

/// Opens the system dialog and adds what the person picked.
/// Returns false when they closed the dialog.
#[tauri::command]
pub async fn outbox_pick(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    folders: bool,
) -> Reply<bool> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let done = move |picked: Option<Vec<FilePath>>| {
        let _ = tx.send(picked);
    };
    let mut dialog = app.dialog().file().set_parent(&window);
    // GTK opens on "Recent", where no folder can be chosen. Windows and macOS
    // remember the last folder, which a fixed start would undo.
    if cfg!(target_os = "linux") {
        if let Ok(home) = app.path().home_dir() {
            dialog = dialog.set_directory(home);
        }
    }
    if folders {
        dialog.pick_folders(done);
    } else {
        dialog.pick_files(done);
    }
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(false);
    };
    state
        .outbox
        .add(picked.into_iter().filter_map(|p| p.into_path().ok()));
    Ok(true)
}

#[tauri::command]
pub async fn outbox_remove(state: State<'_, AppState>, id: String) -> Reply<()> {
    Ok(state.outbox.remove(&id)?)
}

#[tauri::command]
pub async fn outbox_clear(state: State<'_, AppState>) -> Reply<()> {
    state.outbox.clear();
    Ok(())
}

#[tauri::command]
pub async fn transfers_list(state: State<'_, AppState>, filter: Filter) -> Reply<Vec<Transfer>> {
    Ok(state.db.transfers(&filter).await?)
}

#[tauri::command]
pub async fn transfer_totals(state: State<'_, AppState>) -> Reply<Totals> {
    Ok(state.db.transfer_totals().await?)
}

#[tauri::command]
pub async fn transfers_clear(state: State<'_, AppState>) -> Reply<u64> {
    Ok(state.db.transfers_clear().await?)
}

/// Sends everything in the outbox to one device.
#[tauri::command]
pub async fn transfer_send(state: State<'_, AppState>, device: String) -> Reply<String> {
    let node = state.node()?;
    // Before the outbox is emptied.
    state.db.device(&device).await?.ok_or(Error::NotTrusted)?;
    let paths = state.outbox.take()?;
    Ok(node.send_files(&device, paths).await?)
}

/// Transfers of this session, running or just ended.
#[tauri::command]
pub async fn transfer_live(state: State<'_, AppState>) -> Reply<Vec<View>> {
    Ok(state.node()?.transfers())
}

#[tauri::command]
pub async fn transfer_answer(state: State<'_, AppState>, id: String, accept: bool) -> Reply<()> {
    Ok(state.node()?.transfer_answer(&id, accept)?)
}

#[tauri::command]
pub async fn transfer_pause(state: State<'_, AppState>, id: String, paused: bool) -> Reply<()> {
    Ok(state.node()?.transfer_pause(&id, paused)?)
}

#[tauri::command]
pub async fn transfer_cancel(state: State<'_, AppState>, id: String) -> Reply<()> {
    Ok(state.node()?.transfer_cancel(&id)?)
}

#[tauri::command]
pub async fn transfer_dismiss(state: State<'_, AppState>, id: String) -> Reply<()> {
    Ok(state.node()?.transfer_dismiss(&id)?)
}

/// Shows a received file in its folder. It is never opened or started.
#[tauri::command]
pub async fn transfer_show(app: AppHandle, state: State<'_, AppState>, id: String) -> Reply<()> {
    let place = state.db.transfer_place(&id).await?;
    if !place.exists() {
        return Err(Error::NotFound.into());
    }
    app.opener()
        .reveal_item_in_dir(place)
        .map_err(|e| Error::System(e.to_string()))?;
    Ok(())
}
