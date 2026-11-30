use std::fmt::Display;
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
    BundleExportResult, BundleSizeEstimate, ImportAssetsResult, Vault, VaultError, VaultInfo,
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

    fn with_vault<T, E, F>(&self, f: F) -> Result<T, String>
    where
        E: Display,
        F: FnOnce(&Vault) -> Result<T, E>,
    {
        let guard = self
            .vault
            .lock()
            .map_err(|_| "Application state lock poisoned".to_string())?;
        let vault = guard
            .as_ref()
            .ok_or_else(|| "No active Vault is currently open.".to_string())?;
        f(vault).map_err(|e| e.to_string())
    }

    fn with_vault_mut<T, E, F>(&self, f: F) -> Result<T, String>
    where
        E: Display,
        F: FnOnce(&mut Vault) -> Result<T, E>,
    {
        let mut guard = self
            .vault
            .lock()
            .map_err(|_| "Application state lock poisoned".to_string())?;
        let vault = guard
            .as_mut()
            .ok_or_else(|| "No active Vault is currently open.".to_string())?;
        f(vault).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum StartupVaultState {
    None,
    Opened { vault: VaultInfo },
    Missing { missing_path: String },
    Error { path: String, message: String },
}

fn scope_asset_protocol(app: &AppHandle, vault_root: &Path) -> Result<(), String> {
    app.asset_protocol_scope()
        .allow_directory(vault_root, true)
        .map_err(|e| format!("Failed to scope asset protocol: {e}"))
}

fn activate_vault(app: &AppHandle, state: &AppState, vault: Vault) -> Result<VaultInfo, String> {
    scope_asset_protocol(app, vault.root())?;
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

fn resolve_startup_vault_state<F>(
    state: &AppState,
    last_path: Option<PathBuf>,
    on_opened: F,
) -> Result<StartupVaultState, String>
where
    F: FnOnce(&Path) -> Result<(), String>,
{
    let Some(path) = last_path else {
        return Ok(StartupVaultState::None);
    };

    match Vault::open(&path) {
        Ok(vault) => {
            on_opened(vault.root())?;
            let info = vault.info().map_err(|e| e.to_string())?;
            let mut guard = state
                .vault
                .lock()
                .map_err(|_| "Application state lock poisoned".to_string())?;
            *guard = Some(vault);
            Ok(StartupVaultState::Opened { vault: info })
        }
        Err(VaultError::NotFound(_)) => Ok(StartupVaultState::Missing {
            missing_path: path.to_string_lossy().into_owned(),
        }),
        Err(err) => Ok(StartupVaultState::Error {
            path: path.to_string_lossy().into_owned(),
            message: err.to_string(),
        }),
    }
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

    resolve_startup_vault_state(&state, last_path, |root| scope_asset_protocol(&app, root))
}

#[tauri::command]
pub fn create_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<VaultInfo, String> {
    let vault = Vault::create(Path::new(&path)).map_err(|e| e.to_string())?;
    activate_vault(&app, &state, vault)
}

#[tauri::command]
pub fn open_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<VaultInfo, String> {
    let vault = Vault::open(Path::new(&path)).map_err(|e| e.to_string())?;
    activate_vault(&app, &state, vault)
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

#[tauri::command]
pub fn list_lessons(
    state: State<'_, AppState>,
    filter: LessonFilter,
    tag_id: Option<String>,
    search_query: Option<String>,
) -> Result<Vec<LessonSummary>, String> {
    state.with_vault(|vault| {
        vault.list_lessons(filter, tag_id.as_deref(), search_query.as_deref())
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

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::VAULT_DB_FILENAME;

    #[test]
    fn startup_returns_none_when_no_last_vault_path() {
        let dir = TempDir::new().expect("temp dir");
        let state = AppState::new(dir.path().to_path_buf());

        let result = resolve_startup_vault_state(&state, None, |_| Ok(())).expect("startup");
        assert_eq!(result, StartupVaultState::None);
    }

    #[test]
    fn startup_returns_missing_when_folder_does_not_exist() {
        let dir = TempDir::new().expect("temp dir");
        let state = AppState::new(dir.path().to_path_buf());
        let missing_dir = dir.path().join("NonExistentVault");

        let result = resolve_startup_vault_state(&state, Some(missing_dir.clone()), |_| Ok(()))
            .expect("startup");

        assert_eq!(
            result,
            StartupVaultState::Missing {
                missing_path: missing_dir.to_string_lossy().into_owned(),
            }
        );
    }

    #[test]
    fn startup_returns_error_when_folder_exists_but_is_not_a_valid_vault() {
        let dir = TempDir::new().expect("temp dir");
        let state = AppState::new(dir.path().to_path_buf());
        let empty_dir = dir.path().join("NotAVault");
        fs::create_dir_all(&empty_dir).expect("create dir");

        let result = resolve_startup_vault_state(&state, Some(empty_dir.clone()), |_| Ok(()))
            .expect("startup");

        match result {
            StartupVaultState::Error { path, message } => {
                assert_eq!(path, empty_dir.to_string_lossy());
                assert!(
                    message.contains("missing vault.db"),
                    "expected InvalidVault message, got: {message}"
                );
            }
            other => panic!("expected StartupVaultState::Error, got: {other:?}"),
        }
    }

    #[test]
    fn startup_returns_error_when_vault_db_is_corrupt() {
        let dir = TempDir::new().expect("temp dir");
        let state = AppState::new(dir.path().to_path_buf());
        let corrupt_dir = dir.path().join("CorruptVault");
        fs::create_dir_all(&corrupt_dir).expect("create dir");
        fs::write(corrupt_dir.join(VAULT_DB_FILENAME), b"not a sqlite database")
            .expect("write corrupt db");

        let result = resolve_startup_vault_state(&state, Some(corrupt_dir.clone()), |_| Ok(()))
            .expect("startup");

        match result {
            StartupVaultState::Error { path, message } => {
                assert_eq!(path, corrupt_dir.to_string_lossy());
                assert!(
                    message.contains("Database error"),
                    "expected Database error message, got: {message}"
                );
            }
            other => panic!("expected StartupVaultState::Error, got: {other:?}"),
        }
    }

    #[test]
    fn startup_opens_valid_vault_and_stores_it_in_state() {
        let dir = TempDir::new().expect("temp dir");
        let state = AppState::new(dir.path().to_path_buf());
        let vault_dir = dir.path().join("ValidVault");
        Vault::create(&vault_dir).expect("create vault");

        let mut scoped_root: Option<PathBuf> = None;
        let result = resolve_startup_vault_state(&state, Some(vault_dir.clone()), |root| {
            scoped_root = Some(root.to_path_buf());
            Ok(())
        })
        .expect("startup");

        match result {
            StartupVaultState::Opened { vault } => {
                assert_eq!(vault.name, "ValidVault");
                assert!(scoped_root.is_some());
                assert!(state.vault.lock().expect("lock").is_some());
            }
            other => panic!("expected StartupVaultState::Opened, got: {other:?}"),
        }
    }
}
