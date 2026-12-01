use crate::db::{
    CreateLessonFromAssetsInput, CreateLessonInput, LessonDetail, LessonSummary, ListLessonsInput,
    UpdateLessonInput,
};
use crate::session::VaultSession;
use crate::vault::VaultError;

impl VaultSession {
    pub(super) fn list_lessons(
        &self,
        input: ListLessonsInput,
    ) -> Result<Vec<LessonSummary>, VaultError> {
        self.with_vault(|vault| vault.list_lessons(input))
    }

    pub(super) fn get_lesson(&self, id: &str) -> Result<LessonDetail, VaultError> {
        self.with_vault(|vault| vault.get_lesson(id))
    }

    pub(super) fn create_lesson(
        &self,
        input: CreateLessonInput,
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.create_lesson(input))
    }

    pub(super) fn create_lesson_from_assets(
        &self,
        input: CreateLessonFromAssetsInput,
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.create_lesson_from_assets(input))
    }

    pub(super) fn update_lesson(
        &self,
        input: UpdateLessonInput,
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault(|vault| vault.update_lesson(input))
    }

    pub(super) fn set_lesson_themes(
        &self,
        lesson_id: &str,
        theme_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault_mut(|vault| vault.set_lesson_themes(lesson_id, theme_ids))
    }

    pub(super) fn set_lesson_cover_asset(
        &self,
        lesson_id: &str,
        asset_id: Option<&str>,
    ) -> Result<LessonDetail, VaultError> {
        self.with_vault(|vault| vault.set_lesson_cover_asset(lesson_id, asset_id))
    }

    pub(super) fn delete_lesson(&self, id: &str) -> Result<(), VaultError> {
        self.with_vault(|vault| vault.delete_lesson(id))
    }
}
