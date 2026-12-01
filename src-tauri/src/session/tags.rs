use crate::db::{Asset, LessonDetail, Tag};
use crate::session::VaultSession;
use crate::vault::VaultError;

impl VaultSession {
    pub(super) fn list_tags(&self) -> Result<Vec<Tag>, VaultError> {
        self.with_vault(|vault| vault.list_tags())
    }

    pub(super) fn attach_tag_to_lesson(
        &self,
        lesson_id: &str,
        name: &str,
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.attach_tag_to_lesson(lesson_id, name))
    }

    pub(super) fn detach_tag_from_lesson(
        &self,
        lesson_id: &str,
        tag_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.detach_tag_from_lesson(lesson_id, tag_id))
    }

    pub(super) fn attach_tag_to_asset(
        &self,
        asset_id: &str,
        name: &str,
    ) -> Result<Asset, VaultError> {
        self.with_vault_mut(|vault| vault.attach_tag_to_asset(asset_id, name))
    }

    pub(super) fn detach_tag_from_asset(
        &self,
        asset_id: &str,
        tag_id: &str,
    ) -> Result<Asset, VaultError> {
        self.with_vault_mut(|vault| vault.detach_tag_from_asset(asset_id, tag_id))
    }
}
