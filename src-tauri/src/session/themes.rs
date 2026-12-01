use crate::db::{CreateThemeInput, Theme, UpdateThemeInput};
use crate::session::VaultSession;
use crate::vault::VaultError;

impl VaultSession {
    pub(super) fn list_themes(&self) -> Result<Vec<Theme>, VaultError> {
        self.with_vault(|vault| vault.list_themes())
    }

    pub(super) fn create_theme(&self, input: CreateThemeInput) -> Result<Theme, VaultError> {
        self.with_vault(|vault| vault.create_theme(input))
    }

    pub(super) fn update_theme(&self, input: UpdateThemeInput) -> Result<Theme, VaultError> {
        self.with_vault(|vault| vault.update_theme(input))
    }

    pub(super) fn reorder_themes(&self, ordered_ids: &[String]) -> Result<Vec<Theme>, VaultError> {
        self.with_vault_mut(|vault| vault.reorder_themes(ordered_ids))
    }

    pub(super) fn delete_theme(&self, id: &str) -> Result<(), VaultError> {
        self.with_vault(|vault| vault.delete_theme(id))
    }
}
