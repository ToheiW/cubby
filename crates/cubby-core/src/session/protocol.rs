use serde::{Deserialize, Serialize};

use crate::face_analysis::{
    AcceptFaceMatchInput, AcceptFaceMatchResult, ActivityFaceState,
    CommitEnrolmentFaceReferenceInput, CommitEnrolmentFaceReferenceResult, EnrolmentImageInspection,
};
use crate::vault::{
    ActivityRosterEntry, AddFaceDismissalInput, AddFaceRejectionInput, AddTimetableSlotItemInput,
    AddTimetableUnscheduledItemInput, AddToInboxInput, Asset, AssetGroup,
    AssetReplacementPreflight, BulkUpdateAssetMetadataInput, BundleExportResult, CalendarEvent,
    CalendarRangeFilter,
    CalendarTodo, Class, ClassPulse, ClassReportCycles, ClassroomStorageSummary, ClassroomWorkspace,
    ClassroomWorkspaceInput, ClearLocalFaceCacheResult, CollationGroup, CommandPaletteSearchInput,
    CommandPaletteSearchResult, CopyPhotosIntoFolderInput, CopyPhotosIntoFolderResult,
    CreateAssetGroupInput, CreateCalendarEventInput, CreateCalendarTodoInput, CreateClassInput,
    CreateClassWithStudentsInput, CreateClassWithStudentsResult, CreateCollationGroupInput,
    CreateLearningDomainInput, CreateLessonFromAssetsInput, CreateLessonInput,
    CreateLessonReflectionInput,
    CreateMonthlyReportInput, CreateObservationInput, CreatePhotoActivityInput,
    CreatePrintProfileInput, CreateReportSectionInput, CreateSemesterInput, CreateStudentInput,
    CreateTextAssetInput, CreateThemeInput, CreateUnsortedNoteInput, DeleteCalendarEventInput,
    DeleteClassroomPhotoResult, DeletePhotoActivityResult, DeselectPhotoForReportResult,
    DetectedLegacySources, ExportSemesterArchiveResult, ExportSemesterPhotoReportsInput,
    ExportSemesterPhotoReportsResult, FaceCachePurgeResult, FaceDismissal, FaceRejection,
    FileInboxItemsInput, FileInboxItemsResult, ForgetFaceDataResult, HideTimetableWeekRowInput,
    ImportAssetsResult, ImportClassroomPhotosResult, ImportFileAssetsInput, InboxIntakeResult,
    IncomingDuplicateCheckItem, InspectAssetReplacementInput,
    LearningDomain, LegacyImportInput, LegacyImportPreview, LegacyImportResult, LessonDetail,
    LessonRecentReflections, LessonRecentReflectionsInput, LessonReflection,
    LessonSummary, ListAssetsInput, ListCalendarTodosFilter, ListLessonReflectionsFilter,
    ListLessonsInput,
    ListObservationsFilter, MarkWeekAssetsPrintedInput, MonthlyReport, MonthlyReportDetail,
    MoveClassroomPhotoResult, MoveTimetableItemInput, Observation, OpenClassCoverageRadar,
    OpenCoverageRadarInput, PhotoActivitiesOverview, PhotoActivitiesOverviewInput, PhotoActivity,
    PhotoActivityDetail, PhotoTag, PlanningInsights, PlanningInsightsInput, PrintProfile, PropItem,
    PruneSemesterPhotosResult,
    PruneSemesterPreview, PruneSemesterScope, QuickCaptureAnalysis, QuickCaptureAnalyzeInput,
    ReorderCalendarTodosInput, ReorderTimetableWeekRowsInput, ReplaceAssetFileInput,
    ReplaceAssetFileResult, ReportSection, ResolvePrintBatchInput,
    ResolvedVaultPrintBatch, RestoreTimetableWeekRowInput, ReuseExistingAssetInput,
    ReuseExistingAssetResult, SaveScheduleTemplateInput,
    ScheduleTemplate, SelectPhotoForReportInput, SelectPhotoForReportOutcome, Semester,
    SemesterPhotoReportsOverview, SemesterPhotoReportsOverviewInput, SetCalendarTodoCompletedInput,
    SetTimetableDayOffInput, SetTimetableWeekNoteInput, SetWeekAssetPrepStepInput,
    SetWeekAssetPrepStepsBatchInput, StartReportCycleInput, StartReportCycleResult, Student,
    StudentInspectorDetail, StudentPeekDetail, StudentPeekInput, StudentPhotoReportPickerDetail,
    StudentSemesterPhotoReport, SyncTagCountsResult, Theme, TimetableLibraryInput,
    TimetableLibraryResult, TimetableWeek, TimetableWeekPrepChecklist,
    ToggleTimetableExtraDayInput, ToggleWeekAssetPrepStepInput, TriageObservationDraft,
    UnsortedNote, UpdateAssetGroupInput, UpdateAssetInput, UpdateAssetPrepConfigInput,
    UpdateAssetPrintSettingsInput, UpdateCalendarEventInput, UpdateCalendarTodoInput,
    UpdateClassInput, UpdateCollationGroupInput, UpdateLearningDomainInput, UpdateLessonInput,
    UpdateLessonReflectionInput,
    UpdateMonthlyReportInput, UpdateObservationInput, UpdatePhotoActivityInput,
    UpdatePrintProfileInput, UpdateReportSectionInput, UpdateSemesterInput, UpdateStudentInput,
    UpdateThemeInput, UpdateTimetableSlotInput, UpdateWeekAssetPrepStepsInput, UpsertPhotoTagInput,
    UpsertTimetableWeekRowInput, UpsertClassPulseInput, VaultInfo,
};
pub use crate::vault::{
    AssetPickerInput, AssetPickerResult, VaultSnapshot, VaultSnapshotInput,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StartupVaultState {
    None,
    #[serde(rename_all = "camelCase")]
    Opened {
        vault: VaultInfo,
    },
    #[serde(rename_all = "camelCase")]
    Missing {
        missing_path: String,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        path: String,
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "channel", content = "payload", rename_all = "camelCase")]
pub enum VaultRequest {
    Session(VaultSessionCmd),
    Query(VaultQuery),
    Mutate(VaultMutation),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "channel", content = "payload", rename_all = "camelCase")]
pub enum VaultReply {
    Session(VaultSessionReply),
    Query(VaultQueryReply),
    Mutate(VaultMutationReply),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultSessionCmd {
    Startup,
    #[serde(rename_all = "camelCase")]
    CreateVault {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    OpenVault {
        path: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultSessionReply {
    #[serde(rename_all = "camelCase")]
    Startup {
        data: StartupVaultState,
    },
    #[serde(rename_all = "camelCase")]
    CreateVault {
        data: VaultInfo,
    },
    #[serde(rename_all = "camelCase")]
    OpenVault {
        data: VaultInfo,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultQuery {
    #[serde(rename_all = "camelCase")]
    ListLessons {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: ListLessonsInput,
    },
    #[serde(rename_all = "camelCase")]
    GetLessonDetails {
        lesson_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetLessons {
        asset_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CheckFileDuplicates {
        source_paths: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    InspectAssetReplacement {
        input: InspectAssetReplacementInput,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetGroups {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: ListAssetsInput,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetGroupLessons {
        group_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetVaultSnapshot {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: VaultSnapshotInput,
    },
    #[serde(rename_all = "camelCase")]
    GetAssetPickerItems {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: AssetPickerInput,
    },
    #[serde(rename_all = "camelCase")]
    GetTimetableLibraryItems {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: TimetableLibraryInput,
    },
    ListPrintProfiles,
    #[serde(rename_all = "camelCase")]
    ResolvePrintBatch {
        input: ResolvePrintBatchInput,
    },
    #[serde(rename_all = "camelCase")]
    GetTimetableWeekPrepChecklist {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        week_start_date: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ListCalendarEvents {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        filter: CalendarRangeFilter,
    },
    #[serde(rename_all = "camelCase")]
    ListCalendarTodos {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        filter: ListCalendarTodosFilter,
    },
    #[serde(rename_all = "camelCase")]
    SearchCommandPalette {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: CommandPaletteSearchInput,
    },
    #[serde(rename_all = "camelCase")]
    GetClassroomWorkspace {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: ClassroomWorkspaceInput,
    },
    #[serde(rename_all = "camelCase")]
    GetStudentInspectorDetail {
        student_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        as_of_date: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ListObservations {
        filter: ListObservationsFilter,
    },
    #[serde(rename_all = "camelCase")]
    GetOpenCoverageRadar {
        input: OpenCoverageRadarInput,
    },
    #[serde(rename_all = "camelCase")]
    GetStudentPeekDetail {
        input: StudentPeekInput,
    },
    #[serde(rename_all = "camelCase")]
    AnalyzeQuickCapture {
        input: QuickCaptureAnalyzeInput,
    },
    #[serde(rename_all = "camelCase")]
    ListUnsortedNotes {
        class_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ListReportCycles {
        class_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetMonthlyReportDetail {
        report_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ListSemesters {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        include_archived: bool,
    },
    #[serde(rename_all = "camelCase")]
    GetPhotoActivitiesOverview {
        input: PhotoActivitiesOverviewInput,
    },
    #[serde(rename_all = "camelCase")]
    GetPhotoActivityDetail {
        activity_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetSemesterPhotoReportsOverview {
        input: SemesterPhotoReportsOverviewInput,
    },
    #[serde(rename_all = "camelCase")]
    GetStudentPhotoReportPicker {
        student_id: String,
        semester_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetActivityFaceState {
        activity_id: String,
    },
    #[serde(rename_all = "camelCase")]
    InspectEnrolmentImage {
        source_path: String,
    },
    GetClassroomStorageSummary,
    #[serde(rename_all = "camelCase")]
    GetPruneSemesterPreview {
        semester_id: String,
    },
    DetectDefaultLegacySources,
    #[serde(rename_all = "camelCase")]
    PreviewLegacyImport {
        input: LegacyImportInput,
    },
    // Lesson Reflections & Class Pulse planning context (ADR-0021)
    #[serde(rename_all = "camelCase")]
    ListLessonReflections {
        filter: ListLessonReflectionsFilter,
    },
    #[serde(rename_all = "camelCase")]
    GetLessonRecentReflections {
        input: LessonRecentReflectionsInput,
    },
    #[serde(rename_all = "camelCase")]
    GetClassPulse {
        class_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetPlanningInsights {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: PlanningInsightsInput,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultQueryReply {
    #[serde(rename_all = "camelCase")]
    ListLessons {
        data: Vec<LessonSummary>,
    },
    #[serde(rename_all = "camelCase")]
    GetLessonDetails {
        data: Vec<LessonDetail>,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetLessons {
        data: Vec<LessonSummary>,
    },
    #[serde(rename_all = "camelCase")]
    CheckFileDuplicates {
        data: Vec<IncomingDuplicateCheckItem>,
    },
    #[serde(rename_all = "camelCase")]
    InspectAssetReplacement {
        data: AssetReplacementPreflight,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetGroups {
        data: Vec<AssetGroup>,
    },
    #[serde(rename_all = "camelCase")]
    ListAssetGroupLessons {
        data: Vec<LessonSummary>,
    },
    #[serde(rename_all = "camelCase")]
    GetVaultSnapshot {
        data: VaultSnapshot,
    },
    #[serde(rename_all = "camelCase")]
    GetAssetPickerItems {
        data: AssetPickerResult,
    },
    #[serde(rename_all = "camelCase")]
    GetTimetableLibraryItems {
        data: TimetableLibraryResult,
    },
    #[serde(rename_all = "camelCase")]
    ListPrintProfiles {
        data: Vec<PrintProfile>,
    },
    #[serde(rename_all = "camelCase")]
    ResolvePrintBatch {
        data: ResolvedVaultPrintBatch,
    },
    #[serde(rename_all = "camelCase")]
    GetTimetableWeekPrepChecklist {
        data: TimetableWeekPrepChecklist,
    },
    #[serde(rename_all = "camelCase")]
    ListCalendarEvents {
        data: Vec<CalendarEvent>,
    },
    #[serde(rename_all = "camelCase")]
    ListCalendarTodos {
        data: Vec<CalendarTodo>,
    },
    #[serde(rename_all = "camelCase")]
    SearchCommandPalette {
        data: CommandPaletteSearchResult,
    },
    #[serde(rename_all = "camelCase")]
    GetClassroomWorkspace {
        data: ClassroomWorkspace,
    },
    #[serde(rename_all = "camelCase")]
    GetStudentInspectorDetail {
        data: StudentInspectorDetail,
    },
    #[serde(rename_all = "camelCase")]
    ListObservations {
        data: Vec<Observation>,
    },
    #[serde(rename_all = "camelCase")]
    GetOpenCoverageRadar {
        data: OpenClassCoverageRadar,
    },
    #[serde(rename_all = "camelCase")]
    GetStudentPeekDetail {
        data: StudentPeekDetail,
    },
    #[serde(rename_all = "camelCase")]
    AnalyzeQuickCapture {
        data: QuickCaptureAnalysis,
    },
    #[serde(rename_all = "camelCase")]
    ListUnsortedNotes {
        data: Vec<UnsortedNote>,
    },
    #[serde(rename_all = "camelCase")]
    ListReportCycles {
        data: ClassReportCycles,
    },
    #[serde(rename_all = "camelCase")]
    GetMonthlyReportDetail {
        data: MonthlyReportDetail,
    },
    #[serde(rename_all = "camelCase")]
    ListSemesters {
        data: Vec<Semester>,
    },
    #[serde(rename_all = "camelCase")]
    GetPhotoActivitiesOverview {
        data: PhotoActivitiesOverview,
    },
    #[serde(rename_all = "camelCase")]
    GetPhotoActivityDetail {
        data: PhotoActivityDetail,
    },
    #[serde(rename_all = "camelCase")]
    GetSemesterPhotoReportsOverview {
        data: SemesterPhotoReportsOverview,
    },
    #[serde(rename_all = "camelCase")]
    GetStudentPhotoReportPicker {
        data: StudentPhotoReportPickerDetail,
    },
    #[serde(rename_all = "camelCase")]
    GetActivityFaceState {
        data: ActivityFaceState,
    },
    #[serde(rename_all = "camelCase")]
    InspectEnrolmentImage {
        data: EnrolmentImageInspection,
    },
    #[serde(rename_all = "camelCase")]
    GetClassroomStorageSummary {
        data: ClassroomStorageSummary,
    },
    #[serde(rename_all = "camelCase")]
    GetPruneSemesterPreview {
        data: PruneSemesterPreview,
    },
    #[serde(rename_all = "camelCase")]
    DetectDefaultLegacySources {
        data: DetectedLegacySources,
    },
    #[serde(rename_all = "camelCase")]
    PreviewLegacyImport {
        data: LegacyImportPreview,
    },
    #[serde(rename_all = "camelCase")]
    ListLessonReflections {
        data: Vec<LessonReflection>,
    },
    #[serde(rename_all = "camelCase")]
    GetLessonRecentReflections {
        data: LessonRecentReflections,
    },
    #[serde(rename_all = "camelCase")]
    GetClassPulse {
        data: Option<ClassPulse>,
    },
    #[serde(rename_all = "camelCase")]
    GetPlanningInsights {
        data: PlanningInsights,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultMutation {
    // Themes (4)
    #[serde(rename_all = "camelCase")]
    CreateTheme {
        input: CreateThemeInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateTheme {
        input: UpdateThemeInput,
    },
    #[serde(rename_all = "camelCase")]
    ReorderThemes {
        ordered_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteTheme {
        id: String,
    },

    // Lessons (6)
    #[serde(rename_all = "camelCase")]
    CreateLesson {
        input: CreateLessonInput,
    },
    #[serde(rename_all = "camelCase")]
    CreateLessonFromAssets {
        input: CreateLessonFromAssetsInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateLesson {
        input: UpdateLessonInput,
    },
    #[serde(rename_all = "camelCase")]
    SetLessonThemes {
        lesson_id: String,
        theme_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetLessonCoverAsset {
        lesson_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        asset_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteLesson {
        id: String,
    },

    // Tags (4)
    #[serde(rename_all = "camelCase")]
    AttachTagToLesson {
        lesson_id: String,
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromLesson {
        lesson_id: String,
        tag_id: String,
    },
    #[serde(rename_all = "camelCase")]
    AttachTagToAsset {
        asset_id: String,
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromAsset {
        asset_id: String,
        tag_id: String,
    },

    // Props (4)
    #[serde(rename_all = "camelCase")]
    AddProp {
        lesson_id: String,
        label: String,
    },
    #[serde(rename_all = "camelCase")]
    UpdateProp {
        id: String,
        label: String,
    },
    #[serde(rename_all = "camelCase")]
    ReorderProps {
        lesson_id: String,
        ordered_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteProp {
        id: String,
    },

    // Assets (9)
    #[serde(rename_all = "camelCase")]
    CreateTextAsset {
        input: CreateTextAssetInput,
    },
    #[serde(rename_all = "camelCase")]
    ImportFileAssets {
        input: ImportFileAssetsInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAsset {
        input: UpdateAssetInput,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetThemes {
        asset_id: String,
        theme_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    LinkAssetsToLesson {
        lesson_id: String,
        asset_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkAssetFromLesson {
        lesson_id: String,
        asset_id: String,
    },
    #[serde(rename_all = "camelCase")]
    BulkUpdateAssetMetadata {
        input: BulkUpdateAssetMetadataInput,
    },
    #[serde(rename_all = "camelCase")]
    TrashOriginalFiles {
        paths: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteAsset {
        asset_id: String,
    },

    // Asset Groups (12)
    #[serde(rename_all = "camelCase")]
    CreateAssetGroup {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        input: CreateAssetGroupInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAssetGroup {
        input: UpdateAssetGroupInput,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetGroupThemes {
        group_id: String,
        theme_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    AttachTagToAssetGroup {
        group_id: String,
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromAssetGroup {
        group_id: String,
        tag_id: String,
    },
    #[serde(rename_all = "camelCase")]
    AddAssetsToGroup {
        group_id: String,
        asset_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    ReorderAssetGroupMembers {
        group_id: String,
        ordered_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetGroupCover {
        group_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        asset_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    RemoveAssetFromGroup {
        group_id: String,
        asset_id: String,
    },
    #[serde(rename_all = "camelCase")]
    UngroupAssetGroup {
        group_id: String,
    },
    #[serde(rename_all = "camelCase")]
    DeleteAssetGroup {
        group_id: String,
        delete_assets: bool,
    },
    #[serde(rename_all = "camelCase")]
    LinkAssetGroupsToLesson {
        lesson_id: String,
        group_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkAssetGroupFromLesson {
        lesson_id: String,
        group_id: String,
    },

    // Bundle (1)
    #[serde(rename_all = "camelCase")]
    ExportBundleZip {
        lesson_ids: Vec<String>,
    },

    // Inbox (3)
    #[serde(rename_all = "camelCase")]
    AddToInbox {
        input: AddToInboxInput,
    },
    #[serde(rename_all = "camelCase")]
    FileInboxItems {
        input: FileInboxItemsInput,
    },
    #[serde(rename_all = "camelCase")]
    TrashInboxItems {
        relative_paths: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    ReuseExistingAsset {
        input: ReuseExistingAssetInput,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceAssetFile {
        input: ReplaceAssetFileInput,
    },

    // Timetable (16)
    #[serde(rename_all = "camelCase")]
    SaveScheduleTemplate {
        input: SaveScheduleTemplateInput,
    },
    #[serde(rename_all = "camelCase")]
    SetTimetableWeekNote {
        input: SetTimetableWeekNoteInput,
    },
    #[serde(rename_all = "camelCase")]
    SetTimetableDayOff {
        input: SetTimetableDayOffInput,
    },
    #[serde(rename_all = "camelCase")]
    ToggleTimetableExtraDay {
        input: ToggleTimetableExtraDayInput,
    },
    #[serde(rename_all = "camelCase")]
    UpsertTimetableWeekRow {
        input: UpsertTimetableWeekRowInput,
    },
    #[serde(rename_all = "camelCase")]
    HideTimetableWeekRow {
        input: HideTimetableWeekRowInput,
    },
    #[serde(rename_all = "camelCase")]
    RestoreTimetableWeekRow {
        input: RestoreTimetableWeekRowInput,
    },
    #[serde(rename_all = "camelCase")]
    ReorderTimetableWeekRows {
        input: ReorderTimetableWeekRowsInput,
    },
    #[serde(rename_all = "camelCase")]
    AddTimetableSlotItem {
        input: AddTimetableSlotItemInput,
    },
    #[serde(rename_all = "camelCase")]
    AddTimetableUnscheduledItem {
        input: AddTimetableUnscheduledItemInput,
    },
    #[serde(rename_all = "camelCase")]
    MoveTimetableItem {
        input: MoveTimetableItemInput,
    },
    #[serde(rename_all = "camelCase")]
    RemoveTimetableItem {
        placement_id: String,
    },
    #[serde(rename_all = "camelCase")]
    UpdateTimetableSlot {
        input: UpdateTimetableSlotInput,
    },
    #[serde(rename_all = "camelCase")]
    ApplyScheduleTemplateToWeek {
        week_start_date: String,
    },
    #[serde(rename_all = "camelCase")]
    CopyPreviousTimetableWeek {
        week_start_date: String,
    },
    #[serde(rename_all = "camelCase")]
    ExportTimetableWeekBundle {
        week_start_date: String,
    },

    // Print Profiles & Asset Print Settings (4)
    #[serde(rename_all = "camelCase")]
    CreatePrintProfile {
        input: CreatePrintProfileInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdatePrintProfile {
        input: UpdatePrintProfileInput,
    },
    #[serde(rename_all = "camelCase")]
    DeletePrintProfile {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAssetPrintSettings {
        input: UpdateAssetPrintSettingsInput,
    },

    // Prep Checklist & Asset Prep Config (6)
    #[serde(rename_all = "camelCase")]
    UpdateAssetPrepConfig {
        input: UpdateAssetPrepConfigInput,
    },
    #[serde(rename_all = "camelCase")]
    SetWeekAssetPrepStep {
        input: SetWeekAssetPrepStepInput,
    },
    #[serde(rename_all = "camelCase")]
    SetWeekAssetPrepStepsBatch {
        input: SetWeekAssetPrepStepsBatchInput,
    },
    #[serde(rename_all = "camelCase")]
    ToggleWeekAssetPrepStep {
        input: ToggleWeekAssetPrepStepInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateWeekAssetPrepSteps {
        input: UpdateWeekAssetPrepStepsInput,
    },
    #[serde(rename_all = "camelCase")]
    MarkWeekAssetsPrinted {
        input: MarkWeekAssetsPrintedInput,
    },

    // School Calendar & Non-Prep Todos (10)
    #[serde(rename_all = "camelCase")]
    CreateCalendarEvent {
        input: CreateCalendarEventInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateCalendarEvent {
        input: UpdateCalendarEventInput,
    },
    #[serde(rename_all = "camelCase")]
    DeleteCalendarEvent {
        input: DeleteCalendarEventInput,
    },
    #[serde(rename_all = "camelCase")]
    DuplicateCalendarEvent {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateCalendarTodo {
        input: CreateCalendarTodoInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateCalendarTodo {
        input: UpdateCalendarTodoInput,
    },
    #[serde(rename_all = "camelCase")]
    SetCalendarTodoCompleted {
        input: SetCalendarTodoCompletedInput,
    },
    #[serde(rename_all = "camelCase")]
    ReorderCalendarTodos {
        input: ReorderCalendarTodosInput,
    },
    #[serde(rename_all = "camelCase")]
    DeleteCalendarTodo {
        id: String,
    },
    ClearCompletedCalendarTodos,

    // Classroom — Classes, Students, Learning Domains & Report Sections (19)
    #[serde(rename_all = "camelCase")]
    CreateClass {
        input: CreateClassInput,
    },
    #[serde(rename_all = "camelCase")]
    CreateClassWithStudents {
        input: CreateClassWithStudentsInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateClass {
        input: UpdateClassInput,
    },
    #[serde(rename_all = "camelCase")]
    SetClassArchived {
        class_id: String,
        archived: bool,
    },
    #[serde(rename_all = "camelCase")]
    DeleteClass {
        class_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateStudent {
        input: CreateStudentInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateStudent {
        input: UpdateStudentInput,
    },
    #[serde(rename_all = "camelCase")]
    SetStudentActive {
        student_id: String,
        active: bool,
    },
    #[serde(rename_all = "camelCase")]
    SetStudentAvatarFromFile {
        student_id: String,
        source_path: String,
    },
    #[serde(rename_all = "camelCase")]
    ClearStudentAvatar {
        student_id: String,
    },
    #[serde(rename_all = "camelCase")]
    DeleteStudent {
        student_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateLearningDomain {
        input: CreateLearningDomainInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateLearningDomain {
        input: UpdateLearningDomainInput,
    },
    #[serde(rename_all = "camelCase")]
    DeleteLearningDomain {
        domain_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateReportSection {
        input: CreateReportSectionInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateReportSection {
        input: UpdateReportSectionInput,
    },
    #[serde(rename_all = "camelCase")]
    SetReportSectionDomains {
        section_id: String,
        domain_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    ReorderReportSections {
        class_id: String,
        ordered_section_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteReportSection {
        section_id: String,
    },

    // Classroom — Observations, Quick Capture & Unsorted Triage (6)
    #[serde(rename_all = "camelCase")]
    CreateObservation {
        input: CreateObservationInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateObservation {
        input: UpdateObservationInput,
    },
    #[serde(rename_all = "camelCase")]
    DeleteObservation {
        observation_id: String,
    },
    // Lesson Reflections & Class Pulse (ADR-0021)
    #[serde(rename_all = "camelCase")]
    CreateLessonReflection {
        input: CreateLessonReflectionInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateLessonReflection {
        input: UpdateLessonReflectionInput,
    },
    #[serde(rename_all = "camelCase")]
    DeleteLessonReflection {
        reflection_id: String,
    },
    #[serde(rename_all = "camelCase")]
    UpsertClassPulse {
        input: UpsertClassPulseInput,
    },
    #[serde(rename_all = "camelCase")]
    CreateUnsortedNote {
        input: CreateUnsortedNoteInput,
    },
    #[serde(rename_all = "camelCase")]
    TriageUnsortedNote {
        note_id: String,
        drafts: Vec<TriageObservationDraft>,
    },
    #[serde(rename_all = "camelCase")]
    DismissUnsortedNote {
        note_id: String,
    },

    // Classroom — Monthly Reports & Collation Groups (8)
    #[serde(rename_all = "camelCase")]
    StartReportCycle {
        input: StartReportCycleInput,
    },
    #[serde(rename_all = "camelCase")]
    CreateMonthlyReport {
        input: CreateMonthlyReportInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateMonthlyReport {
        input: UpdateMonthlyReportInput,
    },
    #[serde(rename_all = "camelCase")]
    DeleteMonthlyReport {
        report_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateCollationGroup {
        input: CreateCollationGroupInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateCollationGroup {
        input: UpdateCollationGroupInput,
    },
    #[serde(rename_all = "camelCase")]
    DeleteCollationGroup {
        group_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetCollationObservationOverride {
        monthly_report_id: String,
        observation_id: String,
        unfolded: bool,
    },

    // Classroom — Semesters, Photo Activities, Classroom Photos, Tags & Parent Batch Export (19)
    #[serde(rename_all = "camelCase")]
    CreateSemester {
        input: CreateSemesterInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdateSemester {
        input: UpdateSemesterInput,
    },
    #[serde(rename_all = "camelCase")]
    SetSemesterArchived {
        semester_id: String,
        archived: bool,
    },
    #[serde(rename_all = "camelCase")]
    DeleteSemester {
        semester_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CreatePhotoActivity {
        input: CreatePhotoActivityInput,
    },
    #[serde(rename_all = "camelCase")]
    UpdatePhotoActivity {
        input: UpdatePhotoActivityInput,
    },
    #[serde(rename_all = "camelCase")]
    DeletePhotoActivity {
        activity_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetPhotoActivityCoverFromFile {
        activity_id: String,
        source_path: String,
    },
    #[serde(rename_all = "camelCase")]
    SetPhotoActivityCoverFromPhoto {
        activity_id: String,
        photo_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ClearPhotoActivityCover {
        activity_id: String,
    },
    #[serde(rename_all = "camelCase")]
    UpdateActivityRoster {
        activity_id: String,
        student_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetActivityPhotoCount {
        activity_id: String,
        student_id: String,
        photo_count: i64,
    },
    #[serde(rename_all = "camelCase")]
    SyncActivityTagCounts {
        activity_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ImportClassroomPhotos {
        source_paths: Vec<String>,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        activity_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    MoveClassroomPhotos {
        photo_ids: Vec<String>,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        destination_activity_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteClassroomPhotos {
        photo_ids: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    UpsertPhotoTag {
        input: UpsertPhotoTagInput,
    },
    #[serde(rename_all = "camelCase")]
    RemovePhotoTag {
        photo_id: String,
        student_id: String,
    },
    #[serde(rename_all = "camelCase")]
    CopyClassroomPhotosIntoFolder {
        input: CopyPhotosIntoFolderInput,
    },

    // Classroom — Semester Photo Reports & Export (6)
    #[serde(rename_all = "camelCase")]
    SelectPhotoForReport {
        input: SelectPhotoForReportInput,
    },
    #[serde(rename_all = "camelCase")]
    DeselectPhotoForReport {
        student_id: String,
        photo_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetPhotoReportDone {
        student_id: String,
        semester_id: String,
        done: bool,
    },
    #[serde(rename_all = "camelCase")]
    DismissPhotoReportNotice {
        notice_id: String,
    },
    DismissAllPhotoReportNotices,
    #[serde(rename_all = "camelCase")]
    ExportSemesterPhotoReports {
        input: ExportSemesterPhotoReportsInput,
    },

    // Classroom — On-Device CoreML Face Matching, Enrolment & Privacy (10)
    #[serde(rename_all = "camelCase")]
    SetStudentFaceConsent {
        student_id: String,
        face_consent: bool,
    },
    #[serde(rename_all = "camelCase")]
    AddEnrolmentFaceReference {
        input: CommitEnrolmentFaceReferenceInput,
    },
    #[serde(rename_all = "camelCase")]
    DeleteFaceReference {
        reference_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ForgetStudentFaceData {
        student_id: String,
    },
    #[serde(rename_all = "camelCase")]
    StartActivityFaceAnalysis {
        activity_id: String,
    },
    #[serde(rename_all = "camelCase")]
    PauseActivityFaceAnalysis {
        activity_id: String,
    },
    #[serde(rename_all = "camelCase")]
    AcceptFaceMatch {
        input: AcceptFaceMatchInput,
    },
    #[serde(rename_all = "camelCase")]
    RejectFaceSuggestion {
        input: AddFaceRejectionInput,
    },
    #[serde(rename_all = "camelCase")]
    DismissFaceBox {
        input: AddFaceDismissalInput,
    },
    ReconcileFaceCache,
    // Classroom — Storage Accounting, Archive Export, Prune & Face Cache Clearing (3)
    #[serde(rename_all = "camelCase")]
    ExportSemesterArchive {
        semester_id: String,
        destination_dir: String,
        include_semester_reports: bool,
    },
    #[serde(rename_all = "camelCase")]
    PruneSemesterPhotos {
        semester_id: String,
        scope: PruneSemesterScope,
    },
    ClearLocalFaceCache,
    #[serde(rename_all = "camelCase")]
    ExecuteLegacyImport {
        input: LegacyImportInput,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VaultMutationReply {
    // Themes (4)
    #[serde(rename_all = "camelCase")]
    CreateTheme {
        data: Theme,
    },
    #[serde(rename_all = "camelCase")]
    UpdateTheme {
        data: Theme,
    },
    #[serde(rename_all = "camelCase")]
    ReorderThemes {
        data: Vec<Theme>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteTheme {
        data: (),
    },

    // Lessons (6)
    #[serde(rename_all = "camelCase")]
    CreateLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    CreateLessonFromAssets {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    UpdateLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    SetLessonThemes {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    SetLessonCoverAsset {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    DeleteLesson {
        data: (),
    },

    // Tags (4)
    #[serde(rename_all = "camelCase")]
    AttachTagToLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    AttachTagToAsset {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromAsset {
        data: Asset,
    },

    // Props (4)
    #[serde(rename_all = "camelCase")]
    AddProp {
        data: PropItem,
    },
    #[serde(rename_all = "camelCase")]
    UpdateProp {
        data: PropItem,
    },
    #[serde(rename_all = "camelCase")]
    ReorderProps {
        data: Vec<PropItem>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteProp {
        data: (),
    },

    // Assets (9)
    #[serde(rename_all = "camelCase")]
    CreateTextAsset {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    ImportFileAssets {
        data: ImportAssetsResult,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAsset {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetThemes {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    LinkAssetsToLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkAssetFromLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    BulkUpdateAssetMetadata {
        data: Vec<Asset>,
    },
    #[serde(rename_all = "camelCase")]
    TrashOriginalFiles {
        data: usize,
    },
    #[serde(rename_all = "camelCase")]
    DeleteAsset {
        data: (),
    },

    // Asset Groups (12)
    #[serde(rename_all = "camelCase")]
    CreateAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    UpdateAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetGroupThemes {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    AttachTagToAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    DetachTagFromAssetGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    AddAssetsToGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    ReorderAssetGroupMembers {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    SetAssetGroupCover {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    RemoveAssetFromGroup {
        data: AssetGroup,
    },
    #[serde(rename_all = "camelCase")]
    UngroupAssetGroup {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    DeleteAssetGroup {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    LinkAssetGroupsToLesson {
        data: LessonDetail,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkAssetGroupFromLesson {
        data: LessonDetail,
    },

    // Bundle (1)
    #[serde(rename_all = "camelCase")]
    ExportBundleZip {
        data: BundleExportResult,
    },

    // Inbox (3)
    #[serde(rename_all = "camelCase")]
    AddToInbox {
        data: InboxIntakeResult,
    },
    #[serde(rename_all = "camelCase")]
    FileInboxItems {
        data: FileInboxItemsResult,
    },
    #[serde(rename_all = "camelCase")]
    TrashInboxItems {
        data: usize,
    },
    #[serde(rename_all = "camelCase")]
    ReuseExistingAsset {
        data: ReuseExistingAssetResult,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceAssetFile {
        data: ReplaceAssetFileResult,
    },

    // Timetable (16)
    #[serde(rename_all = "camelCase")]
    SaveScheduleTemplate {
        data: ScheduleTemplate,
    },
    #[serde(rename_all = "camelCase")]
    SetTimetableWeekNote {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    SetTimetableDayOff {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    ToggleTimetableExtraDay {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    UpsertTimetableWeekRow {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    HideTimetableWeekRow {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    RestoreTimetableWeekRow {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    ReorderTimetableWeekRows {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    AddTimetableSlotItem {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    AddTimetableUnscheduledItem {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    MoveTimetableItem {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    RemoveTimetableItem {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    UpdateTimetableSlot {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    ApplyScheduleTemplateToWeek {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    CopyPreviousTimetableWeek {
        data: TimetableWeek,
    },
    #[serde(rename_all = "camelCase")]
    ExportTimetableWeekBundle {
        data: BundleExportResult,
    },

    // Print Profiles & Asset Print Settings (4)
    #[serde(rename_all = "camelCase")]
    CreatePrintProfile {
        data: PrintProfile,
    },
    #[serde(rename_all = "camelCase")]
    UpdatePrintProfile {
        data: PrintProfile,
    },
    #[serde(rename_all = "camelCase")]
    DeletePrintProfile {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    UpdateAssetPrintSettings {
        data: Asset,
    },

    // Prep Checklist & Asset Prep Config (6)
    #[serde(rename_all = "camelCase")]
    UpdateAssetPrepConfig {
        data: Asset,
    },
    #[serde(rename_all = "camelCase")]
    SetWeekAssetPrepStep {
        data: TimetableWeekPrepChecklist,
    },
    #[serde(rename_all = "camelCase")]
    SetWeekAssetPrepStepsBatch {
        data: TimetableWeekPrepChecklist,
    },
    #[serde(rename_all = "camelCase")]
    ToggleWeekAssetPrepStep {
        data: TimetableWeekPrepChecklist,
    },
    #[serde(rename_all = "camelCase")]
    UpdateWeekAssetPrepSteps {
        data: TimetableWeekPrepChecklist,
    },
    #[serde(rename_all = "camelCase")]
    MarkWeekAssetsPrinted {
        data: TimetableWeekPrepChecklist,
    },

    // School Calendar & Non-Prep Todos (10)
    #[serde(rename_all = "camelCase")]
    CreateCalendarEvent {
        data: CalendarEvent,
    },
    #[serde(rename_all = "camelCase")]
    UpdateCalendarEvent {
        data: CalendarEvent,
    },
    #[serde(rename_all = "camelCase")]
    DeleteCalendarEvent {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    DuplicateCalendarEvent {
        data: CalendarEvent,
    },
    #[serde(rename_all = "camelCase")]
    CreateCalendarTodo {
        data: CalendarTodo,
    },
    #[serde(rename_all = "camelCase")]
    UpdateCalendarTodo {
        data: CalendarTodo,
    },
    #[serde(rename_all = "camelCase")]
    SetCalendarTodoCompleted {
        data: CalendarTodo,
    },
    #[serde(rename_all = "camelCase")]
    ReorderCalendarTodos {
        data: Vec<CalendarTodo>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteCalendarTodo {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    ClearCompletedCalendarTodos {
        data: usize,
    },

    // Classroom — Classes, Students, Learning Domains & Report Sections (19)
    #[serde(rename_all = "camelCase")]
    CreateClass {
        data: Class,
    },
    #[serde(rename_all = "camelCase")]
    CreateClassWithStudents {
        data: CreateClassWithStudentsResult,
    },
    #[serde(rename_all = "camelCase")]
    UpdateClass {
        data: Class,
    },
    #[serde(rename_all = "camelCase")]
    SetClassArchived {
        data: Class,
    },
    #[serde(rename_all = "camelCase")]
    DeleteClass {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    CreateStudent {
        data: Student,
    },
    #[serde(rename_all = "camelCase")]
    UpdateStudent {
        data: Student,
    },
    #[serde(rename_all = "camelCase")]
    SetStudentActive {
        data: Student,
    },
    #[serde(rename_all = "camelCase")]
    SetStudentAvatarFromFile {
        data: Student,
    },
    #[serde(rename_all = "camelCase")]
    ClearStudentAvatar {
        data: Student,
    },
    #[serde(rename_all = "camelCase")]
    DeleteStudent {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    CreateLearningDomain {
        data: LearningDomain,
    },
    #[serde(rename_all = "camelCase")]
    UpdateLearningDomain {
        data: LearningDomain,
    },
    #[serde(rename_all = "camelCase")]
    DeleteLearningDomain {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    CreateReportSection {
        data: ReportSection,
    },
    #[serde(rename_all = "camelCase")]
    UpdateReportSection {
        data: ReportSection,
    },
    #[serde(rename_all = "camelCase")]
    SetReportSectionDomains {
        data: ReportSection,
    },
    #[serde(rename_all = "camelCase")]
    ReorderReportSections {
        data: Vec<ReportSection>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteReportSection {
        data: (),
    },

    // Classroom — Observations, Quick Capture & Unsorted Triage (6)
    #[serde(rename_all = "camelCase")]
    CreateObservation {
        data: Observation,
    },
    #[serde(rename_all = "camelCase")]
    UpdateObservation {
        data: Observation,
    },
    #[serde(rename_all = "camelCase")]
    DeleteObservation {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    CreateLessonReflection {
        data: LessonReflection,
    },
    #[serde(rename_all = "camelCase")]
    UpdateLessonReflection {
        data: LessonReflection,
    },
    #[serde(rename_all = "camelCase")]
    DeleteLessonReflection {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    UpsertClassPulse {
        data: ClassPulse,
    },
    #[serde(rename_all = "camelCase")]
    CreateUnsortedNote {
        data: UnsortedNote,
    },
    #[serde(rename_all = "camelCase")]
    TriageUnsortedNote {
        data: Vec<Observation>,
    },
    #[serde(rename_all = "camelCase")]
    DismissUnsortedNote {
        data: (),
    },

    // Classroom — Monthly Reports & Collation Groups (8)
    #[serde(rename_all = "camelCase")]
    StartReportCycle {
        data: StartReportCycleResult,
    },
    #[serde(rename_all = "camelCase")]
    CreateMonthlyReport {
        data: MonthlyReport,
    },
    #[serde(rename_all = "camelCase")]
    UpdateMonthlyReport {
        data: MonthlyReport,
    },
    #[serde(rename_all = "camelCase")]
    DeleteMonthlyReport {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    CreateCollationGroup {
        data: CollationGroup,
    },
    #[serde(rename_all = "camelCase")]
    UpdateCollationGroup {
        data: CollationGroup,
    },
    #[serde(rename_all = "camelCase")]
    DeleteCollationGroup {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    SetCollationObservationOverride {
        data: Vec<String>,
    },

    // Classroom — Semesters, Photo Activities, Classroom Photos, Tags & Parent Batch Export (19)
    #[serde(rename_all = "camelCase")]
    CreateSemester {
        data: Semester,
    },
    #[serde(rename_all = "camelCase")]
    UpdateSemester {
        data: Semester,
    },
    #[serde(rename_all = "camelCase")]
    SetSemesterArchived {
        data: Semester,
    },
    #[serde(rename_all = "camelCase")]
    DeleteSemester {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    CreatePhotoActivity {
        data: PhotoActivity,
    },
    #[serde(rename_all = "camelCase")]
    UpdatePhotoActivity {
        data: PhotoActivity,
    },
    #[serde(rename_all = "camelCase")]
    DeletePhotoActivity {
        data: DeletePhotoActivityResult,
    },
    #[serde(rename_all = "camelCase")]
    SetPhotoActivityCoverFromFile {
        data: PhotoActivity,
    },
    #[serde(rename_all = "camelCase")]
    SetPhotoActivityCoverFromPhoto {
        data: PhotoActivity,
    },
    #[serde(rename_all = "camelCase")]
    ClearPhotoActivityCover {
        data: PhotoActivity,
    },
    #[serde(rename_all = "camelCase")]
    UpdateActivityRoster {
        data: Vec<ActivityRosterEntry>,
    },
    #[serde(rename_all = "camelCase")]
    SetActivityPhotoCount {
        data: ActivityRosterEntry,
    },
    #[serde(rename_all = "camelCase")]
    SyncActivityTagCounts {
        data: SyncTagCountsResult,
    },
    #[serde(rename_all = "camelCase")]
    ImportClassroomPhotos {
        data: ImportClassroomPhotosResult,
    },
    #[serde(rename_all = "camelCase")]
    MoveClassroomPhotos {
        data: Vec<MoveClassroomPhotoResult>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteClassroomPhotos {
        data: Vec<DeleteClassroomPhotoResult>,
    },
    #[serde(rename_all = "camelCase")]
    UpsertPhotoTag {
        data: PhotoTag,
    },
    #[serde(rename_all = "camelCase")]
    RemovePhotoTag {
        data: bool,
    },
    #[serde(rename_all = "camelCase")]
    CopyClassroomPhotosIntoFolder {
        data: CopyPhotosIntoFolderResult,
    },

    // Classroom — Semester Photo Reports & Export (6)
    #[serde(rename_all = "camelCase")]
    SelectPhotoForReport {
        data: SelectPhotoForReportOutcome,
    },
    #[serde(rename_all = "camelCase")]
    DeselectPhotoForReport {
        data: DeselectPhotoForReportResult,
    },
    #[serde(rename_all = "camelCase")]
    SetPhotoReportDone {
        data: StudentSemesterPhotoReport,
    },
    #[serde(rename_all = "camelCase")]
    DismissPhotoReportNotice {
        data: bool,
    },
    #[serde(rename_all = "camelCase")]
    DismissAllPhotoReportNotices {
        data: usize,
    },
    #[serde(rename_all = "camelCase")]
    ExportSemesterPhotoReports {
        data: ExportSemesterPhotoReportsResult,
    },

    // Classroom — On-Device CoreML Face Matching, Enrolment & Privacy (10)
    #[serde(rename_all = "camelCase")]
    SetStudentFaceConsent {
        data: Student,
    },
    #[serde(rename_all = "camelCase")]
    AddEnrolmentFaceReference {
        data: CommitEnrolmentFaceReferenceResult,
    },
    #[serde(rename_all = "camelCase")]
    DeleteFaceReference {
        data: (),
    },
    #[serde(rename_all = "camelCase")]
    ForgetStudentFaceData {
        data: ForgetFaceDataResult,
    },
    #[serde(rename_all = "camelCase")]
    StartActivityFaceAnalysis {
        data: ActivityFaceState,
    },
    #[serde(rename_all = "camelCase")]
    PauseActivityFaceAnalysis {
        data: ActivityFaceState,
    },
    #[serde(rename_all = "camelCase")]
    AcceptFaceMatch {
        data: AcceptFaceMatchResult,
    },
    #[serde(rename_all = "camelCase")]
    RejectFaceSuggestion {
        data: FaceRejection,
    },
    #[serde(rename_all = "camelCase")]
    DismissFaceBox {
        data: FaceDismissal,
    },
    #[serde(rename_all = "camelCase")]
    ReconcileFaceCache {
        data: FaceCachePurgeResult,
    },
    // Classroom — Storage Accounting, Archive Export, Prune & Face Cache Clearing (3)
    #[serde(rename_all = "camelCase")]
    ExportSemesterArchive {
        data: ExportSemesterArchiveResult,
    },
    #[serde(rename_all = "camelCase")]
    PruneSemesterPhotos {
        data: PruneSemesterPhotosResult,
    },
    #[serde(rename_all = "camelCase")]
    ClearLocalFaceCache {
        data: ClearLocalFaceCacheResult,
    },
    #[serde(rename_all = "camelCase")]
    ExecuteLegacyImport {
        data: LegacyImportResult,
    },
}
