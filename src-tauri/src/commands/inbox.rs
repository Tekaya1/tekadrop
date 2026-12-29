use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tekadrop_core::inbox::{ExportFormat, Filter, Item, Kind, TagCount};
use tekadrop_core::{text, Error};

use super::Reply;
use crate::state::AppState;

#[tauri::command]
pub async fn inbox_add(
    state: State<'_, AppState>,
    body: String,
    snippet: bool,
    tags: Vec<String>,
) -> Reply<Item> {
    Ok(state.db.inbox_add(&body, snippet, tags).await?)
}

#[tauri::command]
pub async fn inbox_update(
    state: State<'_, AppState>,
    id: String,
    body: String,
    tags: Vec<String>,
) -> Reply<()> {
    Ok(state.db.inbox_update(&id, &body, tags).await?)
}

#[tauri::command]
pub async fn inbox_list(state: State<'_, AppState>, filter: Filter) -> Reply<Vec<Item>> {
    Ok(state.db.inbox_list(&filter).await?)
}

#[tauri::command]
pub async fn inbox_tags(state: State<'_, AppState>) -> Reply<Vec<TagCount>> {
    Ok(state.db.inbox_tags().await?)
}

#[tauri::command]
pub async fn inbox_favorite(state: State<'_, AppState>, id: String, favorite: bool) -> Reply<()> {
    Ok(state.db.inbox_set_favorite(&id, favorite).await?)
}

#[tauri::command]
pub async fn inbox_delete(state: State<'_, AppState>, id: String) -> Reply<()> {
    Ok(state.db.inbox_delete(&id).await?)
}

#[tauri::command]
pub async fn inbox_clear(state: State<'_, AppState>) -> Reply<u64> {
    Ok(state.db.inbox_clear().await?)
}

#[tauri::command]
pub async fn inbox_copy(state: State<'_, AppState>, id: String) -> Reply<()> {
    let item = state.db.inbox_get(&id).await?;
    Ok(state.write_clipboard(item.body)?)
}

/// Opens a saved link by id. The address is checked again here, so nothing but
/// http and https can ever be started.
#[tauri::command]
pub async fn inbox_open(app: AppHandle, state: State<'_, AppState>, id: String) -> Reply<()> {
    let item = state.db.inbox_get(&id).await?;
    if item.kind != Kind::Link || !text::is_web_link(&item.body) {
        return Err(Error::Invalid("link").into());
    }
    app.opener()
        .open_url(item.body, None::<&str>)
        .map_err(|e| Error::System(e.to_string()))?;
    Ok(())
}

/// Returns false when the person closed the dialog.
#[tauri::command]
pub async fn inbox_export(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    format: ExportFormat,
) -> Reply<bool> {
    let (label, extension) = match format {
        ExportFormat::Markdown => ("Markdown", "md"),
        ExportFormat::Json => ("JSON", "json"),
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_parent(&window)
        .add_filter(label, &[extension])
        .set_file_name(format!("tekadrop-inbox.{extension}"))
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.ok().flatten() else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|_| Error::Invalid("file"))?;
    let content = state.db.inbox_export(format).await?;
    tauri::async_runtime::spawn_blocking(move || std::fs::write(path, content))
        .await
        .map_err(|e| Error::System(e.to_string()))??;
    Ok(true)
}

/// Sends copies to other devices. Those that are away get theirs later.
#[tauri::command]
pub async fn inbox_send(state: State<'_, AppState>, id: String, devices: Vec<String>) -> Reply<()> {
    Ok(state.node()?.inbox_send(&id, &devices).await?)
}
