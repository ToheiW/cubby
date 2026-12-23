mod lifecycle;
pub mod protocol;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::face_analysis::{
    accept_face_match, commit_enrolment_face_reference, evaluate_activity_face_state,
    inspect_enrolment_image, reconcile_face_cache, FaceAnalysisCoordinator, FaceProgressCallback,
    UnavailableFaceInferencePort,
};
use crate::face_inference::{FaceInferencePort, StdioFaceInferenceWorker, COREML_FACE_MODEL_ID};
use crate::vault::config::VaultConfigStore;
use crate::vault::trash::TrashAdapter;
use crate::vault::{
    detect_default_legacy_sources, detect_default_legacy_sources_in_home, BundleExportResult,
    BundlePdfRenderer, FaceCachePurgeResult, StubBundlePdfRenderer, Vault, VaultError,
};

pub use protocol::{
    AssetPickerInput, AssetPickerResult, StartupVaultState, VaultMutation, VaultMutationReply,
    VaultQuery, VaultQueryReply, VaultReply, VaultRequest, VaultSessionCmd, VaultSessionReply,
    VaultSnapshot, VaultSnapshotInput,
};

pub struct VaultSession {
    pub(super) vault: Arc<Mutex<Option<Vault>>>,
    pub(super) config_store: VaultConfigStore,
    pub(super) export_dir: PathBuf,
    pub(super) face_cache_path: PathBuf,
    pub(super) trash: Arc<dyn TrashAdapter>,
    pub(super) face_inference: Arc<dyn FaceInferencePort>,
    pub(super) face_coordinator: FaceAnalysisCoordinator,
    pub(super) bundle_pdf_renderer: Arc<dyn BundlePdfRenderer>,
    pub(super) export_date_override: Option<String>,
    pub(super) legacy_home_override: Option<PathBuf>,
}

fn default_face_inference_port() -> Arc<dyn FaceInferencePort> {
    match StdioFaceInferenceWorker::discover() {
        Ok(worker) => Arc::new(worker),
        Err(err) => Arc::new(UnavailableFaceInferencePort::new(err.to_string())),
    }
}

impl VaultSession {
    pub fn new(config_dir: PathBuf, export_dir: PathBuf, trash: Arc<dyn TrashAdapter>) -> Self {
        let face_cache_path = config_dir.join("face_cache.db");
        Self {
            vault: Arc::new(Mutex::new(None)),
            config_store: VaultConfigStore::new(config_dir),
            export_dir,
            face_cache_path,
            trash,
            face_inference: default_face_inference_port(),
            face_coordinator: FaceAnalysisCoordinator::new(),
            bundle_pdf_renderer: Arc::new(StubBundlePdfRenderer),
            export_date_override: None,
            legacy_home_override: None,
        }
    }

    pub fn with_face_cache_path(mut self, face_cache_path: PathBuf) -> Self {
        self.face_cache_path = face_cache_path;
        self
    }

    pub fn with_face_inference(mut self, face_inference: Arc<dyn FaceInferencePort>) -> Self {
        self.face_inference = face_inference;
        self
    }

    pub fn with_bundle_pdf_renderer(mut self, renderer: Arc<dyn BundlePdfRenderer>) -> Self {
        self.bundle_pdf_renderer = renderer;
        self
    }

    pub fn set_face_progress_callback(&self, cb: Option<FaceProgressCallback>) {
        self.face_coordinator.set_progress_callback(cb);
    }

    pub fn face_cache_path(&self) -> &Path {
        &self.face_cache_path
    }

    pub fn with_export_date_override(mut self, export_date: Option<String>) -> Self {
        self.export_date_override = export_date;
        self
    }

    pub fn with_legacy_home_override(mut self, legacy_home: Option<PathBuf>) -> Self {
        self.legacy_home_override = legacy_home;
        self
    }

    pub fn set_legacy_home_override(&mut self, legacy_home: Option<PathBuf>) {
        self.legacy_home_override = legacy_home;
    }

    pub fn execute(&self, request: VaultRequest) -> Result<VaultReply, VaultError> {
        match request {
            VaultRequest::Session(cmd) => self.execute_session(cmd).map(VaultReply::Session),
            VaultRequest::Query(query) => self.execute_query(query).map(VaultReply::Query),
            VaultRequest::Mutate(mutation) => self.execute_mutation(mutation).map(VaultReply::Mutate),
        }
    }

    pub fn get_asset(&self, asset_id: &str) -> Result<crate::vault::Asset, VaultError> {
        self.with_vault(|vault| vault.get_asset(asset_id))
    }

    pub fn get_asset_group(&self, group_id: &str) -> Result<crate::vault::AssetGroup, VaultError> {
        self.with_vault(|vault| vault.get_asset_group(group_id))
    }

    pub fn resolve_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        self.with_vault(|vault| vault.resolve_asset_path(asset_id))
    }

    pub fn resolve_office_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        self.with_vault(|vault| vault.resolve_office_asset_path(asset_id))
    }

    pub fn resolve_pdf_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        self.with_vault(|vault| vault.resolve_pdf_asset_path(asset_id))
    }

    pub fn resolve_inbox_dir_path(&self) -> Result<PathBuf, VaultError> {
        self.with_vault(|vault| vault.resolve_inbox_dir_path())
    }

    pub fn resolve_inbox_file_path(&self, relative_path: &str) -> Result<PathBuf, VaultError> {
        self.with_vault(|vault| vault.resolve_inbox_file_path(relative_path))
    }

    pub fn resolve_inbox_office_file_path(
        &self,
        relative_path: &str,
    ) -> Result<PathBuf, VaultError> {
        self.with_vault(|vault| vault.resolve_inbox_office_file_path(relative_path))
    }

    pub fn resolve_student_avatar_path(&self, student_id: &str) -> Result<Option<PathBuf>, VaultError> {
        self.with_vault(|vault| vault.resolve_student_avatar_path(student_id))
    }

    pub fn resolve_classroom_avatar_path(
        &self,
        relative_path: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        self.with_vault(|vault| vault.resolve_classroom_avatar_path(relative_path))
    }

    pub fn resolve_classroom_photo_media_path(
        &self,
        relative_path: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        self.with_vault(|vault| vault.resolve_classroom_photo_media_path(relative_path))
    }

    pub fn resolve_classroom_photo_path(
        &self,
        photo_id: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        self.with_vault(|vault| vault.resolve_classroom_photo_path(photo_id))
    }

    pub fn resolve_photo_activity_cover_path(
        &self,
        activity_id: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        self.with_vault(|vault| vault.resolve_photo_activity_cover_path(activity_id))
    }

    pub fn resolve_face_enrolment_path(
        &self,
        reference_id: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        self.with_vault(|vault| vault.resolve_face_enrolment_path(reference_id))
    }

    pub fn reconcile_face_cache(&self) -> Result<FaceCachePurgeResult, VaultError> {
        let active_model_id = self.face_inference.model_id().ok();
        self.with_vault(|vault| {
            let Some(cache_arc) = vault.face_cache() else {
                return Ok(FaceCachePurgeResult::default());
            };
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            reconcile_face_cache(vault, &mut cache, active_model_id.as_deref())
                .map(|result| result.purge)
        })
    }

    pub fn list_asset_group_member_ids(&self, group_id: &str) -> Result<Vec<String>, VaultError> {
        self.with_vault(|vault| vault.list_asset_group_member_ids(group_id))
    }

    pub fn data_version(&self) -> Result<Option<i64>, VaultError> {
        let guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
        match guard.as_ref() {
            Some(vault) => vault.data_version().map(Some),
            None => Ok(None),
        }
    }

    pub fn active_vault_root(&self) -> Result<Option<PathBuf>, VaultError> {
        let guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
        Ok(guard.as_ref().map(|vault| vault.root().to_path_buf()))
    }

    pub fn active_vault_sync_state(
        &self,
    ) -> Result<Option<(PathBuf, String, Vec<crate::vault::SyncPeer>)>, VaultError> {
        let guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
        match guard.as_ref() {
            Some(vault) => {
                let meta = vault.sync_meta()?;
                let peers = vault.list_sync_peers()?;
                Ok(Some((vault.root().to_path_buf(), meta.vault_id, peers)))
            }
            None => Ok(None),
        }
    }

    fn execute_query(&self, query: VaultQuery) -> Result<VaultQueryReply, VaultError> {
        match query {
            VaultQuery::ListLessons { input } => self
                .with_vault(|vault| vault.list_lessons(input))
                .map(|data| VaultQueryReply::ListLessons { data }),
            VaultQuery::GetLessonDetails { lesson_ids } => self
                .with_vault(|vault| vault.get_lesson_details(&lesson_ids))
                .map(|data| VaultQueryReply::GetLessonDetails { data }),
            VaultQuery::ListAssetLessons { asset_id } => self
                .with_vault(|vault| vault.list_asset_lessons(&asset_id))
                .map(|data| VaultQueryReply::ListAssetLessons { data }),
            VaultQuery::CheckFileDuplicates { source_paths } => self
                .with_vault_mut(|vault| vault.check_file_duplicates(&source_paths))
                .map(|data| VaultQueryReply::CheckFileDuplicates { data }),
            VaultQuery::InspectAssetReplacement { input } => self
                .with_vault_mut(|vault| {
                    vault.inspect_asset_replacement(&input.asset_id, input.source.into())
                })
                .map(|data| VaultQueryReply::InspectAssetReplacement { data }),
            VaultQuery::ListAssetGroups { input } => self
                .with_vault(|vault| vault.list_asset_groups(input))
                .map(|data| VaultQueryReply::ListAssetGroups { data }),
            VaultQuery::ListAssetGroupLessons { group_id } => self
                .with_vault(|vault| vault.list_asset_group_lessons(&group_id))
                .map(|data| VaultQueryReply::ListAssetGroupLessons { data }),
            VaultQuery::GetVaultSnapshot { input } => self
                .with_vault(|vault| vault.get_vault_snapshot(input))
                .map(|data| VaultQueryReply::GetVaultSnapshot { data }),
            VaultQuery::GetAssetPickerItems { input } => self
                .with_vault(|vault| vault.get_asset_picker_items(input))
                .map(|data| VaultQueryReply::GetAssetPickerItems { data }),
            VaultQuery::GetTimetableLibraryItems { input } => self
                .with_vault(|vault| vault.get_timetable_library_items(input))
                .map(|data| VaultQueryReply::GetTimetableLibraryItems { data }),
            VaultQuery::ListPrintProfiles => self
                .with_vault(|vault| vault.list_print_profiles())
                .map(|data| VaultQueryReply::ListPrintProfiles { data }),
            VaultQuery::ResolvePrintBatch { input } => self
                .with_vault(|vault| vault.resolve_print_batch(input))
                .map(|data| VaultQueryReply::ResolvePrintBatch { data }),
            VaultQuery::GetTimetableWeekPrepChecklist { week_start_date } => self
                .with_vault(|vault| {
                    vault.get_timetable_week_prep_checklist(week_start_date.as_deref())
                })
                .map(|data| VaultQueryReply::GetTimetableWeekPrepChecklist { data }),
            VaultQuery::ListCalendarEvents { filter } => self
                .with_vault(|vault| vault.list_calendar_events_filtered(filter))
                .map(|data| VaultQueryReply::ListCalendarEvents { data }),
            VaultQuery::ListCalendarTodos { filter } => self
                .with_vault(|vault| vault.list_calendar_todos_filtered(filter))
                .map(|data| VaultQueryReply::ListCalendarTodos { data }),
            VaultQuery::SearchCommandPalette { input } => self
                .with_vault(|vault| vault.search_command_palette(input))
                .map(|data| VaultQueryReply::SearchCommandPalette { data }),
            VaultQuery::GetClassroomWorkspace { input } => self
                .with_vault(|vault| vault.get_classroom_workspace(input))
                .map(|data| VaultQueryReply::GetClassroomWorkspace { data }),
            VaultQuery::GetStudentInspectorDetail {
                student_id,
                as_of_date,
            } => self
                .with_vault(|vault| {
                    vault.get_student_inspector_detail(&student_id, as_of_date.as_deref())
                })
                .map(|data| VaultQueryReply::GetStudentInspectorDetail { data }),
            VaultQuery::ListObservations { filter } => self
                .with_vault(|vault| vault.list_observations(&filter))
                .map(|data| VaultQueryReply::ListObservations { data }),
            VaultQuery::ListLessonReflections { filter } => self
                .with_vault(|vault| vault.list_lesson_reflections(&filter))
                .map(|data| VaultQueryReply::ListLessonReflections { data }),
            VaultQuery::GetLessonRecentReflections { input } => self
                .with_vault(|vault| vault.get_lesson_recent_reflections(input))
                .map(|data| VaultQueryReply::GetLessonRecentReflections { data }),
            VaultQuery::GetClassPulse { class_id } => self
                .with_vault(|vault| vault.get_class_pulse(&class_id))
                .map(|data| VaultQueryReply::GetClassPulse { data }),
            VaultQuery::GetPlanningInsights { input } => self
                .with_vault(|vault| vault.get_planning_insights(input))
                .map(|data| VaultQueryReply::GetPlanningInsights { data }),
            VaultQuery::GetOpenCoverageRadar { input } => self
                .with_vault(|vault| vault.get_open_coverage_radar(input))
                .map(|data| VaultQueryReply::GetOpenCoverageRadar { data }),
            VaultQuery::GetStudentPeekDetail { input } => self
                .with_vault(|vault| vault.get_student_peek_detail(input))
                .map(|data| VaultQueryReply::GetStudentPeekDetail { data }),
            VaultQuery::AnalyzeQuickCapture { input } => self
                .with_vault(|vault| vault.analyze_quick_capture(input))
                .map(|data| VaultQueryReply::AnalyzeQuickCapture { data }),
            VaultQuery::ListUnsortedNotes { class_id } => self
                .with_vault(|vault| vault.list_unsorted_notes(&class_id))
                .map(|data| VaultQueryReply::ListUnsortedNotes { data }),
            VaultQuery::ListReportCycles { class_id } => self
                .with_vault(|vault| vault.list_class_report_cycles(&class_id))
                .map(|data| VaultQueryReply::ListReportCycles { data }),
            VaultQuery::GetMonthlyReportDetail { report_id } => self
                .with_vault(|vault| vault.get_monthly_report_detail(&report_id))
                .map(|data| VaultQueryReply::GetMonthlyReportDetail { data }),
            VaultQuery::ListSemesters { include_archived } => self
                .with_vault(|vault| vault.list_semesters(include_archived))
                .map(|data| VaultQueryReply::ListSemesters { data }),
            VaultQuery::GetPhotoActivitiesOverview { input } => self
                .with_vault(|vault| vault.get_photo_activities_overview(input))
                .map(|data| VaultQueryReply::GetPhotoActivitiesOverview { data }),
            VaultQuery::GetPhotoActivityDetail { activity_id } => self
                .with_vault(|vault| vault.get_photo_activity_detail(&activity_id))
                .map(|data| VaultQueryReply::GetPhotoActivityDetail { data }),
            VaultQuery::GetSemesterPhotoReportsOverview { input } => self
                .with_vault(|vault| vault.get_semester_photo_reports_overview(input))
                .map(|data| VaultQueryReply::GetSemesterPhotoReportsOverview { data }),
            VaultQuery::GetStudentPhotoReportPicker {
                student_id,
                semester_id,
            } => self
                .with_vault(|vault| vault.get_student_photo_report_picker(&student_id, &semester_id))
                .map(|data| VaultQueryReply::GetStudentPhotoReportPicker { data }),
            VaultQuery::GetActivityFaceState { activity_id } => {
                let model_id = self
                    .face_inference
                    .model_id()
                    .unwrap_or_else(|_| COREML_FACE_MODEL_ID.to_string());
                self.with_vault(|vault| {
                    let cache_arc = vault.face_cache().ok_or_else(|| {
                        VaultError::Validation(
                            "Device-local FaceCache is not initialized.".to_string(),
                        )
                    })?;
                    let cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
                    evaluate_activity_face_state(vault, &cache, &activity_id, &model_id)
                })
                .map(|data| VaultQueryReply::GetActivityFaceState { data })
            }
            VaultQuery::InspectEnrolmentImage { source_path } => {
                inspect_enrolment_image(self.face_inference.as_ref(), Path::new(&source_path))
                    .map(|data| VaultQueryReply::InspectEnrolmentImage { data })
            }
            VaultQuery::GetClassroomStorageSummary => self
                .with_vault(|vault| vault.classroom_storage_summary())
                .map(|data| VaultQueryReply::GetClassroomStorageSummary { data }),
            VaultQuery::GetPruneSemesterPreview { semester_id } => self
                .with_vault(|vault| vault.preview_prune_semester_photos(&semester_id))
                .map(|data| VaultQueryReply::GetPruneSemesterPreview { data }),
            VaultQuery::DetectDefaultLegacySources => {
                let data = match &self.legacy_home_override {
                    Some(home) => detect_default_legacy_sources_in_home(home),
                    None => detect_default_legacy_sources(),
                };
                Ok(VaultQueryReply::DetectDefaultLegacySources { data })
            }
            VaultQuery::PreviewLegacyImport { input } => self
                .with_vault(|vault| vault.preview_legacy_import(input))
                .map(|data| VaultQueryReply::PreviewLegacyImport { data }),
        }
    }

    fn execute_mutation(&self, mutation: VaultMutation) -> Result<VaultMutationReply, VaultError> {
        match mutation {
            VaultMutation::CreateTheme { input } => self
                .with_vault(|vault| vault.create_theme(input))
                .map(|data| VaultMutationReply::CreateTheme { data }),
            VaultMutation::UpdateTheme { input } => self
                .with_vault(|vault| vault.update_theme(input))
                .map(|data| VaultMutationReply::UpdateTheme { data }),
            VaultMutation::ReorderThemes { ordered_ids } => self
                .with_vault_mut(|vault| vault.reorder_themes(&ordered_ids))
                .map(|data| VaultMutationReply::ReorderThemes { data }),
            VaultMutation::DeleteTheme { id } => self
                .with_vault(|vault| vault.delete_theme(&id))
                .map(|data| VaultMutationReply::DeleteTheme { data }),

            VaultMutation::CreateLesson { input } => self
                .with_vault_mut(|vault| vault.create_lesson(input))
                .map(|data| VaultMutationReply::CreateLesson { data }),
            VaultMutation::CreateLessonFromAssets { input } => self
                .with_vault_mut(|vault| vault.create_lesson_from_assets(input))
                .map(|data| VaultMutationReply::CreateLessonFromAssets { data }),
            VaultMutation::UpdateLesson { input } => self
                .with_vault(|vault| vault.update_lesson(input))
                .map(|data| VaultMutationReply::UpdateLesson { data }),
            VaultMutation::SetLessonThemes {
                lesson_id,
                theme_ids,
            } => self
                .with_vault_mut(|vault| vault.set_lesson_themes(&lesson_id, &theme_ids))
                .map(|data| VaultMutationReply::SetLessonThemes { data }),
            VaultMutation::SetLessonCoverAsset {
                lesson_id,
                asset_id,
            } => self
                .with_vault(|vault| vault.set_lesson_cover_asset(&lesson_id, asset_id.as_deref()))
                .map(|data| VaultMutationReply::SetLessonCoverAsset { data }),
            VaultMutation::DeleteLesson { id } => self
                .with_vault(|vault| vault.delete_lesson(&id))
                .map(|data| VaultMutationReply::DeleteLesson { data }),

            VaultMutation::AttachTagToLesson { lesson_id, name } => self
                .with_vault_mut(|vault| vault.attach_tag_to_lesson(&lesson_id, &name))
                .map(|data| VaultMutationReply::AttachTagToLesson { data }),
            VaultMutation::DetachTagFromLesson { lesson_id, tag_id } => self
                .with_vault_mut(|vault| vault.detach_tag_from_lesson(&lesson_id, &tag_id))
                .map(|data| VaultMutationReply::DetachTagFromLesson { data }),
            VaultMutation::AttachTagToAsset { asset_id, name } => self
                .with_vault_mut(|vault| vault.attach_tag_to_asset(&asset_id, &name))
                .map(|data| VaultMutationReply::AttachTagToAsset { data }),
            VaultMutation::DetachTagFromAsset { asset_id, tag_id } => self
                .with_vault_mut(|vault| vault.detach_tag_from_asset(&asset_id, &tag_id))
                .map(|data| VaultMutationReply::DetachTagFromAsset { data }),

            VaultMutation::AddProp { lesson_id, label } => self
                .with_vault(|vault| vault.add_prop(&lesson_id, &label))
                .map(|data| VaultMutationReply::AddProp { data }),
            VaultMutation::UpdateProp { id, label } => self
                .with_vault(|vault| vault.update_prop(&id, &label))
                .map(|data| VaultMutationReply::UpdateProp { data }),
            VaultMutation::ReorderProps {
                lesson_id,
                ordered_ids,
            } => self
                .with_vault_mut(|vault| vault.reorder_props(&lesson_id, &ordered_ids))
                .map(|data| VaultMutationReply::ReorderProps { data }),
            VaultMutation::DeleteProp { id } => self
                .with_vault(|vault| vault.delete_prop(&id))
                .map(|data| VaultMutationReply::DeleteProp { data }),

            VaultMutation::CreateTextAsset { input } => self
                .with_vault_mut(|vault| vault.create_text_asset(input))
                .map(|data| VaultMutationReply::CreateTextAsset { data }),
            VaultMutation::ImportFileAssets { input } => self
                .with_vault_mut(|vault| vault.import_file_assets(input))
                .map(|data| VaultMutationReply::ImportFileAssets { data }),
            VaultMutation::UpdateAsset { input } => self
                .with_vault(|vault| vault.update_asset(input))
                .map(|data| VaultMutationReply::UpdateAsset { data }),
            VaultMutation::SetAssetThemes {
                asset_id,
                theme_ids,
            } => self
                .with_vault_mut(|vault| vault.set_asset_themes(&asset_id, &theme_ids))
                .map(|data| VaultMutationReply::SetAssetThemes { data }),
            VaultMutation::LinkAssetsToLesson {
                lesson_id,
                asset_ids,
            } => self
                .with_vault_mut(|vault| vault.link_assets_to_lesson(&lesson_id, &asset_ids))
                .map(|data| VaultMutationReply::LinkAssetsToLesson { data }),
            VaultMutation::UnlinkAssetFromLesson {
                lesson_id,
                asset_id,
            } => self
                .with_vault_mut(|vault| vault.unlink_asset_from_lesson(&lesson_id, &asset_id))
                .map(|data| VaultMutationReply::UnlinkAssetFromLesson { data }),
            VaultMutation::BulkUpdateAssetMetadata { input } => self
                .with_vault_mut(|vault| vault.bulk_update_asset_metadata(input))
                .map(|data| VaultMutationReply::BulkUpdateAssetMetadata { data }),
            VaultMutation::TrashOriginalFiles { paths } => {
                let path_bufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
                self.with_vault(|vault| vault.trash_original_files(&path_bufs))
                    .map(|data| VaultMutationReply::TrashOriginalFiles { data })
            }
            VaultMutation::DeleteAsset { asset_id } => self
                .with_vault_mut(|vault| vault.delete_asset(&asset_id))
                .map(|_| VaultMutationReply::DeleteAsset { data: () }),

            VaultMutation::CreateAssetGroup { input } => self
                .with_vault_mut(|vault| vault.create_asset_group(input))
                .map(|data| VaultMutationReply::CreateAssetGroup { data }),
            VaultMutation::UpdateAssetGroup { input } => self
                .with_vault(|vault| vault.update_asset_group(input))
                .map(|data| VaultMutationReply::UpdateAssetGroup { data }),
            VaultMutation::SetAssetGroupThemes {
                group_id,
                theme_ids,
            } => self
                .with_vault_mut(|vault| vault.set_asset_group_themes(&group_id, &theme_ids))
                .map(|data| VaultMutationReply::SetAssetGroupThemes { data }),
            VaultMutation::AttachTagToAssetGroup { group_id, name } => self
                .with_vault_mut(|vault| vault.attach_tag_to_asset_group(&group_id, &name))
                .map(|data| VaultMutationReply::AttachTagToAssetGroup { data }),
            VaultMutation::DetachTagFromAssetGroup { group_id, tag_id } => self
                .with_vault_mut(|vault| vault.detach_tag_from_asset_group(&group_id, &tag_id))
                .map(|data| VaultMutationReply::DetachTagFromAssetGroup { data }),
            VaultMutation::AddAssetsToGroup {
                group_id,
                asset_ids,
            } => self
                .with_vault_mut(|vault| vault.add_assets_to_group(&group_id, &asset_ids))
                .map(|data| VaultMutationReply::AddAssetsToGroup { data }),
            VaultMutation::ReorderAssetGroupMembers {
                group_id,
                ordered_ids,
            } => self
                .with_vault_mut(|vault| vault.reorder_asset_group_members(&group_id, &ordered_ids))
                .map(|data| VaultMutationReply::ReorderAssetGroupMembers { data }),
            VaultMutation::SetAssetGroupCover { group_id, asset_id } => self
                .with_vault(|vault| vault.set_asset_group_cover(&group_id, asset_id.as_deref()))
                .map(|data| VaultMutationReply::SetAssetGroupCover { data }),
            VaultMutation::RemoveAssetFromGroup { group_id, asset_id } => self
                .with_vault_mut(|vault| vault.remove_asset_from_group(&group_id, &asset_id))
                .map(|data| VaultMutationReply::RemoveAssetFromGroup { data }),
            VaultMutation::UngroupAssetGroup { group_id } => self
                .with_vault_mut(|vault| vault.ungroup_asset_group(&group_id))
                .map(|data| VaultMutationReply::UngroupAssetGroup { data }),
            VaultMutation::DeleteAssetGroup {
                group_id,
                delete_assets,
            } => self
                .with_vault_mut(|vault| vault.delete_asset_group(&group_id, delete_assets))
                .map(|data| VaultMutationReply::DeleteAssetGroup { data }),
            VaultMutation::LinkAssetGroupsToLesson {
                lesson_id,
                group_ids,
            } => self
                .with_vault_mut(|vault| vault.link_asset_groups_to_lesson(&lesson_id, &group_ids))
                .map(|data| VaultMutationReply::LinkAssetGroupsToLesson { data }),
            VaultMutation::UnlinkAssetGroupFromLesson {
                lesson_id,
                group_id,
            } => self
                .with_vault_mut(|vault| vault.unlink_asset_group_from_lesson(&lesson_id, &group_id))
                .map(|data| VaultMutationReply::UnlinkAssetGroupFromLesson { data }),

            VaultMutation::ExportBundleZip { lesson_ids } => self
                .export_bundle_zip(&lesson_ids)
                .map(|data| VaultMutationReply::ExportBundleZip { data }),

            VaultMutation::AddToInbox { input } => self
                .with_vault(|vault| vault.add_to_inbox(input))
                .map(|data| VaultMutationReply::AddToInbox { data }),
            VaultMutation::FileInboxItems { input } => self
                .with_vault_mut(|vault| vault.file_inbox_items(input))
                .map(|data| VaultMutationReply::FileInboxItems { data }),
            VaultMutation::TrashInboxItems { relative_paths } => self
                .with_vault(|vault| vault.trash_inbox_items(&relative_paths))
                .map(|data| VaultMutationReply::TrashInboxItems { data }),
            VaultMutation::ReuseExistingAsset { input } => self
                .with_vault_mut(|vault| vault.reuse_existing_asset(input))
                .map(|data| VaultMutationReply::ReuseExistingAsset { data }),
            VaultMutation::ReplaceAssetFile { input } => self
                .with_vault_mut(|vault| {
                    vault.replace_asset_file(
                        &input.asset_id,
                        input.source.into(),
                        input.reset_prep_progress,
                    )
                })
                .map(|data| VaultMutationReply::ReplaceAssetFile { data }),

            VaultMutation::SaveScheduleTemplate { input } => self
                .with_vault_mut(|vault| vault.save_schedule_template(input))
                .map(|data| VaultMutationReply::SaveScheduleTemplate { data }),
            VaultMutation::SetTimetableWeekNote { input } => self
                .with_vault_mut(|vault| vault.set_timetable_week_note(input))
                .map(|data| VaultMutationReply::SetTimetableWeekNote { data }),
            VaultMutation::SetTimetableDayOff { input } => self
                .with_vault_mut(|vault| vault.set_timetable_day_off(input))
                .map(|data| VaultMutationReply::SetTimetableDayOff { data }),
            VaultMutation::ToggleTimetableExtraDay { input } => self
                .with_vault_mut(|vault| vault.toggle_timetable_extra_day(input))
                .map(|data| VaultMutationReply::ToggleTimetableExtraDay { data }),
            VaultMutation::UpsertTimetableWeekRow { input } => self
                .with_vault_mut(|vault| vault.upsert_timetable_week_row(input))
                .map(|data| VaultMutationReply::UpsertTimetableWeekRow { data }),
            VaultMutation::HideTimetableWeekRow { input } => self
                .with_vault_mut(|vault| vault.hide_timetable_week_row(input))
                .map(|data| VaultMutationReply::HideTimetableWeekRow { data }),
            VaultMutation::RestoreTimetableWeekRow { input } => self
                .with_vault_mut(|vault| vault.restore_timetable_week_row(input))
                .map(|data| VaultMutationReply::RestoreTimetableWeekRow { data }),
            VaultMutation::ReorderTimetableWeekRows { input } => self
                .with_vault_mut(|vault| vault.reorder_timetable_week_rows(input))
                .map(|data| VaultMutationReply::ReorderTimetableWeekRows { data }),
            VaultMutation::AddTimetableSlotItem { input } => self
                .with_vault_mut(|vault| vault.add_timetable_slot_item(input))
                .map(|data| VaultMutationReply::AddTimetableSlotItem { data }),
            VaultMutation::AddTimetableUnscheduledItem { input } => self
                .with_vault_mut(|vault| vault.add_timetable_unscheduled_item(input))
                .map(|data| VaultMutationReply::AddTimetableUnscheduledItem { data }),
            VaultMutation::MoveTimetableItem { input } => self
                .with_vault_mut(|vault| vault.move_timetable_item(input))
                .map(|data| VaultMutationReply::MoveTimetableItem { data }),
            VaultMutation::RemoveTimetableItem { placement_id } => self
                .with_vault_mut(|vault| vault.remove_timetable_item(&placement_id))
                .map(|data| VaultMutationReply::RemoveTimetableItem { data }),
            VaultMutation::UpdateTimetableSlot { input } => self
                .with_vault_mut(|vault| vault.update_timetable_slot(input))
                .map(|data| VaultMutationReply::UpdateTimetableSlot { data }),
            VaultMutation::ApplyScheduleTemplateToWeek { week_start_date } => self
                .with_vault_mut(|vault| vault.apply_schedule_template_to_week(&week_start_date))
                .map(|data| VaultMutationReply::ApplyScheduleTemplateToWeek { data }),
            VaultMutation::CopyPreviousTimetableWeek { week_start_date } => self
                .with_vault_mut(|vault| vault.copy_previous_timetable_week(&week_start_date))
                .map(|data| VaultMutationReply::CopyPreviousTimetableWeek { data }),
            VaultMutation::ExportTimetableWeekBundle { week_start_date } => self
                .export_timetable_week_bundle(&week_start_date)
                .map(|data| VaultMutationReply::ExportTimetableWeekBundle { data }),

            VaultMutation::CreatePrintProfile { input } => self
                .with_vault(|vault| vault.create_print_profile(input))
                .map(|data| VaultMutationReply::CreatePrintProfile { data }),
            VaultMutation::UpdatePrintProfile { input } => self
                .with_vault(|vault| vault.update_print_profile(input))
                .map(|data| VaultMutationReply::UpdatePrintProfile { data }),
            VaultMutation::DeletePrintProfile { id } => self
                .with_vault(|vault| vault.delete_print_profile(&id))
                .map(|data| VaultMutationReply::DeletePrintProfile { data }),
            VaultMutation::UpdateAssetPrintSettings { input } => self
                .with_vault(|vault| vault.update_asset_print_settings(input))
                .map(|data| VaultMutationReply::UpdateAssetPrintSettings { data }),

            VaultMutation::UpdateAssetPrepConfig { input } => self
                .with_vault_mut(|vault| vault.update_asset_prep_config(input))
                .map(|data| VaultMutationReply::UpdateAssetPrepConfig { data }),
            VaultMutation::SetWeekAssetPrepStep { input } => self
                .with_vault_mut(|vault| vault.set_week_asset_prep_step(input))
                .map(|data| VaultMutationReply::SetWeekAssetPrepStep { data }),
            VaultMutation::SetWeekAssetPrepStepsBatch { input } => self
                .with_vault_mut(|vault| {
                    vault.set_week_asset_prep_steps_batch(&input.week_start_date, &input.updates)
                })
                .map(|data| VaultMutationReply::SetWeekAssetPrepStepsBatch { data }),
            VaultMutation::ToggleWeekAssetPrepStep { input } => self
                .with_vault_mut(|vault| vault.toggle_week_asset_prep_step(input))
                .map(|data| VaultMutationReply::ToggleWeekAssetPrepStep { data }),
            VaultMutation::UpdateWeekAssetPrepSteps { input } => self
                .with_vault_mut(|vault| vault.update_week_asset_prep_steps(input))
                .map(|data| VaultMutationReply::UpdateWeekAssetPrepSteps { data }),
            VaultMutation::MarkWeekAssetsPrinted { input } => self
                .with_vault_mut(|vault| vault.mark_week_assets_printed(input))
                .map(|data| VaultMutationReply::MarkWeekAssetsPrinted { data }),

            VaultMutation::CreateCalendarEvent { input } => self
                .with_vault(|vault| vault.create_calendar_event(input))
                .map(|data| VaultMutationReply::CreateCalendarEvent { data }),
            VaultMutation::UpdateCalendarEvent { input } => self
                .with_vault(|vault| vault.update_calendar_event(input))
                .map(|data| VaultMutationReply::UpdateCalendarEvent { data }),
            VaultMutation::DeleteCalendarEvent { input } => self
                .with_vault_mut(|vault| vault.delete_calendar_event(input))
                .map(|data| VaultMutationReply::DeleteCalendarEvent { data }),
            VaultMutation::DuplicateCalendarEvent { id } => self
                .with_vault(|vault| vault.duplicate_calendar_event(&id))
                .map(|data| VaultMutationReply::DuplicateCalendarEvent { data }),
            VaultMutation::CreateCalendarTodo { input } => self
                .with_vault(|vault| vault.create_calendar_todo(input))
                .map(|data| VaultMutationReply::CreateCalendarTodo { data }),
            VaultMutation::UpdateCalendarTodo { input } => self
                .with_vault(|vault| vault.update_calendar_todo(input))
                .map(|data| VaultMutationReply::UpdateCalendarTodo { data }),
            VaultMutation::SetCalendarTodoCompleted { input } => self
                .with_vault(|vault| vault.set_calendar_todo_completed(input))
                .map(|data| VaultMutationReply::SetCalendarTodoCompleted { data }),
            VaultMutation::ReorderCalendarTodos { input } => self
                .with_vault_mut(|vault| vault.reorder_calendar_todos(input))
                .map(|data| VaultMutationReply::ReorderCalendarTodos { data }),
            VaultMutation::DeleteCalendarTodo { id } => self
                .with_vault(|vault| vault.delete_calendar_todo(&id))
                .map(|data| VaultMutationReply::DeleteCalendarTodo { data }),
            VaultMutation::ClearCompletedCalendarTodos => self
                .with_vault(|vault| vault.clear_completed_calendar_todos())
                .map(|data| VaultMutationReply::ClearCompletedCalendarTodos { data }),

            VaultMutation::CreateClass { input } => self
                .with_vault_mut(|vault| vault.create_class_with_starter_sections(input))
                .map(|data| VaultMutationReply::CreateClass { data }),
            VaultMutation::CreateClassWithStudents { input } => self
                .with_vault_mut(|vault| vault.create_class_with_students(input))
                .map(|data| VaultMutationReply::CreateClassWithStudents { data }),
            VaultMutation::UpdateClass { input } => self
                .with_vault_mut(|vault| vault.update_class(input))
                .map(|data| VaultMutationReply::UpdateClass { data }),
            VaultMutation::SetClassArchived { class_id, archived } => self
                .with_vault_mut(|vault| vault.set_class_archived(&class_id, archived))
                .map(|data| VaultMutationReply::SetClassArchived { data }),
            VaultMutation::DeleteClass { class_id } => self
                .with_vault_mut(|vault| vault.delete_class(&class_id))
                .map(|data| VaultMutationReply::DeleteClass { data }),
            VaultMutation::CreateStudent { input } => self
                .with_vault_mut(|vault| vault.create_student(input))
                .map(|data| VaultMutationReply::CreateStudent { data }),
            VaultMutation::UpdateStudent { input } => self
                .with_vault_mut(|vault| vault.update_student(input))
                .map(|data| VaultMutationReply::UpdateStudent { data }),
            VaultMutation::SetStudentActive { student_id, active } => self
                .with_vault_mut(|vault| vault.set_student_active(&student_id, active))
                .map(|data| VaultMutationReply::SetStudentActive { data }),
            VaultMutation::SetStudentAvatarFromFile {
                student_id,
                source_path,
            } => self
                .with_vault_mut(|vault| {
                    vault.set_student_avatar_from_file(&student_id, std::path::Path::new(&source_path))
                })
                .map(|data| VaultMutationReply::SetStudentAvatarFromFile { data }),
            VaultMutation::ClearStudentAvatar { student_id } => self
                .with_vault_mut(|vault| vault.clear_student_avatar(&student_id))
                .map(|data| VaultMutationReply::ClearStudentAvatar { data }),
            VaultMutation::DeleteStudent { student_id } => self
                .with_vault_mut(|vault| vault.delete_student(&student_id))
                .map(|data| VaultMutationReply::DeleteStudent { data }),
            VaultMutation::CreateLearningDomain { input } => self
                .with_vault_mut(|vault| vault.create_learning_domain(input))
                .map(|data| VaultMutationReply::CreateLearningDomain { data }),
            VaultMutation::UpdateLearningDomain { input } => self
                .with_vault_mut(|vault| vault.update_learning_domain(input))
                .map(|data| VaultMutationReply::UpdateLearningDomain { data }),
            VaultMutation::DeleteLearningDomain { domain_id } => self
                .with_vault_mut(|vault| vault.delete_learning_domain(&domain_id))
                .map(|data| VaultMutationReply::DeleteLearningDomain { data }),
            VaultMutation::CreateReportSection { input } => self
                .with_vault_mut(|vault| vault.create_report_section(input))
                .map(|data| VaultMutationReply::CreateReportSection { data }),
            VaultMutation::UpdateReportSection { input } => self
                .with_vault_mut(|vault| vault.update_report_section(input))
                .map(|data| VaultMutationReply::UpdateReportSection { data }),
            VaultMutation::SetReportSectionDomains {
                section_id,
                domain_ids,
            } => self
                .with_vault_mut(|vault| vault.set_report_section_domains(&section_id, &domain_ids))
                .map(|data| VaultMutationReply::SetReportSectionDomains { data }),
            VaultMutation::ReorderReportSections {
                class_id,
                ordered_section_ids,
            } => self
                .with_vault_mut(|vault| {
                    vault.reorder_report_sections(&class_id, &ordered_section_ids)
                })
                .map(|data| VaultMutationReply::ReorderReportSections { data }),
            VaultMutation::DeleteReportSection { section_id } => self
                .with_vault_mut(|vault| vault.delete_report_section(&section_id))
                .map(|data| VaultMutationReply::DeleteReportSection { data }),
            VaultMutation::CreateObservation { input } => self
                .with_vault_mut(|vault| vault.create_observation(input))
                .map(|data| VaultMutationReply::CreateObservation { data }),
            VaultMutation::UpdateObservation { input } => self
                .with_vault_mut(|vault| vault.update_observation(input))
                .map(|data| VaultMutationReply::UpdateObservation { data }),
            VaultMutation::DeleteObservation { observation_id } => self
                .with_vault_mut(|vault| vault.delete_observation(&observation_id))
                .map(|data| VaultMutationReply::DeleteObservation { data }),
            VaultMutation::CreateLessonReflection { input } => self
                .with_vault_mut(|vault| vault.create_lesson_reflection(input))
                .map(|data| VaultMutationReply::CreateLessonReflection { data }),
            VaultMutation::UpdateLessonReflection { input } => self
                .with_vault_mut(|vault| vault.update_lesson_reflection(input))
                .map(|data| VaultMutationReply::UpdateLessonReflection { data }),
            VaultMutation::DeleteLessonReflection { reflection_id } => self
                .with_vault_mut(|vault| vault.delete_lesson_reflection(&reflection_id))
                .map(|data| VaultMutationReply::DeleteLessonReflection { data }),
            VaultMutation::UpsertClassPulse { input } => self
                .with_vault_mut(|vault| vault.upsert_class_pulse(input))
                .map(|data| VaultMutationReply::UpsertClassPulse { data }),
            VaultMutation::CreateUnsortedNote { input } => self
                .with_vault_mut(|vault| vault.create_unsorted_note(input))
                .map(|data| VaultMutationReply::CreateUnsortedNote { data }),
            VaultMutation::TriageUnsortedNote { note_id, drafts } => self
                .with_vault_mut(|vault| vault.triage_unsorted_note(&note_id, drafts))
                .map(|data| VaultMutationReply::TriageUnsortedNote { data }),
            VaultMutation::DismissUnsortedNote { note_id } => self
                .with_vault_mut(|vault| vault.dismiss_unsorted_note(&note_id))
                .map(|data| VaultMutationReply::DismissUnsortedNote { data }),
            VaultMutation::StartReportCycle { input } => self
                .with_vault_mut(|vault| vault.start_report_cycle(input))
                .map(|data| VaultMutationReply::StartReportCycle { data }),
            VaultMutation::CreateMonthlyReport { input } => self
                .with_vault_mut(|vault| vault.create_monthly_report(input))
                .map(|data| VaultMutationReply::CreateMonthlyReport { data }),
            VaultMutation::UpdateMonthlyReport { input } => self
                .with_vault_mut(|vault| vault.update_monthly_report(input))
                .map(|data| VaultMutationReply::UpdateMonthlyReport { data }),
            VaultMutation::DeleteMonthlyReport { report_id } => self
                .with_vault_mut(|vault| vault.delete_monthly_report(&report_id))
                .map(|data| VaultMutationReply::DeleteMonthlyReport { data }),
            VaultMutation::CreateCollationGroup { input } => self
                .with_vault_mut(|vault| vault.create_collation_group(input))
                .map(|data| VaultMutationReply::CreateCollationGroup { data }),
            VaultMutation::UpdateCollationGroup { input } => self
                .with_vault_mut(|vault| vault.update_collation_group(input))
                .map(|data| VaultMutationReply::UpdateCollationGroup { data }),
            VaultMutation::DeleteCollationGroup { group_id } => self
                .with_vault_mut(|vault| vault.delete_collation_group(&group_id))
                .map(|data| VaultMutationReply::DeleteCollationGroup { data }),
            VaultMutation::SetCollationObservationOverride {
                monthly_report_id,
                observation_id,
                unfolded,
            } => self
                .with_vault_mut(|vault| {
                    vault.set_collation_observation_override(
                        &monthly_report_id,
                        &observation_id,
                        unfolded,
                    )?;
                    vault.list_collation_observation_overrides(&monthly_report_id)
                })
                .map(|data| VaultMutationReply::SetCollationObservationOverride { data }),

            VaultMutation::CreateSemester { input } => self
                .with_vault_mut(|vault| vault.create_semester(input))
                .map(|data| VaultMutationReply::CreateSemester { data }),
            VaultMutation::UpdateSemester { input } => self
                .with_vault_mut(|vault| vault.update_semester(input))
                .map(|data| VaultMutationReply::UpdateSemester { data }),
            VaultMutation::SetSemesterArchived {
                semester_id,
                archived,
            } => self
                .with_vault_mut(|vault| vault.set_semester_archived(&semester_id, archived))
                .map(|data| VaultMutationReply::SetSemesterArchived { data }),
            VaultMutation::DeleteSemester { semester_id } => self
                .with_vault_mut(|vault| vault.delete_semester(&semester_id))
                .map(|data| VaultMutationReply::DeleteSemester { data }),

            VaultMutation::CreatePhotoActivity { input } => self
                .with_vault_mut(|vault| vault.create_photo_activity(input))
                .map(|data| VaultMutationReply::CreatePhotoActivity { data }),
            VaultMutation::UpdatePhotoActivity { input } => self
                .with_vault_mut(|vault| vault.update_photo_activity(input))
                .map(|data| VaultMutationReply::UpdatePhotoActivity { data }),
            VaultMutation::DeletePhotoActivity { activity_id } => self
                .with_vault_mut(|vault| vault.delete_photo_activity(&activity_id))
                .map(|data| VaultMutationReply::DeletePhotoActivity { data }),
            VaultMutation::SetPhotoActivityCoverFromFile {
                activity_id,
                source_path,
            } => self
                .with_vault_mut(|vault| {
                    vault.set_photo_activity_cover_from_file(
                        &activity_id,
                        std::path::Path::new(&source_path),
                    )
                })
                .map(|data| VaultMutationReply::SetPhotoActivityCoverFromFile { data }),
            VaultMutation::SetPhotoActivityCoverFromPhoto {
                activity_id,
                photo_id,
            } => self
                .with_vault_mut(|vault| {
                    vault.set_photo_activity_cover_from_photo(&activity_id, &photo_id)
                })
                .map(|data| VaultMutationReply::SetPhotoActivityCoverFromPhoto { data }),
            VaultMutation::ClearPhotoActivityCover { activity_id } => self
                .with_vault_mut(|vault| vault.clear_photo_activity_cover(&activity_id))
                .map(|data| VaultMutationReply::ClearPhotoActivityCover { data }),
            VaultMutation::UpdateActivityRoster {
                activity_id,
                student_ids,
            } => self
                .with_vault_mut(|vault| vault.update_activity_roster(&activity_id, &student_ids))
                .map(|data| VaultMutationReply::UpdateActivityRoster { data }),
            VaultMutation::SetActivityPhotoCount {
                activity_id,
                student_id,
                photo_count,
            } => self
                .with_vault_mut(|vault| {
                    vault.set_photo_count(&activity_id, &student_id, photo_count)
                })
                .map(|data| VaultMutationReply::SetActivityPhotoCount { data }),
            VaultMutation::SyncActivityTagCounts { activity_id } => self
                .with_vault_mut(|vault| vault.apply_tag_counts(&activity_id))
                .map(|data| VaultMutationReply::SyncActivityTagCounts { data }),
            VaultMutation::ImportClassroomPhotos {
                source_paths,
                activity_id,
            } => {
                let path_bufs: Vec<PathBuf> = source_paths.iter().map(PathBuf::from).collect();
                self.with_vault_mut(|vault| {
                    vault.import_classroom_photos_from_files(&path_bufs, activity_id.as_deref())
                })
                .map(|data| VaultMutationReply::ImportClassroomPhotos { data })
            }
            VaultMutation::MoveClassroomPhotos {
                photo_ids,
                destination_activity_id,
            } => self
                .with_vault_mut(|vault| {
                    vault.move_classroom_photos(&photo_ids, destination_activity_id.as_deref())
                })
                .map(|data| VaultMutationReply::MoveClassroomPhotos { data }),
            VaultMutation::DeleteClassroomPhotos { photo_ids } => self
                .with_vault_mut(|vault| vault.delete_classroom_photos(&photo_ids))
                .map(|data| VaultMutationReply::DeleteClassroomPhotos { data }),
            VaultMutation::UpsertPhotoTag { input } => self
                .with_vault_mut(|vault| vault.upsert_photo_tag(input))
                .map(|data| VaultMutationReply::UpsertPhotoTag { data }),
            VaultMutation::RemovePhotoTag {
                photo_id,
                student_id,
            } => self
                .with_vault_mut(|vault| vault.remove_photo_tag(&photo_id, &student_id))
                .map(|data| VaultMutationReply::RemovePhotoTag { data }),
            VaultMutation::CopyClassroomPhotosIntoFolder { input } => self
                .with_vault(|vault| {
                    vault.copy_classroom_photos_into_folder(
                        &input.photo_ids,
                        std::path::Path::new(&input.destination_dir),
                    )
                })
                .map(|data| VaultMutationReply::CopyClassroomPhotosIntoFolder { data }),
            VaultMutation::SelectPhotoForReport { input } => self
                .with_vault_mut(|vault| vault.select_photo_for_report(input))
                .map(|data| VaultMutationReply::SelectPhotoForReport { data }),
            VaultMutation::DeselectPhotoForReport {
                student_id,
                photo_id,
            } => self
                .with_vault_mut(|vault| vault.deselect_photo_for_report(&student_id, &photo_id))
                .map(|data| VaultMutationReply::DeselectPhotoForReport { data }),
            VaultMutation::SetPhotoReportDone {
                student_id,
                semester_id,
                done,
            } => self
                .with_vault_mut(|vault| vault.set_photo_report_done(&student_id, &semester_id, done))
                .map(|data| VaultMutationReply::SetPhotoReportDone { data }),
            VaultMutation::DismissPhotoReportNotice { notice_id } => self
                .with_vault_mut(|vault| vault.dismiss_photo_report_notice(&notice_id))
                .map(|data| VaultMutationReply::DismissPhotoReportNotice { data }),
            VaultMutation::DismissAllPhotoReportNotices => self
                .with_vault_mut(|vault| vault.dismiss_all_photo_report_notices())
                .map(|data| VaultMutationReply::DismissAllPhotoReportNotices { data }),
            VaultMutation::ExportSemesterPhotoReports { input } => self
                .with_vault(|vault| vault.export_semester_photo_reports(input))
                .map(|data| VaultMutationReply::ExportSemesterPhotoReports { data }),

            VaultMutation::SetStudentFaceConsent {
                student_id,
                face_consent,
            } => self
                .with_vault_mut(|vault| vault.set_student_face_consent(&student_id, face_consent))
                .map(|data| VaultMutationReply::SetStudentFaceConsent { data }),
            VaultMutation::AddEnrolmentFaceReference { input } => self
                .with_vault_mut(|vault| {
                    let cache_arc = vault.face_cache().ok_or_else(|| {
                        VaultError::Validation(
                            "Device-local FaceCache is not initialized.".to_string(),
                        )
                    })?;
                    let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
                    commit_enrolment_face_reference(
                        vault,
                        &mut cache,
                        self.face_inference.as_ref(),
                        input,
                    )
                })
                .map(|data| VaultMutationReply::AddEnrolmentFaceReference { data }),
            VaultMutation::DeleteFaceReference { reference_id } => self
                .with_vault_mut(|vault| vault.delete_face_reference(&reference_id))
                .map(|()| VaultMutationReply::DeleteFaceReference { data: () }),
            VaultMutation::ForgetStudentFaceData { student_id } => self
                .with_vault_mut(|vault| vault.forget_student_face_data(&student_id))
                .map(|data| VaultMutationReply::ForgetStudentFaceData { data }),
            VaultMutation::StartActivityFaceAnalysis { activity_id } => self
                .face_coordinator
                .start_or_resume(
                    Arc::clone(&self.vault),
                    Arc::clone(&self.face_inference),
                    &activity_id,
                )
                .map(|data| VaultMutationReply::StartActivityFaceAnalysis { data }),
            VaultMutation::PauseActivityFaceAnalysis { activity_id } => self
                .face_coordinator
                .pause(&self.vault, &activity_id)
                .map(|data| VaultMutationReply::PauseActivityFaceAnalysis { data }),
            VaultMutation::AcceptFaceMatch { input } => self
                .with_vault_mut(|vault| {
                    let cache_arc = vault.face_cache().ok_or_else(|| {
                        VaultError::Validation(
                            "Device-local FaceCache is not initialized.".to_string(),
                        )
                    })?;
                    let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
                    accept_face_match(vault, &mut cache, input)
                })
                .map(|data| VaultMutationReply::AcceptFaceMatch { data }),
            VaultMutation::RejectFaceSuggestion { input } => self
                .with_vault_mut(|vault| vault.add_face_rejection(input))
                .map(|data| VaultMutationReply::RejectFaceSuggestion { data }),
            VaultMutation::DismissFaceBox { input } => self
                .with_vault_mut(|vault| vault.add_face_dismissal(input))
                .map(|data| VaultMutationReply::DismissFaceBox { data }),
            VaultMutation::ReconcileFaceCache => self
                .reconcile_face_cache()
                .map(|data| VaultMutationReply::ReconcileFaceCache { data }),
            VaultMutation::ExportSemesterArchive {
                semester_id,
                destination_dir,
                include_semester_reports,
            } => self
                .with_vault(|vault| {
                    vault.export_semester_archive(
                        &semester_id,
                        Path::new(&destination_dir),
                        include_semester_reports,
                    )
                })
                .map(|data| VaultMutationReply::ExportSemesterArchive { data }),
            VaultMutation::PruneSemesterPhotos { semester_id, scope } => {
                self.face_coordinator.stop_all();
                self.with_vault_mut(|vault| vault.prune_semester_photos(&semester_id, scope))
                    .map(|data| VaultMutationReply::PruneSemesterPhotos { data })
            }
            VaultMutation::ClearLocalFaceCache => {
                self.face_coordinator.stop_all();
                self.with_vault(|vault| vault.clear_local_face_cache())
                    .map(|data| VaultMutationReply::ClearLocalFaceCache { data })
            }
            VaultMutation::ExecuteLegacyImport { input } => self
                .with_vault_mut(|vault| vault.execute_legacy_import(input))
                .map(|data| VaultMutationReply::ExecuteLegacyImport { data }),
        }
    }

    fn export_bundle_zip(&self, lesson_ids: &[String]) -> Result<BundleExportResult, VaultError> {
        let date_str = self
            .export_date_override
            .clone()
            .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
        self.with_vault(|vault| {
            vault.export_bundle_to_dir_with_renderer(
                lesson_ids,
                &self.export_dir,
                &date_str,
                self.bundle_pdf_renderer.as_ref(),
            )
        })
    }

    fn export_timetable_week_bundle(
        &self,
        week_start_date: &str,
    ) -> Result<BundleExportResult, VaultError> {
        self.with_vault(|vault| {
            vault.export_timetable_week_bundle_to_dir_with_renderer(
                week_start_date,
                &self.export_dir,
                self.bundle_pdf_renderer.as_ref(),
            )
        })
    }

    fn with_vault<T, F>(&self, f: F) -> Result<T, VaultError>
    where
        F: FnOnce(&Vault) -> Result<T, VaultError>,
    {
        let guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
        let vault = guard.as_ref().ok_or(VaultError::NoActiveVault)?;
        f(vault)
    }

    fn with_vault_mut<T, F>(&self, f: F) -> Result<T, VaultError>
    where
        F: FnOnce(&mut Vault) -> Result<T, VaultError>,
    {
        let mut guard = self.vault.lock().map_err(|_| VaultError::LockPoisoned)?;
        let vault = guard.as_mut().ok_or(VaultError::NoActiveVault)?;
        f(vault)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::config::VaultConfigStore;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        AssetFilterKind, CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput,
        CreateThemeInput, ImportFileAssetsInput, ListAssetsInput, ListLessonsInput, NavSelection,
        VAULT_DB_FILENAME,
    };

    fn test_session(dir: &TempDir) -> (VaultSession, Arc<FakeTrashAdapter>) {
        let trash = Arc::new(FakeTrashAdapter::new());
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::clone(&trash) as Arc<dyn TrashAdapter>,
        )
        .with_export_date_override(Some("2026-11-30".to_string()));
        (session, trash)
    }

    fn open_fresh_vault(dir: &TempDir, name: &str) -> (VaultSession, Arc<FakeTrashAdapter>, String) {
        let (session, trash) = test_session(dir);
        let vault_path = dir.path().join(name);
        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");
        let root = match reply {
            VaultReply::Session(VaultSessionReply::CreateVault { data }) => data.path,
            other => panic!("expected CreateVault reply, got: {other:?}"),
        };
        (session, trash, root)
    }

    #[test]
    fn startup_returns_none_when_no_last_vault_is_saved() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _) = test_session(&dir);

        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup");

        assert_eq!(
            reply,
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::None,
            })
        );
    }

    #[test]
    fn startup_returns_missing_when_saved_vault_folder_does_not_exist() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _) = test_session(&dir);
        let missing_dir = dir.path().join("DeletedVault");
        VaultConfigStore::new(dir.path().join("config"))
            .save_last_vault_path(&missing_dir)
            .expect("save config");

        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup");

        assert_eq!(
            reply,
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::Missing {
                    missing_path: missing_dir.to_string_lossy().into_owned(),
                },
            })
        );
    }

    #[test]
    fn startup_returns_error_when_saved_folder_is_invalid_or_corrupt() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _) = test_session(&dir);
        let config = VaultConfigStore::new(dir.path().join("config"));

        let empty_dir = dir.path().join("NotAVault");
        fs::create_dir_all(&empty_dir).expect("create dir");
        config.save_last_vault_path(&empty_dir).expect("save");

        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup");
        match reply {
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::Error { path, message },
            }) => {
                assert_eq!(path, empty_dir.to_string_lossy());
                assert!(message.contains("missing vault.db"), "got: {message}");
            }
            other => panic!("expected StartupVaultState::Error, got: {other:?}"),
        }

        let corrupt_dir = dir.path().join("CorruptVault");
        fs::create_dir_all(&corrupt_dir).expect("create dir");
        fs::write(corrupt_dir.join(VAULT_DB_FILENAME), b"not sqlite").expect("write corrupt");
        config.save_last_vault_path(&corrupt_dir).expect("save");

        let reply = session
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup");
        match reply {
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::Error { path, message },
            }) => {
                assert_eq!(path, corrupt_dir.to_string_lossy());
                assert!(message.contains("SQLite error"), "got: {message}");
                assert!(!message.contains("Database error"), "got: {message}");
            }
            other => panic!("expected StartupVaultState::Error, got: {other:?}"),
        }
    }

    #[test]
    fn create_open_startup_persist_config_switch_vaults_and_inject_trash_adapter() {
        let dir = TempDir::new().expect("temp dir");
        let (session, trash) = test_session(&dir);

        let vault_a = dir.path().join("VaultA");
        let vault_b = dir.path().join("VaultB");

        let created_a = session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_a.to_string_lossy().into_owned(),
            }))
            .expect("create vault A");
        let info_a = match created_a {
            VaultReply::Session(VaultSessionReply::CreateVault { data }) => data,
            other => panic!("expected CreateVault reply, got: {other:?}"),
        };
        assert_eq!(info_a.name, "VaultA");

        let src_a = dir.path().join("a.pdf");
        fs::write(&src_a, b"%PDF-1.4 a").expect("write src a");
        let canonical_src_a = fs::canonicalize(&src_a).expect("canonical src a");
        session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_a.to_string_lossy().into_owned()],
                    move_originals: true,
                    ..Default::default()
                },
            }))
            .expect("import with move in vault A");
        assert_eq!(trash.trashed_paths(), vec![canonical_src_a.clone()]);

        let created_b = session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_b.to_string_lossy().into_owned(),
            }))
            .expect("create vault B");
        match created_b {
            VaultReply::Session(VaultSessionReply::CreateVault { data }) => {
                assert_eq!(data.name, "VaultB");
                assert_eq!(data.asset_count, 0);
            }
            other => panic!("expected CreateVault reply, got: {other:?}"),
        }

        let reopened_a = session
            .execute(VaultRequest::Session(VaultSessionCmd::OpenVault {
                path: vault_a.to_string_lossy().into_owned(),
            }))
            .expect("open vault A");
        match reopened_a {
            VaultReply::Session(VaultSessionReply::OpenVault { data }) => {
                assert_eq!(data.name, "VaultA");
                assert_eq!(data.asset_count, 1);
            }
            other => panic!("expected OpenVault reply, got: {other:?}"),
        }

        let src_b = dir.path().join("b.pdf");
        fs::write(&src_b, b"%PDF-1.4 b").expect("write src b");
        let canonical_src_b = fs::canonicalize(&src_b).expect("canonical src b");
        session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_b.to_string_lossy().into_owned()],
                    move_originals: true,
                    ..Default::default()
                },
            }))
            .expect("import with move after OpenVault");
        assert_eq!(
            trash.trashed_paths(),
            vec![canonical_src_a, canonical_src_b]
        );

        let (session_restarted, trash_restarted) = test_session(&dir);
        let startup = session_restarted
            .execute(VaultRequest::Session(VaultSessionCmd::Startup))
            .expect("startup reopened");
        match startup {
            VaultReply::Session(VaultSessionReply::Startup {
                data: StartupVaultState::Opened { vault },
            }) => {
                assert_eq!(vault.name, "VaultA");
                assert_eq!(vault.asset_count, 2);
            }
            other => panic!("expected StartupVaultState::Opened, got: {other:?}"),
        }

        let src_c = dir.path().join("c.pdf");
        fs::write(&src_c, b"%PDF-1.4 c").expect("write src c");
        let canonical_src_c = fs::canonicalize(&src_c).expect("canonical src c");
        session_restarted
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_c.to_string_lossy().into_owned()],
                    move_originals: true,
                    ..Default::default()
                },
            }))
            .expect("import with move after Startup");
        assert_eq!(trash_restarted.trashed_paths(), vec![canonical_src_c]);
    }

    #[test]
    fn rejects_queries_mutations_and_resolve_asset_path_without_active_vault() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _) = test_session(&dir);

        let query_err = session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput::default(),
            }))
            .expect_err("query without active vault");
        assert!(matches!(query_err, VaultError::NoActiveVault));

        let mutate_err = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "cloud".to_string(),
                    color: "sky".to_string(),
                },
            }))
            .expect_err("mutate without active vault");
        assert!(matches!(mutate_err, VaultError::NoActiveVault));

        let resolve_err = session
            .resolve_asset_path("any-asset")
            .expect_err("resolve without active vault");
        assert!(matches!(resolve_err, VaultError::NoActiveVault));
    }

    #[test]
    fn resolve_asset_path_verifies_file_backed_existence_and_rejects_text_or_missing_assets() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, vault_root) = open_fresh_vault(&dir, "ResolveVault");

        // Create text asset -> rejected with AssetFileMissing
        let text_asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Freeze Dance".to_string(),
                    notes_markdown: "Pause when music stops".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create text asset")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTextAsset { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let text_err = session
            .resolve_asset_path(&text_asset.id)
            .expect_err("text asset cannot resolve disk path");
        assert!(matches!(text_err, VaultError::AssetFileMissing(_)));

        // Import file asset -> resolves canonical existing path
        let src_pdf = dir.path().join("flashcards.pdf");
        fs::write(&src_pdf, b"%PDF-1.4 flashcards").expect("write pdf");
        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_pdf.to_string_lossy().into_owned()],
                    ..Default::default()
                },
            }))
            .expect("import pdf")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let pdf_asset = &imported.assets[0];
        let resolved = session
            .resolve_asset_path(&pdf_asset.id)
            .expect("resolve present file asset");
        assert_eq!(
            resolved,
            Path::new(&vault_root).join(pdf_asset.relative_path.as_deref().unwrap())
        );
        assert!(resolved.is_file());

        // Externally delete file on disk -> rejected with AssetFileMissing
        fs::remove_file(&resolved).expect("unlink asset file");
        let missing_err = session
            .resolve_asset_path(&pdf_asset.id)
            .expect_err("externally deleted file must fail");
        assert!(matches!(missing_err, VaultError::AssetFileMissing(_)));

        // Nonexistent asset ID -> rejected with NotFound
        let unknown_err = session
            .resolve_asset_path("nonexistent-asset")
            .expect_err("unknown asset must fail");
        assert!(matches!(unknown_err, VaultError::NotFound(_)));
    }

    #[test]
    fn export_bundle_zip_applies_export_dir_and_export_date_override() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "BundleSessionVault");

        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Rainstorm Song".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let exported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ExportBundleZip {
                lesson_ids: vec![lesson.summary.id],
            }))
            .expect("export bundle")
        {
            VaultReply::Mutate(VaultMutationReply::ExportBundleZip { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(exported.zip_filename, "Week_Prep_2026-11-30.zip");
        assert!(Path::new(&exported.zip_path).is_file());
        assert!(Path::new(&exported.zip_path).starts_with(dir.path().join("exports")));
    }

    #[test]
    fn execute_dispatches_all_six_queries_and_representative_mutations() {
        let dir = TempDir::new().expect("temp dir");
        let (session, trash, _) = open_fresh_vault(&dir, "DispatchVault");

        let theme = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "cloud".to_string(),
                    color: "sky".to_string(),
                },
            }))
            .expect("create theme")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Rainstorm Song".to_string(),
                    theme_ids: vec![theme.id.clone()],
                },
            }))
            .expect("create lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let src_img = dir.path().join("rain.png");
        fs::write(&src_img, b"fake-png-bytes").expect("write png");
        let canonical_img = fs::canonicalize(&src_img).expect("canonical png");
        let import_res = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![src_img.to_string_lossy().into_owned()],
                    lesson_id: Some(lesson.summary.id.clone()),
                    move_originals: false,
                    ..Default::default()
                },
            }))
            .expect("import png")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let img_asset = import_res.assets[0].clone();

        let trashed_count = match session
            .execute(VaultRequest::Mutate(VaultMutation::TrashOriginalFiles {
                paths: import_res.verified_original_paths,
            }))
            .expect("trash originals")
        {
            VaultReply::Mutate(VaultMutationReply::TrashOriginalFiles { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(trashed_count, 1);
        assert_eq!(trash.trashed_paths(), vec![canonical_img]);

        let text_asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Rain Chant".to_string(),
                    notes_markdown: "Clap on beat".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create text asset")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTextAsset { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let group = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateAssetGroup {
                input: CreateAssetGroupInput {
                    title: Some("Weather Pack".to_string()),
                    asset_ids: vec![text_asset.id.clone()],
                    theme_ids: vec![theme.id.clone()],
                    tag_names: vec![],
                },
            }))
            .expect("create asset group")
        {
            VaultReply::Mutate(VaultMutationReply::CreateAssetGroup { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let _ = session
            .execute(VaultRequest::Mutate(
                VaultMutation::LinkAssetGroupsToLesson {
                    lesson_id: lesson.summary.id.clone(),
                    group_ids: vec![group.id.clone()],
                },
            ))
            .expect("link asset group to lesson");

        // All 6 retained VaultQuery variants dispatch through VaultSession::execute
        let snapshot = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    active_lesson_id: Some(lesson.summary.id.clone()),
                    ..Default::default()
                },
            }))
            .expect("get vault snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(snapshot.themes.len(), 1);
        assert_eq!(snapshot.lessons.len(), 1);
        assert_eq!(snapshot.assets.len(), 1);
        assert_eq!(snapshot.asset_library_items.len(), 2);

        let picker = match session
            .execute(VaultRequest::Query(VaultQuery::GetAssetPickerItems {
                input: AssetPickerInput::default(),
            }))
            .expect("get asset picker items")
        {
            VaultReply::Query(VaultQueryReply::GetAssetPickerItems { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(picker.items.len(), 2);

        let lessons = match session
            .execute(VaultRequest::Query(VaultQuery::ListLessons {
                input: ListLessonsInput::default(),
            }))
            .expect("list lessons")
        {
            VaultReply::Query(VaultQueryReply::ListLessons { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(lessons.len(), 1);

        let asset_lessons = match session
            .execute(VaultRequest::Query(VaultQuery::ListAssetLessons {
                asset_id: img_asset.id.clone(),
            }))
            .expect("list asset lessons")
        {
            VaultReply::Query(VaultQueryReply::ListAssetLessons { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(asset_lessons.len(), 1);

        let groups = match session
            .execute(VaultRequest::Query(VaultQuery::ListAssetGroups {
                input: ListAssetsInput::default(),
            }))
            .expect("list asset groups")
        {
            VaultReply::Query(VaultQueryReply::ListAssetGroups { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(groups.len(), 1);

        let group_lessons = match session
            .execute(VaultRequest::Query(VaultQuery::ListAssetGroupLessons {
                group_id: group.id.clone(),
            }))
            .expect("list asset group lessons")
        {
            VaultReply::Query(VaultQueryReply::ListAssetGroupLessons { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(group_lessons.len(), 1);

        // Void mutation (DeleteAsset) routes trash through the session's TrashAdapter
        let trash_before_delete = trash.trashed_paths().len();
        let del_asset = session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteAsset {
                asset_id: img_asset.id,
            }))
            .expect("delete asset");
        assert_eq!(
            del_asset,
            VaultReply::Mutate(VaultMutationReply::DeleteAsset { data: () })
        );
        assert_eq!(trash.trashed_paths().len(), trash_before_delete + 1);
    }

    #[test]
    fn vault_request_and_reply_round_trip_camel_case_json_with_void_null_and_defaults() {
        // Session Startup request & Missing reply use camelCase missingPath
        let startup_req: VaultRequest =
            serde_json::from_str(r#"{"channel":"session","payload":{"op":"startup"}}"#)
                .expect("deserialize startup");
        assert_eq!(startup_req, VaultRequest::Session(VaultSessionCmd::Startup));

        let missing_reply = VaultReply::Session(VaultSessionReply::Startup {
            data: StartupVaultState::Missing {
                missing_path: "/tmp/gone".to_string(),
            },
        });
        let missing_json = serde_json::to_value(&missing_reply).expect("serialize missing");
        assert_eq!(
            missing_json,
            serde_json::json!({
                "channel": "session",
                "payload": {
                    "op": "startup",
                    "data": {
                        "status": "missing",
                        "missingPath": "/tmp/gone"
                    }
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<VaultReply>(missing_json).expect("roundtrip missing"),
            missing_reply
        );

        // Query ListLessons with omitted optional input & ListAssetLessons with camelCase assetId
        let list_lessons_default: VaultRequest =
            serde_json::from_str(r#"{"channel":"query","payload":{"op":"listLessons"}}"#)
                .expect("listLessons default");
        assert_eq!(
            list_lessons_default,
            VaultRequest::Query(VaultQuery::ListLessons {
                input: ListLessonsInput::default(),
            })
        );

        let list_asset_lessons: VaultRequest = serde_json::from_str(
            r#"{"channel":"query","payload":{"op":"listAssetLessons","assetId":"a-1"}}"#,
        )
        .expect("listAssetLessons");
        assert_eq!(
            list_asset_lessons,
            VaultRequest::Query(VaultQuery::ListAssetLessons {
                asset_id: "a-1".to_string(),
            })
        );

        // Mutate SetLessonCoverAsset with omitted assetId defaults to None
        let clear_cover: VaultRequest = serde_json::from_str(
            r#"{"channel":"mutate","payload":{"op":"setLessonCoverAsset","lessonId":"l-1"}}"#,
        )
        .expect("setLessonCoverAsset omitted");
        assert_eq!(
            clear_cover,
            VaultRequest::Mutate(VaultMutation::SetLessonCoverAsset {
                lesson_id: "l-1".to_string(),
                asset_id: None,
            })
        );

        // Void mutation reply carries explicit data: null
        let void_reply = VaultReply::Mutate(VaultMutationReply::DeleteTheme { data: () });
        let void_json = serde_json::to_value(&void_reply).expect("serialize void");
        assert_eq!(
            void_json,
            serde_json::json!({
                "channel": "mutate",
                "payload": {
                    "op": "deleteTheme",
                    "data": null
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<VaultReply>(void_json).expect("roundtrip void"),
            void_reply
        );

        // Hydrated DTOs serialize camelCase keys (including flattened LessonDetail)
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "JsonVault");

        let theme_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Shapes".to_string(),
                    icon: "shapes".to_string(),
                    color: "teal".to_string(),
                },
            }))
            .expect("create theme");
        let theme_json = serde_json::to_value(&theme_reply).expect("serialize theme");
        assert!(theme_json["payload"]["data"].get("sortOrder").is_some());
        assert!(theme_json["payload"]["data"].get("lessonCount").is_some());
        assert!(theme_json["payload"]["data"].get("assetCount").is_some());
        assert!(theme_json["payload"]["data"].get("sort_order").is_none());

        let lesson_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Shapes".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create lesson");
        let lesson_id = match &lesson_reply {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => {
                data.summary.id.clone()
            }
            other => panic!("unexpected: {other:?}"),
        };
        let lesson_json = serde_json::to_value(&lesson_reply).expect("serialize lesson reply");
        let data = &lesson_json["payload"]["data"];
        assert_eq!(data["title"], serde_json::json!("Shapes"));
        assert!(data.get("aimsMarkdown").is_some());
        assert!(data.get("coverAssetId").is_some());
        assert!(data.get("themeIds").is_some());
        assert!(data.get("createdAt").is_some());
        assert!(data.get("updatedAt").is_some());
        assert!(data.get("props").is_some());
        assert!(data.get("assets").is_some());
        assert!(data.get("aims_markdown").is_none());
        assert!(data.get("summary").is_none());

        let prop_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::AddProp {
                lesson_id: lesson_id.clone(),
                label: "Blocks".to_string(),
            }))
            .expect("add prop");
        let prop_json = serde_json::to_value(&prop_reply).expect("serialize prop");
        assert!(prop_json["payload"]["data"].get("lessonId").is_some());
        assert!(prop_json["payload"]["data"].get("sortOrder").is_some());
        assert!(prop_json["payload"]["data"].get("lesson_id").is_none());

        let asset_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Shape Song".to_string(),
                    lesson_id: Some(lesson_id.clone()),
                    ..Default::default()
                },
            }))
            .expect("create text asset");
        let asset_json = serde_json::to_value(&asset_reply).expect("serialize asset");
        assert!(asset_json["payload"]["data"].get("notesMarkdown").is_some());
        assert!(asset_json["payload"]["data"].get("mimeType").is_some());
        assert!(asset_json["payload"]["data"].get("sizeBytes").is_some());
        assert_eq!(asset_json["payload"]["data"]["isMissing"], serde_json::json!(false));
        assert!(asset_json["payload"]["data"].get("is_missing").is_none());

        let snap_reply = session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    bundle_lesson_ids: vec![lesson_id.clone()],
                    ..Default::default()
                },
            }))
            .expect("snapshot with bundle estimate");
        let snap_json = serde_json::to_value(&snap_reply).expect("serialize snapshot");
        let est_json = &snap_json["payload"]["data"]["bundleEstimate"];
        assert!(est_json.get("totalBytes").is_some());
        assert!(est_json.get("assetCount").is_some());
        assert!(est_json.get("missingAssets").is_some());

        let exp_reply = session
            .execute(VaultRequest::Mutate(VaultMutation::ExportBundleZip {
                lesson_ids: vec![lesson_id],
            }))
            .expect("export");
        let exp_json = serde_json::to_value(&exp_reply).expect("serialize export");
        assert!(exp_json["payload"]["data"].get("zipPath").is_some());
        assert!(exp_json["payload"]["data"].get("zipFilename").is_some());
        assert!(exp_json["payload"]["data"].get("lessonCount").is_some());
        assert!(exp_json["payload"]["data"].get("zip_path").is_none());
    }

    #[test]
    fn get_vault_snapshot_camel_case_json_roundtrip() {
        // Minimal request omitting optional `input` deserializes with defaults.
        let minimal_req: VaultRequest = serde_json::from_value(serde_json::json!({
            "channel": "query",
            "payload": { "op": "getVaultSnapshot" }
        }))
        .expect("deserialize minimal getVaultSnapshot request");
        assert_eq!(
            minimal_req,
            VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput::default(),
            })
        );

        // Partial input omitting optional fields deserializes cleanly.
        let partial_req: VaultRequest = serde_json::from_value(serde_json::json!({
            "channel": "query",
            "payload": {
                "op": "getVaultSnapshot",
                "input": {
                    "navSelection": { "kind": "unassigned" },
                    "assetUnusedOnly": true,
                    "bundleLessonIds": ["l-1"]
                }
            }
        }))
        .expect("deserialize partial getVaultSnapshot request");
        assert_eq!(
            partial_req,
            VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Unassigned,
                    asset_unused_only: true,
                    bundle_lesson_ids: vec!["l-1".to_string()],
                    ..Default::default()
                },
            })
        );

        // Full reply serializes camelCase keys and round-trips cleanly.
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "JsonSnapshotVault");
        let reply = session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput::default(),
            }))
            .expect("execute getVaultSnapshot");
        let json = serde_json::to_value(&reply).expect("serialize snapshot reply");
        assert_eq!(json["channel"], serde_json::json!("query"));
        assert_eq!(json["payload"]["op"], serde_json::json!("getVaultSnapshot"));
        let data = &json["payload"]["data"];
        for key in [
            "vault",
            "effectiveNavSelection",
            "effectiveActiveTagId",
            "effectiveAssetFilterTagIds",
            "themes",
            "tags",
            "scopedAssetTags",
            "lessons",
            "assets",
            "activeLesson",
            "inspectedAsset",
            "inspectedAssetLessons",
            "bundleItems",
            "bundleEstimate",
        ] {
            assert!(data.get(key).is_some(), "missing camelCase key `{key}`");
        }
        for bad_key in [
            "effective_nav_selection",
            "effective_active_tag_id",
            "effective_asset_filter_tag_ids",
            "scoped_asset_tags",
            "active_lesson",
            "inspected_asset",
            "inspected_asset_lessons",
            "bundle_items",
            "bundle_estimate",
        ] {
            assert!(
                data.get(bad_key).is_none(),
                "unexpected snake_case key `{bad_key}`"
            );
        }

        let roundtripped: VaultReply =
            serde_json::from_value(json).expect("roundtrip VaultReply::GetVaultSnapshot");
        assert_eq!(roundtripped, reply);
    }

    #[test]
    fn get_asset_picker_items_camel_case_json_roundtrip() {
        // Minimal request omitting optional `input` deserializes with defaults (include_groups: true).
        let minimal_req: VaultRequest = serde_json::from_value(serde_json::json!({
            "channel": "query",
            "payload": { "op": "getAssetPickerItems" }
        }))
        .expect("deserialize minimal getAssetPickerItems request");
        assert_eq!(
            minimal_req,
            VaultRequest::Query(VaultQuery::GetAssetPickerItems {
                input: AssetPickerInput::default(),
            })
        );
        assert!(matches!(
            minimal_req,
            VaultRequest::Query(VaultQuery::GetAssetPickerItems {
                input: AssetPickerInput {
                    include_groups: true,
                    ..
                }
            })
        ));

        // Partial input omitting `includeGroups` still defaults `include_groups` to true,
        // and explicit `includeGroups: false` sets it to false.
        let partial_req: VaultRequest = serde_json::from_value(serde_json::json!({
            "channel": "query",
            "payload": {
                "op": "getAssetPickerItems",
                "input": {
                    "filter": { "kind": "unassigned" },
                    "tagIds": ["t-1"],
                    "kind": "pdf",
                    "searchQuery": "rain",
                    "includeGroups": false
                }
            }
        }))
        .expect("deserialize partial getAssetPickerItems request");
        assert_eq!(
            partial_req,
            VaultRequest::Query(VaultQuery::GetAssetPickerItems {
                input: AssetPickerInput {
                    filter: NavSelection::Unassigned,
                    tag_ids: vec!["t-1".to_string()],
                    kind: Some(AssetFilterKind::Pdf),
                    search_query: Some("rain".to_string()),
                    include_groups: false,
                },
            })
        );

        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "JsonPickerVault");
        let reply = session
            .execute(VaultRequest::Query(VaultQuery::GetAssetPickerItems {
                input: AssetPickerInput::default(),
            }))
            .expect("execute getAssetPickerItems");
        let json = serde_json::to_value(&reply).expect("serialize picker reply");
        assert_eq!(json["channel"], serde_json::json!("query"));
        assert_eq!(
            json["payload"]["op"],
            serde_json::json!("getAssetPickerItems")
        );
        let data = &json["payload"]["data"];
        for key in ["scopedTags", "effectiveTagIds", "items"] {
            assert!(data.get(key).is_some(), "missing camelCase key `{key}`");
        }
        for bad_key in ["scoped_tags", "effective_tag_ids"] {
            assert!(
                data.get(bad_key).is_none(),
                "unexpected snake_case key `{bad_key}`"
            );
        }

        let roundtripped: VaultReply =
            serde_json::from_value(json).expect("roundtrip VaultReply::GetAssetPickerItems");
        assert_eq!(roundtripped, reply);
    }

    #[test]
    fn resolve_office_asset_path_verifies_office_kind_and_file_presence() {
        let dir = TempDir::new().expect("temp dir");
        let (closed_session, _) = test_session(&dir);
        assert!(matches!(
            closed_session.resolve_office_asset_path("any-id"),
            Err(VaultError::NoActiveVault)
        ));

        let (session, _, vault_root) = open_fresh_vault(&dir, "OfficeResolveVault");

        let src_docx = dir.path().join("slides.pptx");
        let src_pdf = dir.path().join("worksheet.pdf");
        fs::write(&src_docx, b"pptx-bytes").expect("write pptx");
        fs::write(&src_pdf, b"%PDF-1.4").expect("write pdf");

        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![
                        src_docx.to_string_lossy().into_owned(),
                        src_pdf.to_string_lossy().into_owned(),
                    ],
                    ..Default::default()
                },
            }))
            .expect("import files")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let office_asset = &imported.assets[0];
        let pdf_asset = &imported.assets[1];

        // Present Office asset resolves to existing file inside Vault
        let resolved = session
            .resolve_office_asset_path(&office_asset.id)
            .expect("resolve present office asset");
        assert_eq!(
            resolved,
            Path::new(&vault_root).join(office_asset.relative_path.as_deref().unwrap())
        );
        assert!(resolved.is_file());

        // Non-Office asset (PDF) is rejected with Validation error
        assert!(matches!(
            session.resolve_office_asset_path(&pdf_asset.id),
            Err(VaultError::Validation(_))
        ));

        // Externally removed Office file is rejected with AssetFileMissing
        fs::remove_file(&resolved).expect("remove office file");
        assert!(matches!(
            session.resolve_office_asset_path(&office_asset.id),
            Err(VaultError::AssetFileMissing(_))
        ));

        // Unknown asset ID is rejected with NotFound
        assert!(matches!(
            session.resolve_office_asset_path("missing-id"),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn session_scans_inbox_refreshes_external_changes_and_validates_inbox_paths() {
        let dir = TempDir::new().expect("temp dir");
        let (session_no_vault, _) = test_session(&dir);
        assert!(matches!(
            session_no_vault.resolve_inbox_dir_path(),
            Err(VaultError::NoActiveVault)
        ));
        assert!(matches!(
            session_no_vault.resolve_inbox_file_path("a.pdf"),
            Err(VaultError::NoActiveVault)
        ));

        let (session, _, vault_root) = open_fresh_vault(&dir, "InboxSessionVault");
        let inbox_dir = session
            .resolve_inbox_dir_path()
            .expect("resolve inbox dir");
        assert_eq!(inbox_dir, Path::new(&vault_root).join("inbox"));
        assert!(inbox_dir.is_dir());

        // Externally add nested and top-level files
        fs::write(inbox_dir.join("poster.pdf"), b"%PDF-1.4 poster").expect("write pdf");
        fs::create_dir_all(inbox_dir.join("Winter/Crafts")).expect("mkdir");
        fs::write(inbox_dir.join("Winter/Crafts/snowman.png"), b"png").expect("write png");

        let snapshot = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Inbox,
                    ..Default::default()
                },
            }))
            .expect("snapshot with inbox")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(snapshot.effective_nav_selection, NavSelection::Inbox);
        assert_eq!(snapshot.vault.inbox_count, 2);
        assert_eq!(snapshot.inbox_items.len(), 2);

        let resolved = session
            .resolve_inbox_file_path("Winter/Crafts/snowman.png")
            .expect("resolve nested inbox file");
        assert!(resolved.is_file());

        // Path traversal is strictly rejected
        assert!(matches!(
            session.resolve_inbox_file_path("../vault.db"),
            Err(VaultError::Validation(_))
        ));

        // External rename & delete reflect cleanly on next snapshot
        fs::rename(
            inbox_dir.join("poster.pdf"),
            inbox_dir.join("renamed-poster.pdf"),
        )
        .expect("rename");
        fs::remove_file(inbox_dir.join("Winter/Crafts/snowman.png")).expect("remove");

        let refreshed = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Inbox,
                    ..Default::default()
                },
            }))
            .expect("refreshed snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(refreshed.vault.inbox_count, 1);
        assert_eq!(refreshed.inbox_items.len(), 1);
        assert_eq!(
            refreshed.inbox_items[0].relative_path,
            "renamed-poster.pdf"
        );
    }

    #[test]
    fn vault_session_files_and_trashes_inbox_items_via_protocol() {
        let dir = TempDir::new().expect("temp dir");
        let (session, fake_trash, _) = open_fresh_vault(&dir, "InboxMutateSession");
        let inbox_dir = session
            .resolve_inbox_dir_path()
            .expect("resolve inbox dir");

        let theme = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTheme {
                input: CreateThemeInput {
                    name: "Spring".to_string(),
                    icon: "flower".to_string(),
                    color: "emerald".to_string(),
                },
            }))
            .expect("create theme")
        {
            VaultReply::Mutate(VaultMutationReply::CreateTheme { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };

        fs::create_dir_all(inbox_dir.join("Sub")).expect("create sub");
        fs::write(inbox_dir.join("Sub/keep.pdf"), b"%PDF-1.4 keep").expect("write keep");
        fs::write(inbox_dir.join("Sub/discard.pdf"), b"%PDF-1.4 discard").expect("write discard");

        let filed = match session
            .execute(VaultRequest::Mutate(VaultMutation::FileInboxItems {
                input: crate::vault::FileInboxItemsInput {
                    relative_paths: vec!["Sub/keep.pdf".to_string()],
                    theme_ids: vec![theme.id.clone()],
                    tag_names: vec!["Worksheet".to_string()],
                    ..Default::default()
                },
            }))
            .expect("file inbox item")
        {
            VaultReply::Mutate(VaultMutationReply::FileInboxItems { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(filed.assets.len(), 1);
        assert_eq!(filed.assets[0].theme_ids, vec![theme.id]);

        let trashed = match session
            .execute(VaultRequest::Mutate(VaultMutation::TrashInboxItems {
                relative_paths: vec!["Sub/discard.pdf".to_string()],
            }))
            .expect("trash inbox item")
        {
            VaultReply::Mutate(VaultMutationReply::TrashInboxItems { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(trashed, 1);
        assert_eq!(fake_trash.trashed_paths().len(), 1);
        assert!(!inbox_dir.join("Sub").exists());
        assert!(inbox_dir.is_dir());
    }

    #[test]
    fn batch_trash_mutations_invoke_trash_adapter_once_per_batch() {
        let dir = TempDir::new().expect("tempdir");
        let (session, fake_trash, root) = open_fresh_vault(&dir, "BatchTrashSession");
        let vault_root = Path::new(&root);

        // 1. TrashInboxItems (3 files -> 1 batch)
        let inbox_dir = vault_root.join("inbox");
        let mut inbox_rels = Vec::new();
        for i in 0..3 {
            let name = format!("inbox-{i}.pdf");
            fs::write(inbox_dir.join(&name), b"%PDF-1.4").expect("write inbox");
            inbox_rels.push(name);
        }
        session
            .execute(VaultRequest::Mutate(VaultMutation::TrashInboxItems {
                relative_paths: inbox_rels,
            }))
            .expect("batch trash inbox");
        assert_eq!(fake_trash.trashed_batches().len(), 1);
        assert_eq!(fake_trash.trashed_batches()[0].len(), 3);

        // 2. ImportFileAssets (copy) + TrashOriginalFiles (3 files -> 1 batch)
        let ext_dir = dir.path().join("external");
        fs::create_dir_all(&ext_dir).expect("ext dir");
        let mut copy_sources = Vec::new();
        for i in 0..3 {
            let p = ext_dir.join(format!("orig-{i}.pdf"));
            fs::write(&p, b"%PDF-1.4").expect("write orig");
            copy_sources.push(p.to_string_lossy().into_owned());
        }
        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: crate::vault::ImportFileAssetsInput {
                    source_paths: copy_sources,
                    ..Default::default()
                },
            }))
            .expect("import copy")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        session
            .execute(VaultRequest::Mutate(VaultMutation::TrashOriginalFiles {
                paths: imported.verified_original_paths,
            }))
            .expect("batch trash originals");
        assert_eq!(fake_trash.trashed_batches().len(), 2);
        assert_eq!(fake_trash.trashed_batches()[1].len(), 3);

        // 3. DeleteAssetGroup with delete_assets: true (3 member files -> 1 batch)
        let group = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateAssetGroup {
                input: crate::vault::CreateAssetGroupInput {
                    title: Some("Batch Group".to_string()),
                    asset_ids: imported.assets.iter().map(|a| a.id.clone()).collect(),
                    ..Default::default()
                },
            }))
            .expect("create group")
        {
            VaultReply::Mutate(VaultMutationReply::CreateAssetGroup { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteAssetGroup {
                group_id: group.id,
                delete_assets: true,
            }))
            .expect("delete group with assets");
        assert_eq!(fake_trash.trashed_batches().len(), 3);
        assert_eq!(fake_trash.trashed_batches()[2].len(), 3);

        // 4. ImportFileAssets with move_originals: true (3 files -> 1 batch)
        let mut move_sources = Vec::new();
        for i in 0..3 {
            let p = ext_dir.join(format!("move-{i}.pdf"));
            fs::write(&p, b"%PDF-1.4").expect("write move");
            move_sources.push(p.to_string_lossy().into_owned());
        }
        session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: crate::vault::ImportFileAssetsInput {
                    source_paths: move_sources,
                    move_originals: true,
                    ..Default::default()
                },
            }))
            .expect("import move");
        assert_eq!(fake_trash.trashed_batches().len(), 4);
        assert_eq!(fake_trash.trashed_batches()[3].len(), 3);
    }

    #[test]
    fn dispatches_timetable_mutations_and_reconciles_via_vault_snapshot() {
        use crate::vault::{
            SaveScheduleTemplateInput, ScheduleTemplateRowInput, ScheduleTemplateSlotInput,
            SetTimetableWeekNoteInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "TimetableSessionVault");

        let saved_template = match session
            .execute(VaultRequest::Mutate(VaultMutation::SaveScheduleTemplate {
                input: SaveScheduleTemplateInput {
                    active_weekdays: vec![1, 2, 3, 4, 5],
                    rows: vec![ScheduleTemplateRowInput {
                        id: None,
                        start_time: "08:30".to_string(),
                        end_time: Some("09:15".to_string()),
                        default_label: Some("Circle Time".to_string()),
                        slots: vec![ScheduleTemplateSlotInput {
                            weekday: 5,
                            label_override: Some("Show & Tell".to_string()),
                            no_plan_needed: true,
                        }],
                    }],
                },
            }))
            .expect("save schedule template")
        {
            VaultReply::Mutate(VaultMutationReply::SaveScheduleTemplate { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(saved_template.rows.len(), 1);

        let updated_week = match session
            .execute(VaultRequest::Mutate(VaultMutation::SetTimetableWeekNote {
                input: SetTimetableWeekNoteInput {
                    week_start_date: "2026-03-11".to_string(),
                    note: Some("Spring Theme Week".to_string()),
                },
            }))
            .expect("set week note")
        {
            VaultReply::Mutate(VaultMutationReply::SetTimetableWeekNote { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(updated_week.week_start_date, "2026-03-09");
        assert!(updated_week.is_materialized);
        assert_eq!(updated_week.note.as_deref(), Some("Spring Theme Week"));

        let snapshot = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Timetable,
                    timetable_week_start: Some("2026-03-09".to_string()),
                    ..Default::default()
                },
            }))
            .expect("get snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let timetable = snapshot.timetable.expect("timetable snapshot");
        assert_eq!(timetable.week.note.as_deref(), Some("Spring Theme Week"));
        assert_eq!(
            timetable.week.rows[0].slots[4].effective_label.as_deref(),
            Some("Show & Tell")
        );
        assert!(timetable.week.rows[0].slots[4].effective_no_plan_needed);

        // Slice 2: Slot scheduling, freeform note, picker query, removal, and snapshot reconciliation
        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Welcome Circle".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };

        let library = match session
            .execute(VaultRequest::Query(VaultQuery::GetTimetableLibraryItems {
                input: crate::vault::TimetableLibraryInput {
                    search_query: Some("Welcome".to_string()),
                    ..Default::default()
                },
            }))
            .expect("query timetable library")
        {
            VaultReply::Query(VaultQueryReply::GetTimetableLibraryItems { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(library.items.len(), 1);

        let row_id = timetable.week.rows[0].id.clone();
        let after_add = match session
            .execute(VaultRequest::Mutate(VaultMutation::AddTimetableSlotItem {
                input: crate::vault::AddTimetableSlotItemInput {
                    week_start_date: "2026-03-09".to_string(),
                    week_row_id: row_id.clone(),
                    weekday: 5,
                    item_kind: crate::vault::TimetableItemKind::Lesson,
                    item_id: lesson.summary.id.clone(),
                    target_index: None,
                },
            }))
            .expect("add slot item")
        {
            VaultReply::Mutate(VaultMutationReply::AddTimetableSlotItem { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(after_add.rows[0].slots[4].items.len(), 1);
        let placement_id = after_add.rows[0].slots[4].items[0].id.clone();

        let after_tray_add = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::AddTimetableUnscheduledItem {
                    input: crate::vault::AddTimetableUnscheduledItemInput {
                        week_start_date: "2026-03-09".to_string(),
                        item_kind: crate::vault::TimetableItemKind::Lesson,
                        item_id: lesson.summary.id.clone(),
                        target_index: None,
                    },
                },
            ))
            .expect("add unscheduled item")
        {
            VaultReply::Mutate(VaultMutationReply::AddTimetableUnscheduledItem { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(after_tray_add.unscheduled_items.len(), 1);
        let tray_placement_id = after_tray_add.unscheduled_items[0].id.clone();

        let after_move = match session
            .execute(VaultRequest::Mutate(VaultMutation::MoveTimetableItem {
                input: crate::vault::MoveTimetableItemInput {
                    placement_id: tray_placement_id.clone(),
                    destination: crate::vault::TimetablePlacementDestination::Slot {
                        week_row_id: row_id.clone(),
                        weekday: 5,
                    },
                    target_index: Some(0),
                },
            }))
            .expect("move tray item into slot")
        {
            VaultReply::Mutate(VaultMutationReply::MoveTimetableItem { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert!(after_move.unscheduled_items.is_empty());
        assert_eq!(after_move.rows[0].slots[4].items.len(), 2);
        assert_eq!(after_move.rows[0].slots[4].items[0].id, tray_placement_id);

        session
            .execute(VaultRequest::Mutate(VaultMutation::RemoveTimetableItem {
                placement_id: tray_placement_id,
            }))
            .expect("remove moved placement");

        session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateTimetableSlot {
                input: crate::vault::UpdateTimetableSlotInput {
                    week_start_date: "2026-03-09".to_string(),
                    week_row_id: row_id,
                    weekday: 5,
                    freeform_note: Some("Leo's Birthday".to_string()),
                    ..Default::default()
                },
            }))
            .expect("update slot note");

        let snap_after_edit = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Timetable,
                    timetable_week_start: Some("2026-03-09".to_string()),
                    ..Default::default()
                },
            }))
            .expect("get snapshot after slot edits")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let slot = &snap_after_edit.timetable.expect("timetable").week.rows[0].slots[4];
        assert_eq!(slot.items.len(), 1);
        assert_eq!(slot.freeform_note.as_deref(), Some("Leo's Birthday"));

        session
            .execute(VaultRequest::Mutate(VaultMutation::RemoveTimetableItem {
                placement_id,
            }))
            .expect("remove placement");

        let snap_after_remove = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Timetable,
                    timetable_week_start: Some("2026-03-09".to_string()),
                    ..Default::default()
                },
            }))
            .expect("get snapshot after remove")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert!(
            snap_after_remove.timetable.expect("timetable").week.rows[0].slots[4]
                .items
                .is_empty()
        );
    }

    #[test]
    fn dispatches_timetable_week_override_mutations_and_reconciles_via_snapshot() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "SessionTimetableOverridesVault");

        session
            .execute(VaultRequest::Mutate(VaultMutation::SaveScheduleTemplate {
                input: crate::vault::SaveScheduleTemplateInput {
                    active_weekdays: vec![1, 2, 3, 4, 5],
                    rows: vec![crate::vault::ScheduleTemplateRowInput {
                        id: None,
                        start_time: "08:30".to_string(),
                        end_time: Some("09:00".to_string()),
                        default_label: Some("Circle Time".to_string()),
                        slots: vec![],
                    }],
                },
            }))
            .expect("save template");

        // Day Off
        let after_day_off = match session
            .execute(VaultRequest::Mutate(VaultMutation::SetTimetableDayOff {
                input: crate::vault::SetTimetableDayOffInput {
                    week_start_date: "2026-03-09".to_string(),
                    weekday: 1,
                    is_day_off: true,
                    reason: Some("Holiday".to_string()),
                },
            }))
            .expect("set day off")
        {
            VaultReply::Mutate(VaultMutationReply::SetTimetableDayOff { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert!(after_day_off.days[0].is_day_off);
        assert_eq!(after_day_off.days[0].day_off_reason.as_deref(), Some("Holiday"));

        // Extra Day
        let after_extra = match session
            .execute(VaultRequest::Mutate(VaultMutation::ToggleTimetableExtraDay {
                input: crate::vault::ToggleTimetableExtraDayInput {
                    week_start_date: "2026-03-09".to_string(),
                    weekday: 6,
                    enabled: true,
                },
            }))
            .expect("enable extra day")
        {
            VaultReply::Mutate(VaultMutationReply::ToggleTimetableExtraDay { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(after_extra.days.len(), 6);
        assert!(after_extra.days[5].is_extra_day);

        // Week-only row upsert, hide, reorder, restore
        let after_add_row = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpsertTimetableWeekRow {
                input: crate::vault::UpsertTimetableWeekRowInput {
                    week_start_date: "2026-03-09".to_string(),
                    row_id: None,
                    start_time: "15:00".to_string(),
                    end_time: None,
                    default_label: Some("Parent Showcase".to_string()),
                },
            }))
            .expect("add week row")
        {
            VaultReply::Mutate(VaultMutationReply::UpsertTimetableWeekRow { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(after_add_row.rows.len(), 2);
        let row0_id = after_add_row.rows[0].id.clone();
        let row1_id = after_add_row.rows[1].id.clone();

        session
            .execute(VaultRequest::Mutate(VaultMutation::ReorderTimetableWeekRows {
                input: crate::vault::ReorderTimetableWeekRowsInput {
                    week_start_date: "2026-03-09".to_string(),
                    ordered_row_ids: vec![row1_id.clone(), row0_id.clone()],
                },
            }))
            .expect("reorder rows");

        session
            .execute(VaultRequest::Mutate(VaultMutation::HideTimetableWeekRow {
                input: crate::vault::HideTimetableWeekRowInput {
                    week_start_date: "2026-03-09".to_string(),
                    row_id: row0_id.clone(),
                },
            }))
            .expect("hide row");

        session
            .execute(VaultRequest::Mutate(VaultMutation::RestoreTimetableWeekRow {
                input: crate::vault::RestoreTimetableWeekRowInput {
                    week_start_date: "2026-03-09".to_string(),
                    row_id: row0_id.clone(),
                },
            }))
            .expect("restore row");

        let snap = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Timetable,
                    timetable_week_start: Some("2026-03-09".to_string()),
                    ..Default::default()
                },
            }))
            .expect("get snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let week = snap.timetable.expect("timetable snapshot").week;
        assert_eq!(week.days.len(), 6);
        assert!(week.days[0].is_day_off);
        assert_eq!(week.rows[0].id, row1_id);
        assert_eq!(week.rows[1].id, row0_id);
        assert!(!week.rows[1].is_hidden);
    }

    #[test]
    fn dispatches_apply_schedule_template_and_copy_previous_week_and_reconciles_snapshot() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "SessionTimetableSyncCopyVault");

        let template_v1 = match session
            .execute(VaultRequest::Mutate(VaultMutation::SaveScheduleTemplate {
                input: crate::vault::SaveScheduleTemplateInput {
                    active_weekdays: vec![1, 2, 3, 4, 5],
                    rows: vec![
                        crate::vault::ScheduleTemplateRowInput {
                            id: None,
                            start_time: "08:30".to_string(),
                            end_time: None,
                            default_label: Some("Circle Time".to_string()),
                            slots: vec![],
                        },
                        crate::vault::ScheduleTemplateRowInput {
                            id: None,
                            start_time: "10:30".to_string(),
                            end_time: None,
                            default_label: Some("Music".to_string()),
                            slots: vec![],
                        },
                    ],
                },
            }))
            .expect("save v1 template")
        {
            VaultReply::Mutate(VaultMutationReply::SaveScheduleTemplate { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };

        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Opening Song".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };

        // Populate 2026-03-09 Row 1 (Music) with lesson & Day Off on Tuesday
        session
            .execute(VaultRequest::Mutate(VaultMutation::AddTimetableSlotItem {
                input: crate::vault::AddTimetableSlotItemInput {
                    week_start_date: "2026-03-09".to_string(),
                    week_row_id: template_v1.rows[1].id.clone(),
                    weekday: 1,
                    item_kind: crate::vault::TimetableItemKind::Lesson,
                    item_id: lesson.summary.id,
                    target_index: None,
                },
            }))
            .expect("add slot item");
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetTimetableDayOff {
                input: crate::vault::SetTimetableDayOffInput {
                    week_start_date: "2026-03-09".to_string(),
                    weekday: 2,
                    is_day_off: true,
                    reason: Some("Holiday".to_string()),
                },
            }))
            .expect("set day off");

        // Edit template to remove Row 1 (Music)
        session
            .execute(VaultRequest::Mutate(VaultMutation::SaveScheduleTemplate {
                input: crate::vault::SaveScheduleTemplateInput {
                    active_weekdays: vec![1, 2, 3, 4, 5],
                    rows: vec![crate::vault::ScheduleTemplateRowInput {
                        id: Some(template_v1.rows[0].id.clone()),
                        start_time: "08:45".to_string(),
                        end_time: None,
                        default_label: Some("Morning Circle".to_string()),
                        slots: vec![],
                    }],
                },
            }))
            .expect("save v2 template");

        // Snapshot for 2026-03-09 reports templateDiffers = true
        let snap_drifted = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Timetable,
                    timetable_week_start: Some("2026-03-09".to_string()),
                    ..Default::default()
                },
            }))
            .expect("snapshot drifted")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert!(snap_drifted.timetable.expect("timetable").template_differs);

        // ApplyScheduleTemplateToWeek updates week & moves removed-row item to Unscheduled Tray
        let synced = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::ApplyScheduleTemplateToWeek {
                    week_start_date: "2026-03-09".to_string(),
                },
            ))
            .expect("apply template")
        {
            VaultReply::Mutate(VaultMutationReply::ApplyScheduleTemplateToWeek { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(synced.rows.len(), 1);
        assert_eq!(synced.unscheduled_items.len(), 1);

        // Next week 2026-03-16 sees previousWeekHasContent = true and copies cleanly without Day Off
        let next_snap_before = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Timetable,
                    timetable_week_start: Some("2026-03-16".to_string()),
                    ..Default::default()
                },
            }))
            .expect("next snap before copy")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert!(
            next_snap_before
                .timetable
                .expect("timetable")
                .previous_week_has_content
        );

        let copied = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::CopyPreviousTimetableWeek {
                    week_start_date: "2026-03-16".to_string(),
                },
            ))
            .expect("copy previous week")
        {
            VaultReply::Mutate(VaultMutationReply::CopyPreviousTimetableWeek { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert!(copied.is_materialized);
        assert_eq!(copied.unscheduled_items.len(), 1);
        assert!(!copied.days[1].is_day_off);
    }

    #[test]
    fn export_timetable_week_bundle_writes_monday_named_zip_to_export_dir_and_snapshot_reports_estimate()
    {
        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "TimetableBundleSessionVault");

        let template = match session
            .execute(VaultRequest::Mutate(VaultMutation::SaveScheduleTemplate {
                input: crate::vault::SaveScheduleTemplateInput {
                    active_weekdays: vec![1, 2],
                    rows: vec![crate::vault::ScheduleTemplateRowInput {
                        id: None,
                        start_time: "08:30".to_string(),
                        end_time: None,
                        default_label: Some("Circle Time".to_string()),
                        slots: vec![],
                    }],
                },
            }))
            .expect("save template")
        {
            VaultReply::Mutate(VaultMutationReply::SaveScheduleTemplate { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };

        let lesson = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Rainy Circle".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create lesson")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };

        session
            .execute(VaultRequest::Mutate(VaultMutation::AddTimetableSlotItem {
                input: crate::vault::AddTimetableSlotItemInput {
                    week_start_date: "2026-03-09".to_string(),
                    week_row_id: template.rows[0].id.clone(),
                    weekday: 1,
                    item_kind: crate::vault::TimetableItemKind::Lesson,
                    item_id: lesson.summary.id,
                    target_index: None,
                },
            }))
            .expect("schedule lesson");

        // Snapshot reflects non-zero live bundle estimate
        let snap = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Timetable,
                    timetable_week_start: Some("2026-03-09".to_string()),
                    ..Default::default()
                },
            }))
            .expect("get snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        let timetable = snap.timetable.expect("timetable snapshot");
        assert!(timetable.bundle_estimate.total_bytes > 0);
        assert_eq!(timetable.excluded_inactive_item_count, 0);

        // Export uses canonical week Monday (2026-03-09), NOT session's export_date_override (2026-11-30)
        let exported = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::ExportTimetableWeekBundle {
                    week_start_date: "2026-03-11".to_string(),
                },
            ))
            .expect("export weekly bundle")
        {
            VaultReply::Mutate(VaultMutationReply::ExportTimetableWeekBundle { data }) => data,
            other => panic!("unexpected reply: {other:?}"),
        };
        assert_eq!(exported.zip_filename, "Week_Prep_2026-03-09.zip");
        assert!(Path::new(&exported.zip_path).is_file());
        assert!(Path::new(&exported.zip_path).starts_with(dir.path().join("exports")));
    }

    #[test]
    fn session_dispatches_prep_checklist_queries_and_mutations() {
        use crate::vault::{
            AddTimetableSlotItemInput, MarkWeekAssetsPrintedInput, PrepPrintState,
            ResolvePrintBatchInput, SaveScheduleTemplateInput, ScheduleTemplateRowInput,
            SetWeekAssetPrepStepInput, TimetableItemKind, ToggleWeekAssetPrepStepInput,
            UpdateAssetPrepConfigInput, UpdateWeekAssetPrepStepsInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "PrepSessionVault");

        let template = match session
            .execute(VaultRequest::Mutate(VaultMutation::SaveScheduleTemplate {
                input: SaveScheduleTemplateInput {
                    active_weekdays: vec![1, 2],
                    rows: vec![ScheduleTemplateRowInput {
                        id: None,
                        start_time: "09:00".to_string(),
                        end_time: None,
                        default_label: Some("Morning".to_string()),
                        slots: vec![],
                    }],
                },
            }))
            .expect("save template")
        {
            VaultReply::Mutate(VaultMutationReply::SaveScheduleTemplate { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let pdf = dir.path().join("cards.pdf");
        fs::write(&pdf, b"%PDF-1.4\n/Type /Page\n").unwrap();
        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![pdf.to_string_lossy().into_owned()],
                    ..Default::default()
                },
            }))
            .expect("import")
        {
            VaultReply::Mutate(VaultMutationReply::ImportFileAssets { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let asset_id = imported.assets[0].id.clone();

        session
            .execute(VaultRequest::Mutate(VaultMutation::AddTimetableSlotItem {
                input: AddTimetableSlotItemInput {
                    week_start_date: "2026-03-09".to_string(),
                    week_row_id: template.rows[0].id.clone(),
                    weekday: 1,
                    item_kind: TimetableItemKind::Asset,
                    item_id: asset_id.clone(),
                    target_index: None,
                },
            }))
            .expect("schedule");

        let updated_asset = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateAssetPrepConfig {
                input: UpdateAssetPrepConfigInput {
                    asset_id: asset_id.clone(),
                    prep_steps: Some(vec!["print".into(), "laminate".into()]),
                    ..Default::default()
                },
            }))
            .expect("update prep config")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateAssetPrepConfig { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(updated_asset.prep_steps, vec!["print", "laminate"]);

        let checklist = match session
            .execute(VaultRequest::Query(
                VaultQuery::GetTimetableWeekPrepChecklist {
                    week_start_date: Some("2026-03-09".to_string()),
                },
            ))
            .expect("get checklist")
        {
            VaultReply::Query(VaultQueryReply::GetTimetableWeekPrepChecklist { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(checklist.items.len(), 1);
        assert_eq!(checklist.remaining_total_count, 2);

        let after_printed = match session
            .execute(VaultRequest::Mutate(VaultMutation::MarkWeekAssetsPrinted {
                input: MarkWeekAssetsPrintedInput {
                    week_start_date: "2026-03-09".to_string(),
                    asset_ids: vec![asset_id.clone()],
                },
            }))
            .expect("mark printed")
        {
            VaultReply::Mutate(VaultMutationReply::MarkWeekAssetsPrinted { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(after_printed.remaining_print_count, 0);
        assert_eq!(after_printed.remaining_other_prep_count, 1);

        let batch = match session
            .execute(VaultRequest::Query(VaultQuery::ResolvePrintBatch {
                input: ResolvePrintBatchInput::TimetableWeek {
                    week_start_date: Some("2026-03-09".to_string()),
                    include_unscheduled: Some(false),
                },
            }))
            .expect("resolve week batch")
        {
            VaultReply::Query(VaultQueryReply::ResolvePrintBatch { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            batch.printable_items[0].prep_print_state,
            PrepPrintState::AlreadyPrinted
        );
        assert!(!batch.printable_items[0].default_checked);

        let after_week_step = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::UpdateWeekAssetPrepSteps {
                    input: UpdateWeekAssetPrepStepsInput {
                        week_start_date: "2026-03-09".to_string(),
                        asset_id: asset_id.clone(),
                        add_steps: vec!["Hole punch".to_string()],
                        remove_steps: vec![],
                    },
                },
            ))
            .expect("add week step")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateWeekAssetPrepSteps { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(after_week_step.remaining_other_prep_count, 2);

        let after_toggle = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::ToggleWeekAssetPrepStep {
                    input: ToggleWeekAssetPrepStepInput {
                        week_start_date: "2026-03-09".to_string(),
                        asset_id: asset_id.clone(),
                        step: "laminate".to_string(),
                    },
                },
            ))
            .expect("toggle step")
        {
            VaultReply::Mutate(VaultMutationReply::ToggleWeekAssetPrepStep { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(after_toggle.remaining_other_prep_count, 1);

        let after_set = match session
            .execute(VaultRequest::Mutate(VaultMutation::SetWeekAssetPrepStep {
                input: SetWeekAssetPrepStepInput {
                    week_start_date: "2026-03-09".to_string(),
                    asset_id,
                    step: "Hole punch".to_string(),
                    completed: true,
                },
            }))
            .expect("set step")
        {
            VaultReply::Mutate(VaultMutationReply::SetWeekAssetPrepStep { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(after_set.is_week_ready);
    }

    #[test]
    fn dispatches_calendar_event_and_todo_operations_and_reconciles_snapshot() {
        use crate::vault::{
            CalendarRangeFilter, CreateCalendarEventInput, CreateCalendarTodoInput,
            DeleteCalendarEventInput, ListCalendarTodosFilter, ReorderCalendarTodosInput,
            SetCalendarTodoCompletedInput, UpdateCalendarEventInput, UpdateCalendarTodoInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "CalendarSessionVault");

        let created_event = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateCalendarEvent {
                input: CreateCalendarEventInput {
                    title: "Christmas Performance".to_string(),
                    start_date: "2026-12-18".to_string(),
                    color: Some("amber".to_string()),
                    ..Default::default()
                },
            }))
            .expect("create event")
        {
            VaultReply::Mutate(VaultMutationReply::CreateCalendarEvent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let duplicated = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::DuplicateCalendarEvent {
                    id: created_event.id.clone(),
                },
            ))
            .expect("duplicate event")
        {
            VaultReply::Mutate(VaultMutationReply::DuplicateCalendarEvent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_ne!(duplicated.id, created_event.id);

        session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateCalendarEvent {
                input: UpdateCalendarEventInput {
                    id: duplicated.id.clone(),
                    title: Some("Dress Rehearsal".to_string()),
                    start_date: Some("2026-12-17".to_string()),
                    end_date: Some("2026-12-17".to_string()),
                    ..Default::default()
                },
            }))
            .expect("update duplicated");

        let todo_a = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateCalendarTodo {
                input: CreateCalendarTodoInput {
                    title: "Buy stage tinsel".to_string(),
                    event_id: Some(created_event.id.clone()),
                    ..Default::default()
                },
            }))
            .expect("create todo a")
        {
            VaultReply::Mutate(VaultMutationReply::CreateCalendarTodo { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let todo_b = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateCalendarTodo {
                input: CreateCalendarTodoInput {
                    title: "Order costumes".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create todo b")
        {
            VaultReply::Mutate(VaultMutationReply::CreateCalendarTodo { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateCalendarTodo {
                input: UpdateCalendarTodoInput {
                    id: todo_b.id.clone(),
                    notes: Some("Check sizes".to_string()),
                    ..Default::default()
                },
            }))
            .expect("update todo");

        session
            .execute(VaultRequest::Mutate(VaultMutation::ReorderCalendarTodos {
                input: ReorderCalendarTodosInput {
                    ordered_ids: vec![todo_b.id.clone(), todo_a.id.clone()],
                },
            }))
            .expect("reorder todos");

        session
            .execute(VaultRequest::Mutate(
                VaultMutation::SetCalendarTodoCompleted {
                    input: SetCalendarTodoCompletedInput {
                        id: todo_b.id.clone(),
                        completed: true,
                    },
                },
            ))
            .expect("complete todo b");

        let cleared = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::ClearCompletedCalendarTodos,
            ))
            .expect("clear completed")
        {
            VaultReply::Mutate(VaultMutationReply::ClearCompletedCalendarTodos { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(cleared, 1);

        let queried_events = match session
            .execute(VaultRequest::Query(VaultQuery::ListCalendarEvents {
                filter: CalendarRangeFilter {
                    start_date: Some("2026-12-01".to_string()),
                    end_date: Some("2026-12-31".to_string()),
                    query: None,
                },
            }))
            .expect("list events")
        {
            VaultReply::Query(VaultQueryReply::ListCalendarEvents { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(queried_events.len(), 2);

        let queried_todos = match session
            .execute(VaultRequest::Query(VaultQuery::ListCalendarTodos {
                filter: ListCalendarTodosFilter::default(),
            }))
            .expect("list todos")
        {
            VaultReply::Query(VaultQueryReply::ListCalendarTodos { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(queried_todos.len(), 1);
        assert_eq!(queried_todos[0].id, todo_a.id);

        // Delete event keeping linked todo standalone
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteCalendarEvent {
                input: DeleteCalendarEventInput {
                    id: created_event.id.clone(),
                    delete_linked_todos: false,
                },
            }))
            .expect("delete event");

        let snap = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Calendar,
                    ..Default::default()
                },
            }))
            .expect("snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(snap.effective_nav_selection, NavSelection::Calendar);
        assert_eq!(snap.calendar_events.len(), 1);
        assert_eq!(snap.calendar_events[0].title, "Dress Rehearsal");
        assert_eq!(snap.calendar_todos.len(), 1);
        assert_eq!(snap.calendar_todos[0].event_id, None);

        // Delete remaining todo
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteCalendarTodo {
                id: todo_a.id.clone(),
            }))
            .expect("delete todo");
    }

    #[test]
    fn search_command_palette_roundtrips_through_session() {
        let dir = TempDir::new().expect("temp dir");
        let (session, _trash) = test_session(&dir);
        let vault_path = dir.path().join("SearchSessionVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Senses Flashcards Lesson".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create lesson");

        let reply = match session
            .execute(VaultRequest::Query(VaultQuery::SearchCommandPalette {
                input: crate::vault::CommandPaletteSearchInput {
                    query: "snfl".to_string(),
                    limit_per_group: Some(5),
                    today: Some("2026-12-12".to_string()),
                },
            }))
            .expect("search command palette")
        {
            VaultReply::Query(VaultQueryReply::SearchCommandPalette { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        assert!(!reply.is_empty_query);
        assert_eq!(reply.lessons.len(), 1);
        assert_eq!(reply.lessons[0].title, "Senses Flashcards Lesson");
        assert!(!reply.lessons[0].title_match_indices.is_empty());
    }

    #[test]
    fn classroom_workspace_silent_class_selection_starter_sections_and_atomic_setup() {
        use crate::vault::{
            ClassroomWorkspaceInput, CreateClassInput, CreateClassWithStudentsInput,
            InitialStudentDraft, UpdateClassInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, _trash, _root) = open_fresh_vault(&dir, "ClassroomShellVault");

        // 0 classes -> active_class is None, 6 pre-seeded learning domains present
        let empty_ws = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: ClassroomWorkspaceInput::default(),
            }))
            .expect("empty workspace")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(empty_ws.active_class.is_none());
        assert!(empty_ws.classes.is_empty());
        assert_eq!(empty_ws.learning_domains.len(), 6);
        assert!(empty_ws.report_sections.is_empty());

        // Atomic rollback when CreateClassWithStudents has colliding short_names
        let err = session
            .execute(VaultRequest::Mutate(
                VaultMutation::CreateClassWithStudents {
                    input: CreateClassWithStudentsInput {
                        name: "K2 Bears".to_string(),
                        academic_year: Some("2026-27".to_string()),
                        coverage_radar_target: Some(4),
                        initial_students: vec![
                            InitialStudentDraft {
                                full_name: "Maya Chen".to_string(),
                                short_name: "Maya".to_string(),
                                pronouns: Some("she/her".to_string()),
                                avatar_color: Some("rose".to_string()),
                            },
                            InitialStudentDraft {
                                full_name: "Maya Lin".to_string(),
                                short_name: "maya".to_string(),
                                pronouns: None,
                                avatar_color: None,
                            },
                        ],
                    },
                },
            ))
            .expect_err("duplicate short_name should roll back");
        assert!(matches!(err, VaultError::Validation(_)));

        let after_rollback = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: ClassroomWorkspaceInput::default(),
            }))
            .expect("workspace after rollback")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(after_rollback.classes.is_empty());

        // Atomic setup succeeds and seeds the 4 starter Report Sections mapped to pre-seeded domains
        let created = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::CreateClassWithStudents {
                    input: CreateClassWithStudentsInput {
                        name: "K2 Bears".to_string(),
                        academic_year: Some("2026-27".to_string()),
                        coverage_radar_target: Some(4),
                        initial_students: vec![
                            InitialStudentDraft {
                                full_name: "Maya Chen".to_string(),
                                short_name: "Maya".to_string(),
                                pronouns: Some("she/her".to_string()),
                                avatar_color: Some("rose".to_string()),
                            },
                            InitialStudentDraft {
                                full_name: "Leo Park".to_string(),
                                short_name: "Leo".to_string(),
                                pronouns: Some("he/him".to_string()),
                                avatar_color: Some("blue".to_string()),
                            },
                        ],
                    },
                },
            ))
            .expect("create class with students")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClassWithStudents { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(created.class.name, "K2 Bears");
        assert_eq!(created.class.coverage_radar_target, 4);
        assert_eq!(created.students.len(), 2);

        let section_names: Vec<&str> = created
            .report_sections
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(
            section_names,
            vec![
                "Overview",
                "Social & Self-Help",
                "Motor Skills",
                "Language & Inquiry",
            ]
        );
        let domain_name_by_id: std::collections::HashMap<String, String> = empty_ws
            .learning_domains
            .iter()
            .map(|d| (d.id.clone(), d.name.clone()))
            .collect();
        let mapped_names = |idx: usize| -> Vec<String> {
            created.report_sections[idx]
                .domain_ids
                .iter()
                .map(|id| domain_name_by_id[id].clone())
                .collect()
        };
        assert!(mapped_names(0).is_empty());
        assert_eq!(mapped_names(1), vec!["Self-Help", "Social"]);
        assert_eq!(mapped_names(2), vec!["Motor"]);
        assert_eq!(mapped_names(3), vec!["Inquiry", "Language", "Numeracy"]);

        // Silent single active class auto-selection
        let ws1 = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: ClassroomWorkspaceInput::default(),
            }))
            .expect("ws1")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            ws1.active_class.as_ref().map(|c| c.id.as_str()),
            Some(created.class.id.as_str())
        );

        // Create second class via CreateClass -> also seeds starter sections, preferred_class_id switches
        let class_b = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K1 Foxes".to_string(),
                    academic_year: Some("2026-27".to_string()),
                    coverage_radar_target: None,
                },
            }))
            .expect("create second class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let ws_b = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: ClassroomWorkspaceInput {
                    preferred_class_id: Some(class_b.id.clone()),
                    as_of_date: None,
                },
            }))
            .expect("ws_b")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            ws_b.active_class.as_ref().map(|c| c.id.as_str()),
            Some(class_b.id.as_str())
        );
        assert_eq!(ws_b.report_sections.len(), 4);

        // Update class & archive class_b -> preferred_class_id falls back to active class_a
        session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateClass {
                input: UpdateClassInput {
                    id: created.class.id.clone(),
                    name: Some("K2 Sunbears".to_string()),
                    coverage_radar_target: Some(5),
                    ..Default::default()
                },
            }))
            .expect("update class");
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetClassArchived {
                class_id: class_b.id.clone(),
                archived: true,
            }))
            .expect("archive class_b");

        let ws_fallback = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: ClassroomWorkspaceInput {
                    preferred_class_id: Some(class_b.id.clone()),
                    as_of_date: None,
                },
            }))
            .expect("ws fallback")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            ws_fallback.active_class.as_ref().map(|c| c.name.as_str()),
            Some("K2 Sunbears")
        );
        assert_eq!(ws_fallback.classes.len(), 2);

        // NavSelection::Classroom round-trips through GetVaultSnapshot
        let snap = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput {
                    nav_selection: NavSelection::Classroom,
                    ..Default::default()
                },
            }))
            .expect("classroom snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(snap.effective_nav_selection, NavSelection::Classroom);
        assert_eq!(snap.classroom_unsorted_notes_count, 0);
    }

    #[test]
    fn classroom_students_avatars_domains_sections_and_window_counts_roundtrip() {
        use crate::vault::{
            ClassroomWorkspaceInput, CreateClassInput, CreateLearningDomainInput,
            CreateMonthlyReportInput, CreateObservationInput, CreateReportSectionInput,
            CreateStudentInput, CreateUnsortedNoteInput, UpdateLearningDomainInput,
            UpdateReportSectionInput, UpdateStudentInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, trash, vault_root) = open_fresh_vault(&dir, "ClassroomRosterVault");

        let class = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Owls".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let maya = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Maya Chen".to_string(),
                    short_name: "Maya".to_string(),
                    aliases: vec!["Mimi".to_string()],
                    pronouns: Some("she/her".to_string()),
                    avatar_color: Some("violet".to_string()),
                    face_consent: None,
                },
            }))
            .expect("create maya")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // Upload managed avatar via session op and verify safe path resolution
        let avatar_src = dir.path().join("maya.png");
        fs::write(&avatar_src, b"\x89PNG\r\n\x1a\nmaya-avatar").expect("write png");
        let maya = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::SetStudentAvatarFromFile {
                    student_id: maya.id.clone(),
                    source_path: avatar_src.to_string_lossy().into_owned(),
                },
            ))
            .expect("set avatar")
        {
            VaultReply::Mutate(VaultMutationReply::SetStudentAvatarFromFile { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let avatar_rel = maya
            .avatar_relative_path
            .as_deref()
            .expect("avatar_relative_path");
        assert!(avatar_rel.starts_with("classroom_photos/avatars/"));

        let resolved_avatar = session
            .resolve_student_avatar_path(&maya.id)
            .expect("resolve avatar")
            .expect("avatar file exists");
        assert!(resolved_avatar.is_file());

        // Enrolments path is strictly rejected by resolve_classroom_avatar_path
        let enrol_dir = Path::new(&vault_root)
            .join("classroom_photos")
            .join("enrolments")
            .join("ref-1");
        fs::create_dir_all(&enrol_dir).expect("mkdir enrolments");
        fs::write(enrol_dir.join("face.jpg"), b"biometric").expect("write enrol");
        let enrol_err = session
            .resolve_classroom_avatar_path("classroom_photos/enrolments/ref-1/face.jpg")
            .expect_err("enrolments must never be served as avatar");
        assert!(matches!(enrol_err, VaultError::Validation(_)));

        // Clear avatar routes old file to Trash
        let cleared = match session
            .execute(VaultRequest::Mutate(VaultMutation::ClearStudentAvatar {
                student_id: maya.id.clone(),
            }))
            .expect("clear avatar")
        {
            VaultReply::Mutate(VaultMutationReply::ClearStudentAvatar { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(cleared.avatar_relative_path.is_none());
        assert_eq!(trash.trashed_paths().len(), 1);
        assert!(session
            .resolve_student_avatar_path(&maya.id)
            .expect("resolve cleared")
            .is_none());

        // Seed observations + a prior completed monthly report + an unsorted note directly on the vault
        session
            .with_vault_mut(|vault| {
                vault.create_monthly_report(CreateMonthlyReportInput {
                    class_id: class.id.clone(),
                    student_id: maya.id.clone(),
                    period_start: "2026-02-01".to_string(),
                    period_end: "2026-02-28".to_string(),
                    period_label: Some("Feb 2026".to_string()),
                    status: Some(crate::vault::MonthlyReportStatus::Done),
                    ..Default::default()
                })?;
                // Before open window (in Feb)
                vault.create_observation(CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Old note from February".to_string(),
                    student_ids: vec![maya.id.clone()],
                    observed_at: Some("2026-02-20T09:00:00Z".to_string()),
                    ..Default::default()
                })?;
                // Inside open window (2026-03-01..=2026-03-15)
                vault.create_observation(CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Shared blocks with Leo during free play".to_string(),
                    student_ids: vec![maya.id.clone()],
                    observed_at: Some("2026-03-05T10:15:00Z".to_string()),
                    ..Default::default()
                })?;
                vault.create_unsorted_note(CreateUnsortedNoteInput {
                    class_id: class.id.clone(),
                    raw_text: "Raw hallway note".to_string(),
                    ..Default::default()
                })?;
                Ok(())
            })
            .expect("seed fieldnotes");

        // Workspace open-window count reflects only post-Feb-28 observations + unsorted count = 1
        let ws = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: ClassroomWorkspaceInput {
                    preferred_class_id: None,
                    as_of_date: Some("2026-03-15".to_string()),
                },
            }))
            .expect("ws with counts")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(ws.unsorted_notes_count, 1);
        assert_eq!(ws.student_window_counts.len(), 1);
        assert_eq!(ws.student_window_counts[0].student_id, maya.id);
        assert_eq!(ws.student_window_counts[0].observation_count, 1);
        assert_eq!(ws.student_window_counts[0].window_start, "2026-03-01");
        assert_eq!(ws.student_window_counts[0].window_end, "2026-03-15");

        // VaultSnapshot surfaces classroom_unsorted_notes_count for sidebar badge
        let snap = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput::default(),
            }))
            .expect("snap")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(snap.classroom_unsorted_notes_count, 1);

        // StudentInspectorDetail returns full observation & monthly report history
        let detail = match session
            .execute(VaultRequest::Query(VaultQuery::GetStudentInspectorDetail {
                student_id: maya.id.clone(),
                as_of_date: Some("2026-03-15".to_string()),
            }))
            .expect("inspector detail")
        {
            VaultReply::Query(VaultQueryReply::GetStudentInspectorDetail { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(detail.observations.len(), 2);
        assert_eq!(detail.monthly_reports.len(), 1);
        assert_eq!(detail.window_observation_count, 1);

        // Learning Domains & Report Sections CRUD + reorder + domain remap
        let phonics = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLearningDomain {
                input: CreateLearningDomainInput {
                    name: "Phonics".to_string(),
                    color_token: Some("indigo".to_string()),
                    include_in_planning: None,
                },
            }))
            .expect("create domain")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLearningDomain { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let phonics = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateLearningDomain {
                input: UpdateLearningDomainInput {
                    id: phonics.id.clone(),
                    name: Some("Phonics & Reading".to_string()),
                    color_token: Some("sky".to_string()),
                    include_in_planning: Some(false),
                },
            }))
            .expect("update domain")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateLearningDomain { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(phonics.name, "Phonics & Reading");
        assert!(!phonics.include_in_planning);

        let custom_sec = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateReportSection {
                input: CreateReportSectionInput {
                    class_id: class.id.clone(),
                    name: "Literacy".to_string(),
                    sort_order: None,
                    domain_ids: vec![phonics.id.clone()],
                },
            }))
            .expect("create section")
        {
            VaultReply::Mutate(VaultMutationReply::CreateReportSection { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(custom_sec.domain_ids, vec![phonics.id.clone()]);

        let updated_sec = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateReportSection {
                input: UpdateReportSectionInput {
                    id: custom_sec.id.clone(),
                    name: Some("Early Literacy".to_string()),
                    ..Default::default()
                },
            }))
            .expect("rename section")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateReportSection { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(updated_sec.name, "Early Literacy");

        let mut all_section_ids: Vec<String> = ws.report_sections.iter().map(|s| s.id.clone()).collect();
        all_section_ids.insert(0, custom_sec.id.clone());
        let reordered = match session
            .execute(VaultRequest::Mutate(VaultMutation::ReorderReportSections {
                class_id: class.id.clone(),
                ordered_section_ids: all_section_ids,
            }))
            .expect("reorder sections")
        {
            VaultReply::Mutate(VaultMutationReply::ReorderReportSections { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(reordered[0].id, custom_sec.id);

        session
            .execute(VaultRequest::Mutate(VaultMutation::SetReportSectionDomains {
                section_id: custom_sec.id.clone(),
                domain_ids: vec![],
            }))
            .expect("clear section domains");
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteReportSection {
                section_id: custom_sec.id.clone(),
            }))
            .expect("delete section");
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteLearningDomain {
                domain_id: phonics.id.clone(),
            }))
            .expect("delete domain");

        // Archive / restore / update / delete student
        let updated_maya = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateStudent {
                input: UpdateStudentInput {
                    id: maya.id.clone(),
                    full_name: Some("Maya Chen-Wu".to_string()),
                    ..Default::default()
                },
            }))
            .expect("update student")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(updated_maya.full_name, "Maya Chen-Wu");

        let archived_maya = match session
            .execute(VaultRequest::Mutate(VaultMutation::SetStudentActive {
                student_id: maya.id.clone(),
                active: false,
            }))
            .expect("archive student")
        {
            VaultReply::Mutate(VaultMutationReply::SetStudentActive { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(!archived_maya.active);

        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteStudent {
                student_id: maya.id.clone(),
            }))
            .expect("delete student");
    }

    #[test]
    fn classroom_daily_log_quick_capture_radar_peek_observation_crud_and_palette_search() {
        use crate::quick_capture::AutocompleteTriggerKind;
        use crate::vault::{
            CommandPaletteSearchInput, CoverageRadarWindow, CreateClassInput,
            CreateMonthlyReportInput, CreateObservationInput, CreateStudentInput,
            CreateUnsortedNoteInput, ListObservationsFilter, OpenCoverageRadarInput,
            QuickCaptureAnalyzeInput, StudentPeekInput, UpdateObservationInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "ClassroomDailyLogVault");

        let class = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    coverage_radar_target: Some(2),
                    ..Default::default()
                },
            }))
            .expect("create class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let maya = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Maya Chen".to_string(),
                    short_name: "Maya".to_string(),
                    aliases: vec!["小美".to_string()],
                    ..Default::default()
                },
            }))
            .expect("create maya")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let leo_c = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Leo Chen".to_string(),
                    short_name: "Leo C.".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create leo c")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let leo_m = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Leo Martinez".to_string(),
                    short_name: "Leo M.".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create leo m")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let archived_student = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Maya Old".to_string(),
                    short_name: "MayaOld".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create archived student")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetStudentActive {
                student_id: archived_student.id.clone(),
                active: false,
            }))
            .expect("archive student");

        let ws_init = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: Default::default(),
            }))
            .expect("get workspace")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let social = ws_init
            .learning_domains
            .into_iter()
            .find(|d| d.name.eq_ignore_ascii_case("Social"))
            .expect("seeded Social domain");

        // 1. AnalyzeQuickCapture: ambiguous @Leo + unknown #Drama + known #Social
        let ambig_analysis = match session
            .execute(VaultRequest::Query(VaultQuery::AnalyzeQuickCapture {
                input: QuickCaptureAnalyzeInput {
                    class_id: class.id.clone(),
                    raw_text: "@Leo shared trains #Social #Drama".to_string(),
                    cursor_utf16: Some(4),
                },
            }))
            .expect("analyze ambiguous")
        {
            VaultReply::Query(VaultQueryReply::AnalyzeQuickCapture { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(ambig_analysis.ambiguous_items.len(), 1);
        assert_eq!(ambig_analysis.ambiguous_items[0].raw_token, "@Leo");
        assert_eq!(ambig_analysis.ambiguous_items[0].candidates.len(), 2);
        assert_eq!(
            ambig_analysis.ambiguous_items[0].plain_text_resolved_text,
            "Leo shared trains #Social #Drama"
        );
        assert_eq!(ambig_analysis.resolved_domain_ids, vec![social.id.clone()]);
        assert_eq!(ambig_analysis.unknown_domains.len(), 1);
        assert_eq!(ambig_analysis.unknown_domains[0].name, "Drama");
        assert_eq!(
            ambig_analysis.unknown_domains[0].plain_text_resolved_text,
            "@Leo shared trains #Social Drama"
        );
        assert_eq!(
            ambig_analysis.autocomplete_trigger.as_ref().map(|t| t.kind),
            Some(AutocompleteTriggerKind::Student)
        );
        assert_eq!(ambig_analysis.autocomplete_suggestions.len(), 2);

        // Selecting candidate 0 resolves ambiguity cleanly
        let resolved_for_leo_c = ambig_analysis.ambiguous_items[0].candidates[0]
            .resolved_text
            .clone();
        let clean_analysis = match session
            .execute(VaultRequest::Query(VaultQuery::AnalyzeQuickCapture {
                input: QuickCaptureAnalyzeInput {
                    class_id: class.id.clone(),
                    raw_text: resolved_for_leo_c,
                    cursor_utf16: None,
                },
            }))
            .expect("analyze resolved")
        {
            VaultReply::Query(VaultQueryReply::AnalyzeQuickCapture { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(clean_analysis.ambiguous_items.is_empty());
        assert_eq!(clean_analysis.parse.student_ids, vec![leo_c.id.clone()]);
        assert_eq!(clean_analysis.parse.body, "shared trains");

        // CJK UTF-16 cursor autocomplete trigger
        let cjk_text = "今天 @小";
        let cjk_analysis = match session
            .execute(VaultRequest::Query(VaultQuery::AnalyzeQuickCapture {
                input: QuickCaptureAnalyzeInput {
                    class_id: class.id.clone(),
                    raw_text: cjk_text.to_string(),
                    cursor_utf16: Some(cjk_text.encode_utf16().count() as u32),
                },
            }))
            .expect("analyze cjk")
        {
            VaultReply::Query(VaultQueryReply::AnalyzeQuickCapture { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(cjk_analysis.autocomplete_suggestions.len(), 1);
        assert_eq!(cjk_analysis.autocomplete_suggestions[0].id, maya.id);
        assert_eq!(
            cjk_analysis.autocomplete_suggestions[0].inserted_text,
            "今天 @Maya "
        );

        // 2. Observation CRUD (individual, quote, milestone, whole-class) + UnsortedNote
        let old_quote = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "I built a rocket for the moon!".to_string(),
                    student_ids: vec![maya.id.clone()],
                    domain_ids: vec![social.id.clone()],
                    is_quote: true,
                    observed_at: Some("2026-02-20T09:00:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("create old quote")
        {
            VaultReply::Mutate(VaultMutationReply::CreateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // Cite old_quote in Maya's completed February report (period_end = 2026-02-28)
        session
            .with_vault_mut(|vault| {
                vault.create_monthly_report(CreateMonthlyReportInput {
                    class_id: class.id.clone(),
                    student_id: maya.id.clone(),
                    period_start: "2026-02-01".to_string(),
                    period_end: "2026-02-28".to_string(),
                    period_label: Some("Feb 2026".to_string()),
                    status: Some(crate::vault::MonthlyReportStatus::Done),
                    used_observation_ids: vec![old_quote.id.clone()],
                    ..Default::default()
                })?;
                Ok(())
            })
            .expect("seed feb report");

        // Fresh unused quote for Maya inside open window (2026-03-01..=2026-03-15)
        let fresh_quote = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Look, the caterpillar has tiny feet!".to_string(),
                    student_ids: vec![maya.id.clone()],
                    is_quote: true,
                    is_milestone: true,
                    starred: true,
                    context_text: Some("Garden walk".to_string()),
                    observed_at: Some("2026-03-10T10:30:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("create fresh quote")
        {
            VaultReply::Mutate(VaultMutationReply::CreateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // Leo C. has NO prior report -> 30-day fallback (2026-02-13..=2026-03-15)
        // Add 2 observations for Leo C.: one 20 days ago (in 30d, outside 14d), one 3 days ago (in both)
        let _leo_20d = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Sorted wooden beads by color".to_string(),
                    student_ids: vec![leo_c.id.clone()],
                    observed_at: Some("2026-02-23T09:00:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("create leo 20d");

        let _leo_3d = session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Helped sweep sand table".to_string(),
                    student_ids: vec![leo_c.id.clone()],
                    observed_at: Some("2026-03-12T11:00:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("create leo 3d");

        // Whole-class observation
        let whole_class_obs = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Everyone sang the cleanup song together".to_string(),
                    student_ids: vec![],
                    observed_at: Some("2026-03-14T15:00:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("create whole class obs")
        {
            VaultReply::Mutate(VaultMutationReply::CreateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // Update + list + delete observation
        let updated_obs = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateObservation {
                input: UpdateObservationInput {
                    id: whole_class_obs.id.clone(),
                    starred: Some(true),
                    ..Default::default()
                },
            }))
            .expect("update obs")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(updated_obs.starred);

        let filtered_quotes = match session
            .execute(VaultRequest::Query(VaultQuery::ListObservations {
                filter: ListObservationsFilter {
                    class_id: class.id.clone(),
                    quotes_only: true,
                    milestones_only: true,
                    ..Default::default()
                },
            }))
            .expect("list filtered")
        {
            VaultReply::Query(VaultQueryReply::ListObservations { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(filtered_quotes.len(), 1);
        assert_eq!(filtered_quotes[0].id, fresh_quote.id);

        // 3. Open-Window Coverage Radar across all 3 window modes (as_of_date = 2026-03-15)
        let radar_since = match session
            .execute(VaultRequest::Query(VaultQuery::GetOpenCoverageRadar {
                input: OpenCoverageRadarInput {
                    class_id: class.id.clone(),
                    window: CoverageRadarWindow::SinceLastReport,
                    include_inactive: false,
                    as_of_date: Some("2026-03-15".to_string()),
                },
            }))
            .expect("radar since last report")
        {
            VaultReply::Query(VaultQueryReply::GetOpenCoverageRadar { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(radar_since.target, 2);
        assert_eq!(radar_since.whole_class_observation_count, 1);
        assert_eq!(radar_since.students.len(), 3); // archived student excluded
        // Under-target first: Leo M. (0/2, 0 quotes), Maya (1/2, 1 quote, window 2026-03-01..), then Leo C. (2/2, 0 quotes, 30-day inclusive fallback 2026-02-14..)
        assert_eq!(radar_since.students[0].student_id, leo_m.id);
        assert_eq!(radar_since.students[0].observation_count, 0);
        assert!(radar_since.students[0].below_target);
        assert_eq!(radar_since.students[1].student_id, maya.id);
        assert_eq!(radar_since.students[1].observation_count, 1);
        assert_eq!(radar_since.students[1].quote_count, 1);
        assert_eq!(radar_since.students[1].window_start, "2026-03-01");
        assert!(radar_since.students[1].below_target);
        assert_eq!(radar_since.students[2].student_id, leo_c.id);
        assert_eq!(radar_since.students[2].observation_count, 2);
        assert_eq!(radar_since.students[2].quote_count, 0);
        assert_eq!(radar_since.students[2].window_start, "2026-02-14");
        assert!(!radar_since.students[2].below_target);

        // Last 14 days: Leo C. drops to 1/2 (below target), Maya stays 1/2
        let radar_14d = match session
            .execute(VaultRequest::Query(VaultQuery::GetOpenCoverageRadar {
                input: OpenCoverageRadarInput {
                    class_id: class.id.clone(),
                    window: CoverageRadarWindow::Last14Days,
                    include_inactive: false,
                    as_of_date: Some("2026-03-15".to_string()),
                },
            }))
            .expect("radar 14d")
        {
            VaultReply::Query(VaultQueryReply::GetOpenCoverageRadar { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let leo_c_14d = radar_14d
            .students
            .iter()
            .find(|s| s.student_id == leo_c.id)
            .expect("leo c in 14d");
        assert_eq!(leo_c_14d.observation_count, 1);
        assert!(leo_c_14d.below_target);

        // Last 30 days: Maya includes BOTH Feb 20 and Mar 10 quotes (2/2, 2 quotes)
        let radar_30d = match session
            .execute(VaultRequest::Query(VaultQuery::GetOpenCoverageRadar {
                input: OpenCoverageRadarInput {
                    class_id: class.id.clone(),
                    window: CoverageRadarWindow::Last30Days,
                    include_inactive: false,
                    as_of_date: Some("2026-03-15".to_string()),
                },
            }))
            .expect("radar 30d")
        {
            VaultReply::Query(VaultQueryReply::GetOpenCoverageRadar { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let maya_30d = radar_30d
            .students
            .iter()
            .find(|s| s.student_id == maya.id)
            .expect("maya in 30d");
        assert_eq!(maya_30d.observation_count, 2);
        assert_eq!(maya_30d.quote_count, 2);
        assert!(!maya_30d.below_target);

        // 4. Student Peek detail: marks used vs unused Quotes
        let peek = match session
            .execute(VaultRequest::Query(VaultQuery::GetStudentPeekDetail {
                input: StudentPeekInput {
                    student_id: maya.id.clone(),
                    window: CoverageRadarWindow::SinceLastReport,
                    as_of_date: Some("2026-03-15".to_string()),
                },
            }))
            .expect("student peek")
        {
            VaultReply::Query(VaultQueryReply::GetStudentPeekDetail { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(peek.window_observation_count, 1);
        assert_eq!(peek.target, 2);
        assert_eq!(peek.quotes.len(), 2);
        // Newest quote (fresh_quote) is unused; older quote (old_quote) is used in Feb 2026
        assert_eq!(peek.quotes[0].observation.id, fresh_quote.id);
        assert!(peek.quotes[0].used_in_report_id.is_none());
        assert_eq!(peek.quotes[1].observation.id, old_quote.id);
        assert_eq!(
            peek.quotes[1].used_in_period_label.as_deref(),
            Some("Feb 2026")
        );

        // 5. Command Palette indexes active Students and Observations (excludes archived student)
        let palette_student = match session
            .execute(VaultRequest::Query(VaultQuery::SearchCommandPalette {
                input: CommandPaletteSearchInput {
                    query: "Maya".to_string(),
                    ..Default::default()
                },
            }))
            .expect("palette search maya")
        {
            VaultReply::Query(VaultQueryReply::SearchCommandPalette { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(palette_student.students.len(), 1);
        assert_eq!(palette_student.students[0].id, maya.id);

        let palette_obs = match session
            .execute(VaultRequest::Query(VaultQuery::SearchCommandPalette {
                input: CommandPaletteSearchInput {
                    query: "caterpillar".to_string(),
                    ..Default::default()
                },
            }))
            .expect("palette search obs")
        {
            VaultReply::Query(VaultQueryReply::SearchCommandPalette { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(palette_obs.observations.len(), 1);
        assert_eq!(palette_obs.observations[0].id, fresh_quote.id);
        assert_eq!(palette_obs.observations[0].student_names, vec!["Maya"]);

        // 6. CreateUnsortedNote + DeleteObservation round-trip
        let unsorted = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateUnsortedNote {
                input: CreateUnsortedNoteInput {
                    class_id: class.id.clone(),
                    raw_text: "Quick hallway thought".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create unsorted")
        {
            VaultReply::Mutate(VaultMutationReply::CreateUnsortedNote { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(unsorted.raw_text, "Quick hallway thought");

        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteObservation {
                observation_id: whole_class_obs.id.clone(),
            }))
            .expect("delete obs");
    }

    #[test]
    fn report_studio_cycle_chaining_collation_overrides_and_quote_reuse() {
        use crate::vault::{
            CollationGroupType, CreateClassInput, CreateCollationGroupInput,
            CreateMonthlyReportInput, CreateObservationInput, CreateStudentInput,
            MonthlyReportStatus, StartReportCycleInput, StudentReportWindowOverride,
            UpdateCollationGroupInput, UpdateMonthlyReportInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "ReportStudioSessionVault");

        let class = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // Load seeded starter domains & report sections via ClassroomWorkspace
        let workspace = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: Default::default(),
            }))
            .expect("workspace")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let social_domain = workspace
            .learning_domains
            .iter()
            .find(|d| d.name == "Social")
            .expect("Social domain")
            .clone();
        let motor_domain = workspace
            .learning_domains
            .iter()
            .find(|d| d.name == "Motor")
            .expect("Motor domain")
            .clone();

        let maya = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Maya Chen".to_string(),
                    short_name: "Maya".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create Maya")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let leo = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Leo Park".to_string(),
                    short_name: "Leo".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create Leo")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let archived_student = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Zoe Inactive".to_string(),
                    short_name: "Zoe".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create Zoe")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetStudentActive {
                student_id: archived_student.id.clone(),
                active: false,
            }))
            .expect("archive Zoe");

        // Observations for Maya across Sep & Oct:
        // - prev_quote on Sep 20 (will be cited in September report, then also included if Oct window is widened)
        // - oct_social_1 & oct_social_2 in Social domain
        // - oct_motor_quote in Motor domain (unused quote)
        // - oct_untagged (no domain -> Unmapped / General)
        let prev_quote = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "\"We can build a bridge together!\"".to_string(),
                    student_ids: vec![maya.id.clone()],
                    domain_ids: vec![social_domain.id.clone()],
                    is_quote: true,
                    observed_at: Some("2026-09-20T09:15:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("prev quote")
        {
            VaultReply::Mutate(VaultMutationReply::CreateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let oct_social_1 = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Invited a shy classmate to share the sensory bin.".to_string(),
                    student_ids: vec![maya.id.clone()],
                    domain_ids: vec![social_domain.id.clone()],
                    observed_at: Some("2026-10-05T10:00:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("oct social 1")
        {
            VaultReply::Mutate(VaultMutationReply::CreateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let oct_social_2 = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Led turn-taking calmly during block cleanup.".to_string(),
                    student_ids: vec![maya.id.clone()],
                    domain_ids: vec![social_domain.id.clone()],
                    observed_at: Some("2026-10-18T11:30:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("oct social 2")
        {
            VaultReply::Mutate(VaultMutationReply::CreateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let oct_motor_quote = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "\"Look, I cut all the way around the star!\"".to_string(),
                    student_ids: vec![maya.id.clone()],
                    domain_ids: vec![motor_domain.id.clone()],
                    is_quote: true,
                    observed_at: Some("2026-10-22T14:00:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("oct motor quote")
        {
            VaultReply::Mutate(VaultMutationReply::CreateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let oct_untagged = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateObservation {
                input: CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: "Arrived smiling and greeted every teacher at drop-off.".to_string(),
                    student_ids: vec![maya.id.clone()],
                    domain_ids: vec![],
                    observed_at: Some("2026-10-24T08:30:00Z".to_string()),
                    ..Default::default()
                },
            }))
            .expect("oct untagged")
        {
            VaultReply::Mutate(VaultMutationReply::CreateObservation { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // 1. Seed a prior September Monthly Report for Maya ONLY (period_end = 2026-09-29),
        //    citing prev_quote. Leo has no prior report.
        let sep_maya = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateMonthlyReport {
                input: CreateMonthlyReportInput {
                    class_id: class.id.clone(),
                    student_id: maya.id.clone(),
                    period_start: "2026-09-01".to_string(),
                    period_end: "2026-09-29".to_string(),
                    period_label: Some("September 2026".to_string()),
                    status: Some(MonthlyReportStatus::Done),
                    draft_text: Some("### Overview\nStrong September start.".to_string()),
                    teacher_edited: Some(true),
                    used_observation_ids: vec![prev_quote.id.clone()],
                },
            }))
            .expect("create sep maya report")
        {
            VaultReply::Mutate(VaultMutationReply::CreateMonthlyReport { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // Check suggested starts before October cycle: Maya chains to 2026-09-30, Leo is None.
        let pre_cycles = match session
            .execute(VaultRequest::Query(VaultQuery::ListReportCycles {
                class_id: class.id.clone(),
            }))
            .expect("list cycles before oct")
        {
            VaultReply::Query(VaultQueryReply::ListReportCycles { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(pre_cycles.cycles.len(), 1);
        assert_eq!(pre_cycles.suggested_student_starts.len(), 2); // excludes archived Zoe
        let maya_suggest = pre_cycles
            .suggested_student_starts
            .iter()
            .find(|s| s.student_id == maya.id)
            .expect("maya suggest");
        assert_eq!(maya_suggest.last_period_end.as_deref(), Some("2026-09-29"));
        assert_eq!(
            maya_suggest.suggested_period_start.as_deref(),
            Some("2026-09-30")
        );
        let leo_suggest = pre_cycles
            .suggested_student_starts
            .iter()
            .find(|s| s.student_id == leo.id)
            .expect("leo suggest");
        assert!(leo_suggest.suggested_period_start.is_none());

        // 2. Invalid per-student override rolls back atomically (zero reports created)
        let bad_cycle = session.execute(VaultRequest::Mutate(VaultMutation::StartReportCycle {
            input: StartReportCycleInput {
                class_id: class.id.clone(),
                period_end: "2026-10-31".to_string(),
                period_label: Some("October 2026".to_string()),
                default_first_period_start: Some("2026-10-01".to_string()),
                student_overrides: vec![StudentReportWindowOverride {
                    student_id: leo.id.clone(),
                    period_start: Some("2026-11-05".to_string()),
                    period_end: None,
                }],
            },
        }));
        assert!(matches!(bad_cycle, Err(VaultError::Validation(_))));
        let cycles_after_fail = match session
            .execute(VaultRequest::Query(VaultQuery::ListReportCycles {
                class_id: class.id.clone(),
            }))
            .expect("cycles after rollback")
        {
            VaultReply::Query(VaultQueryReply::ListReportCycles { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(cycles_after_fail.cycles.len(), 1);

        // 3. Start October 2026 report cycle:
        //    - Maya auto-chains to 2026-09-30..2026-10-31
        //    - Leo uses override 2026-10-03..2026-10-31 (instead of default 2026-10-01)
        let oct_result = match session
            .execute(VaultRequest::Mutate(VaultMutation::StartReportCycle {
                input: StartReportCycleInput {
                    class_id: class.id.clone(),
                    period_end: "2026-10-31".to_string(),
                    period_label: Some("October 2026".to_string()),
                    default_first_period_start: Some("2026-10-01".to_string()),
                    student_overrides: vec![StudentReportWindowOverride {
                        student_id: leo.id.clone(),
                        period_start: Some("2026-10-03".to_string()),
                        period_end: None,
                    }],
                },
            }))
            .expect("start oct cycle")
        {
            VaultReply::Mutate(VaultMutationReply::StartReportCycle { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(oct_result.reports.len(), 2);
        let oct_maya = oct_result
            .reports
            .iter()
            .find(|r| r.student_id == maya.id)
            .expect("oct maya")
            .clone();
        let oct_leo = oct_result
            .reports
            .iter()
            .find(|r| r.student_id == leo.id)
            .expect("oct leo")
            .clone();
        assert_eq!(oct_maya.period_start, "2026-09-30");
        assert_eq!(oct_maya.period_end, "2026-10-31");
        assert_eq!(oct_leo.period_start, "2026-10-03");
        assert_eq!(oct_leo.period_end, "2026-10-31");

        // ListReportCycles now returns October 2026 first, then September 2026
        let cycles = match session
            .execute(VaultRequest::Query(VaultQuery::ListReportCycles {
                class_id: class.id.clone(),
            }))
            .expect("list cycles")
        {
            VaultReply::Query(VaultQueryReply::ListReportCycles { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(cycles.cycles.len(), 2);
        assert_eq!(
            cycles.cycles[0].period_label.as_deref(),
            Some("October 2026")
        );
        assert_eq!(cycles.cycles[0].todo_count, 2);
        assert_eq!(cycles.cycles[0].entries[0].student_full_name, "Leo Park");
        assert_eq!(cycles.cycles[0].entries[1].student_full_name, "Maya Chen");

        // 4. Hydrated MonthlyReportDetail: sections + unmapped + CollationGroup + Unfold + Quote reuse
        //    Widen Maya's Oct window back to 2026-09-15 so prev_quote also enters the window and gets flagged.
        let updated_maya = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateMonthlyReport {
                input: UpdateMonthlyReportInput {
                    id: oct_maya.id.clone(),
                    period_start: Some("2026-09-15".to_string()),
                    draft_text: Some("### Social & Self-Help\nMaya led cleanup calmly.".to_string()),
                    teacher_edited: Some(true),
                    status: Some(MonthlyReportStatus::Draft),
                    used_observation_ids: Some(vec![oct_social_1.id.clone(), oct_motor_quote.id.clone()]),
                    ..Default::default()
                },
            }))
            .expect("update maya report")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateMonthlyReport { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(updated_maya.teacher_edited);
        assert_eq!(updated_maya.status, MonthlyReportStatus::Draft);

        // Create a Progression group on Social observations + unfold one observation
        let prog_group = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateCollationGroup {
                input: CreateCollationGroupInput {
                    monthly_report_id: oct_maya.id.clone(),
                    group_type: CollationGroupType::Progression,
                    summary_text: Some("Growing confidence leading peers.".to_string()),
                    teacher_edited: Some(true),
                    observation_ids: vec![oct_social_1.id.clone(), oct_social_2.id.clone()],
                },
            }))
            .expect("create progression")
        {
            VaultReply::Mutate(VaultMutationReply::CreateCollationGroup { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let prog_group = match session
            .execute(VaultRequest::Mutate(VaultMutation::UpdateCollationGroup {
                input: UpdateCollationGroupInput {
                    id: prog_group.id.clone(),
                    summary_text: Some("From inviting one peer to leading group cleanup.".to_string()),
                    teacher_edited: Some(true),
                    ..Default::default()
                },
            }))
            .expect("update progression")
        {
            VaultReply::Mutate(VaultMutationReply::UpdateCollationGroup { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            prog_group.summary_text.as_deref(),
            Some("From inviting one peer to leading group cleanup.")
        );

        let overrides = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::SetCollationObservationOverride {
                    monthly_report_id: oct_maya.id.clone(),
                    observation_id: oct_social_2.id.clone(),
                    unfolded: true,
                },
            ))
            .expect("set unfold override")
        {
            VaultReply::Mutate(VaultMutationReply::SetCollationObservationOverride { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(overrides, vec![oct_social_2.id.clone()]);

        let detail = match session
            .execute(VaultRequest::Query(VaultQuery::GetMonthlyReportDetail {
                report_id: oct_maya.id.clone(),
            }))
            .expect("get detail")
        {
            VaultReply::Query(VaultQueryReply::GetMonthlyReportDetail { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        assert_eq!(detail.student.id, maya.id);
        assert_eq!(detail.all_observations.len(), 5);
        assert_eq!(detail.unmapped_observations.len(), 1);
        assert_eq!(detail.unmapped_observations[0].observation.id, oct_untagged.id);

        let social_section = detail
            .sections
            .iter()
            .find(|s| s.section.name == "Social & Self-Help")
            .expect("Social & Self-Help section");
        assert_eq!(social_section.observations.len(), 3);
        assert_eq!(social_section.collation_groups.len(), 1);
        assert_eq!(social_section.collation_groups[0].id, prog_group.id);

        // prev_quote is flagged with used_in_previous_report pointing to September 2026!
        let prev_quote_item = social_section
            .observations
            .iter()
            .find(|i| i.observation.id == prev_quote.id)
            .expect("prev_quote in Social section");
        let prev_usage = prev_quote_item
            .used_in_previous_report
            .as_ref()
            .expect("prev_quote flagged as used in previous report");
        assert_eq!(prev_usage.report_id, sep_maya.id);
        assert_eq!(prev_usage.period_label.as_deref(), Some("September 2026"));

        // oct_social_1 is cited & folded; oct_social_2 is unfolded
        let social_1_item = social_section
            .observations
            .iter()
            .find(|i| i.observation.id == oct_social_1.id)
            .expect("social 1");
        assert!(social_1_item.cited_in_report);
        assert!(!social_1_item.unfolded);
        assert_eq!(social_1_item.collation_group_ids, vec![prog_group.id.clone()]);

        let social_2_item = social_section
            .observations
            .iter()
            .find(|i| i.observation.id == oct_social_2.id)
            .expect("social 2");
        assert!(!social_2_item.cited_in_report);
        assert!(social_2_item.unfolded);

        // oct_motor_quote is cited in THIS report only -> NOT flagged as used_in_previous_report
        let motor_section = detail
            .sections
            .iter()
            .find(|s| s.section.name == "Motor Skills")
            .expect("Motor Skills section");
        assert_eq!(motor_section.observations.len(), 1);
        assert!(motor_section.observations[0].cited_in_report);
        assert!(motor_section.observations[0].used_in_previous_report.is_none());

        // Delete collation group & clear override
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteCollationGroup {
                group_id: prog_group.id.clone(),
            }))
            .expect("delete collation group");
        let cleared = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::SetCollationObservationOverride {
                    monthly_report_id: oct_maya.id.clone(),
                    observation_id: oct_social_2.id.clone(),
                    unfolded: false,
                },
            ))
            .expect("clear override")
        {
            VaultReply::Mutate(VaultMutationReply::SetCollationObservationOverride { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(cleared.is_empty());
    }

    #[test]
    fn classroom_unsorted_notes_list_convert_atomic_split_rollback_and_dismiss() {
        use crate::vault::{
            ClassroomWorkspaceInput, CreateClassInput, CreateStudentInput,
            CreateUnsortedNoteInput, ListObservationsFilter, TriageObservationDraft,
            UnsortedNoteSource, VaultSnapshotInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, _, _) = open_fresh_vault(&dir, "ClassroomUnsortedTriageVault");

        let class = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    academic_year: Some("2026-27".to_string()),
                    coverage_radar_target: Some(3),
                },
            }))
            .expect("create class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let maya = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Maya Chen".to_string(),
                    short_name: "Maya".to_string(),
                    aliases: vec![],
                    pronouns: Some("she/her".to_string()),
                    avatar_color: Some("rose".to_string()),
                    face_consent: None,
                },
            }))
            .expect("create maya")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let leo = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Leo Park".to_string(),
                    short_name: "Leo".to_string(),
                    aliases: vec![],
                    pronouns: Some("he/him".to_string()),
                    avatar_color: Some("blue".to_string()),
                    face_consent: None,
                },
            }))
            .expect("create leo")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let workspace = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomWorkspace {
                input: ClassroomWorkspaceInput::default(),
            }))
            .expect("get classroom workspace")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomWorkspace { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let social = workspace
            .learning_domains
            .into_iter()
            .find(|d| d.name == "Social")
            .expect("seeded Social domain");

        // Create 3 Unsorted Notes across sources (QuickCapture, ManualPaste, Mcp)
        let note_convert = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateUnsortedNote {
                input: CreateUnsortedNoteInput {
                    class_id: class.id.clone(),
                    raw_text: "@Maya helped friend tie shoes".to_string(),
                    source: UnsortedNoteSource::QuickCapture,
                    captured_at: Some("2026-11-10T09:30:00Z".to_string()),
                },
            }))
            .expect("create convert note")
        {
            VaultReply::Mutate(VaultMutationReply::CreateUnsortedNote { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let note_split = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateUnsortedNote {
                input: CreateUnsortedNoteInput {
                    class_id: class.id.clone(),
                    raw_text: "Maya shared blocks; Leo counted to 20".to_string(),
                    source: UnsortedNoteSource::ManualPaste,
                    captured_at: Some("2026-11-10T10:15:00Z".to_string()),
                },
            }))
            .expect("create split note")
        {
            VaultReply::Mutate(VaultMutationReply::CreateUnsortedNote { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let note_dismiss = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateUnsortedNote {
                input: CreateUnsortedNoteInput {
                    class_id: class.id.clone(),
                    raw_text: "Duplicate scratch reminder".to_string(),
                    source: UnsortedNoteSource::Mcp,
                    captured_at: Some("2026-11-10T08:00:00Z".to_string()),
                },
            }))
            .expect("create dismiss note")
        {
            VaultReply::Mutate(VaultMutationReply::CreateUnsortedNote { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // ListUnsortedNotes returns all 3 waiting notes (newest captured_at first)
        let listed = match session
            .execute(VaultRequest::Query(VaultQuery::ListUnsortedNotes {
                class_id: class.id.clone(),
            }))
            .expect("list unsorted")
        {
            VaultReply::Query(VaultQueryReply::ListUnsortedNotes { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].id, note_split.id);
        assert_eq!(listed[1].id, note_convert.id);
        assert_eq!(listed[2].id, note_dismiss.id);

        // 1. Transactional Convert (1 draft -> creates Observation inheriting captured_at + deletes note)
        let converted = match session
            .execute(VaultRequest::Mutate(VaultMutation::TriageUnsortedNote {
                note_id: note_convert.id.clone(),
                drafts: vec![TriageObservationDraft {
                    raw_text: "helped friend tie shoes".to_string(),
                    student_ids: vec![maya.id.clone()],
                    domain_ids: vec![social.id.clone()],
                    is_quote: false,
                    is_milestone: true,
                    starred: true,
                    context_text: Some("Arrival".to_string()),
                    observed_at: None,
                }],
            }))
            .expect("convert unsorted note")
        {
            VaultReply::Mutate(VaultMutationReply::TriageUnsortedNote { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(converted.len(), 1);
        assert_eq!(converted[0].raw_text, "helped friend tie shoes");
        assert_eq!(converted[0].student_ids, vec![maya.id.clone()]);
        assert_eq!(converted[0].domain_ids, vec![social.id.clone()]);
        assert_eq!(converted[0].observed_at, "2026-11-10T09:30:00Z");
        assert!(converted[0].is_milestone);
        assert!(converted[0].starred);

        // 2. Atomic Split rollback check: valid draft 1 + invalid draft 2 must roll back cleanly
        let split_err = session.execute(VaultRequest::Mutate(VaultMutation::TriageUnsortedNote {
            note_id: note_split.id.clone(),
            drafts: vec![
                TriageObservationDraft {
                    raw_text: "shared blocks kindly".to_string(),
                    student_ids: vec![maya.id.clone()],
                    ..Default::default()
                },
                TriageObservationDraft {
                    raw_text: "   ".to_string(),
                    student_ids: vec![leo.id.clone()],
                    ..Default::default()
                },
            ],
        }));
        assert!(split_err.is_err(), "invalid split draft must fail");

        // Source note is still present and observation count remains 1
        let still_waiting = match session
            .execute(VaultRequest::Query(VaultQuery::ListUnsortedNotes {
                class_id: class.id.clone(),
            }))
            .expect("list after rollback")
        {
            VaultReply::Query(VaultQueryReply::ListUnsortedNotes { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(still_waiting.len(), 2);
        assert!(still_waiting.iter().any(|n| n.id == note_split.id));

        let obs_after_rollback = match session
            .execute(VaultRequest::Query(VaultQuery::ListObservations {
                filter: ListObservationsFilter {
                    class_id: class.id.clone(),
                    ..Default::default()
                },
            }))
            .expect("list obs after rollback")
        {
            VaultReply::Query(VaultQueryReply::ListObservations { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(obs_after_rollback.len(), 1);

        // 3. Valid Atomic Split (2 observations + delete source note in 1 tx)
        let split_obs = match session
            .execute(VaultRequest::Mutate(VaultMutation::TriageUnsortedNote {
                note_id: note_split.id.clone(),
                drafts: vec![
                    TriageObservationDraft {
                        raw_text: "shared blocks with classmates".to_string(),
                        student_ids: vec![maya.id.clone()],
                        domain_ids: vec![social.id.clone()],
                        ..Default::default()
                    },
                    TriageObservationDraft {
                        raw_text: "counted wooden blocks to 20".to_string(),
                        student_ids: vec![leo.id.clone()],
                        is_quote: true,
                        ..Default::default()
                    },
                ],
            }))
            .expect("atomic split")
        {
            VaultReply::Mutate(VaultMutationReply::TriageUnsortedNote { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(split_obs.len(), 2);

        // 4. Dismiss removes the remaining Unsorted Note without creating an Observation
        session
            .execute(VaultRequest::Mutate(VaultMutation::DismissUnsortedNote {
                note_id: note_dismiss.id.clone(),
            }))
            .expect("dismiss unsorted note");

        let remaining_notes = match session
            .execute(VaultRequest::Query(VaultQuery::ListUnsortedNotes {
                class_id: class.id.clone(),
            }))
            .expect("list final unsorted")
        {
            VaultReply::Query(VaultQueryReply::ListUnsortedNotes { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(remaining_notes.is_empty());

        let final_obs = match session
            .execute(VaultRequest::Query(VaultQuery::ListObservations {
                filter: ListObservationsFilter {
                    class_id: class.id.clone(),
                    ..Default::default()
                },
            }))
            .expect("list final obs")
        {
            VaultReply::Query(VaultQueryReply::ListObservations { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(final_obs.len(), 3);

        let snap = match session
            .execute(VaultRequest::Query(VaultQuery::GetVaultSnapshot {
                input: VaultSnapshotInput::default(),
            }))
            .expect("snapshot")
        {
            VaultReply::Query(VaultQueryReply::GetVaultSnapshot { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(snap.classroom_unsorted_notes_count, 0);
    }

    #[test]
    fn desktop_session_photo_coverage_semesters_activities_tags_sync_count_and_copy_into() {
        use crate::vault::{
            ActivityCategory, CopyPhotosIntoFolderInput, CreateClassInput,
            CreatePhotoActivityInput, CreateSemesterInput, CreateStudentInput,
            PhotoActivitiesOverviewInput, PhotoTagSource, UpdatePhotoActivityInput,
            UpsertPhotoTagInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let (session, trash, _root) = open_fresh_vault(&dir, "PhotoCoverageSessionVault");
        let src_dir = dir.path().join("IncomingPhotos");
        let export_dir = dir.path().join("ParentAlbum");
        fs::create_dir_all(&src_dir).expect("mkdir src");
        fs::create_dir_all(&export_dir).expect("mkdir export");

        let class = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let mia = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Mia Chen".to_string(),
                    short_name: "Mia".to_string(),
                    ..Default::default()
                },
            }))
            .expect("mia")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let leo = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id.clone(),
                    full_name: "Leo Park".to_string(),
                    short_name: "Leo".to_string(),
                    ..Default::default()
                },
            }))
            .expect("leo")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // Zero semesters initially
        let empty_overview = match session
            .execute(VaultRequest::Query(VaultQuery::GetPhotoActivitiesOverview {
                input: PhotoActivitiesOverviewInput {
                    class_id: class.id.clone(),
                    as_of_date: Some("2026-10-12".to_string()),
                    ..Default::default()
                },
            }))
            .expect("empty overview")
        {
            VaultReply::Query(VaultQueryReply::GetPhotoActivitiesOverview { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(empty_overview.semesters.is_empty());
        assert!(empty_overview.active_semester.is_none());

        // Create two semesters and verify quiet date-based auto-selection
        let fall = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateSemester {
                input: CreateSemesterInput {
                    name: "2026-27 Fall".to_string(),
                    start_date: Some("2026-09-01".to_string()),
                    end_date: Some("2027-01-20".to_string()),
                },
            }))
            .expect("fall")
        {
            VaultReply::Mutate(VaultMutationReply::CreateSemester { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let spring = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateSemester {
                input: CreateSemesterInput {
                    name: "2026-27 Spring".to_string(),
                    start_date: Some("2027-02-01".to_string()),
                    end_date: Some("2027-06-30".to_string()),
                },
            }))
            .expect("spring")
        {
            VaultReply::Mutate(VaultMutationReply::CreateSemester { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let oct_overview = match session
            .execute(VaultRequest::Query(VaultQuery::GetPhotoActivitiesOverview {
                input: PhotoActivitiesOverviewInput {
                    class_id: class.id.clone(),
                    as_of_date: Some("2026-10-12".to_string()),
                    ..Default::default()
                },
            }))
            .expect("oct overview")
        {
            VaultReply::Query(VaultQueryReply::GetPhotoActivitiesOverview { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            oct_overview.active_semester.as_ref().map(|s| s.id.as_str()),
            Some(fall.id.as_str())
        );

        // Create Activity -> snapshots active students at photo_count = 0; Semester delete refused
        let act = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreatePhotoActivity {
                input: CreatePhotoActivityInput {
                    class_id: class.id.clone(),
                    semester_id: fall.id.clone(),
                    name: "Leaf Rubbings".to_string(),
                    activity_date: "2026-10-12".to_string(),
                    category: Some(ActivityCategory::Art),
                    ..Default::default()
                },
            }))
            .expect("create activity")
        {
            VaultReply::Mutate(VaultMutationReply::CreatePhotoActivity { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteSemester {
                semester_id: fall.id.clone(),
            }))
            .is_err());
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteSemester {
                semester_id: spring.id.clone(),
            }))
            .expect("empty spring semester deletes cleanly");

        // Batch import 2 photos (plus 1 unsupported txt skipped)
        let img1 = src_dir.join("IMG_100.jpg");
        let img2 = src_dir.join("IMG_101.png");
        let txt = src_dir.join("notes.txt");
        fs::write(&img1, b"jpeg-bytes-1").expect("write img1");
        fs::write(&img2, b"png-bytes-2").expect("write img2");
        fs::write(&txt, b"ignore me").expect("write txt");

        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportClassroomPhotos {
                source_paths: vec![
                    img1.to_string_lossy().into_owned(),
                    img2.to_string_lossy().into_owned(),
                    txt.to_string_lossy().into_owned(),
                ],
                activity_id: Some(act.id.clone()),
            }))
            .expect("import photos")
        {
            VaultReply::Mutate(VaultMutationReply::ImportClassroomPhotos { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(imported.imported.len(), 2);
        assert_eq!(imported.skipped.len(), 1);
        let p1 = &imported.imported[0];
        let p2 = &imported.imported[1];

        // Manual tags NEVER auto-bump photo_count
        session
            .execute(VaultRequest::Mutate(VaultMutation::UpsertPhotoTag {
                input: UpsertPhotoTagInput {
                    photo_id: p1.id.clone(),
                    student_id: mia.id.clone(),
                    source: PhotoTagSource::Manual,
                    face_box: None,
                },
            }))
            .expect("tag mia p1");
        session
            .execute(VaultRequest::Mutate(VaultMutation::UpsertPhotoTag {
                input: UpsertPhotoTagInput {
                    photo_id: p2.id.clone(),
                    student_id: mia.id.clone(),
                    source: PhotoTagSource::Manual,
                    face_box: None,
                },
            }))
            .expect("tag mia p2");
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetActivityPhotoCount {
                activity_id: act.id.clone(),
                student_id: leo.id.clone(),
                photo_count: 5,
            }))
            .expect("manual leo count = 5");

        let detail = match session
            .execute(VaultRequest::Query(VaultQuery::GetPhotoActivityDetail {
                activity_id: act.id.clone(),
            }))
            .expect("detail")
        {
            VaultReply::Query(VaultQueryReply::GetPhotoActivityDetail { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let mia_row = detail.roster.iter().find(|r| r.student_id == mia.id).unwrap();
        assert_eq!(mia_row.photo_count, 0, "tags must never auto-bump manual count");
        assert_eq!(mia_row.tagged_photo_count, 2);

        // Upward-only Sync count raises Mia 0 -> 2 and preserves Leo at 5
        let synced = match session
            .execute(VaultRequest::Mutate(VaultMutation::SyncActivityTagCounts {
                activity_id: act.id.clone(),
            }))
            .expect("sync counts")
        {
            VaultReply::Mutate(VaultMutationReply::SyncActivityTagCounts { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(synced.updated_student_count, 1);
        assert_eq!(
            synced.roster.iter().find(|r| r.student_id == mia.id).unwrap().photo_count,
            2
        );
        assert_eq!(
            synced.roster.iter().find(|r| r.student_id == leo.id).unwrap().photo_count,
            5
        );

        // Set as Cover from existing photo copies into covers/
        let covered = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::SetPhotoActivityCoverFromPhoto {
                    activity_id: act.id.clone(),
                    photo_id: p1.id.clone(),
                },
            ))
            .expect("set cover from photo")
        {
            VaultReply::Mutate(VaultMutationReply::SetPhotoActivityCoverFromPhoto { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(covered
            .cover_relative_path
            .as_deref()
            .unwrap()
            .starts_with("classroom_photos/covers/"));

        // Export Parent Album batch via copy_into
        let exported = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::CopyClassroomPhotosIntoFolder {
                    input: CopyPhotosIntoFolderInput {
                        photo_ids: vec![p1.id.clone(), p2.id.clone()],
                        destination_dir: export_dir.to_string_lossy().into_owned(),
                    },
                },
            ))
            .expect("copy_into")
        {
            VaultReply::Mutate(VaultMutationReply::CopyClassroomPhotosIntoFolder { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(exported.copied_count, 2);
        assert!(export_dir.join("IMG_100.jpg").is_file());
        assert!(export_dir.join("IMG_101.png").is_file());

        // Non-destructive Activity Delete moves photos to Unassigned without trashing photos
        let del_act = match session
            .execute(VaultRequest::Mutate(VaultMutation::DeletePhotoActivity {
                activity_id: act.id.clone(),
            }))
            .expect("delete activity")
        {
            VaultReply::Mutate(VaultMutationReply::DeletePhotoActivity { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(del_act.unassigned_photo_count, 2);
        assert_eq!(trash.trashed_paths().len(), 1, "only cover trashed, not photos");

        // Update & verify Unassigned delete routes photos to Trash
        let _ = UpdatePhotoActivityInput::default();
        let del_photos = match session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteClassroomPhotos {
                photo_ids: vec![p1.id.clone()],
            }))
            .expect("delete photo")
        {
            VaultReply::Mutate(VaultMutationReply::DeleteClassroomPhotos { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(del_photos.len(), 1);
        assert!(del_photos[0].trashed_file);
        assert_eq!(trash.trashed_paths().len(), 2);
    }

    #[test]
    fn session_semester_photo_reports_overview_picker_notices_and_export() {
        use crate::vault::{
            ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
            CreateStudentInput, ExportSemesterPhotoReportsInput, PhotoReportExportScope,
            PhotoTagSource, SelectPhotoForReportInput, SelectPhotoForReportOutcome,
            SemesterPhotoReportsOverviewInput, UpsertPhotoTagInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let vault_path = dir.path().join("PhotoReportsSessionVault");
        let src_dir = dir.path().join("Src");
        let export_dir = dir.path().join("ExportReports");
        fs::create_dir_all(&src_dir).expect("mkdir src");

        let trash = Arc::new(FakeTrashAdapter::default());
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            trash,
        );
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let cls = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                },
            }))
            .expect("class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let sem = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateSemester {
                input: CreateSemesterInput {
                    name: "2026-27 Fall".to_string(),
                    start_date: Some("2026-09-01".to_string()),
                    end_date: Some("2027-01-31".to_string()),
                },
            }))
            .expect("sem")
        {
            VaultReply::Mutate(VaultMutationReply::CreateSemester { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let mia = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: cls.id.clone(),
                    full_name: "Maya Chen".to_string(),
                    short_name: "Maya".to_string(),
                    ..Default::default()
                },
            }))
            .expect("maya")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let leo = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: cls.id.clone(),
                    full_name: "Leo Park".to_string(),
                    short_name: "Leo".to_string(),
                    ..Default::default()
                },
            }))
            .expect("leo")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let eng = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreatePhotoActivity {
                input: CreatePhotoActivityInput {
                    class_id: cls.id.clone(),
                    semester_id: sem.id.clone(),
                    name: "Story Circle".to_string(),
                    activity_date: "2026-10-01".to_string(),
                    category: Some(ActivityCategory::English),
                    ..Default::default()
                },
            }))
            .expect("eng")
        {
            VaultReply::Mutate(VaultMutationReply::CreatePhotoActivity { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let ib = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreatePhotoActivity {
                input: CreatePhotoActivityInput {
                    class_id: cls.id.clone(),
                    semester_id: sem.id.clone(),
                    name: "Autumn Walk".to_string(),
                    activity_date: "2026-10-04".to_string(),
                    category: Some(ActivityCategory::Ib),
                    ..Default::default()
                },
            }))
            .expect("ib")
        {
            VaultReply::Mutate(VaultMutationReply::CreatePhotoActivity { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let import_one = |act_id: &str, name: &str| {
            let p = src_dir.join(name);
            fs::write(&p, name.as_bytes()).expect("write src");
            match session
                .execute(VaultRequest::Mutate(VaultMutation::ImportClassroomPhotos {
                    source_paths: vec![p.to_string_lossy().into_owned()],
                    activity_id: Some(act_id.to_string()),
                }))
                .expect("import")
            {
                VaultReply::Mutate(VaultMutationReply::ImportClassroomPhotos { data }) => {
                    data.imported.into_iter().next().unwrap()
                }
                other => panic!("unexpected: {other:?}"),
            }
        };

        let e1 = import_one(&eng.id, "e1.jpg");
        let e2 = import_one(&eng.id, "e2.jpg");
        let e3 = import_one(&eng.id, "e3.jpg");
        let e4 = import_one(&eng.id, "e4.jpg");
        let i1 = import_one(&ib.id, "i1.jpg");
        let i2 = import_one(&ib.id, "i2.jpg");

        // Tag Maya in e1, e2, i1, i2 (leaving e3 untagged to verify tagged vs all counts in picker)
        for p in [&e1, &e2, &i1, &i2] {
            session
                .execute(VaultRequest::Mutate(VaultMutation::UpsertPhotoTag {
                    input: UpsertPhotoTagInput {
                        photo_id: p.id.clone(),
                        student_id: mia.id.clone(),
                        source: PhotoTagSource::Manual,
                        face_box: None,
                    },
                }))
                .expect("tag maya");
        }
        // Tag Leo in e1 only -> gives Leo 1 English tagged photo
        session
            .execute(VaultRequest::Mutate(VaultMutation::UpsertPhotoTag {
                input: UpsertPhotoTagInput {
                    photo_id: e1.id.clone(),
                    student_id: leo.id.clone(),
                    source: PhotoTagSource::Manual,
                    face_box: None,
                },
            }))
            .expect("tag leo");

        // Select e1, e2, i1, i2 for Maya; select e1 only for Leo (With one photo!)
        for p in [&e1, &e2, &i1, &i2] {
            session
                .execute(VaultRequest::Mutate(VaultMutation::SelectPhotoForReport {
                    input: SelectPhotoForReportInput {
                        student_id: mia.id.clone(),
                        photo_id: p.id.clone(),
                        confirm_fourth_photo: false,
                    },
                }))
                .expect("select maya");
        }
        session
            .execute(VaultRequest::Mutate(VaultMutation::SelectPhotoForReport {
                input: SelectPhotoForReportInput {
                    student_id: leo.id.clone(),
                    photo_id: e1.id.clone(),
                    confirm_fourth_photo: false,
                },
            }))
            .expect("select leo");

        // Mark Maya Done
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetPhotoReportDone {
                student_id: mia.id.clone(),
                semester_id: sem.id.clone(),
                done: true,
            }))
            .expect("maya done");

        // Check Activity Detail includes report_selections
        let eng_detail = match session
            .execute(VaultRequest::Query(VaultQuery::GetPhotoActivityDetail {
                activity_id: eng.id.clone(),
            }))
            .expect("detail")
        {
            VaultReply::Query(VaultQueryReply::GetPhotoActivityDetail { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(eng_detail.report_selections.len(), 3);

        // Select 3rd English photo for Maya -> clears Done; 4th triggers NeedsFourthPhotoConfirmation
        session
            .execute(VaultRequest::Mutate(VaultMutation::SelectPhotoForReport {
                input: SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: e3.id.clone(),
                    confirm_fourth_photo: false,
                },
            }))
            .expect("select e3");
        let fourth = match session
            .execute(VaultRequest::Mutate(VaultMutation::SelectPhotoForReport {
                input: SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: e4.id.clone(),
                    confirm_fourth_photo: false,
                },
            }))
            .expect("fourth unconfirmed")
        {
            VaultReply::Mutate(VaultMutationReply::SelectPhotoForReport { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(matches!(
            fourth,
            SelectPhotoForReportOutcome::NeedsFourthPhotoConfirmation { .. }
        ));

        // Deselect e3, mark Maya Done again
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeselectPhotoForReport {
                student_id: mia.id.clone(),
                photo_id: e3.id.clone(),
            }))
            .expect("deselect e3");
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetPhotoReportDone {
                student_id: mia.id.clone(),
                semester_id: sem.id.clone(),
                done: true,
            }))
            .expect("maya done again");

        // Overview counts, available tagged counts, selected counts, and Used activities
        let overview = match session
            .execute(VaultRequest::Query(VaultQuery::GetSemesterPhotoReportsOverview {
                input: SemesterPhotoReportsOverviewInput {
                    class_id: cls.id.clone(),
                    preferred_semester_id: None,
                    as_of_date: Some("2026-10-15".to_string()),
                },
            }))
            .expect("overview")
        {
            VaultReply::Query(VaultQueryReply::GetSemesterPhotoReportsOverview { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(overview.total_students, 2);
        assert_eq!(overview.done_count, 1);
        assert_eq!(overview.ready_count, 1);
        assert_eq!(overview.ready_not_done_count, 0);
        assert_eq!(overview.not_ready_count, 1);
        assert_eq!(overview.with_one_photo_count, 1);
        assert_eq!(overview.used_activities.len(), 2);
        let story_used = overview
            .used_activities
            .iter()
            .find(|u| u.activity_id == eng.id)
            .unwrap();
        assert_eq!(story_used.student_count, 2);
        let mia_row = overview.students.iter().find(|s| s.student.id == mia.id).unwrap();
        assert_eq!(mia_row.tagged_counts.english, 2);
        assert_eq!(mia_row.tagged_counts.ib, 2);
        assert_eq!(mia_row.selected_counts.english, 2);
        assert_eq!(mia_row.selected_counts.ib, 2);

        // Picker detail for Maya
        let picker = match session
            .execute(VaultRequest::Query(VaultQuery::GetStudentPhotoReportPicker {
                student_id: mia.id.clone(),
                semester_id: sem.id.clone(),
            }))
            .expect("picker")
        {
            VaultReply::Query(VaultQueryReply::GetStudentPhotoReportPicker { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(picker.report.is_done);
        let picker_eng = picker
            .activities
            .iter()
            .find(|a| a.activity.id == eng.id)
            .unwrap();
        assert_eq!(picker_eng.tagged_photo_count, 2);
        assert_eq!(picker_eng.selected_photo_count, 2);
        assert_eq!(picker_eng.photos.len(), 4);

        // Deleting an unused photo creates no notice, but deleting e1 (selected by Maya + Leo) creates a notice!
        session
            .execute(VaultRequest::Mutate(VaultMutation::DeleteClassroomPhotos {
                photo_ids: vec![e1.id.clone()],
            }))
            .expect("delete e1");
        let overview_after_del = match session
            .execute(VaultRequest::Query(VaultQuery::GetSemesterPhotoReportsOverview {
                input: SemesterPhotoReportsOverviewInput {
                    class_id: cls.id.clone(),
                    preferred_semester_id: None,
                    as_of_date: None,
                },
            }))
            .expect("overview after del")
        {
            VaultReply::Query(VaultQueryReply::GetSemesterPhotoReportsOverview { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(overview_after_del.notices.len(), 1);
        assert_eq!(overview_after_del.done_count, 0);

        let notice_id = overview_after_del.notices[0].id.clone();
        session
            .execute(VaultRequest::Mutate(VaultMutation::DismissPhotoReportNotice {
                notice_id,
            }))
            .expect("dismiss notice");
        session
            .execute(VaultRequest::Mutate(VaultMutation::DismissAllPhotoReportNotices))
            .expect("dismiss all");

        // Re-select e3 for Maya so Maya is Ready (e2, e3 + i1, i2), mark Done, and export via session
        session
            .execute(VaultRequest::Mutate(VaultMutation::SelectPhotoForReport {
                input: SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: e3.id.clone(),
                    confirm_fourth_photo: false,
                },
            }))
            .expect("select e3");
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetPhotoReportDone {
                student_id: mia.id.clone(),
                semester_id: sem.id.clone(),
                done: true,
            }))
            .expect("done");

        let exported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ExportSemesterPhotoReports {
                input: ExportSemesterPhotoReportsInput {
                    class_id: cls.id.clone(),
                    semester_id: sem.id.clone(),
                    scope: PhotoReportExportScope::Done,
                    approved_replacements: None,
                    destination_dir: export_dir.to_string_lossy().into_owned(),
                },
            }))
            .expect("export reports")
        {
            VaultReply::Mutate(VaultMutationReply::ExportSemesterPhotoReports { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(exported.exported_student_count, 1);
        assert_eq!(exported.total_copied_count, 4);
        assert!(export_dir.join("Maya Chen").join("Maya Chen Story Circle 1.jpg").is_file());
    }

    #[test]
    fn session_classroom_storage_summary_export_prune_preview_and_clear_face_cache() {
        use crate::vault::{
            ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
            CreateStudentInput, PruneSemesterScope, SelectPhotoForReportInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::clone(&trash) as Arc<dyn TrashAdapter>,
        );
        let vault_path = dir.path().join("SessionStorageVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let cls = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                },
            }))
            .expect("class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let mia = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: cls.id.clone(),
                    full_name: "Maya Chen".to_string(),
                    short_name: "Maya".to_string(),
                    ..Default::default()
                },
            }))
            .expect("student")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let sem = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateSemester {
                input: CreateSemesterInput {
                    name: "2026-27 Fall".to_string(),
                    ..Default::default()
                },
            }))
            .expect("semester")
        {
            VaultReply::Mutate(VaultMutationReply::CreateSemester { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let act = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreatePhotoActivity {
                input: CreatePhotoActivityInput {
                    class_id: cls.id.clone(),
                    semester_id: sem.id.clone(),
                    name: "Garden".to_string(),
                    activity_date: "2026-09-12".to_string(),
                    category: Some(ActivityCategory::Ib),
                    description: None,
                },
            }))
            .expect("activity")
        {
            VaultReply::Mutate(VaultMutationReply::CreatePhotoActivity { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let src1 = dir.path().join("p1.jpg");
        let src2 = dir.path().join("p2.jpg");
        fs::write(&src1, vec![7u8; 1500]).expect("src1");
        fs::write(&src2, vec![8u8; 2500]).expect("src2");

        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportClassroomPhotos {
                source_paths: vec![
                    src1.to_string_lossy().into_owned(),
                    src2.to_string_lossy().into_owned(),
                ],
                activity_id: Some(act.id.clone()),
            }))
            .expect("import")
        {
            VaultReply::Mutate(VaultMutationReply::ImportClassroomPhotos { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let p1 = &imported.imported[0];

        session
            .execute(VaultRequest::Mutate(VaultMutation::SelectPhotoForReport {
                input: SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: p1.id.clone(),
                    confirm_fourth_photo: false,
                },
            }))
            .expect("select p1");

        // 1. Storage summary query
        let summary = match session
            .execute(VaultRequest::Query(VaultQuery::GetClassroomStorageSummary))
            .expect("summary")
        {
            VaultReply::Query(VaultQueryReply::GetClassroomStorageSummary { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(summary.semesters.len(), 1);
        assert_eq!(summary.semesters[0].on_disk_photo_count, 2);
        assert_eq!(summary.semesters[0].on_disk_bytes, 4000);

        // 2. Prune preview query
        let preview = match session
            .execute(VaultRequest::Query(VaultQuery::GetPruneSemesterPreview {
                semester_id: sem.id.clone(),
            }))
            .expect("preview")
        {
            VaultReply::Query(VaultQueryReply::GetPruneSemesterPreview { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(!preview.archived);
        assert_eq!(preview.all_photos_count, 2);
        assert_eq!(preview.unselected_photos_count, 1);

        // 3. Pruning an active semester is refused
        assert!(session
            .execute(VaultRequest::Mutate(VaultMutation::PruneSemesterPhotos {
                semester_id: sem.id.clone(),
                scope: PruneSemesterScope::KeepReportSelections,
            }))
            .is_err());

        // 4. Archive semester, export archive, and prune unselected photos
        session
            .execute(VaultRequest::Mutate(VaultMutation::SetSemesterArchived {
                semester_id: sem.id.clone(),
                archived: true,
            }))
            .expect("archive");

        let archive_dir = dir.path().join("ArchiveExport");
        let export_res = match session
            .execute(VaultRequest::Mutate(VaultMutation::ExportSemesterArchive {
                semester_id: sem.id.clone(),
                destination_dir: archive_dir.to_string_lossy().into_owned(),
                include_semester_reports: true,
            }))
            .expect("export archive")
        {
            VaultReply::Mutate(VaultMutationReply::ExportSemesterArchive { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(export_res.exported_photo_count, 2);
        assert_eq!(export_res.exported_report_photo_count, 1);

        let prune_res = match session
            .execute(VaultRequest::Mutate(VaultMutation::PruneSemesterPhotos {
                semester_id: sem.id.clone(),
                scope: PruneSemesterScope::KeepReportSelections,
            }))
            .expect("prune keep selections")
        {
            VaultReply::Mutate(VaultMutationReply::PruneSemesterPhotos { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(prune_res.pruned_photo_count, 1);
        assert_eq!(prune_res.bytes_reclaimed, 2500);
        assert_eq!(trash.trashed_paths().len(), 1);

        // 5. Clear local face cache via session
        let clear_res = match session
            .execute(VaultRequest::Mutate(VaultMutation::ClearLocalFaceCache))
            .expect("clear face cache")
        {
            VaultReply::Mutate(VaultMutationReply::ClearLocalFaceCache { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(clear_res.deleted_photo_face_count, 0);
    }

    #[test]
    fn session_protocol_detects_previews_and_executes_legacy_import() {
        let dir = TempDir::new().expect("temp dir");
        let fake_home = dir.path().join("home");
        let fn_db = fake_home
            .join("Library")
            .join("Application Support")
            .join("FieldNotes")
            .join("fieldnotes.db");
        fs::create_dir_all(fn_db.parent().expect("fn parent")).expect("mkdir fn");
        {
            let conn = rusqlite::Connection::open(&fn_db).expect("open fn db");
            conn.execute_batch(
                "CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE classes (id INTEGER PRIMARY KEY, name TEXT NOT NULL, academic_year TEXT, archived INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE students (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, full_name TEXT NOT NULL, short_name TEXT NOT NULL, nickname TEXT, pronouns TEXT, avatar_color TEXT NOT NULL DEFAULT 'blue', active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE domain_tags (id INTEGER PRIMARY KEY, name TEXT NOT NULL, color_token TEXT NOT NULL DEFAULT 'slate', created_at TEXT NOT NULL);
                 CREATE TABLE observations (id INTEGER PRIMARY KEY, class_id INTEGER NOT NULL, raw_text TEXT NOT NULL, is_quote INTEGER NOT NULL DEFAULT 0, is_milestone INTEGER NOT NULL DEFAULT 0, starred INTEGER NOT NULL DEFAULT 0, context_text TEXT, observed_at TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE observation_students (observation_id INTEGER NOT NULL, student_id INTEGER NOT NULL, PRIMARY KEY (observation_id, student_id));
                 CREATE TABLE observation_domains (observation_id INTEGER NOT NULL, domain_id INTEGER NOT NULL, PRIMARY KEY (observation_id, domain_id));
                 INSERT INTO classes (id, name, academic_year, archived, created_at, updated_at) VALUES (1, 'K2 Bears', '2026-27', 0, '2026-09-01T08:00:00Z', '2026-09-01T08:00:00Z');
                 INSERT INTO students (id, class_id, full_name, short_name, nickname, pronouns, avatar_color, active, created_at, updated_at) VALUES (1, 1, 'Mia Chen', 'Mia', NULL, 'she/her', 'rose', 1, '2026-09-01T08:00:00Z', '2026-09-01T08:00:00Z');
                 INSERT INTO observations (id, class_id, raw_text, is_quote, is_milestone, starred, context_text, observed_at, created_at, updated_at) VALUES (1, 1, 'Mia painted a sun.', 0, 0, 0, NULL, '2026-09-02T09:00:00Z', '2026-09-02T09:00:00Z', '2026-09-02T09:00:00Z');
                 INSERT INTO observation_students (observation_id, student_id) VALUES (1, 1);",
            )
            .expect("seed fn");
        }

        let (base_session, _) = test_session(&dir);
        let session = base_session.with_legacy_home_override(Some(fake_home.clone()));

        let vault_path = dir.path().join("LegacySessionVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let detected = match session
            .execute(VaultRequest::Query(VaultQuery::DetectDefaultLegacySources))
            .expect("detect default legacy sources")
        {
            VaultReply::Query(VaultQueryReply::DetectDefaultLegacySources { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            detected.fieldnotes_db_path.as_deref(),
            Some(fn_db.to_string_lossy().as_ref())
        );
        assert_eq!(detected.photo_vault_dir, None);

        let input = crate::vault::LegacyImportInput {
            fieldnotes_db_path: Some(fn_db),
            photo_vault_dir: None,
            target_class: crate::vault::LegacyImportTargetClass::CreateFromFieldNotes,
            student_mappings: Vec::new(),
            preserve_face_consent: None,
            import_photovault_inbox: false,
        };

        let preview = match session
            .execute(VaultRequest::Query(VaultQuery::PreviewLegacyImport {
                input: input.clone(),
            }))
            .expect("preview legacy import")
        {
            VaultReply::Query(VaultQueryReply::PreviewLegacyImport { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(preview.target_class_name, "K2 Bears");
        assert_eq!(preview.counts.students.new_count, 1);
        assert_eq!(preview.counts.observations.new_count, 1);

        let result = match session
            .execute(VaultRequest::Mutate(VaultMutation::ExecuteLegacyImport {
                input,
            }))
            .expect("execute legacy import")
        {
            VaultReply::Mutate(VaultMutationReply::ExecuteLegacyImport { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(result.target_class_name, "K2 Bears");
        assert_eq!(result.counts.students.new_count, 1);
        assert_eq!(result.counts.observations.new_count, 1);
    }

    #[test]
    fn session_query_get_lesson_details_batches_dedupes_orders_and_hydrates_assets_and_groups() {
        let dir = TempDir::new().expect("temp dir");
        let source_dir = dir.path().join("imports");
        fs::create_dir_all(&source_dir).expect("source dir");

        let pdf_src = source_dir.join("sheet.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 sheet").expect("write pdf");
        let audio_src = source_dir.join("song.mp3");
        fs::write(&audio_src, b"ID3 audio").expect("write mp3");
        let img_src = source_dir.join("card.png");
        fs::write(&img_src, b"\x89PNG\r\n\x1a\ncard").expect("write png");

        let (session, _) = test_session(&dir);
        let vault_path = dir.path().join("LessonDetailsSessionVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let lesson_a = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Lesson A".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create lesson a")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let lesson_b = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateLesson {
                input: CreateLessonInput {
                    title: "Lesson B".to_string(),
                    theme_ids: vec![],
                },
            }))
            .expect("create lesson b")
        {
            VaultReply::Mutate(VaultMutationReply::CreateLesson { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        // Link PDF + audio + text directly to Lesson A, plus a Prop
        session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![
                        pdf_src.to_string_lossy().into_owned(),
                        audio_src.to_string_lossy().into_owned(),
                    ],
                    lesson_id: Some(lesson_a.summary.id.clone()),
                    ..Default::default()
                },
            }))
            .expect("import files to lesson a");
        session
            .execute(VaultRequest::Mutate(VaultMutation::CreateTextAsset {
                input: CreateTextAssetInput {
                    title: "Warmup Chant".to_string(),
                    notes_markdown: "Clap twice".to_string(),
                    lesson_id: Some(lesson_a.summary.id.clone()),
                    ..Default::default()
                },
            }))
            .expect("create text asset on lesson a");
        session
            .execute(VaultRequest::Mutate(VaultMutation::AddProp {
                lesson_id: lesson_a.summary.id.clone(),
                label: "Tambourine".to_string(),
            }))
            .expect("add prop");

        // Create an AssetGroup with an image and link it to Lesson B
        let group = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateAssetGroup {
                input: CreateAssetGroupInput {
                    title: Some("Craft Pack".to_string()),
                    ..Default::default()
                },
            }))
            .expect("create group")
        {
            VaultReply::Mutate(VaultMutationReply::CreateAssetGroup { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        session
            .execute(VaultRequest::Mutate(VaultMutation::ImportFileAssets {
                input: ImportFileAssetsInput {
                    source_paths: vec![img_src.to_string_lossy().into_owned()],
                    group_id: Some(group.id.clone()),
                    ..Default::default()
                },
            }))
            .expect("import image into group");
        session
            .execute(VaultRequest::Mutate(
                VaultMutation::LinkAssetGroupsToLesson {
                    lesson_id: lesson_b.summary.id.clone(),
                    group_ids: vec![group.id.clone()],
                },
            ))
            .expect("link group to lesson b");

        // Empty query returns empty vec
        let empty = match session
            .execute(VaultRequest::Query(VaultQuery::GetLessonDetails {
                lesson_ids: vec![],
            }))
            .expect("empty get_lesson_details")
        {
            VaultReply::Query(VaultQueryReply::GetLessonDetails { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        assert!(empty.is_empty());

        // Batch query with duplicates, missing IDs, and custom order (B before A)
        let details = match session
            .execute(VaultRequest::Query(VaultQuery::GetLessonDetails {
                lesson_ids: vec![
                    "missing-before".to_string(),
                    lesson_b.summary.id.clone(),
                    lesson_a.summary.id.clone(),
                    lesson_b.summary.id.clone(),
                    "missing-after".to_string(),
                ],
            }))
            .expect("batch get_lesson_details")
        {
            VaultReply::Query(VaultQueryReply::GetLessonDetails { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        assert_eq!(details.len(), 2);
        assert_eq!(details[0].summary.id, lesson_b.summary.id);
        assert_eq!(details[0].assets.len(), 0);
        assert_eq!(details[0].asset_groups.len(), 1);
        assert_eq!(details[0].asset_groups[0].id, group.id);
        assert_eq!(details[0].asset_groups[0].assets.len(), 1);
        assert_eq!(
            details[0].asset_groups[0].assets[0].kind,
            crate::vault::AssetKind::Image
        );

        assert_eq!(details[1].summary.id, lesson_a.summary.id);
        assert_eq!(details[1].props.len(), 1);
        assert_eq!(details[1].props[0].label, "Tambourine");
        assert_eq!(details[1].assets.len(), 3);
        let kinds: Vec<crate::vault::AssetKind> =
            details[1].assets.iter().map(|a| a.kind).collect();
        assert_eq!(
            kinds,
            vec![
                crate::vault::AssetKind::Pdf,
                crate::vault::AssetKind::Audio,
                crate::vault::AssetKind::Text
            ]
        );
    }
}
