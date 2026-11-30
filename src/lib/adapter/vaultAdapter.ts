import type {
  Asset,
  BundleExportResult,
  BundleSizeEstimate,
  CreateLessonInput,
  CreateTextAssetInput,
  CreateThemeInput,
  FileDropEvent,
  ImportAssetsResult,
  ImportFileAssetsInput,
  LessonDetail,
  LessonSummary,
  ListAssetsOptions,
  NavSelection,
  PropItem,
  StartupVaultState,
  Tag,
  Theme,
  UpdateAssetInput,
  UpdateLessonInput,
  UpdateThemeInput,
  VaultInfo,
} from '$lib/types';

export interface PickFolderOptions {
  title?: string;
}

export interface PickFilesOptions {
  title?: string;
}

export interface VaultAdapter {
  getStartupVaultState(): Promise<StartupVaultState>;
  createVault(path: string): Promise<VaultInfo>;
  openVault(path: string): Promise<VaultInfo>;
  pickFolder(options?: PickFolderOptions): Promise<string | null>;
  pickFiles(options?: PickFilesOptions): Promise<string[]>;
  onFileDrop(handler: (event: FileDropEvent) => void): Promise<() => void>;
  isCommandKeyPressed(): Promise<boolean>;
  convertFileSrc(filePath: string): string;
  resolveAssetUrl(relativePath: string): string;
  listThemes(): Promise<Theme[]>;
  createTheme(input: CreateThemeInput): Promise<Theme>;
  updateTheme(input: UpdateThemeInput): Promise<Theme>;
  reorderThemes(orderedIds: string[]): Promise<Theme[]>;
  deleteTheme(id: string): Promise<void>;
  listLessons(
    filter: NavSelection,
    tagId?: string | null,
    searchQuery?: string | null
  ): Promise<LessonSummary[]>;
  getLesson(id: string): Promise<LessonDetail>;
  createLesson(input: CreateLessonInput): Promise<LessonDetail>;
  createLessonFromAssets(assetIds: string[], themeIds?: string[] | null): Promise<LessonDetail>;
  updateLesson(input: UpdateLessonInput): Promise<LessonDetail>;
  setLessonThemes(lessonId: string, themeIds: string[]): Promise<LessonDetail>;
  setLessonCoverAsset(lessonId: string, assetId: string | null): Promise<LessonDetail>;
  deleteLesson(id: string): Promise<void>;
  listTags(): Promise<Tag[]>;
  attachTagToLesson(lessonId: string, name: string): Promise<LessonDetail>;
  detachTagFromLesson(lessonId: string, tagId: string): Promise<LessonDetail>;
  addProp(lessonId: string, label: string): Promise<PropItem>;
  updateProp(id: string, label: string): Promise<PropItem>;
  reorderProps(lessonId: string, orderedIds: string[]): Promise<PropItem[]>;
  deleteProp(id: string): Promise<void>;
  listAssets(options: ListAssetsOptions): Promise<Asset[]>;
  listScopedAssetTags(filter: NavSelection): Promise<Tag[]>;
  createTextAsset(input: CreateTextAssetInput): Promise<Asset>;
  updateAsset(input: UpdateAssetInput): Promise<Asset>;
  setAssetThemes(assetId: string, themeIds: string[]): Promise<Asset>;
  attachTagToAsset(assetId: string, name: string): Promise<Asset>;
  detachTagFromAsset(assetId: string, tagId: string): Promise<Asset>;
  listAssetLessons(assetId: string): Promise<LessonSummary[]>;
  importAssets(lessonId: string, sourcePaths: string[]): Promise<ImportAssetsResult>;
  importFileAssets(input: ImportFileAssetsInput): Promise<ImportAssetsResult>;
  linkAssetsToLesson(lessonId: string, assetIds: string[]): Promise<LessonDetail>;
  bulkAddAssetTags(assetIds: string[], tagNames: string[]): Promise<Asset[]>;
  bulkAddAssetThemes(assetIds: string[], themeIds: string[]): Promise<Asset[]>;
  unlinkAssetFromLesson(lessonId: string, assetId: string): Promise<LessonDetail>;
  trashOriginalFiles(paths: string[]): Promise<number>;
  deleteAsset(assetId: string): Promise<void>;
  openAssetInDefaultApp(assetId: string): Promise<void>;
  revealAssetInFinder(assetId: string): Promise<void>;
  estimateBundleSize(lessonIds: string[]): Promise<BundleSizeEstimate>;
  exportBundleZip(lessonIds: string[]): Promise<BundleExportResult>;
}
