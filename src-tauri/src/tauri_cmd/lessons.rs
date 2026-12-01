use tauri::State;

use crate::db::{
    CreateLessonFromAssetsInput, CreateLessonInput, LessonDetail, LessonSummary, ListLessonsInput,
    UpdateLessonInput,
};
use crate::tauri_cmd::{AppState, LegacyNavSelection};

#[tauri::command]
pub fn list_lessons(
    state: State<'_, AppState>,
    filter: LegacyNavSelection,
    tag_id: Option<String>,
    search_query: Option<String>,
) -> Result<Vec<LessonSummary>, String> {
    state.with_vault(|vault| {
        vault.list_lessons(ListLessonsInput {
            filter: filter.into(),
            tag_id,
            search_query,
        })
    })
}

#[tauri::command]
pub fn get_lesson(state: State<'_, AppState>, id: String) -> Result<LessonDetail, String> {
    state.with_vault(|vault| vault.get_lesson(&id))
}

#[tauri::command]
pub fn create_lesson(
    state: State<'_, AppState>,
    title: String,
    theme_ids: Vec<String>,
) -> Result<LessonDetail, String> {
    state.with_vault_mut(|vault| vault.create_lesson(CreateLessonInput { title, theme_ids }))
}

#[tauri::command]
pub fn create_lesson_from_assets(
    state: State<'_, AppState>,
    asset_ids: Vec<String>,
    theme_ids: Option<Vec<String>>,
) -> Result<LessonDetail, String> {
    state.with_vault_mut(|vault| {
        vault.create_lesson_from_assets(CreateLessonFromAssetsInput {
            asset_ids,
            theme_ids,
        })
    })
}

#[tauri::command]
pub fn update_lesson(
    state: State<'_, AppState>,
    id: String,
    title: Option<String>,
    aims_markdown: Option<String>,
) -> Result<LessonDetail, String> {
    state.with_vault(|vault| {
        vault.update_lesson(UpdateLessonInput {
            id,
            title,
            aims_markdown,
        })
    })
}

#[tauri::command]
pub fn set_lesson_themes(
    state: State<'_, AppState>,
    lesson_id: String,
    theme_ids: Vec<String>,
) -> Result<LessonDetail, String> {
    state.with_vault_mut(|vault| vault.set_lesson_themes(&lesson_id, &theme_ids))
}

#[tauri::command]
pub fn set_lesson_cover_asset(
    state: State<'_, AppState>,
    lesson_id: String,
    asset_id: Option<String>,
) -> Result<LessonDetail, String> {
    state.with_vault(|vault| vault.set_lesson_cover_asset(&lesson_id, asset_id.as_deref()))
}

#[tauri::command]
pub fn delete_lesson(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.with_vault(|vault| vault.delete_lesson(&id))
}
