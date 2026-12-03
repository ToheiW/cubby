import type { ListAssetsInput } from '$lib/bindings';

// Domain DTOs & wire input types generated from Rust via `tauri-specta` v2.
export type {
  AddToInboxInput,
  Asset,
  AssetFilterKind,
  AssetGroup,
  AssetKind,
  AssetLibraryItem,
  AssetPickerInput,
  AssetPickerResult,
  BulkUpdateAssetMetadataInput,
  BundleExportResult,
  BundleSizeEstimate,
  CreateAssetGroupInput,
  CreateLessonFromAssetsInput,
  CreateLessonInput,
  CreateTextAssetInput,
  CreateThemeInput,
  FileInboxItemsInput,
  FileInboxItemsResult,
  ImportAssetsResult,
  ImportFileAssetsInput,
  InboxIntakeResult,
  InboxItem,
  LessonDetail,
  LessonSummary,
  ListAssetsInput,
  ListLessonsInput,
  MissingAssetWarning,
  NavSelection,
  PropItem,
  StartupVaultState,
  Tag,
  Theme,
  UpdateAssetGroupInput,
  UpdateAssetInput,
  UpdateLessonInput,
  UpdateThemeInput,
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

export interface DockFilesDroppedEvent {
  paths: string[];
  coldLaunch: boolean;
}

export interface WarmInboxToast {
  addedCount: number;
  skippedCount: number;
}

export type BundleSizeTier = 'green' | 'amber' | 'red';

export type InboxFilterKind = 'all' | 'pdf' | 'office' | 'image' | 'audio' | 'other';
