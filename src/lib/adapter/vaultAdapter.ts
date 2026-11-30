import type {
  CreateThemeInput,
  StartupVaultState,
  Theme,
  UpdateThemeInput,
  VaultInfo,
} from '$lib/types';

export interface PickFolderOptions {
  title?: string;
}

export interface VaultAdapter {
  getStartupVaultState(): Promise<StartupVaultState>;
  createVault(path: string): Promise<VaultInfo>;
  openVault(path: string): Promise<VaultInfo>;
  pickFolder(options?: PickFolderOptions): Promise<string | null>;
  convertFileSrc(filePath: string): string;
  listThemes(): Promise<Theme[]>;
  createTheme(input: CreateThemeInput): Promise<Theme>;
  updateTheme(input: UpdateThemeInput): Promise<Theme>;
  reorderThemes(orderedIds: string[]): Promise<Theme[]>;
  deleteTheme(id: string): Promise<void>;
}
