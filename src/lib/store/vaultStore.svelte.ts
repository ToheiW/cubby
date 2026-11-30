import type { VaultAdapter } from '$lib/adapter/vaultAdapter';
import type { NavSelection, VaultInfo } from '$lib/types';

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

  constructor(private readonly adapter: VaultAdapter) {}

  async initialize(): Promise<void> {
    this.status = 'loading';
    this.errorMessage = null;
    this.missingVaultPath = null;

    try {
      const startup = await this.adapter.getStartupVaultState();
      if (startup.status === 'opened') {
        this.activeVault = startup.vault;
        this.status = 'ready';
      } else if (startup.status === 'missing') {
        this.activeVault = null;
        this.missingVaultPath = startup.missingPath;
        this.status = 'picker';
      } else {
        this.activeVault = null;
        this.status = 'picker';
      }
    } catch (err) {
      this.activeVault = null;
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
