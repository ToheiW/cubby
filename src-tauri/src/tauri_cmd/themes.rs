use tauri::State;

use crate::db::{CreateThemeInput, Theme, UpdateThemeInput};
use crate::tauri_cmd::AppState;

#[tauri::command]
pub fn list_themes(state: State<'_, AppState>) -> Result<Vec<Theme>, String> {
    state.with_vault(|vault| vault.list_themes())
}

#[tauri::command]
pub fn create_theme(
    state: State<'_, AppState>,
    name: String,
    icon: String,
    color: String,
) -> Result<Theme, String> {
    state.with_vault(|vault| vault.create_theme(CreateThemeInput { name, icon, color }))
}

#[tauri::command]
pub fn update_theme(
    state: State<'_, AppState>,
    id: String,
    name: String,
    icon: String,
    color: String,
) -> Result<Theme, String> {
    state.with_vault(|vault| {
        vault.update_theme(UpdateThemeInput {
            id,
            name,
            icon,
            color,
        })
    })
}

#[tauri::command]
pub fn reorder_themes(
    state: State<'_, AppState>,
    ordered_ids: Vec<String>,
) -> Result<Vec<Theme>, String> {
    state.with_vault_mut(|vault| vault.reorder_themes(&ordered_ids))
}

#[tauri::command]
pub fn delete_theme(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.with_vault(|vault| vault.delete_theme(&id))
}
