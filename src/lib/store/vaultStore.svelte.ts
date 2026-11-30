import type { VaultAdapter } from '$lib/adapter/vaultAdapter';
import type {
  CreateThemeInput,
  NavSelection,
  Theme,
  UpdateThemeInput,
  VaultInfo,
} from '$lib/types';

export type VaultStatus = 'loading' | 'picker' | 'ready';

function formatError(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  if (typeof err === 'string') {
    return err;
  }
  return 'An unexpected error occurred.';
}

export class VaultStore {
  status = $state<VaultStatus>('loading');
  activeVault = $state<VaultInfo | null>(null);
  missingVaultPath = $state<string | null>(null);
  errorMessage = $state<string | null>(null);
  isBusy = $state(false);
  navSelection = $state<NavSelection>({ kind: 'all' });
  themes = $state<Theme[]>([]);

  activeTheme = $derived.by(() => {
    if (this.navSelection.kind !== 'theme') {
      return null;
    }
    const themeId = this.navSelection.themeId;
    return this.themes.find((theme) => theme.id === themeId) ?? null;
  });

  constructor(private readonly adapter: VaultAdapter) {}

  async initialize(): Promise<void> {
    this.status = 'loading';
    this.errorMessage = null;
    this.missingVaultPath = null;

    try {
      const startup = await this.adapter.getStartupVaultState();
      if (startup.status === 'opened') {
        this.activeVault = startup.vault;
        this.themes = await this.adapter.listThemes();
        this.status = 'ready';
      } else if (startup.status === 'missing') {
        this.activeVault = null;
        this.themes = [];
        this.missingVaultPath = startup.missingPath;
        this.status = 'picker';
      } else {
        this.activeVault = null;
        this.themes = [];
        this.status = 'picker';
      }
    } catch (err) {
      this.activeVault = null;
      this.themes = [];
      this.errorMessage = formatError(err);
      this.status = 'picker';
    }
  }

  async createNewVault(): Promise<boolean> {
    this.errorMessage = null;
    this.isBusy = true;

    try {
      const selectedPath = await this.adapter.pickFolder({
        title: 'Choose a folder for your new Vault',
      });
      if (!selectedPath) {
        return false;
      }

      const vault = await this.adapter.createVault(selectedPath);
      this.activeVault = vault;
      this.themes = await this.adapter.listThemes();
      this.missingVaultPath = null;
      this.navSelection = { kind: 'all' };
      this.status = 'ready';
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    } finally {
      this.isBusy = false;
    }
  }

  async openExistingVault(): Promise<boolean> {
    this.errorMessage = null;
    this.isBusy = true;

    try {
      const selectedPath = await this.adapter.pickFolder({
        title: 'Open an existing Vault folder',
      });
      if (!selectedPath) {
        return false;
      }

      const vault = await this.adapter.openVault(selectedPath);
      this.activeVault = vault;
      this.themes = await this.adapter.listThemes();
      this.missingVaultPath = null;
      this.navSelection = { kind: 'all' };
      this.status = 'ready';
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    } finally {
      this.isBusy = false;
    }
  }

  async refreshThemes(): Promise<void> {
    if (!this.activeVault) {
      this.themes = [];
      return;
    }
    try {
      this.themes = await this.adapter.listThemes();
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async createTheme(input: CreateThemeInput): Promise<Theme | null> {
    this.errorMessage = null;
    try {
      const created = await this.adapter.createTheme(input);
      this.themes = [...this.themes, created].sort((a, b) => a.sortOrder - b.sortOrder);
      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          themeCount: this.themes.length,
        };
      }
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async updateTheme(input: UpdateThemeInput): Promise<Theme | null> {
    this.errorMessage = null;
    try {
      const updated = await this.adapter.updateTheme(input);
      this.themes = this.themes.map((theme) => (theme.id === updated.id ? updated : theme));
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async reorderThemes(orderedIds: string[]): Promise<boolean> {
    this.errorMessage = null;
    const previous = this.themes;

    const byId = new Map(previous.map((theme) => [theme.id, theme]));
    const optimistic: Theme[] = [];
    for (const id of orderedIds) {
      const found = byId.get(id);
      if (found && !optimistic.includes(found)) {
        optimistic.push(found);
      }
    }
    for (const theme of previous) {
      if (!optimistic.includes(theme)) {
        optimistic.push(theme);
      }
    }
    this.themes = optimistic.map((theme, idx) => ({ ...theme, sortOrder: idx }));

    try {
      this.themes = await this.adapter.reorderThemes(orderedIds);
      return true;
    } catch (err) {
      this.themes = previous;
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async deleteTheme(id: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.adapter.deleteTheme(id);
      this.themes = this.themes.filter((theme) => theme.id !== id);
      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          themeCount: this.themes.length,
        };
      }
      if (this.navSelection.kind === 'theme' && this.navSelection.themeId === id) {
        this.navSelection = { kind: 'all' };
      }
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  selectNav(selection: NavSelection): void {
    this.navSelection = selection;
  }

  clearError(): void {
    this.errorMessage = null;
  }
}

export function createVaultStore(adapter: VaultAdapter): VaultStore {
  return new VaultStore(adapter);
}
