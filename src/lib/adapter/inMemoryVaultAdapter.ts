import type { StartupVaultState, VaultInfo } from '$lib/types';
import type { PickFolderOptions, VaultAdapter } from './vaultAdapter';

export interface InMemoryVaultAdapterOptions {
  existingVaults?: VaultInfo[];
  lastVaultPath?: string | null;
  folderResponses?: Array<string | null>;
}

function basename(filePath: string): string {
  const trimmed = filePath.replace(/\/+$/, '');
  const parts = trimmed.split('/');
  return parts[parts.length - 1] || 'Vault';
}

export class InMemoryVaultAdapter implements VaultAdapter {
  private vaults = new Map<string, VaultInfo>();
  private lastVaultPath: string | null;
  private folderQueue: Array<string | null>;

  constructor(options: InMemoryVaultAdapterOptions = {}) {
    for (const vault of options.existingVaults ?? []) {
      this.vaults.set(vault.path, { ...vault });
    }
    this.lastVaultPath = options.lastVaultPath ?? null;
    this.folderQueue = [...(options.folderResponses ?? [])];
  }

  queueFolderResponse(path: string | null): void {
    this.folderQueue.push(path);
  }

  getLastVaultPath(): string | null {
    return this.lastVaultPath;
  }

  async getStartupVaultState(): Promise<StartupVaultState> {
    if (!this.lastVaultPath) {
      return { status: 'none' };
    }
    const existing = this.vaults.get(this.lastVaultPath);
    if (!existing) {
      return { status: 'missing', missingPath: this.lastVaultPath };
    }
    return { status: 'opened', vault: { ...existing } };
  }

  async createVault(path: string): Promise<VaultInfo> {
    if (this.vaults.has(path)) {
      throw new Error(`A Vault already exists at "${path}". Use "Open Existing Vault" instead.`);
    }
    const vault: VaultInfo = {
      path,
      name: basename(path),
      themeCount: 0,
      lessonCount: 0,
      assetCount: 0,
    };
    this.vaults.set(path, vault);
    this.lastVaultPath = path;
    return { ...vault };
  }

  async openVault(path: string): Promise<VaultInfo> {
    const existing = this.vaults.get(path);
    if (!existing) {
      throw new Error(`No Vault found at "${path}".`);
    }
    this.lastVaultPath = path;
    return { ...existing };
  }

  async pickFolder(_options?: PickFolderOptions): Promise<string | null> {
    if (this.folderQueue.length === 0) {
      return null;
    }
    return this.folderQueue.shift() ?? null;
  }

  convertFileSrc(filePath: string): string {
    return `asset://localhost/${encodeURIComponent(filePath)}`;
  }
}
