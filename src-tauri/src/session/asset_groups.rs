use crate::session::VaultSession;
use crate::vault::{
    AssetGroup, AssetLibraryItem, CreateAssetGroupInput, LessonDetail, LessonSummary,
    ListAssetsInput, UpdateAssetGroupInput, VaultError,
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

    pub(super) fn reorder_asset_group_members(
        &self,
        group_id: &str,
        ordered_ids: &[String],
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault_mut(|vault| vault.reorder_asset_group_members(group_id, ordered_ids))
    }

    pub(super) fn set_asset_group_cover(
        &self,
        group_id: &str,
        asset_id: Option<&str>,
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault(|vault| vault.set_asset_group_cover(group_id, asset_id))
    }

    pub(super) fn remove_asset_from_group(
        &self,
        group_id: &str,
        asset_id: &str,
    ) -> Result<AssetGroup, VaultError> {
        self.with_vault_mut(|vault| vault.remove_asset_from_group(group_id, asset_id))
    }

    pub(super) fn ungroup_asset_group(&self, group_id: &str) -> Result<(), VaultError> {
        self.with_vault_mut(|vault| vault.ungroup_asset_group(group_id))
    }

    pub(super) fn delete_asset_group(
        &self,
        group_id: &str,
        delete_assets: bool,
    ) -> Result<(), VaultError> {
        self.with_vault_mut(|vault| vault.delete_asset_group(group_id, delete_assets))
    }

    pub(super) fn link_asset_groups_to_lesson(
        &self,
        lesson_id: &str,
        group_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.link_asset_groups_to_lesson(lesson_id, group_ids))
    }

    pub(super) fn unlink_asset_group_from_lesson(
        &self,
        lesson_id: &str,
        group_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.unlink_asset_group_from_lesson(lesson_id, group_id))
    }
}
