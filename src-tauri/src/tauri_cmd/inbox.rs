use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::session::VaultSession;

#[tauri::command]
#[specta::specta]
pub async fn open_inbox_folder_in_finder(app: AppHandle) -> Result<(), String> {
    let app_for_task = app.clone();
    let dir = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        session.resolve_inbox_dir_path().map_err(|e| e.to_string())
    })
    .await?;
    app.opener()
        .open_path(dir.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| format!("Failed to open Inbox folder in Finder: {e}"))
}

#[tauri::command]
#[specta::specta]
pub async fn open_inbox_file_in_default_app(
    app: AppHandle,
    relative_path: String,
) -> Result<(), String> {
    let app_for_task = app.clone();
    let path = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        session
            .resolve_inbox_file_path(&relative_path)
            .map_err(|e| e.to_string())
    })
    .await?;
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| format!("Failed to open Inbox file in default app: {e}"))
}

#[tauri::command]
#[specta::specta]
pub async fn reveal_inbox_file_in_finder(
    app: AppHandle,
    relative_path: String,
) -> Result<(), String> {
    let app_for_task = app.clone();
    let path = super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        session
            .resolve_inbox_file_path(&relative_path)
            .map_err(|e| e.to_string())
    })
    .await?;
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| format!("Failed to reveal Inbox file in Finder: {e}"))
}
