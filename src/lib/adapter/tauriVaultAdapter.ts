import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  CreateThemeInput,
  StartupVaultState,
  Theme,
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
  };
}
