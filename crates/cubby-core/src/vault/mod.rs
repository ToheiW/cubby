mod asset_groups;
mod assets;
pub mod blob_store;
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
    AffectedLessonSummary, Asset, AssetFilterKind, AssetKind, AssetReplacementPreflight,
    AssetReplacementSource, AssetReplacementSourceInput, BulkUpdateAssetMetadataInput,
    CreateFileAssetFromBytesInput, CreateTextAssetInput, DuplicateAssetMatch, ImportAssetsResult,
    ImportFileAssetsInput, IncomingDuplicateCheckItem, InspectAssetReplacementInput,
    ListAssetsInput, ReplaceAssetFileInput, ReplaceAssetFileResult, ReplacementProposedFile,
    ReuseExistingAssetInput, ReuseExistingAssetResult, UpdateAssetInput,
    MAX_GENERATED_ASSET_BYTES,
};
pub use blob_store::{
    classroom_media_subspace_root, prepare_contained_destination, resolve_contained_file,
    resolve_existing_contained_file, validate_scoped_vault_path, BlobInstallError,
    BlobInstallOptions, InstalledBlob, PreparedBlobDestination, StagedBlobInstall, TempFileGuard,
    ValidatedVaultPath, VaultPathScope,
};
pub use bundle::{
    escape_html, lesson_prep_guide_filename, render_lesson_prep_guide_html,
    render_markdown_to_safe_html, render_weekly_prep_guide_html, weekly_prep_guide_filename,
    wrap_a4_document_html, BundleExportResult, BundlePdfRenderer, BundleSizeEstimate,
    LessonPrepGuideDoc, MissingAssetWarning, PrepGuideAssetGroupNote, PrepGuideAssetNote,
    PrepGuideCalendarEvent, PrepGuideDay, PrepGuideLessonCard, PrepGuidePropGroup,
    PrepGuideScheduledItem, PrepGuideSlot, PrepGuideStandaloneNote, StubBundlePdfRenderer,
    WeeklyPrepGuideDoc, A4_PRINT_CSS, LESSON_PREP_GUIDE_FILENAME_PREFIX,
    WEEKLY_PREP_GUIDE_FILENAME_PREFIX,
};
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
    encode_bootstrap_frame_header, extract_referenced_blob_shas, format_hlc_utc_date,
    install_bootstrap_snapshot, install_bootstrap_snapshot_for_device_with_trash,
    install_bootstrap_snapshot_with_trash, merge_concurrent_markdown_notes,
    merge_prep_completed_steps_json, parse_bootstrap_frame_prefix,
    validate_classroom_photo_relative_path, validate_sha256_hex, validate_vault_blob_relative_path,
    verify_ancestors_no_symlinks, ApplySyncOpsResult, BlobKind, BlobManifestEntry,
    BlobRetentionPolicy, BlobUploadResponse, BootstrapManifest, BootstrapSnapshotMetadata,
    ClassroomMediaKind, HandshakeRequest, HandshakeResponse, HlcClock, HlcError, HlcTimestamp,
    InboxManifestRefreshResult, InboxReconcileResult, LocalSyncStatus, NeededInboxBlob,
    OversizedInboxWarning, PairRequest, PairResponse, PairedDeviceInfo, QrPairingPayload,
    ReferencedBlobShas, RemoteApplyContext, SyncErrorResponse, SyncInboxManifestEntry, SyncMeta,
    SyncOpsPullResponse, SyncOpsPushRequest, SyncOpsPushResponse, SyncOutboxEntry, SyncPeer,
    SyncRowClockEntry, UniqueNameResolution, BLOB_BEARING_SHA_COLUMNS, BONJOUR_SERVICE_TYPE,
    BONJOUR_SERVICE_TYPE_LOCAL, BOOTSTRAP_STREAM_MAGIC, CLASSROOM_MEDIA_AVATARS_SUBDIR,
    CLASSROOM_MEDIA_COVERS_SUBDIR, CLASSROOM_MEDIA_ENROLMENTS_SUBDIR,
    CLASSROOM_MEDIA_PHOTOS_SUBDIR, MAX_BOOTSTRAP_HEADER_BYTES, OVERSIZED_INBOX_WARNING_BYTES,
    QR_PAIRING_SCHEMA_VERSION, SYNC_DOMAIN_TABLES, SYNC_PROTOCOL_VERSION,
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

pub(crate) fn default_trash_adapter(vault_root: &Path) -> Arc<dyn TrashAdapter> {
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

    pub(crate) fn trash(&self) -> &Arc<dyn TrashAdapter> {
        &self.trash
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
mod tests;
