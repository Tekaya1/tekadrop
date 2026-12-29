use std::sync::Arc;

use tauri::State;
use tekadrop_core::clipboard::Entry;
use tekadrop_core::picture::Picture;
use tekadrop_core::Error;

use super::Reply;
use crate::state::AppState;

/// Runs only when the person presses the button.
#[tauri::command]
pub async fn clipboard_save_current(state: State<'_, AppState>) -> Reply<Entry> {
    if let Some(text) = state.read_clipboard()?.filter(|t| !t.trim().is_empty()) {
        return Ok(state.db.clipboard_add(&text, None).await?);
    }
    let picture = Arc::new(state.read_picture()?.ok_or(Error::Empty)?);
    let png = picture.to_png()?;
    Ok(state.db.clipboard_add_picture(picture, png, None).await?)
}

#[tauri::command]
pub async fn clipboard_list(state: State<'_, AppState>, query: String) -> Reply<Vec<Entry>> {
    Ok(state.db.clipboard_list(&query).await?)
}

#[tauri::command]
pub async fn clipboard_copy(state: State<'_, AppState>, id: String) -> Reply<()> {
    if let Some(png) = state.db.clipboard_picture(&id).await? {
        return Ok(state.write_picture(&Picture::from_png(&png)?)?);
    }
    let entry = state.db.clipboard_get(&id).await?;
    Ok(state.write_clipboard(entry.body)?)
}

#[tauri::command]
pub async fn clipboard_pin(state: State<'_, AppState>, id: String, pinned: bool) -> Reply<()> {
    Ok(state.db.clipboard_set_pinned(&id, pinned).await?)
}

#[tauri::command]
pub async fn clipboard_delete(state: State<'_, AppState>, id: String) -> Reply<()> {
    Ok(state.db.clipboard_delete(&id).await?)
}

#[tauri::command]
pub async fn clipboard_clear(state: State<'_, AppState>) -> Reply<u64> {
    Ok(state.db.clipboard_clear().await?)
}

/// Sends one saved text or picture to a device, also one that was held back before:
/// here the person decides.
#[tauri::command]
pub async fn clipboard_send(state: State<'_, AppState>, id: String, device: String) -> Reply<()> {
    Ok(state.node()?.clipboard_send(&id, &device).await?)
}
