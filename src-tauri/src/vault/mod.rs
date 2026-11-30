pub mod config;

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::db::{Database, DbError};

pub const VAULT_DB_FILENAME: &str = "vault.db";
pub const VAULT_ASSETS_DIRNAME: &str = "assets";

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("Vault folder does not exist: {0}")]
    NotFound(PathBuf),

    #[error("Selected folder is not an existing Vault (missing vault.db): {0}")]
    InvalidVault(PathBuf),

    #[error("A Vault already exists in this folder: {0}")]
    AlreadyExists(PathBuf),

    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Database error: {0}")]
    Db(#[from] DbError),

    #[error("Config serialization error: {0}")]
    Config(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultInfo {
    pub path: String,
    pub name: String,
    pub theme_count: usize,
    pub lesson_count: usize,
    pub asset_count: usize,
}

pub struct Vault {
    root: PathBuf,
    db: Database,
}

impl Vault {
    pub fn create(root: &Path) -> Result<Self, VaultError> {
        let db_path = root.join(VAULT_DB_FILENAME);
        if db_path.exists() {
            return Err(VaultError::AlreadyExists(root.to_path_buf()));
        }

        fs::create_dir_all(root)?;
        fs::create_dir_all(root.join(VAULT_ASSETS_DIRNAME))?;

        let canonical_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let db = Database::open(&canonical_root.join(VAULT_DB_FILENAME))?;

        Ok(Self {
            root: canonical_root,
            db,
        })
    }

    pub fn open(root: &Path) -> Result<Self, VaultError> {
        if !root.exists() || !root.is_dir() {
            return Err(VaultError::NotFound(root.to_path_buf()));
        }

        let db_path = root.join(VAULT_DB_FILENAME);
        if !db_path.is_file() {
            return Err(VaultError::InvalidVault(root.to_path_buf()));
        }

        fs::create_dir_all(root.join(VAULT_ASSETS_DIRNAME))?;
        let canonical_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let db = Database::open(&canonical_root.join(VAULT_DB_FILENAME))?;

        Ok(Self {
            root: canonical_root,
            db,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn db_mut(&mut self) -> &mut Database {
        &mut self.db
    }

    pub fn info(&self) -> Result<VaultInfo, VaultError> {
        let stats = self.db.stats()?;
        let name = self
            .root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Vault")
            .to_string();

        Ok(VaultInfo {
            path: self.root.to_string_lossy().into_owned(),
            name,
            theme_count: stats.theme_count,
            lesson_count: stats.lesson_count,
            asset_count: stats.asset_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::config::VaultConfigStore;
    use tempfile::TempDir;

    #[test]
    fn creates_empty_self_contained_vault_in_selected_folder() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MyTeachingVault");

        let vault = Vault::create(&vault_root).expect("create vault");

        assert!(vault_root.join(VAULT_DB_FILENAME).exists());
        assert!(vault_root.join(VAULT_ASSETS_DIRNAME).is_dir());

        let info = vault.info().expect("vault info");
        assert_eq!(info.name, "MyTeachingVault");
        assert_eq!(info.theme_count, 0);
        assert_eq!(info.lesson_count, 0);
        assert_eq!(info.asset_count, 0);
    }

    #[test]
    fn rejects_creating_a_vault_where_one_already_exists() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ExistingVault");
        Vault::create(&vault_root).expect("first create");

        let err = Vault::create(&vault_root).err().expect("expected error");
        assert!(matches!(err, VaultError::AlreadyExists(_)));
    }

    #[test]
    fn reopens_existing_vault_and_preserves_persisted_metadata() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PersistedVault");

        {
            let vault = Vault::create(&vault_root).expect("create vault");
            vault
                .db()
                .conn()
                .execute(
                    "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                     VALUES ('t1', 'Weather & Seasons', 'sun', 'amber', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    [],
                )
                .expect("insert theme");
        }

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let info = reopened.info().expect("vault info");
        assert_eq!(info.name, "PersistedVault");
        assert_eq!(info.theme_count, 1);
        assert_eq!(info.lesson_count, 0);
    }

    #[test]
    fn opening_non_vault_or_missing_folder_returns_typed_error() {
        let dir = TempDir::new().expect("temp dir");
        let empty_dir = dir.path().join("NotAVault");
        std::fs::create_dir_all(&empty_dir).expect("create dir");

        let invalid = Vault::open(&empty_dir).err().expect("expected invalid");
        assert!(matches!(invalid, VaultError::InvalidVault(_)));

        let missing = Vault::open(&dir.path().join("MissingVault"))
            .err()
            .expect("expected missing");
        assert!(matches!(missing, VaultError::NotFound(_)));
    }

    #[test]
    fn config_store_persists_and_reloads_last_vault_path() {
        let dir = TempDir::new().expect("temp dir");
        let store = VaultConfigStore::new(dir.path().to_path_buf());

        assert_eq!(store.load_last_vault_path().expect("load empty"), None);

        let target = PathBuf::from("/Users/teacher/SpringVault");
        store.save_last_vault_path(&target).expect("save");

        assert_eq!(
            store.load_last_vault_path().expect("load saved"),
            Some(target)
        );
    }
}
