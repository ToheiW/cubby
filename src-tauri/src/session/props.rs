use crate::db::PropItem;
use crate::session::VaultSession;
use crate::vault::VaultError;

impl VaultSession {
    pub(super) fn add_prop(&self, lesson_id: &str, label: &str) -> Result<PropItem, VaultError> {
        self.with_vault(|vault| vault.add_prop(lesson_id, label))
    }

    pub(super) fn update_prop(&self, id: &str, label: &str) -> Result<PropItem, VaultError> {
        self.with_vault(|vault| vault.update_prop(id, label))
    }

    pub(super) fn reorder_props(
        &self,
        lesson_id: &str,
        ordered_ids: &[String],
    ) -> Result<Vec<PropItem>, VaultError> {
        self.with_vault_mut(|vault| vault.reorder_props(lesson_id, ordered_ids))
    }

    pub(super) fn delete_prop(&self, id: &str) -> Result<(), VaultError> {
        self.with_vault(|vault| vault.delete_prop(id))
    }
}
