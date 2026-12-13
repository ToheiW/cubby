use std::path::Path;
use std::sync::Arc;

use crate::session::protocol::{StartupVaultState, VaultSessionCmd, VaultSessionReply};
use crate::session::VaultSession;
use crate::vault::{Vault, VaultError, VaultInfo};

impl VaultSession {
    pub(super) fn execute_session(
        &self,
        cmd: VaultSessionCmd,
    ) -> Result<VaultSessionReply, VaultError> {
        match cmd {
            VaultSessionCmd::Startup => {
                let state = self.startup()?;
                Ok(VaultSessionReply::Startup { data: state })
            }
            VaultSessionCmd::CreateVault { path } => {
                let vault =
                    Vault::create(Path::new(&path))?.with_trash_adapter(Arc::clone(&self.trash));
                let info = self.activate_vault(vault)?;
                Ok(VaultSessionReply::CreateVault { data: info })
            }
            VaultSessionCmd::OpenVault { path } => {
                let vault =
                    Vault::open(Path::new(&path))?.with_trash_adapter(Arc::clone(&self.trash));
                let info = self.activate_vault(vault)?;
                Ok(VaultSessionReply::OpenVault { data: info })
            }
        }
    }

    fn startup(&self) -> Result<StartupVaultState, VaultError> {
        let Some(path) = self.config_store.load_last_vault_path()? else {
            return Ok(StartupVaultState::None);
        };

        match Vault::open(&path) {
            Ok(vault) => {
                let vault = vault.with_trash_adapter(Arc::clone(&self.trash));
                let info = vault.info()?;
                let mut guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
                *guard = Some(vault);
                Ok(StartupVaultState::Opened { vault: info })
            }
            Err(VaultError::VaultNotFound(_)) => Ok(StartupVaultState::Missing {
                missing_path: path.to_string_lossy().into_owned(),
            }),
            Err(err) => Ok(StartupVaultState::Error {
                path: path.to_string_lossy().into_owned(),
                message: err.to_string(),
            }),
        }
    }

    fn activate_vault(&self, vault: Vault) -> Result<VaultInfo, VaultError> {
        self.config_store.save_last_vault_path(vault.root())?;
        let info = vault.info()?;

        let mut guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
        *guard = Some(vault);

        Ok(info)
    }
}
