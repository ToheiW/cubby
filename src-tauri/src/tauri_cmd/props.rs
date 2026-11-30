use tauri::State;

use crate::db::PropItem;
use crate::tauri_cmd::AppState;

#[tauri::command]
pub fn add_prop(
    state: State<'_, AppState>,
    lesson_id: String,
    label: String,
) -> Result<PropItem, String> {
    state.with_vault(|vault| vault.add_prop(&lesson_id, &label))
}

#[tauri::command]
pub fn update_prop(
    state: State<'_, AppState>,
    id: String,
    label: String,
) -> Result<PropItem, String> {
    state.with_vault(|vault| vault.update_prop(&id, &label))
}

#[tauri::command]
pub fn reorder_props(
    state: State<'_, AppState>,
    lesson_id: String,
    ordered_ids: Vec<String>,
) -> Result<Vec<PropItem>, String> {
    state.with_vault_mut(|vault| vault.reorder_props(&lesson_id, &ordered_ids))
}

#[tauri::command]
pub fn delete_prop(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.with_vault(|vault| vault.delete_prop(&id))
}
