pub mod assets;
pub mod bundle;
pub mod lessons;
pub mod modifiers;
pub mod props;
pub mod tags;
pub mod themes;

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::db::NavSelection;
use crate::vault::config::VaultConfigStore;
use crate::vault::{Vault, VaultError, VaultInfo};

pub use assets::*;
pub use bundle::*;
pub use lessons::*;
pub use modifiers::*;
pub use props::*;
pub use tags::*;
pub use themes::*;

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

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LegacyNavSelection {
    All,
    Unassigned,
    Theme {
        #[serde(alias = "themeId")]
        theme_id: String,
    },
}

impl From<LegacyNavSelection> for NavSelection {
    fn from(value: LegacyNavSelection) -> Self {
        match value {
            LegacyNavSelection::All => NavSelection::All,
            LegacyNavSelection::Unassigned => NavSelection::Unassigned,
            LegacyNavSelection::Theme { theme_id } => NavSelection::Theme { theme_id },
        }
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

    #[test]
    fn legacy_nav_selection_accepts_snake_case_and_camel_case_theme_id() {
        let snake: LegacyNavSelection =
            serde_json::from_str(r#"{"kind":"theme","theme_id":"t-1"}"#).expect("snake_case");
        assert_eq!(
            NavSelection::from(snake),
            NavSelection::Theme {
                theme_id: "t-1".to_string()
            }
        );

        let camel: LegacyNavSelection =
            serde_json::from_str(r#"{"kind":"theme","themeId":"t-2"}"#).expect("camelCase");
        assert_eq!(
            NavSelection::from(camel),
            NavSelection::Theme {
                theme_id: "t-2".to_string()
            }
        );
    }
}
