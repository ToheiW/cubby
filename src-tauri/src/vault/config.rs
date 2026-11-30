use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::VaultError;

const CONFIG_FILENAME: &str = "config.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedConfig {
    last_vault_path: Option<String>,
}

pub struct VaultConfigStore {
    config_dir: PathBuf,
}

impl VaultConfigStore {
    pub fn new(config_dir: PathBuf) -> Self {
        Self { config_dir }
    }

    fn config_path(&self) -> PathBuf {
        self.config_dir.join(CONFIG_FILENAME)
    }

    pub fn load_last_vault_path(&self) -> Result<Option<PathBuf>, VaultError> {
        let path = self.config_path();
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&path)?;
        let parsed: PersistedConfig = serde_json::from_str(&raw)?;
        Ok(parsed.last_vault_path.map(PathBuf::from))
    }

    pub fn save_last_vault_path(&self, vault_path: &Path) -> Result<(), VaultError> {
        fs::create_dir_all(&self.config_dir)?;
        let config = PersistedConfig {
            last_vault_path: Some(vault_path.to_string_lossy().into_owned()),
        };
        let raw = serde_json::to_string_pretty(&config)?;
        fs::write(self.config_path(), raw)?;
        Ok(())
    }
}
