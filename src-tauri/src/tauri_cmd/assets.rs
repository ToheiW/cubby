use std::path::PathBuf;

use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::tauri_cmd::AppState;
use crate::vault::ImportAssetsResult;

#[tauri::command]
pub fn import_assets(
    state: State<'_, AppState>,
    lesson_id: String,
    source_paths: Vec<String>,
) -> Result<ImportAssetsResult, String> {
    let paths: Vec<PathBuf> = source_paths.into_iter().map(PathBuf::from).collect();
    state.with_vault(|vault| vault.import_assets(&lesson_id, &paths))
}

#[tauri::command]
pub fn trash_original_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<usize, String> {
    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    state.with_vault(|vault| vault.trash_original_files(&path_bufs))
}

#[tauri::command]
pub fn delete_asset(state: State<'_, AppState>, asset_id: String) -> Result<(), String> {
    state.with_vault(|vault| vault.delete_asset(&asset_id))?;
    Ok(())
}

#[tauri::command]
pub fn open_asset_in_default_app(
    app: AppHandle,
    state: State<'_, AppState>,
    asset_id: String,
) -> Result<(), String> {
    let path = state.with_vault(|vault| vault.resolve_asset_path(&asset_id))?;
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| format!("Failed to open Asset in default app: {e}"))
}

#[tauri::command]
pub fn reveal_asset_in_finder(
    app: AppHandle,
    state: State<'_, AppState>,
    asset_id: String,
) -> Result<(), String> {
    let path = state.with_vault(|vault| vault.resolve_asset_path(&asset_id))?;
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| format!("Failed to reveal Asset in Finder: {e}"))
}
