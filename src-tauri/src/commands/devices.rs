use serde::Serialize;
use tauri::State;
use tekadrop_core::devices::DevicePatch;
use tekadrop_core::net::node::{DeviceView, NearbyView, PairingView};
use tekadrop_core::Error;

use super::Reply;
use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatus {
    running: bool,
    /// Whether devices can be found automatically.
    discovery: bool,
    port: u16,
}

#[tauri::command]
pub async fn network_status(state: State<'_, AppState>) -> Reply<NetworkStatus> {
    Ok(match state.node() {
        Ok(node) => NetworkStatus {
            running: true,
            discovery: node.discovery_works(),
            port: node.port(),
        },
        Err(_) => NetworkStatus {
            running: false,
            discovery: false,
            port: 0,
        },
    })
}

#[tauri::command]
pub async fn devices_list(state: State<'_, AppState>) -> Reply<Vec<DeviceView>> {
    Ok(state.node()?.devices().await?)
}

#[tauri::command]
pub async fn device_update(
    state: State<'_, AppState>,
    id: String,
    patch: DevicePatch,
) -> Reply<()> {
    Ok(state.node()?.device_update(&id, patch).await?)
}

#[tauri::command]
pub async fn device_retry(state: State<'_, AppState>, id: String) -> Reply<()> {
    Ok(state.node()?.device_retry(&id)?)
}

#[tauri::command]
pub async fn device_forget(state: State<'_, AppState>, id: String) -> Reply<()> {
    Ok(state.node()?.device_forget(&id).await?)
}

#[tauri::command]
pub async fn nearby_list(state: State<'_, AppState>) -> Reply<Vec<NearbyView>> {
    Ok(state.node()?.nearby())
}

#[tauri::command]
pub async fn pairing_get(state: State<'_, AppState>) -> Reply<Option<PairingView>> {
    Ok(state.node()?.pairing())
}

#[tauri::command]
pub async fn pairing_open(state: State<'_, AppState>) -> Reply<()> {
    Ok(state.node()?.pairing_open()?)
}

#[tauri::command]
pub async fn pairing_close(state: State<'_, AppState>) -> Reply<()> {
    state.node()?.pairing_close();
    Ok(())
}

#[tauri::command]
pub async fn pairing_decide(state: State<'_, AppState>, accept: bool) -> Reply<()> {
    Ok(state.node()?.pairing_decide(accept)?)
}

#[tauri::command]
pub async fn pair_nearby(state: State<'_, AppState>, id: String) -> Reply<()> {
    Ok(state.node()?.pair_nearby(&id)?)
}

#[tauri::command]
pub async fn pair_manually(state: State<'_, AppState>, text: String) -> Reply<()> {
    Ok(state.node()?.pair_manually(&text)?)
}

#[tauri::command]
pub async fn pairing_copy_link(state: State<'_, AppState>) -> Reply<()> {
    let link = state
        .node()?
        .pairing()
        .and_then(|p| p.link)
        .ok_or(Error::NotFound)?;
    Ok(state.write_clipboard(link.text)?)
}
