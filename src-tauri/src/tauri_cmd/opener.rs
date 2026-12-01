use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::session::VaultSession;

#[tauri::command]
#[specta::specta]
pub fn open_asset_in_default_app(
    app: AppHandle,
    session: State<'_, VaultSession>,
    asset_id: String,
) -> Result<(), String> {
    let path = session
        .resolve_asset_path(&asset_id)
        .map_err(|e| e.to_string())?;
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| format!("Failed to open Asset in default app: {e}"))
}

#[tauri::command]
#[specta::specta]
pub fn reveal_asset_in_finder(
    app: AppHandle,
    session: State<'_, VaultSession>,
    asset_id: String,
) -> Result<(), String> {
    let path = session
        .resolve_asset_path(&asset_id)
        .map_err(|e| e.to_string())?;
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| format!("Failed to reveal Asset in Finder: {e}"))
}
