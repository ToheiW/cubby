import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  Asset,
  AssetKind,
  CreateLessonInput,
  CreateThemeInput,
  LessonDetail,
  LessonSummary,
  NavSelection,
  PropItem,
  StartupVaultState,
  Tag,
  Theme,
  UpdateLessonInput,
  UpdateThemeInput,
  VaultInfo,
} from '$lib/types';
import type { PickFolderOptions, VaultAdapter } from './vaultAdapter';

interface RawVaultInfo {
  path: string;
  name: string;
  theme_count: number;
  lesson_count: number;
  asset_count: number;
}

interface RawStartupVaultState {
  status: 'opened' | 'none' | 'missing';
  vault: RawVaultInfo | null;
  missing_path: string | null;
}

interface RawTheme {
  id: string;
  name: string;
  icon: string;
  color: string;
  sort_order: number;
  lesson_count: number;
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
  lesson_id: string;
  filename: string;
  relative_path: string;
  mime_type: string;
  kind: AssetKind;
  size_bytes: number;
  created_at: string;
}

interface RawLessonSummary {
  id: string;
  title: string;
  aims_markdown: string;
  cover_asset_id: string | null;
  theme_ids: string[];
  tags: RawTag[];
  created_at: string;
  updated_at: string;
}

interface RawLessonDetail extends RawLessonSummary {
  props: RawPropItem[];
  assets: RawAsset[];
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
    lessonId: raw.lesson_id,
    filename: raw.filename,
    relativePath: raw.relative_path,
    mimeType: raw.mime_type,
    kind: raw.kind,
    sizeBytes: raw.size_bytes,
    createdAt: raw.created_at,
  };
}

function mapLessonSummary(raw: RawLessonSummary): LessonSummary {
  return {
    id: raw.id,
    title: raw.title,
    aimsMarkdown: raw.aims_markdown,
    coverAssetId: raw.cover_asset_id,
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

function mapLessonFilter(filter: NavSelection) {
  if (filter.kind === 'theme') {
    return { kind: 'theme', theme_id: filter.themeId };
  }
  return { kind: filter.kind };
}

export function createTauriVaultAdapter(): VaultAdapter {
  return {
    async getStartupVaultState(): Promise<StartupVaultState> {
      const raw = await invoke<RawStartupVaultState>('get_startup_vault_state');
      if (raw.status === 'opened' && raw.vault) {
        return { status: 'opened', vault: mapVaultInfo(raw.vault) };
      }
      if (raw.status === 'missing' && raw.missing_path) {
        return { status: 'missing', missingPath: raw.missing_path };
      }
      return { status: 'none' };
    },

    async createVault(path: string): Promise<VaultInfo> {
      const raw = await invoke<RawVaultInfo>('create_vault', { path });
      return mapVaultInfo(raw);
    },

    async openVault(path: string): Promise<VaultInfo> {
      const raw = await invoke<RawVaultInfo>('open_vault', { path });
      return mapVaultInfo(raw);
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

    convertFileSrc(filePath: string): string {
      return convertFileSrc(filePath);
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

    async listLessons(filter: NavSelection, tagId?: string | null): Promise<LessonSummary[]> {
      const raw = await invoke<RawLessonSummary[]>('list_lessons', {
        filter: mapLessonFilter(filter),
        tagId: tagId ?? null,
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
  };
}
