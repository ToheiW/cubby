import type { StartupVaultState, VaultInfo } from '$lib/types';

export interface PickFolderOptions {
  title?: string;
}

export interface VaultAdapter {
  getStartupVaultState(): Promise<StartupVaultState>;
  createVault(path: string): Promise<VaultInfo>;
  openVault(path: string): Promise<VaultInfo>;
  pickFolder(options?: PickFolderOptions): Promise<string | null>;
  convertFileSrc(filePath: string): string;
}
