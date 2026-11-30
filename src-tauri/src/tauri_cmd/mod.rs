use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::db::{
    CreateLessonInput, CreateThemeInput, LessonDetail, LessonFilter, LessonSummary, PropItem, Tag,
    Theme, UpdateLessonInput, UpdateThemeInput,
};
use crate::vault::config::VaultConfigStore;
use crate::vault::{
    BundleExportResult, BundleSizeEstimate, ImportAssetsResult, Vault, VaultInfo,
};

pub struct AppState {
    pub vault: Mutex<Option<Vault>>,
    pub config_dir: PathBuf,
}

impl AppState {
    pub fn new(config_dir: PathBuf) -> Self {
        Self {
            vault: Mutex::new(None),
            config_dir,
        }
    }

    fn config_store(&self) -> VaultConfigStore {
        VaultConfigStore::new(self.config_dir.clone())
    }
}

#[derive(Debug, Serialize)]
pub struct StartupVaultState {
    pub status: &'static str,
    pub vault: Option<VaultInfo>,
    pub missing_path: Option<String>,
}

fn scope_asset_protocol(app: &AppHandle, vault_root: &Path) -> Result<(), String> {
    app.asset_protocol_scope()
        .allow_directory(vault_root, true)
        .map_err(|e| format!("Failed to scope asset protocol: {e}"))
}

#[tauri::command]
pub fn get_startup_vault_state(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StartupVaultState, String> {
    let last_path = state
        .config_store()
        .load_last_vault_path()
        .map_err(|e| e.to_string())?;

    let Some(path) = last_path else {
        return Ok(StartupVaultState {
            status: "none",
            vault: None,
            missing_path: None,
        });
    };

    match Vault::open(&path) {
        Ok(vault) => {
            scope_asset_protocol(&app, vault.root())?;
            let info = vault.info().map_err(|e| e.to_string())?;
            let mut guard = state
                .vault
                .lock()
                .map_err(|_| "Application state lock poisoned".to_string())?;
            *guard = Some(vault);
            Ok(StartupVaultState {
                status: "opened",
                vault: Some(info),
                missing_path: None,
            })
        }
        Err(_) => Ok(StartupVaultState {
            status: "missing",
            vault: None,
            missing_path: Some(path.to_string_lossy().into_owned()),
        }),
    }
}

#[tauri::command]
pub fn create_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<VaultInfo, String> {
    let vault = Vault::create(Path::new(&path)).map_err(|e| e.to_string())?;
    scope_asset_protocol(&app, vault.root())?;
    state
        .config_store()
        .save_last_vault_path(vault.root())
        .map_err(|e| e.to_string())?;
    let info = vault.info().map_err(|e| e.to_string())?;

    let mut guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    *guard = Some(vault);

    Ok(info)
}

#[tauri::command]
pub fn open_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<VaultInfo, String> {
    let vault = Vault::open(Path::new(&path)).map_err(|e| e.to_string())?;
    scope_asset_protocol(&app, vault.root())?;
    state
        .config_store()
        .save_last_vault_path(vault.root())
        .map_err(|e| e.to_string())?;
    let info = vault.info().map_err(|e| e.to_string())?;

    let mut guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    *guard = Some(vault);

    Ok(info)
}

#[tauri::command]
pub fn get_active_vault(state: State<'_, AppState>) -> Result<Option<VaultInfo>, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    match guard.as_ref() {
        Some(vault) => vault.info().map(Some).map_err(|e| e.to_string()),
        None => Ok(None),
    }
}

#[tauri::command]
pub fn list_themes(state: State<'_, AppState>) -> Result<Vec<Theme>, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.list_themes().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_theme(
    state: State<'_, AppState>,
    name: String,
    icon: String,
    color: String,
) -> Result<Theme, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .create_theme(CreateThemeInput { name, icon, color })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_theme(
    state: State<'_, AppState>,
    id: String,
    name: String,
    icon: String,
    color: String,
) -> Result<Theme, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .update_theme(UpdateThemeInput {
            id,
            name,
            icon,
            color,
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reorder_themes(
    state: State<'_, AppState>,
    ordered_ids: Vec<String>,
) -> Result<Vec<Theme>, String> {
    let mut guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_mut()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.reorder_themes(&ordered_ids).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_theme(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.delete_theme(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_lessons(
    state: State<'_, AppState>,
    filter: LessonFilter,
    tag_id: Option<String>,
    search_query: Option<String>,
) -> Result<Vec<LessonSummary>, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .list_lessons(filter, tag_id.as_deref(), search_query.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_lesson(state: State<'_, AppState>, id: String) -> Result<LessonDetail, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.get_lesson(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_lesson(
    state: State<'_, AppState>,
    title: String,
    theme_ids: Vec<String>,
) -> Result<LessonDetail, String> {
    let mut guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_mut()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .create_lesson(CreateLessonInput { title, theme_ids })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_lesson(
    state: State<'_, AppState>,
    id: String,
    title: Option<String>,
    aims_markdown: Option<String>,
) -> Result<LessonDetail, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .update_lesson(UpdateLessonInput {
            id,
            title,
            aims_markdown,
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_lesson_themes(
    state: State<'_, AppState>,
    lesson_id: String,
    theme_ids: Vec<String>,
) -> Result<LessonDetail, String> {
    let mut guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_mut()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .set_lesson_themes(&lesson_id, &theme_ids)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_lesson_cover_asset(
    state: State<'_, AppState>,
    lesson_id: String,
    asset_id: Option<String>,
) -> Result<LessonDetail, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .set_lesson_cover_asset(&lesson_id, asset_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_lesson(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.delete_lesson(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_tags(state: State<'_, AppState>) -> Result<Vec<Tag>, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.list_tags().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn attach_tag_to_lesson(
    state: State<'_, AppState>,
    lesson_id: String,
    name: String,
) -> Result<LessonDetail, String> {
    let mut guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_mut()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .attach_tag_to_lesson(&lesson_id, &name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn detach_tag_from_lesson(
    state: State<'_, AppState>,
    lesson_id: String,
    tag_id: String,
) -> Result<LessonDetail, String> {
    let mut guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_mut()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .detach_tag_from_lesson(&lesson_id, &tag_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_prop(
    state: State<'_, AppState>,
    lesson_id: String,
    label: String,
) -> Result<PropItem, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.add_prop(&lesson_id, &label).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_prop(
    state: State<'_, AppState>,
    id: String,
    label: String,
) -> Result<PropItem, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.update_prop(&id, &label).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reorder_props(
    state: State<'_, AppState>,
    lesson_id: String,
    ordered_ids: Vec<String>,
) -> Result<Vec<PropItem>, String> {
    let mut guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_mut()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .reorder_props(&lesson_id, &ordered_ids)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_prop(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.delete_prop(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn import_assets(
    state: State<'_, AppState>,
    lesson_id: String,
    source_paths: Vec<String>,
) -> Result<ImportAssetsResult, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    let paths: Vec<PathBuf> = source_paths.into_iter().map(PathBuf::from).collect();
    vault
        .import_assets(&lesson_id, &paths)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn trash_original_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<usize, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    vault
        .trash_original_files(&path_bufs)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_asset(state: State<'_, AppState>, asset_id: String) -> Result<(), String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault.delete_asset(&asset_id).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn open_asset_in_default_app(
    app: AppHandle,
    state: State<'_, AppState>,
    asset_id: String,
) -> Result<(), String> {
    let path = {
        let guard = state
            .vault
            .lock()
            .map_err(|_| "Application state lock poisoned".to_string())?;
        let vault = guard
            .as_ref()
            .ok_or_else(|| "No active Vault is currently open.".to_string())?;
        vault
            .resolve_asset_path(&asset_id)
            .map_err(|e| e.to_string())?
    };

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
    let path = {
        let guard = state
            .vault
            .lock()
            .map_err(|_| "Application state lock poisoned".to_string())?;
        let vault = guard
            .as_ref()
            .ok_or_else(|| "No active Vault is currently open.".to_string())?;
        vault
            .resolve_asset_path(&asset_id)
            .map_err(|e| e.to_string())?
    };

    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| format!("Failed to reveal Asset in Finder: {e}"))
}

#[tauri::command]
pub fn estimate_bundle_size(
    state: State<'_, AppState>,
    lesson_ids: Vec<String>,
) -> Result<BundleSizeEstimate, String> {
    let guard = state
        .vault
        .lock()
        .map_err(|_| "Application state lock poisoned".to_string())?;
    let vault = guard
        .as_ref()
        .ok_or_else(|| "No active Vault is currently open.".to_string())?;
    vault
        .estimate_bundle_size(&lesson_ids)
        .map_err(|e| e.to_string())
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

    let result = {
        let guard = state
            .vault
            .lock()
            .map_err(|_| "Application state lock poisoned".to_string())?;
        let vault = guard
            .as_ref()
            .ok_or_else(|| "No active Vault is currently open.".to_string())?;
        vault
            .export_bundle_to_dir(&lesson_ids, &downloads_dir, &date_str)
            .map_err(|e| e.to_string())?
    };

    app.opener()
        .reveal_item_in_dir(&result.zip_path)
        .map_err(|e| format!("Exported Bundle to {}, but failed to reveal in Finder: {e}", result.zip_path))?;

    Ok(result)
}
