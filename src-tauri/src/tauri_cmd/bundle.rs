use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::tauri_cmd::AppState;
use crate::vault::{BundleExportResult, BundleSizeEstimate};

#[tauri::command]
pub fn estimate_bundle_size(
    state: State<'_, AppState>,
    lesson_ids: Vec<String>,
) -> Result<BundleSizeEstimate, String> {
    state.with_vault(|vault| vault.estimate_bundle_size(&lesson_ids))
}

#[tauri::command]
pub fn export_bundle_zip(
    app: AppHandle,
    state: State<'_, AppState>,
    lesson_ids: Vec<String>,
) -> Result<BundleExportResult, String> {
    let downloads_dir = app
        .path()
        .download_dir()
        .map_err(|e| format!("Failed to resolve Downloads directory: {e}"))?;
    let date_str = chrono::Local::now().format("%Y-%m-%d").to_string();

    let result = state
        .with_vault(|vault| vault.export_bundle_to_dir(&lesson_ids, &downloads_dir, &date_str))?;

    app.opener()
        .reveal_item_in_dir(&result.zip_path)
        .map_err(|e| {
            format!(
                "Exported Bundle to {}, but failed to reveal in Finder: {e}",
                result.zip_path
            )
        })?;

    Ok(result)
}
