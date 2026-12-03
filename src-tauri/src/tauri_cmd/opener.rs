use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::session::VaultSession;

#[tauri::command]
#[specta::specta]
pub async fn open_asset_in_default_app(app: AppHandle, asset_id: String) -> Result<(), String> {
    let app_for_task = app.clone();
    let path = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        session
            .resolve_asset_path(&asset_id)
            .map_err(|e| e.to_string())
    })
    .await?;
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| format!("Failed to open Asset in default app: {e}"))
}

#[tauri::command]
#[specta::specta]
pub async fn reveal_asset_in_finder(app: AppHandle, asset_id: String) -> Result<(), String> {
    let app_for_task = app.clone();
    let path = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        session
            .resolve_asset_path(&asset_id)
            .map_err(|e| e.to_string())
    })
    .await?;
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| format!("Failed to reveal Asset in Finder: {e}"))
}
