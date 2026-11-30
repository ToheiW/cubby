use tauri::State;

use crate::db::{Asset, LessonDetail, Tag};
use crate::tauri_cmd::AppState;

#[tauri::command]
pub fn list_tags(state: State<'_, AppState>) -> Result<Vec<Tag>, String> {
    state.with_vault(|vault| vault.list_tags())
}

#[tauri::command]
pub fn attach_tag_to_lesson(
    state: State<'_, AppState>,
    lesson_id: String,
    name: String,
) -> Result<LessonDetail, String> {
    state.with_vault_mut(|vault| vault.attach_tag_to_lesson(&lesson_id, &name))
}

#[tauri::command]
pub fn detach_tag_from_lesson(
    state: State<'_, AppState>,
    lesson_id: String,
    tag_id: String,
) -> Result<LessonDetail, String> {
    state.with_vault_mut(|vault| vault.detach_tag_from_lesson(&lesson_id, &tag_id))
}

#[tauri::command]
pub fn attach_tag_to_asset(
    state: State<'_, AppState>,
    asset_id: String,
    name: String,
) -> Result<Asset, String> {
    state.with_vault_mut(|vault| vault.attach_tag_to_asset(&asset_id, &name))
}

#[tauri::command]
pub fn detach_tag_from_asset(
    state: State<'_, AppState>,
    asset_id: String,
    tag_id: String,
) -> Result<Asset, String> {
    state.with_vault_mut(|vault| vault.detach_tag_from_asset(&asset_id, &tag_id))
}
