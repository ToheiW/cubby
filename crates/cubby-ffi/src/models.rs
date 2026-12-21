//! UniFFI value-type DTOs (`Record` and `Enum`) for the mobile companion (`ADR-0005`, `ADR-0016`).

use cubby_core::sync_client::{PeerSyncPhase, PeerSyncProgress, PeerSyncSummary};
use cubby_core::vault::{
    AffectedLessonSummary, AssetKind, AssetReplacementSource, DuplicateAssetMatch,
    OversizedInboxWarning, ReplacementProposedFile, TimetableItemKind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileAssetKind {
    Image,
    Pdf,
    Office,
    Audio,
    Text,
    Other,
}

impl From<AssetKind> for MobileAssetKind {
    fn from(kind: AssetKind) -> Self {
        match kind {
            AssetKind::Image => Self::Image,
            AssetKind::Pdf => Self::Pdf,
            AssetKind::Office => Self::Office,
            AssetKind::Audio => Self::Audio,
            AssetKind::Text => Self::Text,
            AssetKind::Other => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileTimetableItemKind {
    Lesson,
    Asset,
    AssetGroup,
}

impl From<TimetableItemKind> for MobileTimetableItemKind {
    fn from(kind: TimetableItemKind) -> Self {
        match kind {
            TimetableItemKind::Lesson => Self::Lesson,
            TimetableItemKind::Asset => Self::Asset,
            TimetableItemKind::AssetGroup => Self::AssetGroup,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileTheme {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub sort_order: i64,
    pub lesson_count: u32,
    pub asset_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileTag {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePropItem {
    pub id: String,
    pub lesson_id: String,
    pub label: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAssetSummary {
    pub id: String,
    pub group_id: Option<String>,
    pub title: String,
    pub notes_markdown: String,
    pub filename: Option<String>,
    pub relative_path: Option<String>,
    /// Absolute on-device file path when the Asset is file-backed and present on disk.
    pub local_file_path: Option<String>,
    pub mime_type: String,
    pub kind: MobileAssetKind,
    pub size_bytes: i64,
    pub is_missing: bool,
    pub theme_ids: Vec<String>,
    pub tags: Vec<MobileTag>,
    pub lesson_ids: Vec<String>,
    pub prep_steps: Vec<String>,
    pub prep_no_prep_needed: bool,
    pub already_made: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAssetGroupSummary {
    pub id: String,
    pub title: String,
    pub notes_markdown: String,
    pub cover_asset_id: Option<String>,
    pub cover_local_file_path: Option<String>,
    pub assets: Vec<MobileAssetSummary>,
    pub theme_ids: Vec<String>,
    pub tags: Vec<MobileTag>,
    pub lesson_ids: Vec<String>,
    pub has_missing_files: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileLessonSummary {
    pub id: String,
    pub title: String,
    pub aims_markdown: String,
    pub cover_asset_id: Option<String>,
    pub cover_local_file_path: Option<String>,
    pub theme_ids: Vec<String>,
    pub tags: Vec<MobileTag>,
    /// Total **Lesson Reflections** recorded for this Lesson (cheap badge; `ADR-0021`).
    #[uniffi(default = 0)]
    pub reflection_count: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileCalendarEvent {
    pub id: String,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub color: String,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileCalendarTodo {
    pub id: String,
    pub title: String,
    pub notes: Option<String>,
    pub due_date: Option<String>,
    pub event_id: Option<String>,
    pub event_title: Option<String>,
    pub completed_at: Option<String>,
    pub is_completed: bool,
    pub is_overdue: bool,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileInboxItem {
    pub relative_path: String,
    pub local_file_path: String,
    pub filename: String,
    pub subfolder: Option<String>,
    pub title_suggestion: String,
    pub mime_type: String,
    pub kind: MobileAssetKind,
    pub size_bytes: i64,
    pub modified_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileOversizedInboxWarning {
    pub relative_path: String,
    pub size_bytes: u64,
    pub threshold_bytes: u64,
}

// ---------------------------------------------------------------------------
// Coarse Read Models (ADR-0005 / ADR-0016)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileDayReadiness {
    pub weekday: u8,
    pub day_name: String,
    pub date: String,
    pub is_today: bool,
    pub is_day_off: bool,
    pub day_off_reason: Option<String>,
    pub total_assets: u32,
    pub ready_assets: u32,
    pub remaining_print_count: u32,
    pub remaining_other_prep_count: u32,
    pub remaining_total_count: u32,
    pub is_ready: bool,
    pub slot_item_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileMorningProp {
    pub label: String,
    pub lesson_ids: Vec<String>,
    pub lesson_titles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileTimetablePlacedItem {
    pub id: String,
    pub sort_order: i64,
    pub item_kind: MobileTimetableItemKind,
    pub target_id: String,
    pub title: String,
    pub prop_labels: Vec<String>,
    pub asset_kind: Option<MobileAssetKind>,
    pub local_file_path: Option<String>,
    pub is_missing: bool,
    pub is_ready: bool,
    pub remaining_prep_count: u32,
    pub lesson: Option<MobileLessonSummary>,
    pub asset: Option<MobileAssetSummary>,
    pub asset_group: Option<MobileAssetGroupSummary>,
    /// Linked audio Assets when `item_kind == Lesson` (for 1-tap classroom playback).
    pub lesson_audio_assets: Vec<MobileAssetSummary>,
    /// Linked non-text previewable Assets when `item_kind == Lesson` (for 1-tap Quick Look).
    pub lesson_preview_assets: Vec<MobileAssetSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileTodaySlot {
    pub week_row_id: String,
    pub start_time: String,
    pub end_time: Option<String>,
    pub time_override: Option<String>,
    pub effective_label: Option<String>,
    pub effective_no_plan_needed: bool,
    pub freeform_note: Option<String>,
    pub items: Vec<MobileTimetablePlacedItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TodayView {
    pub date: String,
    pub weekday: u8,
    pub day_name: String,
    pub week_start_date: String,
    pub is_weekend: bool,
    pub is_day_off: bool,
    pub day_off_reason: Option<String>,
    /// Next Monday ISO date (`YYYY-MM-DD`) to power the "Weekend — Preview Monday" action.
    pub next_monday_date: String,
    pub week_readiness_strip: Vec<MobileDayReadiness>,
    pub prep_remaining_count: u32,
    pub prep_total_assets: u32,
    pub prep_ready_assets: u32,
    pub calendar_events: Vec<MobileCalendarEvent>,
    pub morning_props: Vec<MobileMorningProp>,
    pub slots: Vec<MobileTodaySlot>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileTimetableSlot {
    pub week_row_id: String,
    pub weekday: u8,
    pub effective_label: Option<String>,
    pub time_override: Option<String>,
    pub effective_no_plan_needed: bool,
    pub freeform_note: Option<String>,
    pub items: Vec<MobileTimetablePlacedItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileTimetableRow {
    pub id: String,
    pub source_template_row_id: Option<String>,
    pub start_time: String,
    pub end_time: Option<String>,
    pub default_label: Option<String>,
    pub sort_order: i64,
    pub is_hidden: bool,
    pub slots: Vec<MobileTimetableSlot>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileTimetableDay {
    pub weekday: u8,
    pub day_name: String,
    pub date: String,
    pub is_extra_day: bool,
    pub is_day_off: bool,
    pub day_off_reason: Option<String>,
    pub total_assets: u32,
    pub ready_assets: u32,
    pub remaining_total_count: u32,
    pub is_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TimetableWeekView {
    pub week_start_date: String,
    pub note: Option<String>,
    pub is_materialized: bool,
    pub has_schedule_template: bool,
    pub days: Vec<MobileTimetableDay>,
    pub rows: Vec<MobileTimetableRow>,
    pub unscheduled_items: Vec<MobileTimetablePlacedItem>,
    pub total_assets: u32,
    pub ready_assets: u32,
    pub remaining_total_count: u32,
    pub is_week_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePrepStepState {
    pub step: String,
    pub label: String,
    pub is_built_in: bool,
    pub is_week_only: bool,
    pub is_completed: bool,
    pub satisfied_by_already_made: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePrepChecklistPlacement {
    pub placement_id: String,
    pub weekday: Option<u8>,
    pub day_name: Option<String>,
    pub time_label: Option<String>,
    pub slot_label: Option<String>,
    pub source_kind: MobileTimetableItemKind,
    pub source_id: String,
    pub source_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePrepChecklistItem {
    pub asset_id: String,
    pub title: String,
    pub filename: Option<String>,
    pub local_file_path: Option<String>,
    pub kind: MobileAssetKind,
    pub is_missing: bool,
    pub already_made: bool,
    pub prep_no_prep_needed: bool,
    pub steps: Vec<MobilePrepStepState>,
    pub is_ready: bool,
    pub needs_print: bool,
    pub remaining_step_count: u32,
    pub completed_step_count: u32,
    pub total_step_count: u32,
    pub scheduled_weekdays: Vec<u8>,
    pub in_unscheduled_tray: bool,
    pub source_titles: Vec<String>,
    pub placements: Vec<MobilePrepChecklistPlacement>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PrepChecklistView {
    pub week_start_date: String,
    pub items: Vec<MobilePrepChecklistItem>,
    pub days: Vec<MobileDayReadiness>,
    pub total_assets: u32,
    pub ready_assets: u32,
    pub remaining_print_count: u32,
    pub remaining_other_prep_count: u32,
    pub remaining_total_count: u32,
    pub is_week_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileCalendarDayMarker {
    pub date: String,
    pub event_colors: Vec<String>,
    pub event_count: u32,
    pub open_todo_count: u32,
    pub has_overdue_todo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CalendarMonthView {
    pub year: i32,
    pub month: u32,
    pub today: String,
    pub month_start_date: String,
    pub month_end_date: String,
    pub day_markers: Vec<MobileCalendarDayMarker>,
    pub events: Vec<MobileCalendarEvent>,
    pub todos: Vec<MobileCalendarTodo>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchLessonHit {
    pub id: String,
    pub title: String,
    pub theme_names: Vec<String>,
    pub updated_at: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchAssetHit {
    pub id: String,
    pub title: String,
    pub kind: MobileAssetKind,
    pub filename: Option<String>,
    pub local_file_path: Option<String>,
    pub is_missing: bool,
    pub group_id: Option<String>,
    pub already_made: bool,
    pub theme_names: Vec<String>,
    pub updated_at: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchAssetGroupHit {
    pub id: String,
    pub title: String,
    pub asset_count: u32,
    pub has_missing_files: bool,
    pub theme_names: Vec<String>,
    pub updated_at: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchThemeHit {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub lesson_count: u32,
    pub asset_count: u32,
    pub title_match_indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchTagHit {
    pub id: String,
    pub name: String,
    pub title_match_indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchCalendarEventHit {
    pub id: String,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub color: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchTodoHit {
    pub id: String,
    pub title: String,
    pub due_date: Option<String>,
    pub completed_at: Option<String>,
    pub event_id: Option<String>,
    pub event_title: Option<String>,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchInboxHit {
    pub relative_path: String,
    pub local_file_path: String,
    pub filename: String,
    pub subfolder: Option<String>,
    pub kind: MobileAssetKind,
    pub size_bytes: i64,
    pub modified_at: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSearchTimetableWeekHit {
    pub week_start_date: String,
    pub label: String,
    pub note: Option<String>,
    pub is_materialized: bool,
    pub is_relative_jump: bool,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchView {
    pub query: String,
    pub is_empty_query: bool,
    pub lessons: Vec<MobileSearchLessonHit>,
    pub assets: Vec<MobileSearchAssetHit>,
    pub asset_groups: Vec<MobileSearchAssetGroupHit>,
    pub themes: Vec<MobileSearchThemeHit>,
    pub tags: Vec<MobileSearchTagHit>,
    pub calendar_events: Vec<MobileSearchCalendarEventHit>,
    pub calendar_todos: Vec<MobileSearchTodoHit>,
    pub inbox_items: Vec<MobileSearchInboxHit>,
    pub timetable_weeks: Vec<MobileSearchTimetableWeekHit>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LibraryView {
    pub inbox_count: u32,
    pub themes: Vec<MobileTheme>,
    pub tags: Vec<MobileTag>,
    pub assets: Vec<MobileAssetSummary>,
    pub asset_groups: Vec<MobileAssetGroupSummary>,
    pub lessons: Vec<MobileLessonSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LessonDetailView {
    pub summary: MobileLessonSummary,
    pub props: Vec<MobilePropItem>,
    pub assets: Vec<MobileAssetSummary>,
    pub asset_groups: Vec<MobileAssetGroupSummary>,
    pub themes: Vec<MobileTheme>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AssetDetailView {
    pub asset: MobileAssetSummary,
    pub themes: Vec<MobileTheme>,
    pub linked_lessons: Vec<MobileLessonSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct InboxView {
    pub items: Vec<MobileInboxItem>,
    pub total_count: u32,
    pub total_size_bytes: u64,
    pub oversized_warnings: Vec<MobileOversizedInboxWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSyncPeerInfo {
    pub peer_device_id: String,
    pub peer_name: String,
    pub last_pulled_seq: i64,
    pub last_pushed_seq: i64,
    pub last_synced_at: Option<String>,
    pub paired_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncStatusView {
    pub vault_path: String,
    pub vault_name: String,
    pub device_id: String,
    pub vault_id: String,
    pub last_hlc: String,
    pub latest_outbox_seq: i64,
    pub pending_unsynced_edit_count: u32,
    pub peers: Vec<MobileSyncPeerInfo>,
    pub last_synced_at: Option<String>,
}

// ---------------------------------------------------------------------------
// Typed Mutation Inputs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CreateMobileTodoInput {
    pub title: String,
    pub notes: Option<String>,
    pub due_date: Option<String>,
    pub event_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdateMobileTodoInput {
    pub id: String,
    pub title: Option<String>,
    pub notes: Option<String>,
    pub clear_notes: bool,
    pub due_date: Option<String>,
    pub clear_due_date: bool,
    pub event_id: Option<String>,
    pub clear_event_id: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CreateMobileEventInput {
    pub title: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub color: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdateMobileEventInput {
    pub id: String,
    pub title: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub start_time: Option<String>,
    pub clear_start_time: bool,
    pub end_time: Option<String>,
    pub clear_end_time: bool,
    pub color: Option<String>,
    pub notes: Option<String>,
    pub clear_notes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileFileInboxInput {
    pub relative_paths: Vec<String>,
    pub title: Option<String>,
    pub notes_markdown: Option<String>,
    pub theme_ids: Vec<String>,
    pub tag_names: Vec<String>,
    pub lesson_id: Option<String>,
    pub group_id: Option<String>,
    pub create_group_title: Option<String>,
    pub allow_unassigned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SaveGeneratedPdfAssetInput {
    pub filename: String,
    pub pdf_bytes: Vec<u8>,
    pub title: Option<String>,
    pub notes_markdown: String,
    pub theme_ids: Vec<String>,
    pub tag_names: Vec<String>,
    pub lesson_id: Option<String>,
    pub group_id: Option<String>,
    #[uniffi(default = false)]
    pub allow_new_tags: bool,
}

// ---------------------------------------------------------------------------
// Peer Sync Client DTOs & Progress
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePairResult {
    pub protocol_version: u8,
    pub bearer_token: String,
    pub vault_id: String,
    pub server_device_id: String,
    pub server_device_name: String,
    pub cert_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PeerSyncConfig {
    pub host: String,
    pub port: u16,
    pub cert_fingerprint: String,
    pub bearer_token: String,
    pub device_id: String,
    pub device_name: String,
    /// Optional expected `vault_id` (required on incremental sync, `None` when freshly paired before bootstrap).
    pub expected_vault_id: Option<String>,
    /// Optional custom oversized Inbox warning threshold in bytes (`None` defaults to 250 MB).
    pub oversized_inbox_threshold_bytes: Option<u64>,
    /// Whether archived-**Semester** **Classroom Photos** are skipped during download and
    /// automatically offloaded locally after a verified sync (`ADR-0020`, default `true`).
    #[uniffi(default = true)]
    pub auto_offload_archived_semesters: bool,
    /// Optional path to the device-local SQLite `FaceCache` strictly outside the **Vault**
    /// directory (`ADR-0019`). When provided, Phase 7 biometric purge and post-sync `FaceCache`
    /// reconciliation execute atomically during sync.
    #[uniffi(default = None)]
    pub face_cache_path: Option<String>,
    /// Optional active CoreML face model ID used for post-sync `FaceCache` reconciliation.
    #[uniffi(default = None)]
    pub active_face_model_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncPhase {
    Handshaking,
    BootstrappingDatabase,
    DownloadingBlobs,
    PushingOps,
    UploadingBlobs,
    PullingOps,
    Completed,
}

impl From<PeerSyncPhase> for SyncPhase {
    fn from(value: PeerSyncPhase) -> Self {
        match value {
            PeerSyncPhase::Handshaking => Self::Handshaking,
            PeerSyncPhase::BootstrappingDatabase => Self::BootstrappingDatabase,
            PeerSyncPhase::DownloadingBlobs => Self::DownloadingBlobs,
            PeerSyncPhase::PushingOps => Self::PushingOps,
            PeerSyncPhase::UploadingBlobs => Self::UploadingBlobs,
            PeerSyncPhase::PullingOps => Self::PullingOps,
            PeerSyncPhase::Completed => Self::Completed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncProgress {
    pub phase: SyncPhase,
    pub completed_files: u32,
    pub total_files: u32,
    pub transferred_bytes: u64,
    pub total_bytes: u64,
    pub current_item: Option<String>,
}

impl From<PeerSyncProgress> for SyncProgress {
    fn from(value: PeerSyncProgress) -> Self {
        Self {
            phase: value.phase.into(),
            completed_files: value.completed_files,
            total_files: value.total_files,
            transferred_bytes: value.transferred_bytes,
            total_bytes: value.total_bytes,
            current_item: value.current_item,
        }
    }
}

impl From<OversizedInboxWarning> for MobileOversizedInboxWarning {
    fn from(value: OversizedInboxWarning) -> Self {
        Self {
            relative_path: value.relative_path,
            size_bytes: value.size_bytes,
            threshold_bytes: value.threshold_bytes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncSummary {
    pub did_bootstrap: bool,
    pub vault_id: String,
    pub server_device_id: String,
    pub server_device_name: String,
    pub pushed_ops: u32,
    pub pulled_ops: u32,
    pub uploaded_blobs: u32,
    pub downloaded_blobs: u32,
    pub note_conflicts_merged: u32,
    pub prep_unions_merged: u32,
    pub oversized_inbox_warnings: Vec<MobileOversizedInboxWarning>,
    /// Count of local archived-**Semester** **Classroom Photos** automatically offloaded at the
    /// end of a successful incremental sync (`ADR-0020`).
    #[uniffi(default = 0)]
    pub offloaded_photos: u32,
    /// Bytes reclaimed by post-sync automatic offloading (`ADR-0020`).
    #[uniffi(default = 0)]
    pub offloaded_bytes: u64,
}

impl From<PeerSyncSummary> for SyncSummary {
    fn from(value: PeerSyncSummary) -> Self {
        Self {
            did_bootstrap: value.did_bootstrap,
            vault_id: value.vault_id,
            server_device_id: value.server_device_id,
            server_device_name: value.server_device_name,
            pushed_ops: value.pushed_ops,
            pulled_ops: value.pulled_ops,
            uploaded_blobs: value.uploaded_blobs,
            downloaded_blobs: value.downloaded_blobs,
            note_conflicts_merged: value.note_conflicts_merged,
            prep_unions_merged: value.prep_unions_merged,
            oversized_inbox_warnings: value
                .oversized_inbox_warnings
                .into_iter()
                .map(Into::into)
                .collect(),
            offloaded_photos: value.offloaded_photos,
            offloaded_bytes: value.offloaded_bytes,
        }
    }
}

// ---------------------------------------------------------------------------
// Asset File Replacement DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum MobileAssetReplacementSource {
    FilePath { path: String },
    Bytes { filename: String, bytes: Vec<u8> },
}

impl From<MobileAssetReplacementSource> for AssetReplacementSource {
    fn from(source: MobileAssetReplacementSource) -> Self {
        match source {
            MobileAssetReplacementSource::FilePath { path } => Self::ExternalPath {
                path: std::path::PathBuf::from(path),
                filename_override: None,
            },
            MobileAssetReplacementSource::Bytes { filename, bytes } => {
                Self::Bytes { filename, bytes }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAffectedLessonSummary {
    pub lesson_id: String,
    pub title: String,
    pub linked_directly: bool,
    pub linked_via_group: bool,
}

impl From<AffectedLessonSummary> for MobileAffectedLessonSummary {
    fn from(value: AffectedLessonSummary) -> Self {
        Self {
            lesson_id: value.lesson_id,
            title: value.title,
            linked_directly: value.linked_directly,
            linked_via_group: value.linked_via_group,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileReplacementProposedFile {
    pub filename: String,
    pub mime_type: String,
    pub kind: MobileAssetKind,
    pub size_bytes: i64,
    pub content_sha256: String,
}

impl From<ReplacementProposedFile> for MobileReplacementProposedFile {
    fn from(value: ReplacementProposedFile) -> Self {
        Self {
            filename: value.filename,
            mime_type: value.mime_type,
            kind: value.kind.into(),
            size_bytes: value.size_bytes,
            content_sha256: value.content_sha256,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileDuplicateAssetMatch {
    pub asset_id: String,
    pub title: String,
    pub filename: String,
    pub kind: MobileAssetKind,
    pub already_made: bool,
    pub group_id: Option<String>,
    pub group_title: Option<String>,
    pub lesson_ids: Vec<String>,
    pub lesson_titles: Vec<String>,
}

impl From<DuplicateAssetMatch> for MobileDuplicateAssetMatch {
    fn from(value: DuplicateAssetMatch) -> Self {
        Self {
            asset_id: value.asset_id,
            title: value.title,
            filename: value.filename,
            kind: value.kind.into(),
            already_made: value.already_made,
            group_id: value.group_id,
            group_title: value.group_title,
            lesson_ids: value.lesson_ids,
            lesson_titles: value.lesson_titles,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAssetReplacementPreflight {
    pub asset_id: String,
    pub title: String,
    pub current_filename: Option<String>,
    pub current_mime_type: String,
    pub current_kind: MobileAssetKind,
    pub current_size_bytes: i64,
    pub current_content_sha256: Option<String>,
    pub current_is_missing: bool,
    pub already_made: bool,
    pub group_id: Option<String>,
    pub group_title: Option<String>,
    pub proposed: MobileReplacementProposedFile,
    pub is_identical_to_current: bool,
    pub affected_lessons: Vec<MobileAffectedLessonSummary>,
    pub active_timetable_week_starts: Vec<String>,
    pub completed_prep_week_starts: Vec<String>,
    pub matching_other_assets: Vec<MobileDuplicateAssetMatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileReplaceAssetFileResult {
    pub asset: MobileAssetSummary,
    pub unchanged: bool,
    pub previous_filename: Option<String>,
    pub previous_relative_path: Option<String>,
    pub cleared_already_made: bool,
    pub reset_prep_week_starts: Vec<String>,
    pub affected_lessons: Vec<MobileAffectedLessonSummary>,
}
