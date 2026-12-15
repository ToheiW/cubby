import type { DockFilesDroppedPayload, ListAssetsInput } from '$lib/bindings';

// Domain DTOs & wire input types generated from Rust via `tauri-specta` v2.
export type {
  ActivityCategory,
  ActivityCoverageSummary,
  ActivityRosterEntry,
  AddTimetableSlotItemInput,
  AddTimetableUnscheduledItemInput,
  AddToInboxInput,
  AmbiguousMention,
  AmbiguousStudentCandidate,
  Asset,
  AssetFilterKind,
  AssetGroup,
  AssetKind,
  AssetLibraryItem,
  AssetPickerInput,
  AssetPickerResult,
  AutocompleteTrigger,
  AutocompleteTriggerKind,
  BatchItemInput,
  BatchItemOutcome,
  BatchItemStatus,
  BatchPlan,
  BatchSubmitReport,
  BulkUpdateAssetMetadataInput,
  BundleExportResult,
  BundleSizeEstimate,
  CalendarEvent,
  CalendarRangeFilter,
  CalendarTodo,
  Class,
  ClassReportCycles,
  ClassroomPhoto,
  ClassroomWorkspace,
  ClassroomWorkspaceInput,
  CollationGroup,
  CollationGroupType,
  ColorMode,
  CommandPaletteAssetGroupHit,
  CommandPaletteAssetHit,
  CommandPaletteCalendarEventHit,
  CommandPaletteInboxHit,
  CommandPaletteLessonHit,
  CommandPaletteObservationHit,
  CommandPaletteSearchInput,
  CommandPaletteSearchResult,
  CommandPaletteStudentHit,
  CommandPaletteTagHit,
  CommandPaletteThemeHit,
  CommandPaletteTimetableWeekHit,
  CommandPaletteTodoHit,
  CopyPhotosIntoFolderInput,
  CopyPhotosIntoFolderResult,
  CoverageRadarWindow,
  CreateAssetGroupInput,
  CreateCalendarEventInput,
  CreateCalendarTodoInput,
  CreateClassInput,
  CreateClassWithStudentsInput,
  CreateClassWithStudentsResult,
  CreateCollationGroupInput,
  CreateLearningDomainInput,
  CreateLessonFromAssetsInput,
  CreateLessonInput,
  CreateMonthlyReportInput,
  CreateObservationInput,
  CreatePhotoActivityInput,
  CreatePrintProfileInput,
  CreateReportSectionInput,
  CreateSemesterInput,
  CreateStudentInput,
  CreateTextAssetInput,
  CreateThemeInput,
  CreateUnsortedNoteInput,
  CupsQueueState,
  DeleteCalendarEventInput,
  DeleteClassroomPhotoResult,
  DeletePhotoActivityResult,
  DeselectPhotoForReportResult,
  DockFilesDroppedPayload,
  DriverDialect,
  DuplexMode,
  ExportSemesterPhotoReportsInput,
  ExportSemesterPhotoReportsResult,
  FileInboxItemsInput,
  FileInboxItemsResult,
  HideTimetableWeekRowInput,
  ImportAssetsResult,
  ImportClassroomPhotosResult,
  ImportFileAssetsInput,
  InboxIntakeResult,
  InboxItem,
  InitialStudentDraft,
  InputTrayStatus,
  LearningDomain,
  LessonDetail,
  LessonSummary,
  ListAssetsInput,
  ListCalendarTodosFilter,
  ListLessonsInput,
  ListObservationsFilter,
  LocalSyncStatus,
  MacOsPresetInfo,
  MarkWeekAssetsPrintedInput,
  MarkerSupplyStatus,
  MissingAssetWarning,
  MonthlyReport,
  MonthlyReportDetail,
  MonthlyReportStatus,
  MoveClassroomPhotoResult,
  MoveTimetableItemInput,
  NavSelection,
  NormalizedFaceBox,
  Observation,
  OpenClassCoverageRadar,
  OpenCoverageRadarInput,
  OpenStudentCoverageEntry,
  PairedDeviceInfo,
  PaperSize,
  PaperSource,
  PhotoActivitiesOverview,
  PhotoActivitiesOverviewInput,
  PhotoActivity,
  PhotoActivityDetail,
  PhotoActivitySummary,
  PhotoReportActivityGroup,
  PhotoReportExportScope,
  PhotoReportNotice,
  PhotoReportSelection,
  PhotoReportStatus,
  PhotoTag,
  PhotoTagSource,
  PrepChecklistAssetItem,
  PrepChecklistDaySummary,
  PrepChecklistPlacedItemSummary,
  PrepChecklistPlacementRef,
  PrepPrintState,
  PrepStepState,
  PreparePrintBatchInput,
  PreparedBatchItem,
  PresetAuthInspection,
  PresetAuthStatus,
  PrintBatchSlotContext,
  PrintProfile,
  PrintSettings,
  PrintSettingsPatch,
  PrinterConfig,
  PrinterPreflightDiagnostics,
  PrinterState,
  PrinterStatus,
  PropItem,
  QrPairingPayload,
  QuickCaptureAmbiguousItem,
  QuickCaptureAnalysis,
  QuickCaptureAnalyzeInput,
  QuickCaptureAutocompleteSuggestion,
  QuickCaptureDisambiguationOption,
  QuickCaptureParseResult,
  QuickCaptureUnknownDomainItem,
  QuickCaptureUnmatchedMentionItem,
  QuotePreviousUsage,
  ReorderCalendarTodosInput,
  ReorderTimetableWeekRowsInput,
  ReportCycleEntry,
  ReportCycleSummary,
  ReportObservationItem,
  ReportSection,
  ReportSectionCollation,
  ResolvePrintBatchInput,
  ResolvedPrintBatchItem,
  ResolvedVaultPrintBatch,
  RestoreTimetableWeekRowInput,
  SaveScheduleTemplateInput,
  ScalingMode,
  ScheduleTemplate,
  ScheduleTemplateRow,
  ScheduleTemplateRowInput,
  ScheduleTemplateSlot,
  ScheduleTemplateSlotInput,
  SelectPhotoForReportInput,
  SelectPhotoForReportOutcome,
  Semester,
  SemesterPhotoReportCategoryCounts,
  SemesterPhotoReportStudentEntry,
  SemesterPhotoReportsOverview,
  SemesterPhotoReportsOverviewInput,
  SetCalendarTodoCompletedInput,
  SetTimetableDayOffInput,
  SetTimetableWeekNoteInput,
  SetWeekAssetPrepStepInput,
  SetWeekAssetPrepStepsBatchInput,
  SkippedBatchItem,
  SkippedClassroomPhotoImport,
  SkippedItemKind,
  SkippedPrintBatchItem,
  SkippedVaultAssetReason,
  StartReportCycleInput,
  StartReportCycleResult,
  StartupVaultState,
  Student,
  StudentInspectorDetail,
  StudentPeekDetail,
  StudentPeekInput,
  StudentPeekQuote,
  StudentPhotoReportExportSummary,
  StudentPhotoReportPickerDetail,
  StudentReportPickerActivity,
  StudentReportPickerPhoto,
  StudentReportWindowOverride,
  StudentSemesterPhotoReport,
  StudentSuggestedReportStart,
  StudentWindowCount,
  SubmitPrintBatchInput,
  SyncTagCountsResult,
  Tag,
  Theme,
  TimetableItemKind,
  TimetableItemTarget,
  TimetableLibraryInput,
  TimetableLibraryResult,
  TimetablePlacedItem,
  TimetablePlacementDestination,
  TimetableSlot,
  TimetableSnapshot,
  TimetableWeek,
  TimetableWeekDay,
  TimetableWeekPrepChecklist,
  TimetableWeekRow,
  ToggleTimetableExtraDayInput,
  ToggleWeekAssetPrepStepInput,
  TriageObservationDraft,
  UnsortedNote,
  UnsortedNoteSource,
  UpdateAssetGroupInput,
  UpdateAssetInput,
  UpdateAssetPrepConfigInput,
  UpdateAssetPrintSettingsInput,
  UpdateCalendarEventInput,
  UpdateCalendarTodoInput,
  UpdateClassInput,
  UpdateCollationGroupInput,
  UpdateLearningDomainInput,
  UpdateLessonInput,
  UpdateMonthlyReportInput,
  UpdateObservationInput,
  UpdatePhotoActivityInput,
  UpdatePrintProfileInput,
  UpdateReportSectionInput,
  UpdateSemesterInput,
  UpdateStudentInput,
  UpdateThemeInput,
  UpdateTimetableSlotInput,
  UpdateWeekAssetPrepStepsInput,
  UpsertPhotoTagInput,
  UpsertTimetableWeekRowInput,
  UsedReportActivitySummary,
  VaultInfo,
  VaultSnapshot,
  VaultSnapshotInput,
  WeekAssetPrepStepUpdate,
} from '$lib/bindings';

/** Alias retained for UI components referencing `ListAssetsOptions`. */
export type ListAssetsOptions = ListAssetsInput;

// UI-only frontend types (not part of the Rust wire contract).

export type ViewMode = 'grid' | 'list';

export type VaultTab = 'lessons' | 'assets';

export interface AssetLibraryItemIds {
  assetIds: string[];
  assetGroupIds: string[];
}

export interface PendingTrashOriginals {
  lessonId: string | null;
  importedCount: number;
  originalPaths: string[];
}

export interface ImportMoveNotice {
  importedCount: number;
  trashedCount: number;
}

export type FileDropEvent =
  | { type: 'enter'; paths: string[] }
  | { type: 'over'; paths: string[] }
  | { type: 'drop'; paths: string[] }
  | { type: 'leave' };

export type DockFilesDroppedEvent = DockFilesDroppedPayload;

export interface WarmInboxToast {
  addedCount: number;
  skippedCount: number;
}

export type BundleSizeTier = 'green' | 'amber' | 'red';

export type InboxFilterKind = 'all' | 'pdf' | 'office' | 'image' | 'audio' | 'other';

export type CalendarViewMode = 'month' | 'upcoming';

export type CalendarSelectedItem =
  | { kind: 'event'; id: string }
  | { kind: 'todo'; id: string };

export type ClassroomTab = 'dailyLog' | 'photoActivities' | 'students' | 'reports';

export type ClassroomReportsSubTab = 'monthlyNarrative' | 'semesterPhoto';

export type SemesterPhotoReportStatusFilter =
  | 'all'
  | 'notReady'
  | 'ready'
  | 'notDone'
  | 'readyNotDone'
  | 'withOnePhoto'
  | 'done';

export type ManageClassTab = 'classSettings' | 'semesters' | 'reportSections' | 'learningDomains';

export type CoverageRadarFilter = 'all' | 'needs_notes' | 'no_quote';
