use crate::session::VaultSession;
use crate::vault::{
    AssetGroup, AssetLibraryItem, CreateAssetGroupInput, LessonSummary, ListAssetsInput,
    UpdateAssetGroupInput, VaultError,
};

impl VaultSession {
    pub(super) fn get_asset_group(&self, id: &str) -> Result<AssetGroup, VaultError> {
        self.with_vault(|vault| vault.get_asset_group(id))
    }

    pub(super) fn list_asset_groups(
        &self,
        input: ListAssetsInput,
    ) -> Result<Vec<AssetGroup>, VaultError> {
        self.with_vault(|vault| vault.list_asset_groups(input))
    }

    pub(super) fn list_asset_library_items(
        &self,
        input: ListAssetsInput,
    ) -> Result<Vec<AssetLibraryItem>, VaultError> {
        self.with_vault(|vault| vault.list_asset_library_items(input))
    }

    pub(super) fn list_asset_group_lessons(
        &self,
        group_id: &str,
    ) -> Result<Vec<LessonSummary>, VaultError> {
        self.with_vault(|vault| vault.list_asset_group_lessons(group_id))
    }

    pub(super) fn create_asset_group(
        &self,
        input: CreateAssetGroupInput,
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault_mut(|vault| vault.create_asset_group(input))
    }

    pub(super) fn update_asset_group(
        &self,
        input: UpdateAssetGroupInput,
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault(|vault| vault.update_asset_group(input))
    }

    pub(super) fn set_asset_group_themes(
        &self,
        group_id: &str,
        theme_ids: &[String],
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault_mut(|vault| vault.set_asset_group_themes(group_id, theme_ids))
    }

    pub(super) fn attach_tag_to_asset_group(
        &self,
        group_id: &str,
        name: &str,
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault_mut(|vault| vault.attach_tag_to_asset_group(group_id, name))
    }

    pub(super) fn detach_tag_from_asset_group(
        &self,
        group_id: &str,
        tag_id: &str,
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault_mut(|vault| vault.detach_tag_from_asset_group(group_id, tag_id))
    }

    pub(super) fn add_assets_to_group(
        &self,
        group_id: &str,
        asset_ids: &[String],
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault_mut(|vault| vault.add_assets_to_group(group_id, asset_ids))
    }
}
