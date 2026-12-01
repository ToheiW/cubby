use std::path::PathBuf;

use crate::db::{
    Asset, BulkUpdateAssetMetadataInput, CreateTextAssetInput, LessonDetail, LessonSummary,
    ListAssetsInput, NavSelection, Tag, UpdateAssetInput,
};
use crate::session::VaultSession;
use crate::vault::{ImportAssetsResult, ImportFileAssetsInput, VaultError};

impl VaultSession {
    pub(super) fn list_assets(&self, input: ListAssetsInput) -> Result<Vec<Asset>, VaultError> {
        self.with_vault(|vault| vault.list_assets(input))
    }

    pub(super) fn list_scoped_asset_tags(
        &self,
        filter: NavSelection,
    ) -> Result<Vec<Tag>, VaultError> {
        self.with_vault(|vault| vault.list_scoped_asset_tags(filter))
    }

    pub(super) fn create_text_asset(
        &self,
        input: CreateTextAssetInput,
    ) -> Result<Asset, VaultError> {
        self.with_vault_mut(|vault| vault.create_text_asset(input))
    }

    pub(super) fn import_file_assets(
        &self,
        input: ImportFileAssetsInput,
    ) -> Result<ImportAssetsResult, VaultError> {
        self.with_vault_mut(|vault| vault.import_file_assets(input))
    }

    pub(super) fn update_asset(&self, input: UpdateAssetInput) -> Result<Asset, VaultError> {
        self.with_vault(|vault| vault.update_asset(input))
    }

    pub(super) fn set_asset_themes(
        &self,
        asset_id: &str,
        theme_ids: &[String],
    ) -> Result<Asset, VaultError> {
        self.with_vault_mut(|vault| vault.set_asset_themes(asset_id, theme_ids))
    }

    pub(super) fn list_asset_lessons(
        &self,
        asset_id: &str,
    ) -> Result<Vec<LessonSummary>, VaultError> {
        self.with_vault(|vault| vault.list_asset_lessons(asset_id))
    }

    pub(super) fn link_assets_to_lesson(
        &self,
        lesson_id: &str,
        asset_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.link_assets_to_lesson(lesson_id, asset_ids))
    }

    pub(super) fn unlink_asset_from_lesson(
        &self,
        lesson_id: &str,
        asset_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.unlink_asset_from_lesson(lesson_id, asset_id))
    }

    pub(super) fn bulk_update_asset_metadata(
        &self,
        input: BulkUpdateAssetMetadataInput,
    ) -> Result<Vec<Asset>, VaultError> {
        self.with_vault_mut(|vault| vault.bulk_update_asset_metadata(input))
    }

    pub(super) fn trash_original_files(&self, paths: &[String]) -> Result<usize, VaultError> {
        let path_bufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        self.with_vault(|vault| vault.trash_original_files(&path_bufs))
    }

    pub(super) fn delete_asset(&self, asset_id: &str) -> Result<(), VaultError> {
        self.with_vault_mut(|vault| vault.delete_asset(asset_id))?;
        Ok(())
    }
}
