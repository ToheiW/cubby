export interface VaultInfo {
  path: string;
  name: string;
  themeCount: number;
  lessonCount: number;
  assetCount: number;
}

export type StartupVaultState =
  | { status: 'opened'; vault: VaultInfo }
  | { status: 'none' }
  | { status: 'missing'; missingPath: string }
  | { status: 'error'; path: string; message: string };

export type NavSelection =
  | { kind: 'all' }
  | { kind: 'unassigned' }
  | { kind: 'theme'; themeId: string };

export type ViewMode = 'grid' | 'list';

export type WorkspaceTab = 'lessons' | 'assets';

export interface Theme {
  id: string;
  name: string;
  icon: string;
  color: string;
  sortOrder: number;
  lessonCount?: number;
  assetCount?: number;
  createdAt: string;
  updatedAt: string;
}

export interface CreateThemeInput {
  name: string;
  icon: string;
  color: string;
}

export interface UpdateThemeInput {
  id: string;
  name: string;
  icon: string;
  color: string;
}

export interface Tag {
  id: string;
  name: string;
  createdAt: string;
}

export interface PropItem {
  id: string;
  lessonId: string;
  label: string;
  sortOrder: number;
  createdAt: string;
}

export type AssetKind = 'image' | 'pdf' | 'audio' | 'text' | 'other';

export interface Asset {
  id: string;
  title: string;
  notesMarkdown: string;
  filename: string | null;
  relativePath: string | null;
  mimeType: string;
  kind: AssetKind;
  sizeBytes: number;
  isMissing: boolean;
  themeIds: string[];
  tags: Tag[];
  lessonIds: string[];
  createdAt: string;
  updatedAt: string;
}

export interface ListAssetsOptions {
  filter: NavSelection;
  tagIds?: string[];
  kind?: AssetKind | null;
  unusedOnly?: boolean;
  searchQuery?: string | null;
}

export interface CreateTextAssetInput {
  title: string;
  notesMarkdown: string;
  themeIds: string[];
  tagNames: string[];
  lessonId?: string | null;
}

export interface UpdateAssetInput {
  id: string;
  title?: string;
  notesMarkdown?: string;
}

export interface ImportFileAssetsInput {
  sourcePaths: string[];
  themeIds?: string[];
  tagNames?: string[];
  lessonId?: string | null;
  moveOriginals?: boolean;
}

export interface ImportAssetsResult {
  assets: Asset[];
  verifiedOriginalPaths: string[];
  trashedOriginalCount: number;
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

export interface LessonSummary {
  id: string;
  title: string;
  aimsMarkdown: string;
  coverAssetId: string | null;
  coverAsset: Asset | null;
  themeIds: string[];
  tags: Tag[];
  createdAt: string;
  updatedAt: string;
}

export interface LessonDetail extends LessonSummary {
  props: PropItem[];
  assets: Asset[];
}

export interface CreateLessonInput {
  title: string;
  themeIds: string[];
}

export interface UpdateLessonInput {
  id: string;
  title?: string;
  aimsMarkdown?: string;
}

export interface MissingAssetWarning {
  lessonId: string;
  lessonTitle: string;
  assetId: string;
  filename: string;
}

export interface BundleSizeEstimate {
  totalBytes: number;
  assetCount: number;
  missingAssets: MissingAssetWarning[];
}

export interface BundleExportResult {
  zipPath: string;
  zipFilename: string;
  totalBytes: number;
  lessonCount: number;
  assetCount: number;
  missingAssets: MissingAssetWarning[];
}

export type BundleSizeTier = 'green' | 'amber' | 'red';
