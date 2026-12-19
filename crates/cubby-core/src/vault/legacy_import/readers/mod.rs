mod fieldnotes;
mod photo_coverage;
mod sqlite_util;

pub(super) use fieldnotes::LoadedFieldNotes;
pub(super) use photo_coverage::LoadedPhotoCoverage;
pub(super) use sqlite_util::{resolve_legacy_relative_file, ResolvedLegacyFile};

use crate::vault::legacy_import::LegacyImportInput;
use crate::vault::VaultError;

use fieldnotes::read_fieldnotes;
use photo_coverage::read_photo_coverage;
use sqlite_util::TempDirGuard;

pub(super) struct LoadedLegacySources {
    pub fieldnotes: Option<LoadedFieldNotes>,
    pub photo_coverage: Option<LoadedPhotoCoverage>,
}

pub(super) fn load_legacy_sources(
    input: &LegacyImportInput,
) -> Result<LoadedLegacySources, VaultError> {
    if input.fieldnotes_db_path.is_none() && input.photo_vault_dir.is_none() {
        return Err(VaultError::Validation(
            "Select at least one legacy source (FieldNotes database or Photo Coverage folder)."
                .to_string(),
        ));
    }

    let temp_guard = TempDirGuard::new()?;

    let fieldnotes = if let Some(ref db_path) = input.fieldnotes_db_path {
        Some(read_fieldnotes(db_path, temp_guard.path())?)
    } else {
        None
    };

    let photo_coverage = if let Some(ref dir_path) = input.photo_vault_dir {
        Some(read_photo_coverage(dir_path, temp_guard.path())?)
    } else {
        None
    };

    Ok(LoadedLegacySources {
        fieldnotes,
        photo_coverage,
    })
}
