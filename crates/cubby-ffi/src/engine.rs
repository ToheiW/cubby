//! Thread-safe UniFFI `CubbyMobileEngine` handle over a private local Vault (`ADR-0016`).
//!
//! All SQLite and filesystem operations are dispatched on Tokio's blocking thread pool via
//! `tokio::task::spawn_blocking` inside UniFFI `async fn` exports (`async_runtime = "tokio"`),
//! guaranteeing Swift callers never block `MainActor` or Swift's cooperative thread pool.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cubby_core::mcp::{McpMode, McpServer, MobilePrintBackend};
use cubby_core::vault::{FaceCache, VAULT_DB_FILENAME};
use serde_json::{json, Value};

use crate::classroom::{
    self, CaptureMobileQuickNoteInput, ClassNotesView, CreateMobileClassInput,
    CreateMobileObservationInput, MobileAutocompleteState, MobileClassSummary,
    MobileLearningDomain, MobileObservation,
    MobileQuickCaptureOutcome, MobileQuickCaptureParseResult, MobileUnsortedNote,
    PromoteMobileUnsortedNoteInput, StudentTimelineView, UpdateMobileObservationInput,
};
use crate::classroom_storage::{
    self, MobileClassroomStorageSummary, MobileClearLocalFaceCacheResult,
    MobileOffloadArchivedPhotosResult, MobileOffloadEligibility,
};
use crate::error::CubbyFfiError;
use crate::face_cache::{
    self, MobileAcceptFaceTagInput, MobileAcceptFaceTagResult, MobileActivityAnalysisPlan,
    MobileActivityFaceEvaluation, MobileDetectedFaceInput, MobileFaceCacheReconcileResult,
    MobileLocalFaceJob, MobileLocalFaceJobStatus, MobileNormalizedFaceBox,
    MobileRecordPhotoAnalysisResult,
};
use crate::{create_mobile_vault, init_process_hygiene, open_mobile_vault};
use crate::models::{
    AssetDetailView, CalendarMonthView, CreateMobileEventInput, CreateMobileTodoInput, InboxView,
    LessonDetailView, LibraryView, MobileAssetReplacementPreflight, MobileAssetReplacementSource,
    MobileAssetSummary, MobileCalendarEvent, MobileCalendarTodo, MobileFileInboxInput,
    MobileInboxItem, MobileReplaceAssetFileResult, PrepChecklistView, SaveGeneratedPdfAssetInput,
    SearchView, SyncStatusView, TimetableWeekView, TodayView, UpdateMobileEventInput,
    UpdateMobileTodoInput,
};
use crate::mutations;
use crate::photo_coverage::{
    self, ClassPhotosView, CreateMobilePhotoActivityInput, CreateMobileSemesterInput,
    ImportMobileClassroomPhotoBytesInput, ImportMobileClassroomPhotoInput, MobileClassroomPhoto,
    MobileDeselectPhotoForReportResult, MobileMoveClassroomPhotosResult,
    MobilePhotoActivitySummary, MobileSelectPhotoForReportOutcome, MobileSemester,
    MobileSyncTagCountsResult, PhotoActivityDetailView, UpdateMobilePhotoActivityInput,
};
use crate::planning::{
    self, CreateMobileLessonReflectionInput, MobileClassPulse, MobileLessonRecentReflections,
    MobileLessonReflection, MobilePlanningInsights, MobilePlanningInsightsInput,
    UpdateMobileLessonReflectionInput, UpsertMobileClassPulseInput,
};
use crate::printing::{
    self, FfiDirectJobSubmission, FfiMobilePrintBackend, FfiPrintBatchTarget, FfiPrintProfile,
    FfiPrintSettings, FfiPrintSettingsPatch, FfiPrinterStatus, FfiProvisionedPrinter,
    FfiResolvedPrintBatch, MobilePrintHostCallback,
};
use crate::read_models;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DbFileIdentity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(not(unix))]
    len: u64,
}

fn db_file_identity(vault_root: &Path) -> Option<DbFileIdentity> {
    let meta = fs::metadata(vault_root.join(VAULT_DB_FILENAME)).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(DbFileIdentity {
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        Some(DbFileIdentity { len: meta.len() })
    }
}

struct EngineState {
    server: Option<McpServer>,
    db_identity: Option<DbFileIdentity>,
    print_backend: Option<Arc<dyn MobilePrintBackend>>,
    face_cache_path: Option<PathBuf>,
}

impl EngineState {
    fn build_server(
        mut vault: cubby_core::vault::Vault,
        print_backend: Option<Arc<dyn MobilePrintBackend>>,
        face_cache_path: Option<&Path>,
    ) -> Result<McpServer, CubbyFfiError> {
        if let Some(cache_path) = face_cache_path {
            let cache = FaceCache::open_for_vault(cache_path, &vault)?;
            vault.set_face_cache(Some(Arc::new(Mutex::new(cache))))?;
        }
        let server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile);
        Ok(match print_backend {
            Some(backend) => server.with_mobile_print_backend(backend),
            None => server,
        })
    }

    fn ensure_server(&mut self, vault_path: &Path) -> Result<&mut McpServer, CubbyFfiError> {
        let current_id = db_file_identity(vault_path);
        let needs_reopen = self.server.is_none()
            || current_id.is_none()
            || self.db_identity != current_id;

        if needs_reopen {
            // Drop any previous handle before opening the replaced/fresh vault.db inode.
            self.server = None;
            let vault = if vault_path.join(VAULT_DB_FILENAME).is_file() {
                open_mobile_vault(vault_path)?
            } else {
                create_mobile_vault(vault_path)?
            };
            self.db_identity = db_file_identity(vault_path);
            let server = Self::build_server(
                vault,
                self.print_backend.clone(),
                self.face_cache_path.as_deref(),
            )?;
            self.server = Some(server);
        }

        self.server.as_mut().ok_or_else(|| CubbyFfiError::Internal {
            message: "Vault engine failed to initialize".to_string(),
        })
    }
}

#[derive(uniffi::Object)]
pub struct CubbyMobileEngine {
    vault_path: PathBuf,
    state: Arc<Mutex<EngineState>>,
}

impl CubbyMobileEngine {
    async fn run_blocking<T, F>(&self, f: F) -> Result<T, CubbyFfiError>
    where
        T: Send + 'static,
        F: FnOnce(&mut McpServer) -> Result<T, CubbyFfiError> + Send + 'static,
    {
        let vault_path = self.vault_path.clone();
        let state = Arc::clone(&self.state);
        tokio::task::spawn_blocking(move || {
            let mut guard = state.lock().map_err(|_| CubbyFfiError::Internal {
                message: "Mobile engine lock poisoned".to_string(),
            })?;
            let server = guard.ensure_server(&vault_path)?;
            f(server)
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Mobile engine worker task panicked: {e}"),
        })?
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl CubbyMobileEngine {
    /// Opens an existing local Vault at `vault_path`, or creates a new private Vault there if
    /// `vault.db` does not exist yet. Safely ignores `SIGPIPE` on Unix.
    #[uniffi::constructor]
    pub fn open_or_create(vault_path: String) -> Result<Arc<Self>, CubbyFfiError> {
        init_process_hygiene();
        let trimmed = vault_path.trim();
        if trimmed.is_empty() {
            return Err(CubbyFfiError::Validation {
                message: "Vault path cannot be empty".to_string(),
            });
        }
        let path = PathBuf::from(trimmed);
        let vault = if path.join(VAULT_DB_FILENAME).is_file() {
            open_mobile_vault(&path)?
        } else {
            create_mobile_vault(&path)?
        };
        let canonical = vault.root().to_path_buf();
        let db_identity = db_file_identity(&canonical);
        let server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile);

        Ok(Arc::new(Self {
            vault_path: canonical,
            state: Arc::new(Mutex::new(EngineState {
                server: Some(server),
                db_identity,
                print_backend: None,
                face_cache_path: None,
            })),
        }))
    }

    /// Opens an existing local Vault at `vault_path` (failing if `vault.db` is absent).
    #[uniffi::constructor]
    pub fn open_existing(vault_path: String) -> Result<Arc<Self>, CubbyFfiError> {
        init_process_hygiene();
        let trimmed = vault_path.trim();
        if trimmed.is_empty() {
            return Err(CubbyFfiError::Validation {
                message: "Vault path cannot be empty".to_string(),
            });
        }
        let path = PathBuf::from(trimmed);
        let vault = open_mobile_vault(&path)?;
        let canonical = vault.root().to_path_buf();
        let db_identity = db_file_identity(&canonical);
        let server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile);

        Ok(Arc::new(Self {
            vault_path: canonical,
            state: Arc::new(Mutex::new(EngineState {
                server: Some(server),
                db_identity,
                print_backend: None,
                face_cache_path: None,
            })),
        }))
    }

    /// Returns the canonical root path of the local private Vault.
    pub fn vault_path(&self) -> String {
        self.vault_path.to_string_lossy().into_owned()
    }

    /// Forces the engine to drop and reopen its SQLite handle (e.g. after bootstrap or reset).
    pub async fn reload_vault(&self) -> Result<(), CubbyFfiError> {
        let vault_path = self.vault_path.clone();
        let state = Arc::clone(&self.state);
        tokio::task::spawn_blocking(move || {
            let mut guard = state.lock().map_err(|_| CubbyFfiError::Internal {
                message: "Mobile engine lock poisoned".to_string(),
            })?;
            guard.server = None;
            guard.db_identity = None;
            let _ = guard.ensure_server(&vault_path)?;
            Ok(())
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Reload vault task panicked: {e}"),
        })?
    }

    // -----------------------------------------------------------------------
    // Coarse Read Models (ADR-0005)
    // -----------------------------------------------------------------------

    pub async fn get_today(&self, date_override: Option<String>) -> Result<TodayView, CubbyFfiError> {
        self.run_blocking(move |server| {
            read_models::build_today_view(server.vault(), date_override.as_deref())
        })
        .await
    }

    pub async fn get_timetable_week(
        &self,
        week_date: Option<String>,
    ) -> Result<TimetableWeekView, CubbyFfiError> {
        self.run_blocking(move |server| {
            read_models::build_timetable_week_view(server.vault(), week_date.as_deref())
        })
        .await
    }

    pub async fn get_prep_checklist(
        &self,
        week_date: Option<String>,
        today_override: Option<String>,
    ) -> Result<PrepChecklistView, CubbyFfiError> {
        self.run_blocking(move |server| {
            read_models::build_prep_checklist_view(
                server.vault(),
                week_date.as_deref(),
                today_override.as_deref(),
            )
        })
        .await
    }

    pub async fn get_calendar_month(
        &self,
        year: i32,
        month: u32,
        today_override: Option<String>,
    ) -> Result<CalendarMonthView, CubbyFfiError> {
        self.run_blocking(move |server| {
            read_models::build_calendar_month_view(
                server.vault(),
                year,
                month,
                today_override.as_deref(),
            )
        })
        .await
    }

    pub async fn search_vault(
        &self,
        query: String,
        limit_per_group: Option<u32>,
        today_override: Option<String>,
    ) -> Result<SearchView, CubbyFfiError> {
        self.run_blocking(move |server| {
            read_models::build_search_view(
                server.vault(),
                &query,
                limit_per_group,
                today_override.as_deref(),
            )
        })
        .await
    }

    pub async fn get_library(&self) -> Result<LibraryView, CubbyFfiError> {
        self.run_blocking(|server| read_models::build_library_view(server.vault()))
            .await
    }

    pub async fn get_lesson_detail(
        &self,
        lesson_id: String,
    ) -> Result<LessonDetailView, CubbyFfiError> {
        self.run_blocking(move |server| {
            read_models::build_lesson_detail_view(server.vault(), &lesson_id)
        })
        .await
    }

    pub async fn get_asset_detail(
        &self,
        asset_id: String,
    ) -> Result<AssetDetailView, CubbyFfiError> {
        self.run_blocking(move |server| {
            read_models::build_asset_detail_view(server.vault(), &asset_id)
        })
        .await
    }

    pub async fn get_inbox(&self) -> Result<InboxView, CubbyFfiError> {
        self.run_blocking(|server| read_models::build_inbox_view(server.vault()))
            .await
    }

    pub async fn get_sync_status(
        &self,
        peer_device_id: Option<String>,
    ) -> Result<SyncStatusView, CubbyFfiError> {
        self.run_blocking(move |server| {
            read_models::build_sync_status_view(server.vault(), peer_device_id.as_deref())
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Typed Domain Mutations
    // -----------------------------------------------------------------------

    pub async fn update_lesson(
        &self,
        lesson_id: String,
        title: Option<String>,
        aims_markdown: Option<String>,
    ) -> Result<LessonDetailView, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::update_lesson(server.vault_mut(), lesson_id, title, aims_markdown)
        })
        .await
    }

    pub async fn update_asset(
        &self,
        asset_id: String,
        title: Option<String>,
        notes_markdown: Option<String>,
    ) -> Result<AssetDetailView, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::update_asset(server.vault_mut(), asset_id, title, notes_markdown)
        })
        .await
    }

    pub async fn toggle_prep_step(
        &self,
        week_start_date: String,
        asset_id: String,
        step: String,
    ) -> Result<PrepChecklistView, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::toggle_prep_step(server.vault_mut(), week_start_date, asset_id, step)
        })
        .await
    }

    pub async fn set_prep_step(
        &self,
        week_start_date: String,
        asset_id: String,
        step: String,
        completed: bool,
    ) -> Result<PrepChecklistView, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::set_prep_step(
                server.vault_mut(),
                week_start_date,
                asset_id,
                step,
                completed,
            )
        })
        .await
    }

    pub async fn set_asset_already_made(
        &self,
        asset_id: String,
        already_made: bool,
    ) -> Result<AssetDetailView, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::set_asset_already_made(server.vault_mut(), asset_id, already_made)
        })
        .await
    }

    pub async fn toggle_calendar_todo(
        &self,
        todo_id: String,
        completed: bool,
    ) -> Result<MobileCalendarTodo, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::toggle_calendar_todo(server.vault_mut(), todo_id, completed)
        })
        .await
    }

    pub async fn create_calendar_todo(
        &self,
        input: CreateMobileTodoInput,
    ) -> Result<MobileCalendarTodo, CubbyFfiError> {
        self.run_blocking(move |server| mutations::create_calendar_todo(server.vault_mut(), input))
            .await
    }

    pub async fn update_calendar_todo(
        &self,
        input: UpdateMobileTodoInput,
    ) -> Result<MobileCalendarTodo, CubbyFfiError> {
        self.run_blocking(move |server| mutations::update_calendar_todo(server.vault_mut(), input))
            .await
    }

    pub async fn delete_calendar_todo(&self, todo_id: String) -> Result<(), CubbyFfiError> {
        self.run_blocking(move |server| mutations::delete_calendar_todo(server.vault_mut(), todo_id))
            .await
    }

    pub async fn create_calendar_event(
        &self,
        input: CreateMobileEventInput,
    ) -> Result<MobileCalendarEvent, CubbyFfiError> {
        self.run_blocking(move |server| mutations::create_calendar_event(server.vault_mut(), input))
            .await
    }

    pub async fn update_calendar_event(
        &self,
        input: UpdateMobileEventInput,
    ) -> Result<MobileCalendarEvent, CubbyFfiError> {
        self.run_blocking(move |server| mutations::update_calendar_event(server.vault_mut(), input))
            .await
    }

    pub async fn delete_calendar_event(
        &self,
        event_id: String,
        delete_linked_todos: bool,
    ) -> Result<(), CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::delete_calendar_event(server.vault_mut(), event_id, delete_linked_todos)
        })
        .await
    }

    pub async fn file_inbox_items(
        &self,
        input: MobileFileInboxInput,
    ) -> Result<Vec<MobileAssetSummary>, CubbyFfiError> {
        self.run_blocking(move |server| mutations::file_inbox_items(server.vault_mut(), input))
            .await
    }

    pub async fn trash_inbox_items(
        &self,
        relative_paths: Vec<String>,
    ) -> Result<u32, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::trash_inbox_items(server.vault_mut(), relative_paths)
        })
        .await
    }

    pub async fn ingest_staged_inbox_file(
        &self,
        staged_path: String,
        suggested_filename: Option<String>,
    ) -> Result<MobileInboxItem, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::ingest_staged_inbox_file(
                server.vault_mut(),
                staged_path,
                suggested_filename,
            )
        })
        .await
    }

    pub async fn save_generated_pdf_asset(
        &self,
        input: SaveGeneratedPdfAssetInput,
    ) -> Result<MobileAssetSummary, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::save_generated_pdf_asset(server.vault_mut(), input)
        })
        .await
    }

    pub async fn link_asset_to_lesson(
        &self,
        asset_id: String,
        lesson_id: String,
        inherit_lesson_themes: bool,
    ) -> Result<MobileAssetSummary, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::link_asset_to_lesson(
                server.vault_mut(),
                asset_id,
                lesson_id,
                inherit_lesson_themes,
            )
        })
        .await
    }

    pub async fn inspect_asset_replacement(
        &self,
        asset_id: String,
        source: MobileAssetReplacementSource,
    ) -> Result<MobileAssetReplacementPreflight, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::inspect_asset_replacement(server.vault_mut(), asset_id, source)
        })
        .await
    }

    pub async fn replace_asset_file(
        &self,
        asset_id: String,
        source: MobileAssetReplacementSource,
        reset_prep_progress: bool,
    ) -> Result<MobileReplaceAssetFileResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            mutations::replace_asset_file(server.vault_mut(), asset_id, source, reset_prep_progress)
        })
        .await
    }

    pub async fn refresh_inbox_manifest(&self) -> Result<InboxView, CubbyFfiError> {
        self.run_blocking(|server| {
            server.vault_mut().refresh_local_inbox_manifest()?;
            read_models::build_inbox_view(server.vault())
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Classroom Hub (`Class → Notes` & `Class → Roster`, Phase 2 Ticket 07)
    // -----------------------------------------------------------------------

    pub async fn get_class_notes(
        &self,
        class_id: Option<String>,
        today_override: Option<String>,
    ) -> Result<ClassNotesView, CubbyFfiError> {
        self.run_blocking(move |server| {
            classroom::build_class_notes_view(
                server.vault(),
                class_id.as_deref(),
                today_override.as_deref(),
            )
        })
        .await
    }

    pub async fn get_student_timeline(
        &self,
        student_id: String,
        today_override: Option<String>,
    ) -> Result<StudentTimelineView, CubbyFfiError> {
        self.run_blocking(move |server| {
            classroom::build_student_timeline_view(
                server.vault(),
                &student_id,
                today_override.as_deref(),
            )
        })
        .await
    }

    pub async fn get_observation(
        &self,
        observation_id: String,
    ) -> Result<Option<MobileObservation>, CubbyFfiError> {
        self.run_blocking(move |server| classroom::get_observation(server.vault(), &observation_id))
            .await
    }

    pub async fn get_unsorted_note(
        &self,
        note_id: String,
    ) -> Result<Option<MobileUnsortedNote>, CubbyFfiError> {
        self.run_blocking(move |server| classroom::get_unsorted_note(server.vault(), &note_id))
            .await
    }

    pub async fn parse_quick_capture(
        &self,
        class_id: String,
        raw_text: String,
    ) -> Result<MobileQuickCaptureParseResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            classroom::parse_quick_capture_view(server.vault(), &class_id, &raw_text)
        })
        .await
    }

    pub async fn get_quick_capture_autocomplete(
        &self,
        class_id: String,
        text: String,
        cursor_byte: u32,
    ) -> Result<MobileAutocompleteState, CubbyFfiError> {
        self.run_blocking(move |server| {
            classroom::build_quick_capture_autocomplete(
                server.vault(),
                &class_id,
                &text,
                cursor_byte,
            )
        })
        .await
    }

    pub async fn create_class(
        &self,
        input: CreateMobileClassInput,
    ) -> Result<MobileClassSummary, CubbyFfiError> {
        self.run_blocking(move |server| classroom::create_class(server.vault_mut(), input))
            .await
    }

    pub async fn create_observation(
        &self,
        input: CreateMobileObservationInput,
    ) -> Result<MobileObservation, CubbyFfiError> {
        self.run_blocking(move |server| classroom::create_observation(server.vault_mut(), input))
            .await
    }

    pub async fn update_observation(
        &self,
        input: UpdateMobileObservationInput,
    ) -> Result<MobileObservation, CubbyFfiError> {
        self.run_blocking(move |server| classroom::update_observation(server.vault_mut(), input))
            .await
    }

    pub async fn delete_observation(&self, observation_id: String) -> Result<(), CubbyFfiError> {
        self.run_blocking(move |server| {
            classroom::delete_observation(server.vault_mut(), observation_id)
        })
        .await
    }

    pub async fn capture_quick_note(
        &self,
        input: CaptureMobileQuickNoteInput,
    ) -> Result<MobileQuickCaptureOutcome, CubbyFfiError> {
        self.run_blocking(move |server| classroom::capture_quick_note(server.vault_mut(), input))
            .await
    }

    pub async fn promote_unsorted_note(
        &self,
        input: PromoteMobileUnsortedNoteInput,
    ) -> Result<MobileObservation, CubbyFfiError> {
        self.run_blocking(move |server| classroom::promote_unsorted_note(server.vault_mut(), input))
            .await
    }

    pub async fn dismiss_unsorted_note(&self, note_id: String) -> Result<(), CubbyFfiError> {
        self.run_blocking(move |server| {
            classroom::dismiss_unsorted_note(server.vault_mut(), note_id)
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Lesson Reflections, Class Pulse & Planning Insights (`ADR-0021`)
    // -----------------------------------------------------------------------

    /// Lists **Lesson Reflections** newest first by **Lesson** and/or **Class** (at least one required).
    pub async fn list_lesson_reflections(
        &self,
        lesson_id: Option<String>,
        class_id: Option<String>,
        taught_on_from: Option<String>,
        limit: Option<u32>,
    ) -> Result<Vec<MobileLessonReflection>, CubbyFfiError> {
        self.run_blocking(move |server| {
            planning::list_lesson_reflections(
                server.vault(),
                lesson_id,
                class_id,
                taught_on_from,
                limit,
            )
        })
        .await
    }

    /// Latest reflections (default 2) plus the total count for one **Lesson**, annotated with
    /// relative age and cohort relation to `active_class_id` (defaults to the first active **Class**).
    pub async fn get_lesson_recent_reflections(
        &self,
        lesson_id: String,
        active_class_id: Option<String>,
        limit: Option<u32>,
        as_of_date: Option<String>,
    ) -> Result<MobileLessonRecentReflections, CubbyFfiError> {
        self.run_blocking(move |server| {
            planning::get_lesson_recent_reflections(
                server.vault(),
                lesson_id,
                active_class_id,
                limit,
                as_of_date,
            )
        })
        .await
    }

    pub async fn create_lesson_reflection(
        &self,
        input: CreateMobileLessonReflectionInput,
    ) -> Result<MobileLessonReflection, CubbyFfiError> {
        self.run_blocking(move |server| planning::create_lesson_reflection(server.vault_mut(), input))
            .await
    }

    pub async fn update_lesson_reflection(
        &self,
        input: UpdateMobileLessonReflectionInput,
    ) -> Result<MobileLessonReflection, CubbyFfiError> {
        self.run_blocking(move |server| planning::update_lesson_reflection(server.vault_mut(), input))
            .await
    }

    pub async fn delete_lesson_reflection(
        &self,
        reflection_id: String,
    ) -> Result<(), CubbyFfiError> {
        self.run_blocking(move |server| {
            planning::delete_lesson_reflection(server.vault_mut(), reflection_id)
        })
        .await
    }

    /// **Class Pulse** for `class_id` (or the first active **Class** when `None`).
    pub async fn get_class_pulse(
        &self,
        class_id: Option<String>,
    ) -> Result<Option<MobileClassPulse>, CubbyFfiError> {
        self.run_blocking(move |server| planning::get_class_pulse(server.vault(), class_id))
            .await
    }

    pub async fn upsert_class_pulse(
        &self,
        input: UpsertMobileClassPulseInput,
    ) -> Result<MobileClassPulse, CubbyFfiError> {
        self.run_blocking(move |server| planning::upsert_class_pulse(server.vault_mut(), input))
            .await
    }

    pub async fn get_planning_insights(
        &self,
        input: MobilePlanningInsightsInput,
    ) -> Result<MobilePlanningInsights, CubbyFfiError> {
        self.run_blocking(move |server| planning::get_planning_insights(server.vault(), input))
            .await
    }

    /// Toggles whether **Observations** tagged with a **Learning Domain** feed AI planning.
    pub async fn set_learning_domain_include_in_planning(
        &self,
        domain_id: String,
        include_in_planning: bool,
    ) -> Result<MobileLearningDomain, CubbyFfiError> {
        self.run_blocking(move |server| {
            planning::set_learning_domain_include_in_planning(
                server.vault_mut(),
                domain_id,
                include_in_planning,
            )
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Classroom Photo Coverage (`Class → Photos`, Phase 3 Ticket 04)
    // -----------------------------------------------------------------------

    pub async fn get_class_photos(
        &self,
        class_id: Option<String>,
        semester_id: Option<String>,
        today_override: Option<String>,
    ) -> Result<ClassPhotosView, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::build_class_photos_view(
                server.vault(),
                class_id.as_deref(),
                semester_id.as_deref(),
                today_override.as_deref(),
            )
        })
        .await
    }

    pub async fn create_semester(
        &self,
        input: CreateMobileSemesterInput,
    ) -> Result<MobileSemester, CubbyFfiError> {
        self.run_blocking(move |server| photo_coverage::create_semester(server.vault_mut(), input))
            .await
    }

    pub async fn get_photo_activity_detail(
        &self,
        activity_id: String,
    ) -> Result<PhotoActivityDetailView, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::build_photo_activity_detail_view(server.vault(), &activity_id)
        })
        .await
    }

    pub async fn create_photo_activity(
        &self,
        input: CreateMobilePhotoActivityInput,
    ) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::create_photo_activity(server.vault_mut(), input)
        })
        .await
    }

    pub async fn update_photo_activity(
        &self,
        input: UpdateMobilePhotoActivityInput,
    ) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::update_photo_activity(server.vault_mut(), input)
        })
        .await
    }

    pub async fn set_photo_activity_cover_from_photo(
        &self,
        activity_id: String,
        photo_id: String,
    ) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::set_photo_activity_cover_from_photo(
                server.vault_mut(),
                activity_id,
                photo_id,
            )
        })
        .await
    }

    pub async fn set_photo_activity_cover_from_file(
        &self,
        activity_id: String,
        source_path: String,
    ) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::set_photo_activity_cover_from_file(
                server.vault_mut(),
                activity_id,
                source_path,
            )
        })
        .await
    }

    pub async fn set_photo_activity_cover_from_bytes(
        &self,
        activity_id: String,
        filename: String,
        bytes: Vec<u8>,
    ) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::set_photo_activity_cover_from_bytes(
                server.vault_mut(),
                activity_id,
                filename,
                bytes,
            )
        })
        .await
    }

    pub async fn clear_photo_activity_cover(
        &self,
        activity_id: String,
    ) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::clear_photo_activity_cover(server.vault_mut(), activity_id)
        })
        .await
    }

    pub async fn import_classroom_photos_from_files(
        &self,
        activity_id: Option<String>,
        items: Vec<ImportMobileClassroomPhotoInput>,
    ) -> Result<Vec<MobileClassroomPhoto>, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::import_classroom_photos_from_files(
                server.vault_mut(),
                activity_id,
                items,
            )
        })
        .await
    }

    pub async fn import_classroom_photos_from_bytes(
        &self,
        activity_id: Option<String>,
        items: Vec<ImportMobileClassroomPhotoBytesInput>,
    ) -> Result<Vec<MobileClassroomPhoto>, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::import_classroom_photos_from_bytes(
                server.vault_mut(),
                activity_id,
                items,
            )
        })
        .await
    }

    pub async fn get_unassigned_classroom_photos(
        &self,
    ) -> Result<Vec<MobileClassroomPhoto>, CubbyFfiError> {
        self.run_blocking(|server| photo_coverage::list_unassigned_classroom_photos(server.vault()))
            .await
    }

    pub async fn move_classroom_photos(
        &self,
        photo_ids: Vec<String>,
        destination_activity_id: Option<String>,
    ) -> Result<MobileMoveClassroomPhotosResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::move_classroom_photos(
                server.vault_mut(),
                photo_ids,
                destination_activity_id,
            )
        })
        .await
    }

    pub async fn delete_classroom_photos(
        &self,
        photo_ids: Vec<String>,
    ) -> Result<u32, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::delete_classroom_photos(server.vault_mut(), photo_ids)
        })
        .await
    }

    pub async fn set_activity_student_photo_count(
        &self,
        activity_id: String,
        student_id: String,
        photo_count: u32,
    ) -> Result<PhotoActivityDetailView, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::set_activity_student_photo_count(
                server.vault_mut(),
                activity_id,
                student_id,
                photo_count,
            )
        })
        .await
    }

    pub async fn sync_activity_tag_counts(
        &self,
        activity_id: String,
    ) -> Result<MobileSyncTagCountsResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::sync_activity_tag_counts(server.vault_mut(), activity_id)
        })
        .await
    }

    pub async fn set_classroom_photo_tag(
        &self,
        photo_id: String,
        student_id: String,
        tagged: bool,
    ) -> Result<MobileClassroomPhoto, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::set_classroom_photo_tag(
                server.vault_mut(),
                photo_id,
                student_id,
                tagged,
            )
        })
        .await
    }

    pub async fn select_photo_for_report(
        &self,
        student_id: String,
        photo_id: String,
        confirm_fourth_photo: bool,
    ) -> Result<MobileSelectPhotoForReportOutcome, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::select_photo_for_report(
                server.vault_mut(),
                student_id,
                photo_id,
                confirm_fourth_photo,
            )
        })
        .await
    }

    pub async fn deselect_photo_for_report(
        &self,
        student_id: String,
        photo_id: String,
    ) -> Result<MobileDeselectPhotoForReportResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            photo_coverage::deselect_photo_for_report(server.vault_mut(), student_id, photo_id)
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Device-Local FaceCache & On-Device CoreML Matcher (`ADR-0019`, Ticket 07)
    // -----------------------------------------------------------------------

    /// Opens and attaches the device-local SQLite `FaceCache` strictly outside the **Vault**
    /// directory (`ADR-0019`), automatically re-attaching it across `reload_vault()` calls.
    pub async fn configure_face_cache(&self, face_cache_path: String) -> Result<(), CubbyFfiError> {
        let trimmed = face_cache_path.trim().to_string();
        if trimmed.is_empty() {
            return Err(CubbyFfiError::Validation {
                message: "FaceCache path cannot be empty.".to_string(),
            });
        }
        let vault_path = self.vault_path.clone();
        let state = Arc::clone(&self.state);
        tokio::task::spawn_blocking(move || {
            let path = PathBuf::from(&trimmed);
            let mut guard = state.lock().map_err(|_| CubbyFfiError::Internal {
                message: "Mobile engine lock poisoned".to_string(),
            })?;
            let server = guard.ensure_server(&vault_path)?;
            let cache = FaceCache::open_for_vault(&path, server.vault())?;
            server
                .vault_mut()
                .set_face_cache(Some(Arc::new(Mutex::new(cache))))?;
            guard.face_cache_path = Some(path);
            Ok(())
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Configure FaceCache task panicked: {e}"),
        })?
    }

    pub async fn get_activity_face_evaluation(
        &self,
        activity_id: String,
        active_model_id: String,
    ) -> Result<MobileActivityFaceEvaluation, CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::get_activity_face_evaluation(
                server.vault(),
                &activity_id,
                &active_model_id,
            )
        })
        .await
    }

    pub async fn prepare_activity_face_analysis(
        &self,
        activity_id: String,
        active_model_id: String,
    ) -> Result<MobileActivityAnalysisPlan, CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::prepare_activity_face_analysis(
                server.vault(),
                &activity_id,
                &active_model_id,
            )
        })
        .await
    }

    pub async fn store_face_enrolment_embedding(
        &self,
        face_reference_id: String,
        model_id: String,
        embedding: Vec<f32>,
    ) -> Result<bool, CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::store_face_enrolment_embedding(
                server.vault(),
                face_reference_id,
                model_id,
                embedding,
            )
        })
        .await
    }

    pub async fn record_photo_face_analysis(
        &self,
        photo_id: String,
        model_id: String,
        faces: Vec<MobileDetectedFaceInput>,
    ) -> Result<MobileRecordPhotoAnalysisResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::record_photo_face_analysis(server.vault_mut(), photo_id, model_id, faces)
        })
        .await
    }

    pub async fn mark_photo_face_unreadable(
        &self,
        photo_id: String,
        model_id: Option<String>,
        reason: String,
    ) -> Result<(), CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::mark_photo_face_unreadable(server.vault(), photo_id, model_id, reason)
        })
        .await
    }

    pub async fn checkpoint_local_face_job(
        &self,
        activity_id: String,
        status: MobileLocalFaceJobStatus,
        cursor_photo_id: Option<String>,
        message: Option<String>,
    ) -> Result<MobileLocalFaceJob, CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::checkpoint_local_face_job(
                server.vault(),
                activity_id,
                status,
                cursor_photo_id,
                message,
            )
        })
        .await
    }

    pub async fn accept_face_suggestion(
        &self,
        input: MobileAcceptFaceTagInput,
    ) -> Result<MobileAcceptFaceTagResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::accept_face_suggestion(server.vault_mut(), input)
        })
        .await
    }

    pub async fn reject_face_suggestion(
        &self,
        photo_id: String,
        student_id: String,
        face_box: MobileNormalizedFaceBox,
    ) -> Result<(), CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::reject_face_suggestion(server.vault_mut(), photo_id, student_id, face_box)
        })
        .await
    }

    pub async fn dismiss_face_box(
        &self,
        photo_id: String,
        face_box: MobileNormalizedFaceBox,
    ) -> Result<(), CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::dismiss_face_box(server.vault_mut(), photo_id, face_box)
        })
        .await
    }

    pub async fn reconcile_face_cache(
        &self,
        active_model_id: Option<String>,
    ) -> Result<MobileFaceCacheReconcileResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            face_cache::reconcile_face_cache(server.vault(), active_model_id.as_deref())
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Classroom Storage, Safe Local Offload & Clear Local Face Cache (`ADR-0020`)
    // -----------------------------------------------------------------------

    pub async fn classroom_storage_summary(
        &self,
    ) -> Result<MobileClassroomStorageSummary, CubbyFfiError> {
        self.run_blocking(|server| classroom_storage::classroom_storage_summary(server.vault()))
            .await
    }

    pub async fn check_mobile_offload_eligibility(
        &self,
    ) -> Result<MobileOffloadEligibility, CubbyFfiError> {
        self.run_blocking(|server| {
            classroom_storage::check_mobile_offload_eligibility(server.vault())
        })
        .await
    }

    pub async fn offload_archived_semester_photos(
        &self,
        semester_id: Option<String>,
    ) -> Result<MobileOffloadArchivedPhotosResult, CubbyFfiError> {
        self.run_blocking(move |server| {
            classroom_storage::offload_archived_semester_photos(server.vault(), semester_id)
        })
        .await
    }

    pub async fn clear_local_face_cache(
        &self,
    ) -> Result<MobileClearLocalFaceCacheResult, CubbyFfiError> {
        self.run_blocking(|server| classroom_storage::clear_local_face_cache(server.vault()))
            .await
    }

    // -----------------------------------------------------------------------
    // Embedded MCP Bridge (`McpMode::EmbeddedMobile`)
    // -----------------------------------------------------------------------

    /// Returns the system instructions for `McpMode::EmbeddedMobile`.
    pub fn mcp_instructions(&self) -> String {
        McpServer::instructions_for_mode(McpMode::EmbeddedMobile).to_string()
    }

    /// Returns a JSON array of MCP `ToolDefinition` objects (with `inputSchema` and
    /// `annotations.destructiveHint`) filtered for `McpMode::EmbeddedMobile`.
    pub async fn mcp_list_tools_json(&self) -> Result<String, CubbyFfiError> {
        self.run_blocking(|server| {
            let tools = server.list_tools();
            serde_json::to_string(&tools).map_err(|e| CubbyFfiError::Internal {
                message: format!("Failed to serialize MCP tools: {e}"),
            })
        })
        .await
    }

    /// Invokes a single MCP tool in-process using `McpMode::EmbeddedMobile` and returns the
    /// serialized JSON `ToolCallResult` (`{ "content": [...], "isError": bool }`).
    pub async fn mcp_call_tool_json(
        &self,
        name: String,
        arguments_json: String,
    ) -> Result<String, CubbyFfiError> {
        self.run_blocking(move |server| {
            let trimmed = arguments_json.trim();
            let parsed_args: Value = if trimmed.is_empty() {
                json!({})
            } else {
                serde_json::from_str(trimmed).map_err(|e| CubbyFfiError::Validation {
                    message: format!("Invalid MCP tool arguments JSON: {e}"),
                })?
            };
            let result = server.call_tool(&name, parsed_args);
            serde_json::to_string(&result).map_err(|e| CubbyFfiError::Internal {
                message: format!("Failed to serialize MCP tool result: {e}"),
            })
        })
        .await
    }

    // -----------------------------------------------------------------------
    // Direct School-Copier Printing & Embedded Mobile MCP Print Backend (`ADR-0017`)
    // -----------------------------------------------------------------------

    /// Attaches (or clears) the iOS host callback bridging Keychain-stored printers, out-of-Vault
    /// Office PDF cache lookups, and on-device `PDFKit` preparation into `McpMode::EmbeddedMobile`.
    pub async fn attach_mobile_print_host(
        &self,
        host: Option<Arc<dyn MobilePrintHostCallback>>,
    ) -> Result<(), CubbyFfiError> {
        let vault_path = self.vault_path.clone();
        let state = Arc::clone(&self.state);
        tokio::task::spawn_blocking(move || {
            let mut guard = state.lock().map_err(|_| CubbyFfiError::Internal {
                message: "Mobile engine lock poisoned".to_string(),
            })?;
            guard.print_backend = host
                .map(|cb| Arc::new(FfiMobilePrintBackend::new(cb)) as Arc<dyn MobilePrintBackend>);
            // Re-instantiate McpServer so the new backend takes effect immediately.
            guard.server = None;
            guard.db_identity = None;
            let _ = guard.ensure_server(&vault_path)?;
            Ok(())
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Attach mobile print host task panicked: {e}"),
        })?
    }

    /// Lists all Vault Print Profiles (read-only on iPhone).
    pub async fn list_print_profiles(&self) -> Result<Vec<FfiPrintProfile>, CubbyFfiError> {
        self.run_blocking(|server| printing::list_print_profiles(server.vault()))
            .await
    }

    /// Resolves a Timetable Day, Remaining Week, Lesson, Asset Group, or single Asset into a
    /// deduplicated print batch with effective Print Profile + override settings.
    pub async fn resolve_print_batch(
        &self,
        target: FfiPrintBatchTarget,
    ) -> Result<FfiResolvedPrintBatch, CubbyFfiError> {
        self.run_blocking(move |server| printing::resolve_print_batch(server.vault(), target))
            .await
    }

    /// Persists an Asset's default Print Profile link and sparse overrides into the local Vault.
    pub async fn update_asset_print_defaults(
        &self,
        asset_id: String,
        profile_id: Option<String>,
        overrides: FfiPrintSettingsPatch,
    ) -> Result<AssetDetailView, CubbyFfiError> {
        self.run_blocking(move |server| {
            printing::update_asset_print_defaults(
                server.vault(),
                asset_id.clone(),
                profile_id,
                overrides,
            )?;
            read_models::build_asset_detail_view(server.vault(), &asset_id)
        })
        .await
    }

    /// Marks the weekly `print` Prep Step complete for `asset_ids` in `week_start_date`, returning
    /// the number of Assets whose Prep Step was marked.
    pub async fn mark_print_prep_steps_complete(
        &self,
        week_start_date: String,
        asset_ids: Vec<String>,
    ) -> Result<u32, CubbyFfiError> {
        self.run_blocking(move |server| {
            printing::mark_print_prep_steps_complete(server.vault_mut(), week_start_date, asset_ids)
        })
        .await
    }

    /// Queries live IPP `631` `Get-Printer-Attributes` telemetry for a provisioned printer off
    /// the Vault mutex on Tokio's blocking pool. Never throws on unreachable printers.
    pub async fn query_direct_printer_status(
        &self,
        printer: FfiProvisionedPrinter,
        timeout_ms: Option<u32>,
    ) -> Result<FfiPrinterStatus, CubbyFfiError> {
        init_process_hygiene();
        tokio::task::spawn_blocking(move || {
            printing::query_direct_printer_status(&printer, timeout_ms)
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Direct printer status task panicked: {e}"),
        })
    }

    /// Frames `pdf_bytes` with a PJL + PDF envelope (including provisioned opaque Konica Minolta
    /// auth lines) and streams it over raw TCP `9100` on Tokio's blocking pool.
    pub async fn submit_direct_pjl_pdf_job(
        &self,
        printer: FfiProvisionedPrinter,
        job_name: String,
        settings: FfiPrintSettings,
        pdf_bytes: Vec<u8>,
        timeout_ms: Option<u32>,
    ) -> Result<FfiDirectJobSubmission, CubbyFfiError> {
        init_process_hygiene();
        tokio::task::spawn_blocking(move || {
            printing::submit_direct_pjl_pdf_job(
                &printer,
                &job_name,
                &settings,
                &pdf_bytes,
                timeout_ms,
            )
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Direct PJL+PDF print job task panicked: {e}"),
        })?
    }
}
