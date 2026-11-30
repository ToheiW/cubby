import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import type { StartupVaultState, VaultInfo } from '$lib/types';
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

function mapVaultInfo(raw: RawVaultInfo): VaultInfo {
  return {
    path: raw.path,
    name: raw.name,
    themeCount: raw.theme_count,
    lessonCount: raw.lesson_count,
    assetCount: raw.asset_count,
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
  };
}
