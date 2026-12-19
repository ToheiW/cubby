mod asset_groups;
mod assets;
mod bundle;
mod calendar;
mod class_pulse;
mod classroom_media;
mod classroom_roster;
mod classroom_storage;
pub mod config;
mod face_cache;
mod fieldnotes;
mod inbox;
mod invariants;
mod legacy_import;
mod lesson_reflections;
mod lessons;
mod migrations;
mod photo_coverage;
mod planning_insights;
mod prep;
mod print_batch;
mod print_profiles;
pub mod print_types;
mod props;
mod search;
mod snapshot;
pub mod sync;
mod tags;
mod themes;
mod timetable;
pub mod trash;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[cfg(feature = "desktop-trash")]
use crate::vault::trash::SystemTrashAdapter;
#[cfg(not(feature = "desktop-trash"))]
use crate::vault::trash::SoftDeleteTrashAdapter;
use crate::vault::trash::{TrashAdapter, TrashError};

pub use asset_groups::{
    AssetGroup, AssetLibraryItem, CreateAssetGroupInput, UpdateAssetGroupInput,
};
pub(crate) use assets::detect_mime_and_kind;
pub use assets::{
    Asset, AssetFilterKind, AssetKind, BulkUpdateAssetMetadataInput, CreateFileAssetFromBytesInput,
    CreateTextAssetInput, ImportAssetsResult, ImportFileAssetsInput, ListAssetsInput,
    UpdateAssetInput, MAX_GENERATED_ASSET_BYTES,
};
pub use bundle::{BundleExportResult, BundleSizeEstimate, MissingAssetWarning};
pub use classroom_media::{
    ClassroomMediaDeleteSummary, ClassroomMediaTarget, ManagedClassroomMedia,
};
pub use classroom_roster::{
    Class, ClassroomWorkspace, ClassroomWorkspaceInput, CreateClassInput,
    CreateClassWithStudentsInput, CreateClassWithStudentsResult, CreateSemesterInput,
    CreateStudentInput, InitialStudentDraft, Semester, Student, StudentFaceReferenceCount,
    StudentFaceReferenceItem, StudentInspectorDetail, StudentWindowCount, UpdateClassInput,
    UpdateSemesterInput, UpdateStudentInput, DEFAULT_COVERAGE_RADAR_TARGET,
    DEFAULT_STUDENT_AVATAR_COLOR,
};
pub use classroom_storage::{
    ClassroomStorageSummary, ExportSemesterArchiveResult, MobileOffloadBlockReason,
    MobileOffloadEligibility, OffloadArchivedPhotosResult, PruneSemesterPhotosResult,
    PruneSemesterPreview, PruneSemesterScope, SemesterStorageSummary,
};
pub use face_cache::{
    ActivityFaceEvaluation, ActivityFaceJobProgress, ActivityFaceSuggestion,
    ActivityReviewQueueItem, AnalysisResetResult, CachedEnrolmentEmbedding, CachedPhotoFace,
    CachedPhotoState, ClearLocalFaceCacheResult, DetectedFaceObservation, FaceCache,
    FaceCachePurgeResult, LocalFaceJob, LocalFaceJobStatus, ModelRebuildResetResult,
    PhotoFaceState, RecordPhotoAnalysisInput, RecordPhotoAnalysisResult,
    ReferenceAdmissionResetResult, StoreEnrolmentEmbeddingInput, StoreEnrolmentEmbeddingResult,
    UpsertLocalFaceJobInput, EMBEDDING_BLOB_BYTES,
};
pub use fieldnotes::{
    resolve_unambiguous_student_mention_label, ClassCoverageRadar, ClassReportCycles,
    CollationGroup, CollationGroupType, CoverageRadarWindow, CreateCollationGroupInput,
    CreateLearningDomainInput, CreateMonthlyReportInput, CreateObservationInput,
    CreateReportSectionInput, CreateUnsortedNoteInput, LearningDomain, ListMonthlyReportsFilter,
    ListObservationsFilter, MonthlyReport, MonthlyReportDetail, MonthlyReportStatus, Observation,
    OpenClassCoverageRadar, OpenCoverageRadarInput, OpenStudentCoverageEntry,
    QuickCaptureAmbiguousItem, QuickCaptureAnalysis, QuickCaptureAnalyzeInput,
    QuickCaptureAutocompleteSuggestion, QuickCaptureDisambiguationOption, QuickCaptureInput,
    QuickCaptureOutcome, QuickCaptureUnknownDomainItem, QuickCaptureUnmatchedMentionItem,
    QuotePreviousUsage, ReportCycleEntry, ReportCycleSummary, ReportObservationItem, ReportSection,
    ReportSectionCollation, StartReportCycleInput, StartReportCycleResult, StudentCoverageEntry,
    StudentPeekDetail, StudentPeekInput, StudentPeekQuote, StudentReportWindowOverride,
    StudentSuggestedReportStart, TriageObservationDraft, UnsortedNote, UnsortedNoteSource,
    UpdateCollationGroupInput, UpdateLearningDomainInput, UpdateMonthlyReportInput,
    UpdateObservationInput, UpdateReportSectionInput, UpdateUnsortedNoteInput,
    DEFAULT_LEARNING_DOMAIN_COLOR,
};
pub use calendar::{
    CalendarEvent, CalendarRangeFilter, CalendarTodo, CreateCalendarEventInput,
    CreateCalendarTodoInput, DeleteCalendarEventInput, ListCalendarTodosFilter,
    ReorderCalendarTodosInput, SetCalendarTodoCompletedInput, UpdateCalendarEventInput,
    UpdateCalendarTodoInput, CALENDAR_EVENT_COLORS, DEFAULT_CALENDAR_EVENT_COLOR,
};
pub use inbox::{
    AddToInboxInput, FileInboxItemsInput, FileInboxItemsResult, InboxIntakeResult, InboxItem,
    VAULT_INBOX_DIRNAME,
};
pub use legacy_import::{
    detect_default_legacy_sources, detect_default_legacy_sources_in_home, DetectedLegacySources,
    GalleryOverflowTrim, LegacyImportCounts, LegacyImportEntityCount, LegacyImportInput,
    LegacyImportPreview, LegacyImportResult, LegacyImportTargetClass, LegacyImportWarning,
    LegacyImportWarningKind, StudentMappingOverride, StudentMappingTarget, StudentMatchPlanRow,
    StudentMatchResolution, LEGACY_IMPORT_UUID_NAMESPACE,
};
pub use class_pulse::{
    ClassPulse, ClassPulseEditSource, PlanningThemeRef, UpsertClassPulseInput,
    CLASS_PULSE_BODY_MAX_CHARS, CLASS_PULSE_FOCUS_NOTE_MAX_CHARS, CLASS_PULSE_STALE_AFTER_DAYS,
};
pub use lesson_reflections::{
    canonicalize_lesson_reflection_signals, format_relative_age, CreateLessonReflectionInput,
    LessonRecentReflections, LessonRecentReflectionsInput, LessonReflection,
    LessonReflectionCohortRelation, LessonReflectionSignal, LessonReflectionSummary,
    ListLessonReflectionsFilter, UpdateLessonReflectionInput, DEFAULT_RECENT_LESSON_REFLECTIONS,
};
pub use lessons::{
    CreateLessonFromAssetsInput, CreateLessonInput, LessonDetail, LessonSummary, ListLessonsInput,
    UpdateLessonInput,
};
pub use planning_insights::{
    PlanningInsights, PlanningInsightsInput, PlanningInsightsMode, PlanningObservation,
    PlanningObservationScope, PlanningReflection, DEFAULT_OBSERVATION_WINDOW_DAYS,
    DEFAULT_REFLECTION_WINDOW_DAYS, MAX_OBSERVATION_WINDOW_DAYS, MAX_PLANNING_OBSERVATIONS,
    MAX_PLANNING_REFLECTIONS, MAX_REFLECTION_WINDOW_DAYS,
};
pub use photo_coverage::{
    safe_name, ActivityCategory, ActivityCoverageSummary, ActivityRosterEntry,
    AddFaceDismissalInput, AddFaceRejectionInput, AddPhotoFaceReferenceInput, ClassroomPhoto,
    CopyPhotosIntoFolderInput, CopyPhotosIntoFolderResult, CreatePhotoActivityInput,
    DeleteClassroomPhotoResult, DeletePhotoActivityResult, DeselectPhotoForReportResult,
    ExportSemesterPhotoReportsInput, ExportSemesterPhotoReportsResult, FaceDismissal,
    FaceReference, FaceRejection, ForgetFaceDataResult, ImportClassroomPhotoBytesInput,
    ImportClassroomPhotoInput, ImportClassroomPhotosResult, ListPhotoActivitiesFilter,
    MoveClassroomPhotoResult, NormalizedFaceBox, PhotoActivitiesOverview,
    PhotoActivitiesOverviewInput, PhotoActivity, PhotoActivityDetail, PhotoActivitySummary,
    PhotoFileState, PhotoReportActivityGroup, PhotoReportExportScope, PhotoReportNotice,
    PhotoReportSelection,
    PhotoReportStatus, PhotoTag, PhotoTagSource, SelectPhotoForReportInput,
    SelectPhotoForReportOutcome, SemesterPhotoReportCategoryCounts,
    SemesterPhotoReportStudentEntry, SemesterPhotoReportsOverview,
    SemesterPhotoReportsOverviewInput, SemesterStudentCoverageEntry, SkippedClassroomPhotoImport,
    StudentPhotoReportExportSummary, StudentPhotoReportPickerDetail, StudentReportPickerActivity,
    StudentReportPickerPhoto, StudentSemesterPhotoReport, SyncTagCountsResult,
    UpdatePhotoActivityInput, UpsertPhotoTagInput, UsedReportActivitySummary,
    REPORT_MAX_PHOTOS_PER_ACTIVITY, REPORT_MIN_PHOTOS_PER_ACTIVITY,
    REPORT_REQUIRED_ACTIVITY_COUNT,
};
pub use prep::{
    is_built_in_prep_step, is_printable_asset_kind, normalize_prep_step, prep_step_label,
    resolve_week_start_iso, validate_prep_step, MarkWeekAssetsPrintedInput,
    MarkWeekAssetsPrintedResult, PrepChecklistAssetItem, PrepChecklistDaySummary,
    PrepChecklistPlacedItemSummary, PrepChecklistPlacementRef, PrepStepState,
    SetWeekAssetPrepStepInput, SetWeekAssetPrepStepsBatchInput, TimetableWeekPrepChecklist,
    ToggleWeekAssetPrepStepInput, UpdateAssetPrepConfigInput, UpdateWeekAssetPrepStepsInput,
    WeekAssetPrepStepUpdate,
    MAX_PREP_BATCH_UPDATES, MAX_PREP_STEPS_PER_ASSET, MAX_PREP_STEP_LEN, PREP_STEP_CUT,
    PREP_STEP_LAMINATE, PREP_STEP_PRINT,
};
pub use print_batch::{
    classify_vault_asset_for_print, PrepPrintState, PrintBatchSlotContext, ResolvePrintBatchInput,
    ResolvedPrintBatchItem, ResolvedVaultPrintBatch, SkippedPrintBatchItem,
    SkippedVaultAssetReason,
};
pub use print_profiles::{
    resolve_asset_effective_print_settings, CreatePrintProfileInput, PrintProfile,
    UpdateAssetPrintSettingsInput, UpdatePrintProfileInput,
};
pub use print_types::{
    ColorMode, DuplexMode, PaperSize, PaperSource, PrintSettings, PrintSettingsPatch, ScalingMode,
};
pub use props::PropItem;
pub use search::{
    CommandPaletteAssetGroupHit, CommandPaletteAssetHit, CommandPaletteCalendarEventHit,
    CommandPaletteInboxHit, CommandPaletteLessonHit, CommandPaletteObservationHit,
    CommandPaletteSearchInput, CommandPaletteSearchResult, CommandPaletteStudentHit,
    CommandPaletteTagHit, CommandPaletteThemeHit, CommandPaletteTimetableWeekHit,
    CommandPaletteTodoHit, DEFAULT_COMMAND_PALETTE_LIMIT_PER_GROUP,
    MAX_COMMAND_PALETTE_LIMIT_PER_GROUP,
};
pub use snapshot::{AssetPickerInput, AssetPickerResult, VaultSnapshot, VaultSnapshotInput};
pub use sync::{
    compute_bytes_sha256, compute_file_sha256, decode_bootstrap_manifest_json,
    encode_bootstrap_frame_header, format_hlc_utc_date, install_bootstrap_snapshot,
    install_bootstrap_snapshot_for_device_with_trash, install_bootstrap_snapshot_with_trash,
    merge_concurrent_markdown_notes,
    merge_prep_completed_steps_json, parse_bootstrap_frame_prefix,
    validate_classroom_photo_relative_path, validate_sha256_hex, validate_vault_blob_relative_path,
    verify_ancestors_no_symlinks, ApplySyncOpsResult, BlobKind, BlobManifestEntry,
    BlobRetentionPolicy, BlobUploadResponse, BootstrapManifest, BootstrapSnapshotMetadata,
    ClassroomMediaKind,
    CLASSROOM_MEDIA_AVATARS_SUBDIR, CLASSROOM_MEDIA_COVERS_SUBDIR,
    CLASSROOM_MEDIA_ENROLMENTS_SUBDIR, CLASSROOM_MEDIA_PHOTOS_SUBDIR,
    HandshakeRequest, HandshakeResponse, HlcClock, HlcError, HlcTimestamp,
    InboxManifestRefreshResult, InboxReconcileResult, LocalSyncStatus, NeededInboxBlob,
    OversizedInboxWarning, PairRequest, PairResponse, PairedDeviceInfo, QrPairingPayload,
    RemoteApplyContext, SyncErrorResponse, SyncInboxManifestEntry, SyncMeta, SyncOpsPullResponse,
    SyncOpsPushRequest, SyncOpsPushResponse, SyncOutboxEntry, SyncPeer, SyncRowClockEntry,
    UniqueNameResolution, BONJOUR_SERVICE_TYPE, BONJOUR_SERVICE_TYPE_LOCAL, BOOTSTRAP_STREAM_MAGIC,
    MAX_BOOTSTRAP_HEADER_BYTES, OVERSIZED_INBOX_WARNING_BYTES, QR_PAIRING_SCHEMA_VERSION,
    SYNC_DOMAIN_TABLES, SYNC_PROTOCOL_VERSION,
};
pub use tags::Tag;
pub use themes::{CreateThemeInput, Theme, UpdateThemeInput};
pub use timetable::{
    deterministic_timetable_week_row_id, AddTimetableSlotItemInput,
    AddTimetableUnscheduledItemInput, DeduplicatedPropEntry, HideTimetableWeekRowInput,
    LessonPrepPlacementSource, LessonPropsEntry, ListTimetableWeeksInput, ListTimetableWeeksResult,
    MoveTimetableItemInput, ReorderTimetableWeekRowsInput, RestoreTimetableWeekRowInput,
    SaveScheduleTemplateInput, ScheduleTemplate, ScheduleTemplateRow, ScheduleTemplateRowInput,
    ScheduleTemplateSlot, ScheduleTemplateSlotInput, ScheduleTimetableItemsBatchInput,
    SetTimetableDayOffInput, SetTimetableWeekNoteInput, TimetableBatchMutationResult,
    TimetableBatchOperation, TimetableDayOffSummary, TimetableItemKind, TimetableItemTarget,
    TimetableLibraryInput, TimetableLibraryResult, TimetableOverviewSummary, TimetablePlacedItem,
    TimetablePlacementDestination, TimetablePrepBundleEstimate, TimetableSlot, TimetableSlotPatch,
    TimetableSnapshot, TimetableWeek, TimetableWeekDay, TimetableWeekPrepSummary, TimetableWeekRow,
    TimetableWeekSummary, TimetableWriteWarning, TimetableWriteWarningCode,
    ToggleTimetableExtraDayInput, UpdateTimetableSlotInput, UpdateTimetableSlotsBatchInput,
    UpsertTimetableWeekRowInput, TIMETABLE_WEEK_ROW_UUID_NAMESPACE,
};
pub(crate) use timetable::{
    format_iso_date, normalize_week_start_date, validate_time_hhmm, weekday_name,
};

pub const VAULT_DB_FILENAME: &str = "vault.db";
pub const VAULT_ASSETS_DIRNAME: &str = "assets";
pub const VAULT_CLASSROOM_PHOTOS_DIRNAME: &str = "classroom_photos";
pub const VAULT_TRASH_DIRNAME: &str = trash::VAULT_TRASH_DIRNAME;
const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_millis(5000);

fn default_trash_adapter(vault_root: &Path) -> Arc<dyn TrashAdapter> {
    #[cfg(feature = "desktop-trash")]
    {
        let _ = vault_root;
        Arc::new(SystemTrashAdapter)
    }
    #[cfg(not(feature = "desktop-trash"))]
    {
        Arc::new(SoftDeleteTrashAdapter::for_vault(vault_root))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum NavSelection {
    #[default]
    All,
    Inbox,
    Timetable,
    Calendar,
    Classroom,
    Unassigned,
    #[serde(rename_all = "camelCase")]
    Theme {
        theme_id: String,
    },
}

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("Vault folder does not exist: {0}")]
    VaultNotFound(PathBuf),

    #[error("Selected folder is not an existing Vault (missing vault.db): {0}")]
    InvalidVault(PathBuf),

    #[error("A Vault already exists in this folder: {0}")]
    AlreadyExists(PathBuf),

    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Config serialization error: {0}")]
    Config(#[from] serde_json::Error),

    #[error("Trash error: {0}")]
    Trash(#[from] TrashError),

    #[error("Source file does not exist or is not a file: {0}")]
    InvalidSourceFile(PathBuf),

    #[error("Path is not a verified imported original and cannot be trashed: {0}")]
    UnverifiedTrashPath(PathBuf),

    #[error("Asset file is missing from disk: {0}")]
    AssetFileMissing(PathBuf),

    #[error("Cannot export an empty Bundle")]
    EmptyBundle,

    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("This photo is already in this Photo Activity.")]
    DuplicatePhotoInActivity {
        activity_id: String,
        existing_photo_id: String,
    },

    #[error("No active Vault is currently open.")]
    NoActiveVault,

    #[error("Application state lock poisoned")]
    LockPoisoned,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct VaultInfo {
    pub path: String,
    pub name: String,
    pub theme_count: usize,
    pub lesson_count: usize,
    pub asset_count: usize,
    pub inbox_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct VaultStats {
    theme_count: usize,
    lesson_count: usize,
    asset_count: usize,
}

fn open_connection(path: &Path) -> Result<Connection, VaultError> {
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(SQLITE_BUSY_TIMEOUT)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    migrations::run_migrations(&mut conn)?;
    Ok(conn)
}

pub struct Vault {
    root: PathBuf,
    conn: Connection,
    trash: Arc<dyn TrashAdapter>,
    verified_import_originals: Mutex<HashSet<PathBuf>>,
    face_cache: Option<Arc<Mutex<FaceCache>>>,
}

impl Vault {
    pub fn create(root: &Path) -> Result<Self, VaultError> {
        let db_path = root.join(VAULT_DB_FILENAME);
        if db_path.exists() {
            return Err(VaultError::AlreadyExists(root.to_path_buf()));
        }

        fs::create_dir_all(root)?;
        fs::create_dir_all(root.join(VAULT_ASSETS_DIRNAME))?;
        fs::create_dir_all(root.join(VAULT_INBOX_DIRNAME))?;
        fs::create_dir_all(root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME))?;

        let canonical_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let conn = open_connection(&canonical_root.join(VAULT_DB_FILENAME))?;

        let trash = default_trash_adapter(&canonical_root);
        Ok(Self {
            root: canonical_root,
            conn,
            trash,
            verified_import_originals: Mutex::new(HashSet::new()),
            face_cache: None,
        })
    }

    pub fn open(root: &Path) -> Result<Self, VaultError> {
        if !root.exists() || !root.is_dir() {
            return Err(VaultError::VaultNotFound(root.to_path_buf()));
        }

        let db_path = root.join(VAULT_DB_FILENAME);
        if !db_path.is_file() {
            return Err(VaultError::InvalidVault(root.to_path_buf()));
        }

        fs::create_dir_all(root.join(VAULT_ASSETS_DIRNAME))?;
        fs::create_dir_all(root.join(VAULT_INBOX_DIRNAME))?;
        fs::create_dir_all(root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME))?;
        let canonical_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let conn = open_connection(&canonical_root.join(VAULT_DB_FILENAME))?;

        let trash = default_trash_adapter(&canonical_root);
        let mut vault = Self {
            root: canonical_root,
            conn,
            trash,
            verified_import_originals: Mutex::new(HashSet::new()),
            face_cache: None,
        };
        vault.migrate_legacy_asset_paths()?;
        vault.backfill_missing_asset_sha256()?;
        Ok(vault)
    }

    pub fn with_trash_adapter(mut self, trash: Arc<dyn TrashAdapter>) -> Self {
        self.trash = trash;
        self
    }

    /// Attaches a device-local [`FaceCache`] (strictly outside this Vault's folder and bound to
    /// the same `vault_id`) so local **Forget face data**, `face_consent = false`, student/class
    /// deletes, photo deletes/moves, and [`Vault::apply_remote_ops`] automatically purge or
    /// reconcile cached embeddings.
    pub fn with_face_cache(
        mut self,
        face_cache: Arc<Mutex<FaceCache>>,
    ) -> Result<Self, VaultError> {
        self.set_face_cache(Some(face_cache))?;
        Ok(self)
    }

    /// Sets or clears the attached device-local [`FaceCache`], validating `vault_id` equality and
    /// outside-Vault path containment when `Some`.
    pub fn set_face_cache(
        &mut self,
        face_cache: Option<Arc<Mutex<FaceCache>>>,
    ) -> Result<(), VaultError> {
        if let Some(ref cache_arc) = face_cache {
            let expected_vault_id = self.sync_meta()?.vault_id;
            let cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            if cache.vault_id() != expected_vault_id {
                return Err(VaultError::Validation(format!(
                    "Cannot attach FaceCache for vault_id '{}' to Vault '{}'.",
                    cache.vault_id(),
                    expected_vault_id
                )));
            }
            let _ = face_cache::ensure_outside_vault(cache.db_path(), &self.root)?;
        }
        self.face_cache = face_cache;
        Ok(())
    }

    pub fn face_cache(&self) -> Option<Arc<Mutex<FaceCache>>> {
        self.face_cache.clone()
    }

    pub fn asset_dir(&self, asset_id: &str) -> PathBuf {
        self.root.join(VAULT_ASSETS_DIRNAME).join(asset_id)
    }

    pub fn classroom_photos_dir(&self) -> PathBuf {
        self.root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn data_version(&self) -> Result<i64, VaultError> {
        let version: i64 = self
            .conn
            .query_row("PRAGMA data_version", [], |row| row.get(0))?;
        Ok(version)
    }

    #[cfg(test)]
    fn conn(&self) -> &Connection {
        &self.conn
    }

    #[cfg(test)]
    fn migration_version(&self) -> Result<i64, VaultError> {
        let version = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        Ok(version)
    }

    #[cfg(test)]
    fn journal_mode(&self) -> Result<String, VaultError> {
        let mode: String = self
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        Ok(mode)
    }

    #[cfg(test)]
    fn foreign_keys_enabled(&self) -> Result<bool, VaultError> {
        let enabled: i64 = self
            .conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
        Ok(enabled != 0)
    }

    fn stats(&self) -> Result<VaultStats, VaultError> {
        let theme_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM themes", [], |row| row.get(0))?;
        let lesson_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM lessons", [], |row| row.get(0))?;
        let standalone_asset_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM assets WHERE group_id IS NULL",
            [],
            |row| row.get(0),
        )?;
        let asset_group_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM asset_groups", [], |row| row.get(0))?;
        let asset_count = standalone_asset_count + asset_group_count;

        Ok(VaultStats {
            theme_count: theme_count as usize,
            lesson_count: lesson_count as usize,
            asset_count: asset_count as usize,
        })
    }

    pub(in crate::vault) fn info_with_inbox_count(
        &self,
        inbox_count: usize,
    ) -> Result<VaultInfo, VaultError> {
        let stats = self.stats()?;
        let name = self
            .root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Vault")
            .to_string();

        Ok(VaultInfo {
            path: self.root.to_string_lossy().into_owned(),
            name,
            theme_count: stats.theme_count,
            lesson_count: stats.lesson_count,
            asset_count: stats.asset_count,
            inbox_count,
        })
    }

    pub fn info(&self) -> Result<VaultInfo, VaultError> {
        let inbox_count = self.scan_inbox()?.len();
        self.info_with_inbox_count(inbox_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::config::VaultConfigStore;
    use tempfile::TempDir;

    #[test]
    fn creates_empty_self_contained_vault_in_selected_folder() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MyTeachingVault");

        let vault = Vault::create(&vault_root).expect("create vault");

        assert!(vault_root.join(VAULT_DB_FILENAME).exists());
        assert!(vault_root.join(VAULT_ASSETS_DIRNAME).is_dir());
        assert_eq!(
            vault.journal_mode().expect("journal mode").to_lowercase(),
            "wal"
        );
        assert!(vault.foreign_keys_enabled().expect("foreign keys"));
        assert!(vault.migration_version().expect("migration version") >= 2);

        let info = vault.info().expect("vault info");
        assert_eq!(info.name, "MyTeachingVault");
        assert_eq!(info.theme_count, 0);
        assert_eq!(info.lesson_count, 0);
        assert_eq!(info.asset_count, 0);
    }

    #[test]
    fn rejects_creating_a_vault_where_one_already_exists() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ExistingVault");
        Vault::create(&vault_root).expect("first create");

        let err = Vault::create(&vault_root).err().expect("expected error");
        assert!(matches!(err, VaultError::AlreadyExists(_)));
    }

    #[test]
    fn reopens_existing_vault_and_preserves_persisted_metadata() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PersistedVault");

        let v1 = {
            let vault = Vault::create(&vault_root).expect("create vault");
            vault
                .conn()
                .execute(
                    "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                     VALUES ('t1', 'Weather & Seasons', 'sun', 'amber', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    [],
                )
                .expect("insert theme");
            vault.migration_version().expect("version")
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        assert_eq!(reopened.migration_version().expect("version"), v1);
        assert!(reopened.foreign_keys_enabled().expect("foreign keys"));
        let info = reopened.info().expect("vault info");
        assert_eq!(info.name, "PersistedVault");
        assert_eq!(info.theme_count, 1);
        assert_eq!(info.lesson_count, 0);
    }

    #[test]
    fn opening_non_vault_or_missing_folder_returns_typed_error() {
        let dir = TempDir::new().expect("temp dir");
        let empty_dir = dir.path().join("NotAVault");
        std::fs::create_dir_all(&empty_dir).expect("create dir");

        let invalid = Vault::open(&empty_dir).err().expect("expected invalid");
        assert!(matches!(invalid, VaultError::InvalidVault(_)));

        let missing_path = dir.path().join("MissingVault");
        let missing = Vault::open(&missing_path)
            .err()
            .expect("expected missing");
        assert!(matches!(missing, VaultError::VaultNotFound(_)));
        assert_eq!(
            missing.to_string(),
            format!("Vault folder does not exist: {}", missing_path.display())
        );
    }

    #[test]
    fn flattened_vault_error_messages_omit_database_error_prefix() {
        let validation = VaultError::Validation("Theme name cannot be empty.".to_string());
        assert_eq!(
            validation.to_string(),
            "Validation error: Theme name cannot be empty."
        );
        assert!(!validation.to_string().contains("Database error"));

        let not_found = VaultError::NotFound("Lesson not found: l1".to_string());
        assert_eq!(not_found.to_string(), "Not found: Lesson not found: l1");
        assert!(!not_found.to_string().contains("Database error"));

        let sqlite = VaultError::Sqlite(rusqlite::Error::InvalidQuery);
        assert!(sqlite.to_string().starts_with("SQLite error: "));
        assert!(!sqlite.to_string().contains("Database error"));
    }

    #[test]
    fn enforces_foreign_keys_and_stateless_props_schema() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("SchemaVault")).expect("create vault");

        // Foreign key enforcement: inserting a prop for a nonexistent lesson must fail
        let fk_err = vault.conn().execute(
            "INSERT INTO props (id, lesson_id, label, sort_order, created_at)
             VALUES ('p1', 'nonexistent-lesson', 'Tambourine', 0, '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(fk_err.is_err(), "expected FK constraint violation");

        // Props table must not have an is_checked column
        let mut stmt = vault
            .conn()
            .prepare("PRAGMA table_info(props)")
            .expect("pragma table_info");
        let columns: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("query columns")
            .collect::<Result<_, _>>()
            .expect("collect columns");
        assert!(!columns.iter().any(|c| c == "is_checked"));
    }

    #[test]
    fn migrates_v1_vault_to_v2_reusable_assets_preserving_covers_links_and_themes() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LegacyV1Vault");
        std::fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME)).expect("create vault dir");
        let db_path = vault_root.join(VAULT_DB_FILENAME);

        // Build a genuine v1 database using only 0001_initial.sql
        {
            let conn = Connection::open(&db_path).expect("open raw v1");
            conn.pragma_update(None, "foreign_keys", "ON")
                .expect("fk on");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("create schema_migrations");
            conn.execute_batch(include_str!("migrations/0001_initial.sql"))
                .expect("apply v1 sql");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("record v1");

            conn.execute(
                "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('t1', 'Christmas', 'sparkles', 'rose', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                        ('t2', 'Music', 'music', 'violet', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert themes");

            conn.execute(
                "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
                 VALUES ('l1', 'Jingle Bells', 'Sing loud', NULL, '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z')",
                [],
            )
            .expect("insert lesson");

            conn.execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES ('l1', 't1'), ('l1', 't2')",
                [],
            )
            .expect("link lesson themes");

            conn.execute(
                "INSERT INTO assets (id, lesson_id, filename, relative_path, mime_type, kind, size_bytes, created_at)
                 VALUES ('a1', 'l1', 'bells.pdf', 'assets/l1/bells.pdf', 'application/pdf', 'pdf', 1024, '2026-01-02T01:00:00Z'),
                        ('a2', 'l1', 'cover.png', 'assets/l1/cover.png', 'image/png', 'image', 2048, '2026-01-02T02:00:00Z')",
                [],
            )
            .expect("insert v1 assets");

            conn.execute(
                "UPDATE lessons SET cover_asset_id = 'a2' WHERE id = 'l1'",
                [],
            )
            .expect("set explicit cover");
        }

        // Opening via Vault::open must run v2 (and subsequent) migrations cleanly with FK intact
        let vault = Vault::open(&vault_root).expect("open and migrate to v2");
        assert!(vault.migration_version().expect("version") >= 2);
        assert!(vault
            .foreign_keys_enabled()
            .expect("fk enabled after migration"));

        let detail = vault.get_lesson("l1").expect("get migrated lesson");
        assert_eq!(detail.summary.cover_asset_id.as_deref(), Some("a2"));
        assert_eq!(detail.assets.len(), 2);
        assert_eq!(detail.assets[0].id, "a1");
        assert_eq!(detail.assets[1].id, "a2");

        // Verify v2 columns and backfilled asset_themes / lesson_assets
        let (title, notes): (String, String) = vault
            .conn()
            .query_row(
                "SELECT title, notes_markdown FROM assets WHERE id = 'a1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("query migrated asset v2 cols");
        assert_eq!(title, "bells.pdf");
        assert_eq!(notes, "");

        let asset_theme_count: i64 = vault
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM asset_themes WHERE asset_id = 'a1'",
                [],
                |row| row.get(0),
            )
            .expect("count backfilled asset_themes");
        assert_eq!(asset_theme_count, 2);
    }

    #[test]
    fn migrates_v2_vault_to_v3_asset_groups_with_fk_integrity_and_unchanged_asset_paths() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LegacyV2Vault");
        std::fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME).join("a1"))
            .expect("create asset dir");
        let asset_file = vault_root.join(VAULT_ASSETS_DIRNAME).join("a1").join("snowman.pdf");
        std::fs::write(&asset_file, b"%PDF-1.4 snowman").expect("write asset file");
        let db_path = vault_root.join(VAULT_DB_FILENAME);

        // Build a genuine v2 database using 0001_initial.sql + 0002_reusable_assets.sql
        {
            let conn = Connection::open(&db_path).expect("open raw v2");
            conn.pragma_update(None, "foreign_keys", "OFF")
                .expect("fk off");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("create schema_migrations");
            conn.execute_batch(include_str!("migrations/0001_initial.sql"))
                .expect("apply v1 sql");
            conn.execute_batch(include_str!("migrations/0002_reusable_assets.sql"))
                .expect("apply v2 sql");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, '2026-01-01T00:00:00Z'), (2, '2026-01-02T00:00:00Z')",
                [],
            )
            .expect("record v1 and v2");
            conn.pragma_update(None, "foreign_keys", "ON")
                .expect("fk on");

            conn.execute(
                "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('t1', 'Winter', 'snowflake', 'sky', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert theme");
            conn.execute(
                "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
                 VALUES ('a1', 'Snowman Template', 'Cut on dashed lines', 'snowman.pdf', 'assets/a1/snowman.pdf', 'application/pdf', 'pdf', 16, '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z')",
                [],
            )
            .expect("insert v2 asset");
            conn.execute(
                "INSERT INTO asset_themes (asset_id, theme_id) VALUES ('a1', 't1')",
                [],
            )
            .expect("link asset theme");
        }

        let vault = Vault::open(&vault_root).expect("open and migrate v2 -> v3+");
        assert!(vault.migration_version().expect("version") >= 3);
        assert!(vault.foreign_keys_enabled().expect("fk enabled"));

        // Existing Asset & disk file are preserved at unchanged ADR-0003 path
        let asset = vault.get_asset("a1").expect("get migrated asset");
        assert_eq!(asset.title, "Snowman Template");
        assert_eq!(asset.relative_path.as_deref(), Some("assets/a1/snowman.pdf"));
        assert!(!asset.is_missing);
        assert!(asset_file.is_file());
        assert_eq!(asset.theme_ids, vec!["t1".to_string()]);

        // New v3 columns exist on assets with expected defaults
        let (group_id, group_sort_order): (Option<String>, i64) = vault
            .conn()
            .query_row(
                "SELECT group_id, group_sort_order FROM assets WHERE id = 'a1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("query v3 asset columns");
        assert_eq!(group_id, None);
        assert_eq!(group_sort_order, 0);

        // Foreign keys on new v3 tables are enforced
        let bad_group_theme = vault.conn().execute(
            "INSERT INTO asset_group_themes (group_id, theme_id) VALUES ('nonexistent-group', 't1')",
            [],
        );
        assert!(bad_group_theme.is_err(), "expected FK violation on asset_group_themes");
    }

    #[test]
    fn enforces_v2_asset_file_vs_text_check_constraints() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("CheckVault")).expect("create vault");

        // Text asset with NULL filename & relative_path succeeds
        vault
            .conn()
            .execute(
                "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
                 VALUES ('txt1', 'Freeze Dance', 'Stop when music stops', NULL, NULL, 'text/markdown', 'text', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert valid text asset");

        // Text asset with non-null filename must fail CHECK
        let bad_text = vault.conn().execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES ('txt2', 'Bad Text', '', 'bad.txt', NULL, 'text/markdown', 'text', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(bad_text.is_err(), "text asset with filename must fail CHECK");

        // File asset with NULL relative_path must fail CHECK
        let bad_file = vault.conn().execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES ('pdf1', 'Bad PDF', '', 'sheet.pdf', NULL, 'application/pdf', 'pdf', 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(
            bad_file.is_err(),
            "file asset without relative_path must fail CHECK"
        );

        // Office asset with non-null filename & relative_path succeeds
        vault
            .conn()
            .execute(
                "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
                 VALUES ('off1', 'Slides', '', 'slides.pptx', 'assets/off1/slides.pptx', 'application/vnd.openxmlformats-officedocument.presentationml.presentation', 'office', 250, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert valid office asset");

        // Office asset with NULL filename or relative_path must fail CHECK
        let bad_office_filename = vault.conn().execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES ('off2', 'Bad Office', '', NULL, 'assets/off2/slides.pptx', 'application/vnd.openxmlformats-officedocument.presentationml.presentation', 'office', 250, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(
            bad_office_filename.is_err(),
            "office asset without filename must fail CHECK"
        );

        let bad_office_path = vault.conn().execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES ('off3', 'Bad Office Path', '', 'slides.pptx', NULL, 'application/vnd.openxmlformats-officedocument.presentationml.presentation', 'office', 250, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(
            bad_office_path.is_err(),
            "office asset without relative_path must fail CHECK"
        );
    }

    #[test]
    fn migrates_v3_vault_to_v4_backfilling_only_six_office_formats_idempotently() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LegacyV3Vault");
        std::fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME)).expect("assets dir");

        // Create files on disk for present assets (leave a_missing_doc absent from disk)
        let present_files = [
            ("a_docx", "worksheet.docx", b"docx-v3".as_slice()),
            ("a_doc_upper", "LEGACY.DOC", b"doc-v3".as_slice()),
            ("a_pptx", "Slides.Pptx", b"pptx-v3".as_slice()),
            ("a_ppt", "deck.ppt", b"ppt-v3".as_slice()),
            ("a_xlsx", "tracker.xlsx", b"xlsx-v3".as_slice()),
            ("a_xls_mime", "gradebook_no_ext", b"xls-v3".as_slice()),
            ("a_rtf", "handout.rtf", b"rtf-v3".as_slice()),
            ("a_csv", "roster.csv", b"csv-v3".as_slice()),
            ("a_txt", "readme.txt", b"txt-v3".as_slice()),
            ("a_md", "guide.md", b"md-v3".as_slice()),
            ("a_zip", "pack.zip", b"zip-v3".as_slice()),
            ("a_pages", "lesson.pages", b"pages-v3".as_slice()),
            ("a_key", "talk.key", b"key-v3".as_slice()),
            ("a_numbers", "scores.numbers", b"numbers-v3".as_slice()),
            ("a_odt", "doc.odt", b"odt-v3".as_slice()),
            ("a_odp", "deck.odp", b"odp-v3".as_slice()),
            ("a_ods", "sheet.ods", b"ods-v3".as_slice()),
            ("a_pdf", "craft.pdf", b"%PDF-1.4".as_slice()),
            ("a_png", "photo.png", b"png-v3".as_slice()),
        ];
        for (id, filename, bytes) in present_files {
            let asset_dir = vault_root.join(VAULT_ASSETS_DIRNAME).join(id);
            std::fs::create_dir_all(&asset_dir).expect("create asset dir");
            std::fs::write(asset_dir.join(filename), bytes).expect("write asset file");
        }

        let db_path = vault_root.join(VAULT_DB_FILENAME);
        {
            let conn = Connection::open(&db_path).expect("open raw v3");
            conn.pragma_update(None, "foreign_keys", "OFF").expect("fk off");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("create schema_migrations");
            conn.execute_batch(include_str!("migrations/0001_initial.sql")).expect("v1");
            conn.execute_batch(include_str!("migrations/0002_reusable_assets.sql")).expect("v2");
            conn.execute_batch(include_str!("migrations/0003_asset_groups.sql")).expect("v3");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at)
                 VALUES (1, '2026-01-01T00:00:00Z'), (2, '2026-01-02T00:00:00Z'), (3, '2026-01-03T00:00:00Z')",
                [],
            )
            .expect("record v1..v3");
            conn.pragma_update(None, "foreign_keys", "ON").expect("fk on");

            conn.execute(
                "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('t1', 'Autumn', 'leaf', 'amber', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("theme");
            conn.execute(
                "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
                 VALUES ('l1', 'Fall Review', '', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("lesson");
            conn.execute(
                "INSERT INTO asset_groups (id, title, notes_markdown, cover_asset_id, created_at, updated_at)
                 VALUES ('g1', 'Office Pack', '', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("group");

            let rows: &[(&str, &str, Option<&str>, Option<&str>, &str, &str, Option<&str>, i64)] = &[
                ("a_docx", "Worksheet", Some("worksheet.docx"), Some("assets/a_docx/worksheet.docx"), "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "other", Some("g1"), 0),
                ("a_doc_upper", "Legacy Doc", Some("LEGACY.DOC"), Some("assets/a_doc_upper/LEGACY.DOC"), "application/octet-stream", "other", None, 0),
                ("a_pptx", "Mixed Slide Deck", Some("Slides.Pptx"), Some("assets/a_pptx/Slides.Pptx"), "application/vnd.openxmlformats-officedocument.presentationml.presentation", "other", None, 0),
                ("a_ppt", "Old Deck", Some("deck.ppt"), Some("assets/a_ppt/deck.ppt"), "application/vnd.ms-powerpoint", "other", None, 0),
                ("a_xlsx", "Tracker", Some("tracker.xlsx"), Some("assets/a_xlsx/tracker.xlsx"), "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "other", None, 0),
                ("a_xls_mime", "Gradebook", Some("gradebook_no_ext"), Some("assets/a_xls_mime/gradebook_no_ext"), "application/vnd.ms-excel", "other", None, 0),
                ("a_missing_doc", "Missing Word", Some("gone.docx"), Some("assets/a_missing_doc/gone.docx"), "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "other", None, 0),
                ("a_rtf", "Handout RTF", Some("handout.rtf"), Some("assets/a_rtf/handout.rtf"), "application/rtf", "other", None, 0),
                ("a_csv", "Roster CSV", Some("roster.csv"), Some("assets/a_csv/roster.csv"), "text/csv", "other", None, 0),
                ("a_txt", "Readme TXT", Some("readme.txt"), Some("assets/a_txt/readme.txt"), "text/plain", "other", None, 0),
                ("a_md", "Guide MD", Some("guide.md"), Some("assets/a_md/guide.md"), "text/markdown", "other", None, 0),
                ("a_zip", "Pack ZIP", Some("pack.zip"), Some("assets/a_zip/pack.zip"), "application/zip", "other", None, 0),
                ("a_pages", "Pages File", Some("lesson.pages"), Some("assets/a_pages/lesson.pages"), "application/octet-stream", "other", None, 0),
                ("a_key", "Keynote File", Some("talk.key"), Some("assets/a_key/talk.key"), "application/octet-stream", "other", None, 0),
                ("a_numbers", "Numbers File", Some("scores.numbers"), Some("assets/a_numbers/scores.numbers"), "application/octet-stream", "other", None, 0),
                ("a_odt", "ODT File", Some("doc.odt"), Some("assets/a_odt/doc.odt"), "application/octet-stream", "other", None, 0),
                ("a_odp", "ODP File", Some("deck.odp"), Some("assets/a_odp/deck.odp"), "application/octet-stream", "other", None, 0),
                ("a_ods", "ODS File", Some("sheet.ods"), Some("assets/a_ods/sheet.ods"), "application/octet-stream", "other", None, 0),
                ("a_pdf", "Craft PDF", Some("craft.pdf"), Some("assets/a_pdf/craft.pdf"), "application/pdf", "pdf", None, 0),
                ("a_png", "Photo PNG", Some("photo.png"), Some("assets/a_png/photo.png"), "image/png", "image", None, 0),
                ("a_text", "Warmup Note", None, None, "text/markdown", "text", None, 0),
            ];

            for (id, title, filename, rel_path, mime, kind, group_id, group_sort) in rows {
                conn.execute(
                    "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at, group_id, group_sort_order)
                     VALUES (?1, ?2, '', ?3, ?4, ?5, ?6, 10, '2026-01-03T10:00:00Z', '2026-01-03T11:00:00Z', ?7, ?8)",
                    rusqlite::params![id, title, filename, rel_path, mime, kind, group_id, group_sort],
                )
                .expect("insert v3 asset");
            }

            conn.execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at) VALUES ('l1', 'a_pptx', 0, '2026-01-03T10:00:00Z')",
                [],
            )
            .expect("link lesson asset");
            conn.execute(
                "INSERT INTO asset_themes (asset_id, theme_id) VALUES ('a_pptx', 't1')",
                [],
            )
            .expect("link asset theme");
        }

        let vault = Vault::open(&vault_root).expect("open and migrate v3 -> v4+");
        assert!(vault.migration_version().expect("version") >= 4);
        assert!(vault.foreign_keys_enabled().expect("fk enabled"));

        // All six Office formats (including uppercase/mixed-case, MIME-only, and missing on disk) migrated to office
        for id in ["a_docx", "a_doc_upper", "a_pptx", "a_ppt", "a_xlsx", "a_xls_mime", "a_missing_doc"] {
            let asset = vault.get_asset(id).expect("get migrated office asset");
            assert_eq!(asset.kind, AssetKind::Office, "expected {id} to migrate to office");
            assert_eq!(asset.created_at, "2026-01-03T10:00:00Z");
            assert_eq!(asset.updated_at, "2026-01-03T11:00:00Z");
        }
        assert!(vault.get_asset("a_missing_doc").expect("missing").is_missing);
        assert_eq!(
            vault.get_asset("a_docx").expect("grouped").group_id.as_deref(),
            Some("g1")
        );
        assert_eq!(
            vault.get_asset("a_pptx").expect("linked").lesson_ids,
            vec!["l1".to_string()]
        );
        assert_eq!(
            vault.get_asset("a_pptx").expect("themed").theme_ids,
            vec!["t1".to_string()]
        );

        // Non-Office files remain untouched
        for id in [
            "a_rtf", "a_csv", "a_txt", "a_md", "a_zip", "a_pages", "a_key", "a_numbers",
            "a_odt", "a_odp", "a_ods",
        ] {
            let asset = vault.get_asset(id).expect("get other asset");
            assert_eq!(asset.kind, AssetKind::Other, "expected {id} to stay other");
            assert_eq!(asset.updated_at, "2026-01-03T11:00:00Z");
        }
        assert_eq!(vault.get_asset("a_pdf").expect("pdf").kind, AssetKind::Pdf);
        assert_eq!(vault.get_asset("a_png").expect("png").kind, AssetKind::Image);
        assert_eq!(vault.get_asset("a_text").expect("text").kind, AssetKind::Text);

        // Disk files untouched
        assert_eq!(
            std::fs::read(vault_root.join("assets/a_docx/worksheet.docx")).expect("read docx"),
            b"docx-v3"
        );

        // Reopening is idempotent and indexes exist
        drop(vault);
        let reopened = Vault::open(&vault_root).expect("reopen v4+ vault");
        assert!(reopened.migration_version().expect("version") >= 4);
        assert_eq!(reopened.get_asset("a_docx").expect("docx").kind, AssetKind::Office);
        let index_names: Vec<String> = {
            let mut stmt = reopened
                .conn()
                .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'assets'")
                .expect("prepare index query");
            stmt.query_map([], |row| row.get(0))
                .expect("query indexes")
                .collect::<Result<Vec<_>, _>>()
                .expect("collect indexes")
        };
        assert!(index_names.contains(&"idx_assets_kind".to_string()));
        assert!(index_names.contains(&"idx_assets_group_id".to_string()));
    }

    #[test]
    fn migrates_v4_vault_to_v5_adding_timetable_tables_without_data_loss() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LegacyV4Vault");
        std::fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME).join("a1"))
            .expect("create asset dir");
        std::fs::create_dir_all(vault_root.join(VAULT_INBOX_DIRNAME)).expect("create inbox dir");
        std::fs::write(vault_root.join("assets/a1/song.mp3"), b"mp3-bytes").expect("write mp3");
        std::fs::write(vault_root.join("inbox/draft.pdf"), b"%PDF-1.4").expect("write inbox file");

        let db_path = vault_root.join(VAULT_DB_FILENAME);
        {
            let conn = Connection::open(&db_path).expect("open raw v4");
            conn.pragma_update(None, "foreign_keys", "OFF").expect("fk off");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("create schema_migrations");
            conn.execute_batch(include_str!("migrations/0001_initial.sql")).expect("v1");
            conn.execute_batch(include_str!("migrations/0002_reusable_assets.sql")).expect("v2");
            conn.execute_batch(include_str!("migrations/0003_asset_groups.sql")).expect("v3");
            conn.execute_batch(include_str!("migrations/0004_office_asset_kind.sql")).expect("v4");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at)
                 VALUES (1, '2026-01-01T00:00:00Z'),
                        (2, '2026-01-02T00:00:00Z'),
                        (3, '2026-01-03T00:00:00Z'),
                        (4, '2026-01-04T00:00:00Z')",
                [],
            )
            .expect("record v1..v4");
            conn.pragma_update(None, "foreign_keys", "ON").expect("fk on");

            conn.execute(
                "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('t1', 'Music', 'music', 'violet', 0, '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z')",
                [],
            )
            .expect("insert theme");
            conn.execute(
                "INSERT INTO tags (id, name, created_at) VALUES ('tag1', 'Songs', '2026-01-04T00:00:00Z')",
                [],
            )
            .expect("insert tag");
            conn.execute(
                "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
                 VALUES ('l1', 'Morning Circle', 'Sing together', NULL, '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z')",
                [],
            )
            .expect("insert lesson");
            conn.execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES ('l1', 't1')",
                [],
            )
            .expect("insert lesson theme");
            conn.execute(
                "INSERT INTO lesson_tags (lesson_id, tag_id) VALUES ('l1', 'tag1')",
                [],
            )
            .expect("insert lesson tag");
            conn.execute(
                "INSERT INTO props (id, lesson_id, label, sort_order, created_at)
                 VALUES ('p1', 'l1', 'Tambourine', 0, '2026-01-04T00:00:00Z')",
                [],
            )
            .expect("insert prop");
            conn.execute(
                "INSERT INTO asset_groups (id, title, notes_markdown, cover_asset_id, created_at, updated_at)
                 VALUES ('g1', 'Song Pack', '', NULL, '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z')",
                [],
            )
            .expect("insert group");
            conn.execute(
                "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at, group_id, group_sort_order)
                 VALUES ('a1', 'Hello Song', '', 'song.mp3', 'assets/a1/song.mp3', 'audio/mpeg', 'audio', 9, '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z', 'g1', 0)",
                [],
            )
            .expect("insert asset");
        }

        let vault = Vault::open(&vault_root).expect("open and migrate v4 -> v5");
        assert!(vault.migration_version().expect("version") >= 5);
        assert!(vault.foreign_keys_enabled().expect("fk enabled"));

        // All pre-existing entities and Inbox remain completely intact
        let info = vault.info().expect("vault info");
        assert_eq!(info.theme_count, 1);
        assert_eq!(info.lesson_count, 1);
        assert_eq!(info.asset_count, 1); // 1 group containing 1 asset
        assert_eq!(info.inbox_count, 1);

        let lesson = vault.get_lesson("l1").expect("preserved lesson");
        assert_eq!(lesson.summary.title, "Morning Circle");
        assert_eq!(lesson.props.len(), 1);
        assert_eq!(lesson.props[0].label, "Tambourine");
        assert_eq!(lesson.summary.tags.len(), 1);
        let group = vault.get_asset_group("g1").expect("preserved group");
        assert_eq!(group.title, "Song Pack");
        assert_eq!(group.assets.len(), 1);
        assert_eq!(group.assets[0].id, "a1");

        // All v5 Timetable tables exist and enforce foreign keys / check constraints
        let table_names: Vec<String> = {
            let mut stmt = vault
                .conn()
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
                .expect("query tables");
            stmt.query_map([], |row| row.get(0))
                .expect("map tables")
                .collect::<Result<Vec<_>, _>>()
                .expect("collect tables")
        };
        for expected in [
            "schedule_template_config",
            "schedule_template_rows",
            "schedule_template_slots",
            "timetable_weeks",
            "timetable_week_days",
            "timetable_week_rows",
            "timetable_week_slots",
            "timetable_slot_items",
            "timetable_unscheduled_items",
        ] {
            assert!(
                table_names.iter().any(|t| t == expected),
                "missing v5 table: {expected}"
            );
        }

        // Polymorphic CHECK constraint rejects invalid item_kind/FK combinations
        let bad_slot_fk = vault.conn().execute(
            "INSERT INTO timetable_week_slots (week_row_id, weekday) VALUES ('nonexistent-row', 1)",
            [],
        );
        assert!(bad_slot_fk.is_err(), "expected FK enforcement on timetable_week_slots");
    }

    #[test]
    fn nav_selection_round_trips_camel_case_json_and_rejects_unknown_kind() {
        let all: NavSelection = serde_json::from_str(r#"{"kind":"all"}"#).expect("deserialize all");
        assert_eq!(all, NavSelection::All);
        assert_eq!(
            serde_json::to_value(&all).expect("serialize all"),
            serde_json::json!({ "kind": "all" })
        );

        let unassigned: NavSelection =
            serde_json::from_str(r#"{"kind":"unassigned"}"#).expect("deserialize unassigned");
        assert_eq!(unassigned, NavSelection::Unassigned);
        assert_eq!(
            serde_json::to_value(&unassigned).expect("serialize unassigned"),
            serde_json::json!({ "kind": "unassigned" })
        );

        let timetable: NavSelection =
            serde_json::from_str(r#"{"kind":"timetable"}"#).expect("deserialize timetable");
        assert_eq!(timetable, NavSelection::Timetable);
        assert_eq!(
            serde_json::to_value(&timetable).expect("serialize timetable"),
            serde_json::json!({ "kind": "timetable" })
        );

        let theme: NavSelection =
            serde_json::from_str(r#"{"kind":"theme","themeId":"theme-1"}"#)
                .expect("deserialize theme");
        assert_eq!(
            theme,
            NavSelection::Theme {
                theme_id: "theme-1".to_string(),
            }
        );
        assert_eq!(
            serde_json::to_value(&theme).expect("serialize theme"),
            serde_json::json!({ "kind": "theme", "themeId": "theme-1" })
        );

        let bad_kind = serde_json::from_str::<NavSelection>(r#"{"kind":"archived"}"#);
        assert!(bad_kind.is_err(), "unknown NavSelection kind must fail");

        let snake_field =
            serde_json::from_str::<NavSelection>(r#"{"kind":"theme","theme_id":"theme-1"}"#);
        assert!(
            snake_field.is_err(),
            "NavSelection must require camelCase themeId on wire"
        );
    }

    #[test]
    fn structured_vault_input_structs_deserialize_camel_case_with_defaults() {
        let create_theme_min: CreateThemeInput =
            serde_json::from_str(r#"{"name":"Music"}"#).expect("minimal CreateThemeInput");
        assert_eq!(
            create_theme_min,
            CreateThemeInput {
                name: "Music".to_string(),
                icon: String::new(),
                color: String::new(),
            }
        );

        let update_theme_min: UpdateThemeInput =
            serde_json::from_str(r#"{"id":"t1","name":"Music"}"#)
                .expect("minimal UpdateThemeInput");
        assert_eq!(
            update_theme_min,
            UpdateThemeInput {
                id: "t1".to_string(),
                name: "Music".to_string(),
                icon: None,
                color: None,
            }
        );

        let update_theme: UpdateThemeInput = serde_json::from_str(
            r#"{"id":"t1","name":"Music","icon":"music","color":"violet"}"#,
        )
        .expect("UpdateThemeInput");
        assert_eq!(
            update_theme,
            UpdateThemeInput {
                id: "t1".to_string(),
                name: "Music".to_string(),
                icon: Some("music".to_string()),
                color: Some("violet".to_string()),
            }
        );

        let list_lessons_min: ListLessonsInput =
            serde_json::from_str(r#"{"filter":{"kind":"unassigned"}}"#)
                .expect("minimal ListLessonsInput");
        assert_eq!(
            list_lessons_min,
            ListLessonsInput {
                filter: NavSelection::Unassigned,
                tag_id: None,
                search_query: None,
            }
        );
        let list_lessons_full: ListLessonsInput = serde_json::from_str(
            r#"{"filter":{"kind":"theme","themeId":"t1"},"tagId":"tag-1","searchQuery":"rain"}"#,
        )
        .expect("full ListLessonsInput");
        assert_eq!(
            list_lessons_full,
            ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: "t1".to_string(),
                },
                tag_id: Some("tag-1".to_string()),
                search_query: Some("rain".to_string()),
            }
        );

        let create_lesson_min: CreateLessonInput =
            serde_json::from_str(r#"{"title":"Rainstorm"}"#).expect("minimal CreateLessonInput");
        assert_eq!(
            create_lesson_min,
            CreateLessonInput {
                title: "Rainstorm".to_string(),
                theme_ids: vec![],
            }
        );
        let create_lesson_full: CreateLessonInput =
            serde_json::from_str(r#"{"title":"Rainstorm","themeIds":["t1","t2"]}"#)
                .expect("full CreateLessonInput");
        assert_eq!(create_lesson_full.theme_ids, vec!["t1", "t2"]);

        let from_assets_inherit: CreateLessonFromAssetsInput =
            serde_json::from_str(r#"{"assetIds":["a1","a2"]}"#)
                .expect("inherit CreateLessonFromAssetsInput");
        assert_eq!(
            from_assets_inherit,
            CreateLessonFromAssetsInput {
                asset_ids: vec!["a1".to_string(), "a2".to_string()],
                asset_group_ids: vec![],
                theme_ids: None,
            }
        );
        let from_assets_explicit_empty: CreateLessonFromAssetsInput =
            serde_json::from_str(r#"{"assetIds":["a1"],"themeIds":[]}"#)
                .expect("explicit empty themeIds");
        assert_eq!(from_assets_explicit_empty.theme_ids, Some(vec![]));

        let update_lesson_min: UpdateLessonInput =
            serde_json::from_str(r#"{"id":"l1"}"#).expect("minimal UpdateLessonInput");
        assert_eq!(
            update_lesson_min,
            UpdateLessonInput {
                id: "l1".to_string(),
                title: None,
                aims_markdown: None,
            }
        );
        let update_lesson_aims: UpdateLessonInput =
            serde_json::from_str(r#"{"id":"l1","aimsMarkdown":"Sing together"}"#)
                .expect("partial UpdateLessonInput");
        assert_eq!(update_lesson_aims.title, None);
        assert_eq!(
            update_lesson_aims.aims_markdown.as_deref(),
            Some("Sing together")
        );

        let list_assets_min: ListAssetsInput =
            serde_json::from_str(r#"{"filter":{"kind":"all"}}"#).expect("minimal ListAssetsInput");
        assert_eq!(
            list_assets_min,
            ListAssetsInput {
                filter: NavSelection::All,
                tag_ids: vec![],
                kind: None,
                unused_only: false,
                search_query: None,
            }
        );
        let list_assets_full: ListAssetsInput = serde_json::from_str(
            r#"{"filter":{"kind":"theme","themeId":"t1"},"tagIds":["g1"],"kind":"pdf","unusedOnly":true,"searchQuery":"star"}"#,
        )
        .expect("full ListAssetsInput");
        assert_eq!(
            list_assets_full,
            ListAssetsInput {
                filter: NavSelection::Theme {
                    theme_id: "t1".to_string(),
                },
                tag_ids: vec!["g1".to_string()],
                kind: Some(AssetFilterKind::Pdf),
                unused_only: true,
                search_query: Some("star".to_string()),
            }
        );

        let create_text_min: CreateTextAssetInput =
            serde_json::from_str(r#"{"title":"Freeze Dance"}"#)
                .expect("minimal CreateTextAssetInput");
        assert_eq!(
            create_text_min,
            CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: String::new(),
                theme_ids: None,
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            }
        );
        let create_text_full: CreateTextAssetInput = serde_json::from_str(
            r#"{"title":"Freeze Dance","notesMarkdown":"Pause!","themeIds":["t1"],"tagNames":["Game"],"lessonId":"l1"}"#,
        )
        .expect("full CreateTextAssetInput");
        assert_eq!(create_text_full.notes_markdown, "Pause!");
        assert_eq!(create_text_full.theme_ids, Some(vec!["t1".to_string()]));
        assert_eq!(create_text_full.tag_names, vec!["Game"]);
        assert_eq!(create_text_full.lesson_id.as_deref(), Some("l1"));

        let update_asset_min: UpdateAssetInput =
            serde_json::from_str(r#"{"id":"a1"}"#).expect("minimal UpdateAssetInput");
        assert_eq!(
            update_asset_min,
            UpdateAssetInput {
                id: "a1".to_string(),
                title: None,
                notes_markdown: None,
            }
        );
        let update_asset_notes: UpdateAssetInput =
            serde_json::from_str(r#"{"id":"a1","notesMarkdown":"Updated"}"#)
                .expect("partial UpdateAssetInput");
        assert_eq!(update_asset_notes.title, None);
        assert_eq!(update_asset_notes.notes_markdown.as_deref(), Some("Updated"));

        let bulk_min: BulkUpdateAssetMetadataInput =
            serde_json::from_str(r#"{"assetIds":["a1"]}"#)
                .expect("minimal BulkUpdateAssetMetadataInput");
        assert_eq!(
            bulk_min,
            BulkUpdateAssetMetadataInput {
                asset_ids: vec!["a1".to_string()],
                asset_group_ids: vec![],
                tag_names: vec![],
                theme_ids: vec![],
            }
        );
        let bulk_full: BulkUpdateAssetMetadataInput = serde_json::from_str(
            r#"{"assetIds":["a1","a2"],"assetGroupIds":["g1"],"tagNames":["Craft"],"themeIds":["t1"]}"#,
        )
        .expect("full BulkUpdateAssetMetadataInput");
        assert_eq!(bulk_full.asset_ids, vec!["a1", "a2"]);
        assert_eq!(bulk_full.asset_group_ids, vec!["g1"]);
        assert_eq!(bulk_full.tag_names, vec!["Craft"]);
        assert_eq!(bulk_full.theme_ids, vec!["t1"]);
    }

    #[test]
    fn config_store_persists_and_reloads_last_vault_path() {
        let dir = TempDir::new().expect("temp dir");
        let store = VaultConfigStore::new(dir.path().to_path_buf());

        assert_eq!(store.load_last_vault_path().expect("load empty"), None);

        let target = PathBuf::from("/Users/teacher/SpringVault");
        store.save_last_vault_path(&target).expect("save");

        assert_eq!(
            store.load_last_vault_path().expect("load saved"),
            Some(target)
        );
    }

    #[test]
    fn rejects_unknown_theme_ids_with_not_found_across_all_theme_writes() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("ThemeCheckVault")).expect("create vault");
        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: String::new(),
                color: String::new(),
            })
            .expect("create theme");
        let missing = "nonexistent-theme".to_string();

        // create_lesson
        let err = vault
            .create_lesson(CreateLessonInput {
                title: "Snow".to_string(),
                theme_ids: vec![theme.id.clone(), missing.clone()],
            })
            .expect_err("create_lesson should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");

        // Valid baseline entities
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Snow".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create valid lesson");
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Song".to_string(),
                notes_markdown: String::new(),
                theme_ids: Some(vec![theme.id.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create valid asset");
        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Craft Pack".to_string()),
                asset_ids: vec![],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
            })
            .expect("create valid group");

        // set_lesson_themes
        let err = vault
            .set_lesson_themes(&lesson.summary.id, &[theme.id.clone(), missing.clone()])
            .expect_err("set_lesson_themes should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");
        assert_eq!(
            vault.get_lesson(&lesson.summary.id).unwrap().summary.theme_ids,
            vec![theme.id.clone()]
        );

        // create_lesson_from_assets
        let err = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![asset.id.clone()],
                asset_group_ids: vec![],
                theme_ids: Some(vec![theme.id.clone(), missing.clone()]),
            })
            .expect_err("create_lesson_from_assets should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");

        // create_text_asset
        let err = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Bad".to_string(),
                notes_markdown: String::new(),
                theme_ids: Some(vec![missing.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect_err("create_text_asset should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");

        // import_file_assets
        let src_file = dir.path().join("flake.pdf");
        fs::write(&src_file, b"%PDF-1.4 flake").expect("write source file");
        let err = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![src_file.to_string_lossy().into_owned()],
                theme_ids: vec![missing.clone()],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect_err("import_file_assets should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");

        // set_asset_themes
        let err = vault
            .set_asset_themes(&asset.id, &[theme.id.clone(), missing.clone()])
            .expect_err("set_asset_themes should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");
        assert_eq!(
            vault.get_asset(&asset.id).unwrap().theme_ids,
            vec![theme.id.clone()]
        );

        // create_asset_group
        let err = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Bad Group".to_string()),
                asset_ids: vec![],
                theme_ids: vec![missing.clone()],
                tag_names: vec![],
            })
            .expect_err("create_asset_group should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");

        // set_asset_group_themes
        let err = vault
            .set_asset_group_themes(&group.id, &[theme.id.clone(), missing.clone()])
            .expect_err("set_asset_group_themes should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");
        assert_eq!(
            vault.get_asset_group(&group.id).unwrap().theme_ids,
            vec![theme.id.clone()]
        );

        // bulk_update_asset_metadata
        let err = vault
            .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![asset.id.clone()],
                asset_group_ids: vec![group.id.clone()],
                tag_names: vec![],
                theme_ids: vec![theme.id.clone(), missing],
            })
            .expect_err("bulk_update_asset_metadata should reject unknown theme");
        assert!(matches!(err, VaultError::NotFound(_)), "got: {err:?}");
    }

    #[test]
    fn updating_grouped_asset_touches_parent_group_without_cascading_to_linked_lessons() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("TouchBoundaryVault")).expect("create vault");
        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Seasons".to_string(),
                icon: String::new(),
                color: String::new(),
            })
            .expect("create theme");
        let member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Leaf Notes".to_string(),
                notes_markdown: "Collect leaves".to_string(),
                theme_ids: Some(vec![theme.id.clone()]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create member");
        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Autumn Pack".to_string()),
                asset_ids: vec![member.id.clone()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
            })
            .expect("create group");
        let lesson = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![],
                asset_group_ids: vec![group.id.clone()],
                theme_ids: Some(vec![theme.id.clone()]),
            })
            .expect("create lesson from group");

        let before_group_updated = vault.get_asset_group(&group.id).unwrap().updated_at;
        let before_lesson_updated = vault.get_lesson(&lesson.summary.id).unwrap().summary.updated_at;

        std::thread::sleep(std::time::Duration::from_millis(5));
        let updated_member = vault
            .update_asset(UpdateAssetInput {
                id: member.id.clone(),
                title: Some("Autumn Leaf Notes".to_string()),
                notes_markdown: None,
            })
            .expect("update grouped asset");

        let after_group_updated = vault.get_asset_group(&group.id).unwrap().updated_at;
        let after_lesson_updated = vault.get_lesson(&lesson.summary.id).unwrap().summary.updated_at;

        assert_ne!(updated_member.updated_at, member.updated_at);
        assert_ne!(
            after_group_updated, before_group_updated,
            "editing a grouped Asset should touch its parent Asset Group"
        );
        assert_eq!(
            after_lesson_updated, before_lesson_updated,
            "editing a grouped Asset should not cascade updated_at to linked Lessons"
        );

        std::thread::sleep(std::time::Duration::from_millis(5));
        vault.delete_theme(&theme.id).expect("delete theme");
        assert_eq!(
            vault.get_asset_group(&group.id).unwrap().updated_at,
            after_group_updated,
            "deleting a Theme should not scramble Asset Group updated_at"
        );
        assert_eq!(
            vault.get_lesson(&lesson.summary.id).unwrap().summary.updated_at,
            after_lesson_updated,
            "deleting a Theme should not scramble Lesson updated_at"
        );
    }

    #[test]
    fn lesson_cover_rejects_missing_file_on_explicit_set_and_clears_when_removed_from_group() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("CoverRulesVault")).expect("create vault");

        let img1_src = dir.path().join("cover1.png");
        let img2_src = dir.path().join("cover2.png");
        fs::write(&img1_src, b"\x89PNG\r\n\x1a\ncover1").expect("write img1");
        fs::write(&img2_src, b"\x89PNG\r\n\x1a\ncover2").expect("write img2");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    img1_src.to_string_lossy().into_owned(),
                    img2_src.to_string_lossy().into_owned(),
                ],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import images");
        let img1 = &imported.assets[0];
        let img2 = &imported.assets[1];

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Craft Photos".to_string()),
                asset_ids: vec![img1.id.clone(), img2.id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create group");

        let lesson = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![],
                asset_group_ids: vec![group.id.clone()],
                theme_ids: None,
            })
            .expect("create lesson from group");

        // Explicitly select img2 as the Lesson cover
        let lesson = vault
            .set_lesson_cover_asset(&lesson.summary.id, Some(&img2.id))
            .expect("set lesson cover to img2");
        assert_eq!(lesson.summary.cover_asset_id.as_deref(), Some(img2.id.as_str()));

        // Removing img2 from the group must clear lessons.cover_asset_id (not directly linked)
        vault
            .remove_asset_from_group(&group.id, &img2.id)
            .expect("remove img2 from group");
        let refreshed = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(
            refreshed.summary.cover_asset_id, None,
            "removing group member used as Lesson cover must clear lessons.cover_asset_id"
        );
        assert_eq!(
            refreshed.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(img1.id.as_str()),
            "fallback cover should resolve to remaining group member img1"
        );

        // Delete img1 from disk so it becomes is_missing == true
        let img1_disk = vault.root().join(img1.relative_path.as_ref().unwrap());
        fs::remove_file(&img1_disk).expect("delete img1 on disk");

        // Fallback cover still surfaces the missing visual Asset
        let with_missing_fallback = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(
            with_missing_fallback
                .summary
                .cover_asset
                .as_ref()
                .map(|a| (a.id.as_str(), a.is_missing)),
            Some((img1.id.as_str(), true))
        );

        // Explicit set_lesson_cover_asset must reject missing files (matching set_asset_group_cover)
        let err = vault
            .set_lesson_cover_asset(&lesson.summary.id, Some(&img1.id))
            .expect_err("explicitly setting a missing file as Lesson cover must fail");
        assert!(matches!(err, VaultError::Validation(_)), "got: {err:?}");
    }

    #[test]
    fn read_hydration_and_snapshots_are_strictly_read_only_when_disk_size_changes() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("ReadPurityVault")).expect("create vault");

        let src = dir.path().join("sheet.pdf");
        fs::write(&src, b"12345").expect("write 5 bytes");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![src.to_string_lossy().into_owned()],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import pdf");
        let asset = &imported.assets[0];
        assert_eq!(asset.size_bytes, 5);

        // Grow file on disk externally to 16 bytes
        let disk_path = vault.root().join(asset.relative_path.as_ref().unwrap());
        fs::write(&disk_path, b"0123456789abcdef").expect("grow to 16 bytes");

        // Hydrating via get_asset and get_vault_snapshot must return live 16 bytes
        // without mutating assets.size_bytes in SQLite.
        let hydrated = vault.get_asset(&asset.id).expect("get_asset");
        assert_eq!(hydrated.size_bytes, 16);
        assert!(!hydrated.is_missing);

        let snap = vault
            .get_vault_snapshot(VaultSnapshotInput::default())
            .expect("get_vault_snapshot");
        assert_eq!(snap.assets[0].size_bytes, 16);

        let stored_size: i64 = vault
            .conn()
            .query_row(
                "SELECT size_bytes FROM assets WHERE id = ?1",
                rusqlite::params![asset.id],
                |row| row.get(0),
            )
            .expect("stored size_bytes");
        assert_eq!(
            stored_size, 5,
            "read hydration must not perform silent UPDATE assets SET size_bytes writes"
        );
    }

    #[test]
    fn concurrent_writes_from_two_vault_handles_succeed_under_busy_timeout() {
        use std::sync::{Arc, Barrier};
        use std::thread;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ConcurrentVault");
        let vault_a = Vault::create(&vault_root).expect("create vault A");
        let vault_b = Vault::open(&vault_root).expect("open vault B");

        let busy_timeout: i64 = vault_a
            .conn()
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .expect("query busy_timeout");
        assert!(
            busy_timeout >= 5000,
            "expected PRAGMA busy_timeout >= 5000ms, got {busy_timeout}"
        );

        let barrier = Arc::new(Barrier::new(2));
        let barrier_a = Arc::clone(&barrier);
        let barrier_b = Arc::clone(&barrier);

        let handle_a = thread::spawn(move || {
            barrier_a.wait();
            for i in 0..25 {
                vault_a
                    .create_theme(CreateThemeInput {
                        name: format!("Theme A-{i:02}"),
                        icon: "sun".to_string(),
                        color: "amber".to_string(),
                    })
                    .unwrap_or_else(|err| panic!("vault_a write {i} failed: {err}"));
            }
        });

        let handle_b = thread::spawn(move || {
            barrier_b.wait();
            for i in 0..25 {
                vault_b
                    .create_theme(CreateThemeInput {
                        name: format!("Theme B-{i:02}"),
                        icon: "cloud".to_string(),
                        color: "sky".to_string(),
                    })
                    .unwrap_or_else(|err| panic!("vault_b write {i} failed: {err}"));
            }
        });

        handle_a.join().expect("thread A panicked");
        handle_b.join().expect("thread B panicked");

        let verifier = Vault::open(&vault_root).expect("reopen vault");
        let themes = verifier.list_themes().expect("list themes");
        assert_eq!(themes.len(), 50);
    }

    #[test]
    fn concurrent_transactional_writes_from_two_vault_handles_succeed_under_wal() {
        use std::sync::{Arc, Barrier};
        use std::thread;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ConcurrentTxVault");
        let mut vault_a = Vault::create(&vault_root).expect("create vault A");
        let theme = vault_a
            .create_theme(CreateThemeInput {
                name: "Shared Theme".to_string(),
                icon: "sun".to_string(),
                color: "amber".to_string(),
            })
            .expect("create theme");
        let seed_asset = vault_a
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "seed.txt".to_string(),
                bytes: b"seed".to_vec(),
                title: Some("Seed".to_string()),
                notes_markdown: String::new(),
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["Tag-0".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create seed asset");
        let tag_id = seed_asset.tags[0].id.clone();

        let mut vault_b = Vault::open(&vault_root).expect("open vault B");

        let barrier = Arc::new(Barrier::new(2));
        let barrier_a = Arc::clone(&barrier);
        let barrier_b = Arc::clone(&barrier);
        let theme_id_b = theme.id.clone();

        let handle_a = thread::spawn(move || {
            barrier_a.wait();
            for i in 1..=25 {
                vault_a
                    .rename_tag(&tag_id, &format!("Tag-{i}"))
                    .unwrap_or_else(|err| panic!("vault_a rename_tag {i} failed: {err}"));
            }
        });

        let handle_b = thread::spawn(move || {
            barrier_b.wait();
            for i in 0..25 {
                vault_b
                    .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                        filename: format!("gen-{i:02}.txt"),
                        bytes: format!("content-{i}").into_bytes(),
                        title: Some(format!("Generated {i:02}")),
                        notes_markdown: String::new(),
                        theme_ids: vec![theme_id_b.clone()],
                        tag_names: vec![format!("WriterB-{i:02}")],
                        lesson_id: None,
                        group_id: None,
                    })
                    .unwrap_or_else(|err| {
                        panic!("vault_b create_file_asset_from_bytes {i} failed: {err}")
                    });
            }
        });

        handle_a.join().expect("thread A panicked");
        handle_b.join().expect("thread B panicked");

        let verifier = Vault::open(&vault_root).expect("reopen vault");
        let assets = verifier
            .list_assets(ListAssetsInput::default())
            .expect("list assets");
        assert_eq!(assets.len(), 26);
        let tags = verifier.list_tags().expect("list tags");
        assert!(
            tags.iter().any(|t| t.name == "Tag-25"),
            "expected final renamed tag Tag-25, got: {tags:?}"
        );
    }

    #[test]
    fn data_version_advances_only_on_external_connection_commits() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("DataVersionVault");
        let vault_a = Vault::create(&vault_root).expect("create vault A");
        let vault_b = Vault::open(&vault_root).expect("open vault B");

        let v0 = vault_a.data_version().expect("initial data_version");

        // Same-connection write must NOT advance data_version
        vault_a
            .create_theme(CreateThemeInput {
                name: "Self Write".to_string(),
                icon: "sun".to_string(),
                color: "amber".to_string(),
            })
            .expect("self write");
        assert_eq!(
            vault_a.data_version().expect("after self write"),
            v0,
            "same-connection write must not advance PRAGMA data_version"
        );

        // External-connection commit MUST advance data_version
        vault_b
            .create_theme(CreateThemeInput {
                name: "External Write".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("external write");
        let v1 = vault_a.data_version().expect("after external write");
        assert!(
            v1 > v0,
            "external commit must advance PRAGMA data_version (v0={v0}, v1={v1})"
        );

        // Subsequent same-connection write still does NOT advance data_version
        vault_a
            .create_theme(CreateThemeInput {
                name: "Second Self Write".to_string(),
                icon: "star".to_string(),
                color: "teal".to_string(),
            })
            .expect("second self write");
        assert_eq!(
            vault_a.data_version().expect("after second self write"),
            v1
        );
    }
}
