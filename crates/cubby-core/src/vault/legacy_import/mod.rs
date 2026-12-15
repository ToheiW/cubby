//! One-time legacy migration engine for standalone **FieldNotes** (`fieldnotes.db`)
//! and standalone **Photo Coverage** (`PhotoVault/`) into Cubby's Unified Classroom Hub.
//!
//! Guarantees:
//! - **WAL-safe strictly read-only access:** copies `.db`, `-wal`, and `-shm` into a
//!   private temporary directory cleaned up on drop; never opens, locks, writes to, or
//!   checkpoints live legacy databases.
//! - **Deterministic UUIDv5 idempotency:** derives deterministic IDs from canonical
//!   legacy fingerprints + record IDs so re-runs skip already-imported entities without
//!   overwriting post-import Cubby edits.
//! - **Biometric separation (`ADR-0019`):** never reads or persists raw ONNX `faces.embedding`
//!   vectors into `vault.db`; enforces `GALLERY_CAP = 20` (enrolments first, then newest photo
//!   refs) behind an explicit `preserve_face_consent` toggle.
//! - **Atomic commit & rollback:** wraps all SQLite inserts in one transaction (allowing
//!   normal HLC sync triggers to fire) and unlinks all newly copied files + empty folders
//!   on any SQL or I/O failure.

mod executor;
mod planner;
mod readers;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::{Vault, VaultError};

/// Fixed UUIDv5 namespace for deterministic legacy FieldNotes / Photo Coverage import IDs.
pub const LEGACY_IMPORT_UUID_NAMESPACE: Uuid =
    Uuid::from_u128(0x9d7a_4b12_6e3f_4a89_9c15_2f8e_1034_a6c1);

/// How the legacy importer chooses or creates the target Cubby **Class**.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LegacyImportTargetClass {
    /// Import all FieldNotes classes (attaching Photo Coverage to FieldNotes' active class).
    #[default]
    CreateFromFieldNotes,
    /// Create a new Cubby Class (attaching FieldNotes' active class and/or Photo Coverage to it).
    #[serde(rename_all = "camelCase")]
    CreateNew {
        name: String,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        academic_year: Option<String>,
    },
    /// Merge into an existing Cubby Class.
    #[serde(rename_all = "camelCase")]
    ExistingClass { class_id: String },
}

/// Explicit target action for a manual **Student Match Review** override.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum StudentMappingTarget {
    /// Create a brand-new Cubby Student even if an existing student matched by name.
    CreateNew,
    /// Merge into a specific existing Cubby Student inside the target Class.
    #[serde(rename_all = "camelCase")]
    ExistingStudent { student_id: String },
}

/// Manual student pairing or remapping override supplied from **Student Match Review**.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentMappingOverride {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub fieldnotes_student_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub photo_coverage_student_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub target: Option<StudentMappingTarget>,
}

/// Input accepted by both [`Vault::preview_legacy_import`] and [`Vault::execute_legacy_import`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub fieldnotes_db_path: Option<PathBuf>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub photo_vault_dir: Option<PathBuf>,
    #[serde(default)]
    pub target_class: LegacyImportTargetClass,
    #[serde(default)]
    pub student_mappings: Vec<StudentMappingOverride>,
    /// Whether to preserve legacy `face_consent`, enrolment portraits, Reference Gallery pointers,
    /// rejections, and dismissals (`ADR-0019`). When `None`, defaults to `true` whenever Photo
    /// Coverage has at least one opted-in student (`face_consent = 1`), else `false`.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub preserve_face_consent: Option<bool>,
    /// Whether to import images found in `<photo_vault_dir>/inbox/` as **Unassigned** photos.
    #[serde(default)]
    pub import_photovault_inbox: bool,
}

/// New vs already-imported (skipped) counts for a single entity type.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportEntityCount {
    pub new_count: usize,
    pub already_imported_skipped: usize,
}

impl LegacyImportEntityCount {
    pub fn total(&self) -> usize {
        self.new_count + self.already_imported_skipped
    }
}

/// Complete entity-by-entity breakdown of new vs skipped records.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportCounts {
    pub classes: LegacyImportEntityCount,
    pub students: LegacyImportEntityCount,
    pub learning_domains: LegacyImportEntityCount,
    pub observations: LegacyImportEntityCount,
    pub unsorted_notes: LegacyImportEntityCount,
    pub monthly_reports: LegacyImportEntityCount,
    pub synthesized_monthly_reports: LegacyImportEntityCount,
    pub collation_groups: LegacyImportEntityCount,
    pub collation_overrides: LegacyImportEntityCount,
    pub semesters: LegacyImportEntityCount,
    pub photo_activities: LegacyImportEntityCount,
    pub activity_rosters: LegacyImportEntityCount,
    pub classroom_photos: LegacyImportEntityCount,
    pub unassigned_inbox_photos: LegacyImportEntityCount,
    pub student_avatars: LegacyImportEntityCount,
    pub activity_covers: LegacyImportEntityCount,
    pub photo_tags: LegacyImportEntityCount,
    pub photo_report_selections: LegacyImportEntityCount,
    pub photo_report_done: LegacyImportEntityCount,
    pub photo_report_notices: LegacyImportEntityCount,
    pub face_references: LegacyImportEntityCount,
    pub face_enrolments: LegacyImportEntityCount,
    pub face_rejections: LegacyImportEntityCount,
    pub face_dismissals: LegacyImportEntityCount,
}

/// Resolution status for a single row in the **Student Match Review** table.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum StudentMatchResolution {
    CreateNew,
    MatchExisting,
    AlreadyImported,
}

/// One unified row in the dry-run **Student Match Review** plan.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentMatchPlanRow {
    pub fieldnotes_student_id: Option<String>,
    pub fieldnotes_full_name: Option<String>,
    pub fieldnotes_short_name: Option<String>,
    pub fieldnotes_pronouns: Option<String>,
    pub photo_coverage_student_id: Option<String>,
    pub photo_coverage_name: Option<String>,
    pub photo_coverage_has_avatar: bool,
    pub photo_coverage_face_consent: bool,
    pub resolved_student_id: String,
    pub resolved_full_name: String,
    pub resolved_short_name: String,
    pub resolved_aliases: Vec<String>,
    pub resolved_pronouns: Option<String>,
    pub resolved_avatar_color: String,
    pub resolved_active: bool,
    pub resolved_face_consent: bool,
    pub resolution: StudentMatchResolution,
    pub matched_existing_name: Option<String>,
    pub auto_matched: bool,
    pub collision_warning: Option<String>,
}

/// Categories of non-fatal warnings surfaced during dry-run preview and execution.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum LegacyImportWarningKind {
    MissingSourceFile,
    UnsafeSourcePath,
    UnknownActivityCategory,
    NameCollision,
    GalleryCapTrimmed,
    InvalidMonthFormat,
    SkippedDependentRecord,
    SkippedInboxEntry,
}

/// A structured non-fatal warning from preview or execution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportWarning {
    pub kind: LegacyImportWarningKind,
    pub message: String,
}

/// Reports how many legacy face references were trimmed to enforce `GALLERY_CAP = 20`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct GalleryOverflowTrim {
    pub student_id: String,
    pub student_name: String,
    pub legacy_reference_count: usize,
    pub kept_reference_count: usize,
    pub trimmed_count: usize,
}

/// Dry-run preview returned by [`Vault::preview_legacy_import`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportPreview {
    pub fieldnotes_fingerprint: Option<String>,
    pub photo_coverage_fingerprint: Option<String>,
    pub target_class_id: String,
    pub target_class_name: String,
    pub target_class_is_new: bool,
    pub student_matches: Vec<StudentMatchPlanRow>,
    pub counts: LegacyImportCounts,
    pub estimated_copied_media_bytes: u64,
    pub legacy_face_consent_student_count: usize,
    pub effective_preserve_face_consent: bool,
    pub default_preserve_face_consent: bool,
    pub gallery_overflow_trims: Vec<GalleryOverflowTrim>,
    pub photovault_inbox_image_count: usize,
    pub photovault_inbox_bytes: u64,
    pub warnings: Vec<LegacyImportWarning>,
}

/// Final summary returned by [`Vault::execute_legacy_import`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportResult {
    pub target_class_id: String,
    pub target_class_name: String,
    pub fieldnotes_fingerprint: Option<String>,
    pub photo_coverage_fingerprint: Option<String>,
    pub effective_preserve_face_consent: bool,
    pub counts: LegacyImportCounts,
    pub copied_media_files: usize,
    pub copied_media_bytes: u64,
    pub gallery_overflow_trims: Vec<GalleryOverflowTrim>,
    pub warnings: Vec<LegacyImportWarning>,
}

/// Default macOS standalone legacy source paths detected in the user's home directory.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DetectedLegacySources {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub fieldnotes_db_path: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub photo_vault_dir: Option<String>,
}

/// Detects standalone **FieldNotes** (`~/Library/Application Support/FieldNotes/fieldnotes.db`)
/// and standalone **Photo Coverage** (`~/Documents/PhotoVault`) under `home_dir`.
pub fn detect_default_legacy_sources_in_home(home_dir: &Path) -> DetectedLegacySources {
    let fieldnotes_candidate = home_dir
        .join("Library")
        .join("Application Support")
        .join("FieldNotes")
        .join("fieldnotes.db");
    let fieldnotes_db_path = if fieldnotes_candidate.is_file() {
        Some(fieldnotes_candidate.to_string_lossy().into_owned())
    } else {
        None
    };

    let photo_vault_candidate = home_dir.join("Documents").join("PhotoVault");
    let photo_vault_dir =
        if photo_vault_candidate.is_dir() && photo_vault_candidate.join("vault.db").is_file() {
            Some(photo_vault_candidate.to_string_lossy().into_owned())
        } else {
            None
        };

    DetectedLegacySources {
        fieldnotes_db_path,
        photo_vault_dir,
    }
}

/// Detects standalone legacy sources under the current user's `$HOME` directory.
pub fn detect_default_legacy_sources() -> DetectedLegacySources {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    match home {
        Some(home_dir) => detect_default_legacy_sources_in_home(&home_dir),
        None => DetectedLegacySources::default(),
    }
}

/// Derives a deterministic UUIDv5 ID for a legacy record.
pub(crate) fn deterministic_legacy_id(
    app: &str,
    fingerprint: &str,
    table: &str,
    legacy_id: &str,
) -> String {
    Uuid::new_v5(
        &LEGACY_IMPORT_UUID_NAMESPACE,
        format!("{app}:{fingerprint}:{table}:{legacy_id}").as_bytes(),
    )
    .to_string()
}

impl Vault {
    /// Performs a strictly read-only, WAL-safe dry-run preview of importing standalone
    /// **FieldNotes** (`fieldnotes.db`), standalone **Photo Coverage** (`PhotoVault/`),
    /// or both together into this **Vault**.
    pub fn preview_legacy_import(
        &self,
        input: LegacyImportInput,
    ) -> Result<LegacyImportPreview, VaultError> {
        let loaded = readers::load_legacy_sources(&input)?;
        let plan = planner::build_import_plan(self, &input, &loaded)?;
        Ok(plan.to_preview())
    }

    /// Atomically executes the legacy migration into this **Vault** using deterministic
    /// UUIDv5 IDs, SHA-256 media verification, strict biometric separation (`ADR-0019`),
    /// and automatic rollback + copied-file cleanup on any SQL or I/O error.
    pub fn execute_legacy_import(
        &mut self,
        input: LegacyImportInput,
    ) -> Result<LegacyImportResult, VaultError> {
        let loaded = readers::load_legacy_sources(&input)?;
        let plan = planner::build_import_plan(self, &input, &loaded)?;
        executor::execute_import_plan(self, &plan)
    }

    #[cfg(test)]
    pub(crate) fn execute_legacy_import_with_fault(
        &mut self,
        input: LegacyImportInput,
        fault_injection: &str,
    ) -> Result<LegacyImportResult, VaultError> {
        let loaded = readers::load_legacy_sources(&input)?;
        let plan = planner::build_import_plan(self, &input, &loaded)?;
        executor::execute_import_plan_with_fault(self, &plan, Some(fault_injection))
    }
}
