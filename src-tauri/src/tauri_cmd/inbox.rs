use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::session::VaultSession;

#[tauri::command]
#[specta::specta]
pub fn open_inbox_folder_in_finder(
    app: AppHandle,
    session: State<'_, VaultSession>,
) -> Result<(), String> {
    let dir = session
        .resolve_inbox_dir_path()
        .map_err(|e| e.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| format!("Failed to open Inbox folder in Finder: {e}"))
}

#[tauri::command]
#[specta::specta]
pub fn open_inbox_file_in_default_app(
    app: AppHandle,
    session: State<'_, VaultSession>,
    relative_path: String,
) -> Result<(), String> {
    let path = session
        .resolve_inbox_file_path(&relative_path)
        .map_err(|e| e.to_string())?;
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| format!("Failed to open Inbox file in default app: {e}"))
}

#[tauri::command]
#[specta::specta]
pub fn reveal_inbox_file_in_finder(
    app: AppHandle,
    session: State<'_, VaultSession>,
    relative_path: String,
) -> Result<(), String> {
    let path = session
        .resolve_inbox_file_path(&relative_path)
        .map_err(|e| e.to_string())?;
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| format!("Failed to reveal Inbox file in Finder: {e}"))
}
