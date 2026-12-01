import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  Asset,
  AssetKind,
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
  MissingAssetWarning,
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
import type { PickFilesOptions, PickFolderOptions, VaultAdapter } from './vaultAdapter';

interface RawVaultInfo {
  path: string;
  name: string;
  theme_count: number;
  lesson_count: number;
  asset_count: number;
}

type RawStartupVaultState =
  | { status: 'opened'; vault: RawVaultInfo }
  | { status: 'none' }
  | { status: 'missing'; missing_path: string }
  | { status: 'error'; path: string; message: string };

interface RawTheme {
  id: string;
  name: string;
  icon: string;
  color: string;
  sort_order: number;
  lesson_count: number;
  asset_count: number;
  created_at: string;
  updated_at: string;
}

interface RawTag {
  id: string;
  name: string;
  created_at: string;
}

interface RawPropItem {
  id: string;
  lesson_id: string;
  label: string;
  sort_order: number;
  created_at: string;
}

interface RawAsset {
  id: string;
  title: string;
  notes_markdown: string;
  filename: string | null;
  relative_path: string | null;
  mime_type: string;
  kind: AssetKind;
  size_bytes: number;
  is_missing?: boolean;
  theme_ids: string[];
  tags: RawTag[];
  lesson_ids: string[];
  created_at: string;
  updated_at: string;
}

interface RawImportAssetsResult {
  assets: RawAsset[];
  verified_original_paths: string[];
  trashed_original_count?: number;
}

interface RawLessonSummary {
  id: string;
  title: string;
  aims_markdown: string;
  cover_asset_id: string | null;
  cover_asset: RawAsset | null;
  theme_ids: string[];
  tags: RawTag[];
  created_at: string;
  updated_at: string;
}

interface RawLessonDetail extends RawLessonSummary {
  props: RawPropItem[];
  assets: RawAsset[];
}

interface RawMissingAssetWarning {
  lesson_id: string;
  lesson_title: string;
  asset_id: string;
  filename: string;
}

interface RawBundleSizeEstimate {
  total_bytes: number;
  asset_count: number;
  missing_assets: RawMissingAssetWarning[];
}

interface RawBundleExportResult {
  zip_path: string;
  zip_filename: string;
  total_bytes: number;
  lesson_count: number;
  asset_count: number;
  missing_assets: RawMissingAssetWarning[];
}

function mapVaultInfo(raw: RawVaultInfo): VaultInfo {
  return {
    path: raw.path,
    name: raw.name,
    themeCount: raw.theme_count,
    lessonCount: raw.lesson_count,
    assetCount: raw.asset_count,
  };
}

function mapTheme(raw: RawTheme): Theme {
  return {
    id: raw.id,
    name: raw.name,
    icon: raw.icon,
    color: raw.color,
    sortOrder: raw.sort_order,
    lessonCount: raw.lesson_count,
    assetCount: raw.asset_count,
    createdAt: raw.created_at,
    updatedAt: raw.updated_at,
  };
}

function mapTag(raw: RawTag): Tag {
  return {
    id: raw.id,
    name: raw.name,
    createdAt: raw.created_at,
  };
}

function mapPropItem(raw: RawPropItem): PropItem {
  return {
    id: raw.id,
    lessonId: raw.lesson_id,
    label: raw.label,
    sortOrder: raw.sort_order,
    createdAt: raw.created_at,
  };
}

function mapAsset(raw: RawAsset): Asset {
  return {
    id: raw.id,
    title: raw.title,
    notesMarkdown: raw.notes_markdown,
    filename: raw.filename,
    relativePath: raw.relative_path,
    mimeType: raw.mime_type,
    kind: raw.kind,
    sizeBytes: raw.size_bytes,
    isMissing: raw.is_missing ?? false,
    themeIds: raw.theme_ids,
    tags: raw.tags.map(mapTag),
    lessonIds: raw.lesson_ids,
    createdAt: raw.created_at,
    updatedAt: raw.updated_at,
  };
}

function mapLessonSummary(raw: RawLessonSummary): LessonSummary {
  return {
    id: raw.id,
    title: raw.title,
    aimsMarkdown: raw.aims_markdown,
    coverAssetId: raw.cover_asset_id,
    coverAsset: raw.cover_asset ? mapAsset(raw.cover_asset) : null,
    themeIds: raw.theme_ids,
    tags: raw.tags.map(mapTag),
    createdAt: raw.created_at,
    updatedAt: raw.updated_at,
  };
}

function mapLessonDetail(raw: RawLessonDetail): LessonDetail {
  return {
    ...mapLessonSummary(raw),
    props: raw.props.map(mapPropItem),
    assets: raw.assets.map(mapAsset),
  };
}

function mapMissingAssetWarning(raw: RawMissingAssetWarning): MissingAssetWarning {
  return {
    lessonId: raw.lesson_id,
    lessonTitle: raw.lesson_title,
    assetId: raw.asset_id,
    filename: raw.filename,
  };
}

function mapLessonFilter(filter: NavSelection) {
  if (filter.kind === 'theme') {
    return { kind: 'theme', theme_id: filter.themeId };
  }
  return { kind: filter.kind };
}

function joinVaultPath(vaultRoot: string, relativePath: string): string {
  const cleanRoot = vaultRoot.replace(/\/+$/, '');
  const cleanRelative = relativePath.replace(/^\/+/, '');
  return `${cleanRoot}/${cleanRelative}`;
}

export function createTauriVaultAdapter(): VaultAdapter {
  let activeVaultRoot: string | null = null;

  return {
    async getStartupVaultState(): Promise<StartupVaultState> {
      const raw = await invoke<RawStartupVaultState>('get_startup_vault_state');
      if (raw.status === 'opened') {
        const vault = mapVaultInfo(raw.vault);
        activeVaultRoot = vault.path;
        return { status: 'opened', vault };
      }
      activeVaultRoot = null;
      if (raw.status === 'missing') {
        return { status: 'missing', missingPath: raw.missing_path };
      }
      if (raw.status === 'error') {
        return { status: 'error', path: raw.path, message: raw.message };
      }
      return { status: 'none' };
    },

    async createVault(path: string): Promise<VaultInfo> {
      const raw = await invoke<RawVaultInfo>('create_vault', { path });
      const vault = mapVaultInfo(raw);
      activeVaultRoot = vault.path;
      return vault;
    },

    async openVault(path: string): Promise<VaultInfo> {
      const raw = await invoke<RawVaultInfo>('open_vault', { path });
      const vault = mapVaultInfo(raw);
      activeVaultRoot = vault.path;
      return vault;
    },

    async pickFolder(options?: PickFolderOptions): Promise<string | null> {
      const selected = await open({
        directory: true,
        multiple: false,
        title: options?.title,
      });
      if (typeof selected === 'string') {
        return selected;
      }
      return null;
    },

    async pickFiles(options?: PickFilesOptions): Promise<string[]> {
      const selected = await open({
        directory: false,
        multiple: true,
        title: options?.title,
      });
      if (Array.isArray(selected)) {
        return selected.filter((item): item is string => typeof item === 'string');
      }
      if (typeof selected === 'string') {
        return [selected];
      }
      return [];
    },

    async onFileDrop(handler: (event: FileDropEvent) => void): Promise<() => void> {
      const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === 'enter') {
          handler({ type: 'enter', paths: payload.paths });
        } else if (payload.type === 'over') {
          handler({ type: 'over', paths: [] });
        } else if (payload.type === 'drop') {
          handler({ type: 'drop', paths: payload.paths });
        } else {
          handler({ type: 'leave' });
        }
      });
      return unlisten;
    },

    async isCommandKeyPressed(): Promise<boolean> {
      return invoke<boolean>('is_command_key_pressed');
    },

    convertFileSrc(filePath: string): string {
      return convertFileSrc(filePath);
    },

    resolveAssetUrl(relativePath: string): string {
      if (!activeVaultRoot) {
        return '';
      }
      return convertFileSrc(joinVaultPath(activeVaultRoot, relativePath));
    },

    async listThemes(): Promise<Theme[]> {
      const raw = await invoke<RawTheme[]>('list_themes');
      return raw.map(mapTheme);
    },

    async createTheme(input: CreateThemeInput): Promise<Theme> {
      const raw = await invoke<RawTheme>('create_theme', {
        name: input.name,
        icon: input.icon,
        color: input.color,
      });
      return mapTheme(raw);
    },

    async updateTheme(input: UpdateThemeInput): Promise<Theme> {
      const raw = await invoke<RawTheme>('update_theme', {
        id: input.id,
        name: input.name,
        icon: input.icon,
        color: input.color,
      });
      return mapTheme(raw);
    },

    async reorderThemes(orderedIds: string[]): Promise<Theme[]> {
      const raw = await invoke<RawTheme[]>('reorder_themes', {
        orderedIds,
      });
      return raw.map(mapTheme);
    },

    async deleteTheme(id: string): Promise<void> {
      await invoke<void>('delete_theme', { id });
    },

    async listLessons(
      filter: NavSelection,
      tagId?: string | null,
      searchQuery?: string | null
    ): Promise<LessonSummary[]> {
      const trimmedSearch = searchQuery?.trim() ?? '';
      const raw = await invoke<RawLessonSummary[]>('list_lessons', {
        filter: mapLessonFilter(filter),
        tagId: tagId ?? null,
        searchQuery: trimmedSearch.length > 0 ? trimmedSearch : null,
      });
      return raw.map(mapLessonSummary);
    },

    async getLesson(id: string): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('get_lesson', { id });
      return mapLessonDetail(raw);
    },

    async createLesson(input: CreateLessonInput): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('create_lesson', {
        title: input.title,
        themeIds: input.themeIds,
      });
      return mapLessonDetail(raw);
    },

    async createLessonFromAssets(
      assetIds: string[],
      themeIds?: string[] | null
    ): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('create_lesson_from_assets', {
        assetIds,
        themeIds: themeIds ?? null,
      });
      return mapLessonDetail(raw);
    },

    async updateLesson(input: UpdateLessonInput): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('update_lesson', {
        id: input.id,
        title: input.title ?? null,
        aimsMarkdown: input.aimsMarkdown ?? null,
      });
      return mapLessonDetail(raw);
    },

    async setLessonThemes(lessonId: string, themeIds: string[]): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('set_lesson_themes', {
        lessonId,
        themeIds,
      });
      return mapLessonDetail(raw);
    },

    async setLessonCoverAsset(lessonId: string, assetId: string | null): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('set_lesson_cover_asset', {
        lessonId,
        assetId,
      });
      return mapLessonDetail(raw);
    },

    async deleteLesson(id: string): Promise<void> {
      await invoke<void>('delete_lesson', { id });
    },

    async listTags(): Promise<Tag[]> {
      const raw = await invoke<RawTag[]>('list_tags');
      return raw.map(mapTag);
    },

    async attachTagToLesson(lessonId: string, name: string): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('attach_tag_to_lesson', {
        lessonId,
        name,
      });
      return mapLessonDetail(raw);
    },

    async detachTagFromLesson(lessonId: string, tagId: string): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('detach_tag_from_lesson', {
        lessonId,
        tagId,
      });
      return mapLessonDetail(raw);
    },

    async addProp(lessonId: string, label: string): Promise<PropItem> {
      const raw = await invoke<RawPropItem>('add_prop', { lessonId, label });
      return mapPropItem(raw);
    },

    async updateProp(id: string, label: string): Promise<PropItem> {
      const raw = await invoke<RawPropItem>('update_prop', { id, label });
      return mapPropItem(raw);
    },

    async reorderProps(lessonId: string, orderedIds: string[]): Promise<PropItem[]> {
      const raw = await invoke<RawPropItem[]>('reorder_props', { lessonId, orderedIds });
      return raw.map(mapPropItem);
    },

    async deleteProp(id: string): Promise<void> {
      await invoke<void>('delete_prop', { id });
    },

    async listAssets(options: ListAssetsOptions): Promise<Asset[]> {
      const trimmedSearch = options.searchQuery?.trim() ?? '';
      const raw = await invoke<RawAsset[]>('list_assets', {
        filter: mapLessonFilter(options.filter ?? { kind: 'all' }),
        tagIds: options.tagIds ?? [],
        kind: options.kind ?? null,
        unusedOnly: options.unusedOnly ?? false,
        searchQuery: trimmedSearch.length > 0 ? trimmedSearch : null,
      });
      return raw.map(mapAsset);
    },

    async listScopedAssetTags(filter: NavSelection): Promise<Tag[]> {
      const raw = await invoke<RawTag[]>('list_scoped_asset_tags', {
        filter: mapLessonFilter(filter),
      });
      return raw.map(mapTag);
    },

    async createTextAsset(input: CreateTextAssetInput): Promise<Asset> {
      const raw = await invoke<RawAsset>('create_text_asset', {
        title: input.title,
        notesMarkdown: input.notesMarkdown,
        themeIds: input.themeIds ?? null,
        tagNames: input.tagNames,
        lessonId: input.lessonId ?? null,
      });
      return mapAsset(raw);
    },

    async updateAsset(input: UpdateAssetInput): Promise<Asset> {
      const raw = await invoke<RawAsset>('update_asset', {
        id: input.id,
        title: input.title ?? null,
        notesMarkdown: input.notesMarkdown ?? null,
      });
      return mapAsset(raw);
    },

    async setAssetThemes(assetId: string, themeIds: string[]): Promise<Asset> {
      const raw = await invoke<RawAsset>('set_asset_themes', {
        assetId,
        themeIds,
      });
      return mapAsset(raw);
    },

    async attachTagToAsset(assetId: string, name: string): Promise<Asset> {
      const raw = await invoke<RawAsset>('attach_tag_to_asset', {
        assetId,
        name,
      });
      return mapAsset(raw);
    },

    async detachTagFromAsset(assetId: string, tagId: string): Promise<Asset> {
      const raw = await invoke<RawAsset>('detach_tag_from_asset', {
        assetId,
        tagId,
      });
      return mapAsset(raw);
    },

    async listAssetLessons(assetId: string): Promise<LessonSummary[]> {
      const raw = await invoke<RawLessonSummary[]>('list_asset_lessons', { assetId });
      return raw.map(mapLessonSummary);
    },

    async importAssets(lessonId: string, sourcePaths: string[]): Promise<ImportAssetsResult> {
      return this.importFileAssets({
        lessonId,
        sourcePaths,
        moveOriginals: false,
      });
    },

    async importFileAssets(input: ImportFileAssetsInput): Promise<ImportAssetsResult> {
      const raw = await invoke<RawImportAssetsResult>('import_file_assets', {
        sourcePaths: input.sourcePaths,
        themeIds: input.themeIds ?? [],
        tagNames: input.tagNames ?? [],
        lessonId: input.lessonId ?? null,
        moveOriginals: input.moveOriginals ?? false,
      });
      return {
        assets: raw.assets.map(mapAsset),
        verifiedOriginalPaths: raw.verified_original_paths,
        trashedOriginalCount: raw.trashed_original_count ?? 0,
      };
    },

    async linkAssetsToLesson(lessonId: string, assetIds: string[]): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('link_assets_to_lesson', {
        lessonId,
        assetIds,
      });
      return mapLessonDetail(raw);
    },

    async bulkAddAssetTags(assetIds: string[], tagNames: string[]): Promise<Asset[]> {
      const raw = await invoke<RawAsset[]>('bulk_add_asset_tags', {
        assetIds,
        tagNames,
      });
      return raw.map(mapAsset);
    },

    async bulkAddAssetThemes(assetIds: string[], themeIds: string[]): Promise<Asset[]> {
      const raw = await invoke<RawAsset[]>('bulk_add_asset_themes', {
        assetIds,
        themeIds,
      });
      return raw.map(mapAsset);
    },

    async unlinkAssetFromLesson(lessonId: string, assetId: string): Promise<LessonDetail> {
      const raw = await invoke<RawLessonDetail>('unlink_asset_from_lesson', {
        lessonId,
        assetId,
      });
      return mapLessonDetail(raw);
    },

    async trashOriginalFiles(paths: string[]): Promise<number> {
      return invoke<number>('trash_original_files', { paths });
    },

    async deleteAsset(assetId: string): Promise<void> {
      await invoke<void>('delete_asset', { assetId });
    },

    async openAssetInDefaultApp(assetId: string): Promise<void> {
      await invoke<void>('open_asset_in_default_app', { assetId });
    },

    async revealAssetInFinder(assetId: string): Promise<void> {
      await invoke<void>('reveal_asset_in_finder', { assetId });
    },

    async estimateBundleSize(lessonIds: string[]): Promise<BundleSizeEstimate> {
      const raw = await invoke<RawBundleSizeEstimate>('estimate_bundle_size', { lessonIds });
      return {
        totalBytes: raw.total_bytes,
        assetCount: raw.asset_count,
        missingAssets: raw.missing_assets.map(mapMissingAssetWarning),
      };
    },

    async exportBundleZip(lessonIds: string[]): Promise<BundleExportResult> {
      const raw = await invoke<RawBundleExportResult>('export_bundle_zip', { lessonIds });
      return {
        zipPath: raw.zip_path,
        zipFilename: raw.zip_filename,
        totalBytes: raw.total_bytes,
        lessonCount: raw.lesson_count,
        assetCount: raw.asset_count,
        missingAssets: raw.missing_assets.map(mapMissingAssetWarning),
      };
    },
  };
}
