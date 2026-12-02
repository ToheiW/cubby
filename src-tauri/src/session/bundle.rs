use crate::session::VaultSession;
use crate::vault::{BundleExportResult, VaultError};

impl VaultSession {
    pub(super) fn export_bundle_zip(
        &self,
        lesson_ids: &[String],
    ) -> Result<BundleExportResult, VaultError> {
        let date_str = self
            .export_date_override
            .clone()
            .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
        self.with_vault(|vault| vault.export_bundle_to_dir(lesson_ids, &self.export_dir, &date_str))
    }
}
