use crate::db::LessonDetail;
use crate::vault::{Vault, VaultError};

impl Vault {
    pub fn create_lesson_from_assets(
        &mut self,
        asset_ids: &[String],
        theme_ids: Option<&[String]>,
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.create_lesson_from_assets(asset_ids, theme_ids)?;
        self.hydrate_lesson_assets(detail)
    }
}
