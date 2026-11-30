import type {
  CreateThemeInput,
  StartupVaultState,
  Theme,
  UpdateThemeInput,
  VaultInfo,
} from '$lib/types';
import type { PickFolderOptions, VaultAdapter } from './vaultAdapter';

export interface InMemoryVaultAdapterOptions {
  existingVaults?: VaultInfo[];
  lastVaultPath?: string | null;
  folderResponses?: Array<string | null>;
  themesByVault?: Record<string, Theme[]>;
}

function basename(filePath: string): string {
  const trimmed = filePath.replace(/\/+$/, '');
  const parts = trimmed.split('/');
  return parts[parts.length - 1] || 'Vault';
}

export class InMemoryVaultAdapter implements VaultAdapter {
  private vaults = new Map<string, VaultInfo>();
  private themesByVault = new Map<string, Theme[]>();
  private activeVaultPath: string | null = null;
  private lastVaultPath: string | null;
  private folderQueue: Array<string | null>;
  private nextId = 1;

  constructor(options: InMemoryVaultAdapterOptions = {}) {
    for (const vault of options.existingVaults ?? []) {
      this.vaults.set(vault.path, { ...vault });
      const initialThemes = (options.themesByVault?.[vault.path] ?? []).map((t) => ({ ...t }));
      this.themesByVault.set(vault.path, initialThemes);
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

  private requireActiveVaultPath(): string {
    if (!this.activeVaultPath) {
      throw new Error('No active Vault is currently open.');
    }
    return this.activeVaultPath;
  }

  private getVaultThemesRef(vaultPath: string): Theme[] {
    let list = this.themesByVault.get(vaultPath);
    if (!list) {
      list = [];
      this.themesByVault.set(vaultPath, list);
    }
    return list;
  }

  async getStartupVaultState(): Promise<StartupVaultState> {
    if (!this.lastVaultPath) {
      return { status: 'none' };
    }
    const existing = this.vaults.get(this.lastVaultPath);
    if (!existing) {
      return { status: 'missing', missingPath: this.lastVaultPath };
    }
    this.activeVaultPath = existing.path;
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
    this.themesByVault.set(path, []);
    this.lastVaultPath = path;
    this.activeVaultPath = path;
    return { ...vault };
  }

  async openVault(path: string): Promise<VaultInfo> {
    const existing = this.vaults.get(path);
    if (!existing) {
      throw new Error(`No Vault found at "${path}".`);
    }
    this.lastVaultPath = path;
    this.activeVaultPath = path;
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

  async listThemes(): Promise<Theme[]> {
    const vaultPath = this.requireActiveVaultPath();
    return [...this.getVaultThemesRef(vaultPath)]
      .sort((a, b) => a.sortOrder - b.sortOrder)
      .map((theme) => ({ ...theme }));
  }

  async createTheme(input: CreateThemeInput): Promise<Theme> {
    const vaultPath = this.requireActiveVaultPath();
    const name = input.name.trim();
    if (!name) {
      throw new Error('Theme name cannot be empty.');
    }

    const list = this.getVaultThemesRef(vaultPath);
    const maxOrder = list.reduce((max, item) => Math.max(max, item.sortOrder), -1);
    const now = new Date().toISOString();
    const theme: Theme = {
      id: `theme-${this.nextId++}`,
      name,
      icon: input.icon.trim() || 'folder',
      color: input.color.trim() || 'blue',
      sortOrder: maxOrder + 1,
      lessonCount: 0,
      createdAt: now,
      updatedAt: now,
    };
    list.push(theme);

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.themeCount = list.length;
    }

    return { ...theme };
  }

  async updateTheme(input: UpdateThemeInput): Promise<Theme> {
    const vaultPath = this.requireActiveVaultPath();
    const name = input.name.trim();
    if (!name) {
      throw new Error('Theme name cannot be empty.');
    }

    const list = this.getVaultThemesRef(vaultPath);
    const existing = list.find((t) => t.id === input.id);
    if (!existing) {
      throw new Error(`Theme not found: ${input.id}`);
    }

    existing.name = name;
    existing.icon = input.icon.trim() || 'folder';
    existing.color = input.color.trim() || 'blue';
    existing.updatedAt = new Date().toISOString();

    return { ...existing };
  }

  async reorderThemes(orderedIds: string[]): Promise<Theme[]> {
    const vaultPath = this.requireActiveVaultPath();
    const list = this.getVaultThemesRef(vaultPath);
    const byId = new Map(list.map((t) => [t.id, t]));
    const finalList: Theme[] = [];

    for (const id of orderedIds) {
      const found = byId.get(id);
      if (found && !finalList.includes(found)) {
        finalList.push(found);
      }
    }
    for (const item of list) {
      if (!finalList.includes(item)) {
        finalList.push(item);
      }
    }

    const now = new Date().toISOString();
    finalList.forEach((item, idx) => {
      item.sortOrder = idx;
      item.updatedAt = now;
    });
    this.themesByVault.set(vaultPath, finalList);

    return finalList.map((t) => ({ ...t }));
  }

  async deleteTheme(id: string): Promise<void> {
    const vaultPath = this.requireActiveVaultPath();
    const list = this.getVaultThemesRef(vaultPath);
    const idx = list.findIndex((t) => t.id === id);
    if (idx === -1) {
      throw new Error(`Theme not found: ${id}`);
    }
    list.splice(idx, 1);

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.themeCount = list.length;
    }
  }
}
