use crate::session::{
    AssetPickerInput, AssetPickerResult, VaultSession, VaultSnapshot, VaultSnapshotInput,
};
use crate::vault::VaultError;

impl VaultSession {
    pub(super) fn get_vault_snapshot(
        &self,
        input: VaultSnapshotInput,
    ) -> Result<VaultSnapshot, VaultError> {
        self.with_vault(|vault| vault.get_vault_snapshot(input))
    }

    pub(super) fn get_asset_picker_items(
        &self,
        input: AssetPickerInput,
    ) -> Result<AssetPickerResult, VaultError> {
        self.with_vault(|vault| vault.get_asset_picker_items(input))
    }
}
