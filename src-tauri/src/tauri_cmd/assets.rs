use std::path::PathBuf;

use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::db::{
    Asset, AssetFilter, CreateTextAssetInput, LessonDetail, LessonSummary, Tag, UpdateAssetInput,
};
use crate::tauri_cmd::AppState;
use crate::vault::{ImportAssetsResult, ImportFileAssetsInput};

#[tauri::command]
pub fn list_assets(
    state: State<'_, AppState>,
    filter: AssetFilter,
    tag_ids: Option<Vec<String>>,
    kind: Option<String>,
    unused_only: Option<bool>,
    search_query: Option<String>,
) -> Result<Vec<Asset>, String> {
    let tags = tag_ids.unwrap_or_default();
    state.with_vault(|vault| {
        vault.list_assets(
            filter,
            &tags,
            kind.as_deref(),
            unused_only.unwrap_or(false),
            search_query.as_deref(),
        )
    })
}

#[tauri::command]
pub fn list_scoped_asset_tags(
    state: State<'_, AppState>,
    filter: AssetFilter,
) -> Result<Vec<Tag>, String> {
    state.with_vault(|vault| vault.list_scoped_asset_tags(filter))
}

#[tauri::command]
pub fn create_text_asset(
    state: State<'_, AppState>,
    title: String,
    notes_markdown: String,
    theme_ids: Option<Vec<String>>,
    tag_names: Vec<String>,
    lesson_id: Option<String>,
) -> Result<Asset, String> {
    state.with_vault_mut(|vault| {
        vault.create_text_asset(CreateTextAssetInput {
            title,
            notes_markdown,
            theme_ids,
            tag_names,
            lesson_id,
        })
    })
}

#[tauri::command]
pub fn update_asset(
    state: State<'_, AppState>,
    id: String,
    title: Option<String>,
    notes_markdown: Option<String>,
) -> Result<Asset, String> {
    state.with_vault(|vault| {
        vault.update_asset(UpdateAssetInput {
            id,
            title,
            notes_markdown,
        })
    })
}

#[tauri::command]
pub fn set_asset_themes(
    state: State<'_, AppState>,
    asset_id: String,
    theme_ids: Vec<String>,
) -> Result<Asset, String> {
    state.with_vault_mut(|vault| vault.set_asset_themes(&asset_id, &theme_ids))
}

#[tauri::command]
pub fn list_asset_lessons(
    state: State<'_, AppState>,
    asset_id: String,
) -> Result<Vec<LessonSummary>, String> {
    state.with_vault(|vault| vault.list_asset_lessons(&asset_id))
}

#[tauri::command]
pub fn import_assets(
    state: State<'_, AppState>,
    lesson_id: String,
    source_paths: Vec<String>,
) -> Result<ImportAssetsResult, String> {
    let paths: Vec<PathBuf> = source_paths.into_iter().map(PathBuf::from).collect();
    state.with_vault_mut(|vault| vault.import_assets(&lesson_id, &paths))
}

#[tauri::command]
pub fn import_file_assets(
    state: State<'_, AppState>,
    source_paths: Vec<String>,
    theme_ids: Option<Vec<String>>,
    tag_names: Option<Vec<String>>,
    lesson_id: Option<String>,
    move_originals: Option<bool>,
) -> Result<ImportAssetsResult, String> {
    let paths: Vec<PathBuf> = source_paths.into_iter().map(PathBuf::from).collect();
    state.with_vault_mut(|vault| {
        vault.import_file_assets(ImportFileAssetsInput {
            source_paths: paths,
            theme_ids: theme_ids.unwrap_or_default(),
            tag_names: tag_names.unwrap_or_default(),
            lesson_id,
            move_originals: move_originals.unwrap_or(false),
        })
    })
}

#[tauri::command]
pub fn link_assets_to_lesson(
    state: State<'_, AppState>,
    lesson_id: String,
    asset_ids: Vec<String>,
) -> Result<LessonDetail, String> {
    state.with_vault_mut(|vault| vault.link_assets_to_lesson(&lesson_id, &asset_ids))
}

#[tauri::command]
pub fn bulk_add_asset_tags(
    state: State<'_, AppState>,
    asset_ids: Vec<String>,
    tag_names: Vec<String>,
) -> Result<Vec<Asset>, String> {
    state.with_vault_mut(|vault| vault.bulk_add_asset_tags(&asset_ids, &tag_names))
}

#[tauri::command]
pub fn bulk_add_asset_themes(
    state: State<'_, AppState>,
    asset_ids: Vec<String>,
    theme_ids: Vec<String>,
) -> Result<Vec<Asset>, String> {
    state.with_vault_mut(|vault| vault.bulk_add_asset_themes(&asset_ids, &theme_ids))
}

#[tauri::command]
pub fn unlink_asset_from_lesson(
    state: State<'_, AppState>,
    lesson_id: String,
    asset_id: String,
) -> Result<LessonDetail, String> {
    state.with_vault_mut(|vault| vault.unlink_asset_from_lesson(&lesson_id, &asset_id))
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
    state.with_vault_mut(|vault| vault.delete_asset(&asset_id))?;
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
