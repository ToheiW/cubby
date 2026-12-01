use crate::db::{CreateLessonFromAssetsInput, LessonDetail};
use crate::vault::{Vault, VaultError};

impl Vault {
    pub fn create_lesson_from_assets(
        &mut self,
        input: CreateLessonFromAssetsInput,
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.create_lesson_from_assets(input)?;
        self.hydrate_lesson_assets(detail)
    }
}
