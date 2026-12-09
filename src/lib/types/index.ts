import type { DockFilesDroppedPayload, ListAssetsInput } from '$lib/bindings';

// Domain DTOs & wire input types generated from Rust via `tauri-specta` v2.
export type {
  AddTimetableSlotItemInput,
  AddTimetableUnscheduledItemInput,
  AddToInboxInput,
  Asset,
  AssetFilterKind,
  AssetGroup,
  AssetKind,
  AssetLibraryItem,
  AssetPickerInput,
  AssetPickerResult,
  BatchItemInput,
  BatchItemOutcome,
  BatchItemStatus,
  BatchPlan,
  BatchSubmitReport,
  BulkUpdateAssetMetadataInput,
  BundleExportResult,
  BundleSizeEstimate,
  ColorMode,
  CreateAssetGroupInput,
  CreateLessonFromAssetsInput,
  CreateLessonInput,
  CreatePrintProfileInput,
  CreateTextAssetInput,
  CreateThemeInput,
  CupsQueueState,
  DockFilesDroppedPayload,
  DriverDialect,
  DuplexMode,
  FileInboxItemsInput,
  FileInboxItemsResult,
  HideTimetableWeekRowInput,
  ImportAssetsResult,
  ImportFileAssetsInput,
  InboxIntakeResult,
  InboxItem,
  InputTrayStatus,
  LessonDetail,
  LessonSummary,
  ListAssetsInput,
  ListLessonsInput,
  MacOsPresetInfo,
  MarkerSupplyStatus,
  MissingAssetWarning,
  MoveTimetableItemInput,
  NavSelection,
  PaperSize,
  PaperSource,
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
  ReorderTimetableWeekRowsInput,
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
  SetTimetableDayOffInput,
  SetTimetableWeekNoteInput,
  SkippedBatchItem,
  SkippedItemKind,
  SkippedPrintBatchItem,
  SkippedVaultAssetReason,
  StartupVaultState,
  SubmitPrintBatchInput,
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
  TimetableWeekRow,
  ToggleTimetableExtraDayInput,
  UpdateAssetGroupInput,
  UpdateAssetInput,
  UpdateAssetPrintSettingsInput,
  UpdateLessonInput,
  UpdatePrintProfileInput,
  UpdateThemeInput,
  UpdateTimetableSlotInput,
  UpsertTimetableWeekRowInput,
  VaultInfo,
  VaultSnapshot,
  VaultSnapshotInput,
} from '$lib/bindings';

/** Alias retained for UI components referencing `ListAssetsOptions`. */
export type ListAssetsOptions = ListAssetsInput;

// UI-only frontend types (not part of the Rust wire contract).

export type ViewMode = 'grid' | 'list';

export type VaultTab = 'lessons' | 'assets';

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
