import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type {
  ImportAssetsResult,
  ImportMoveNotice,
  PendingTrashOriginals,
} from '$lib/types';

export interface StandaloneImportDefaults {
  themeIds: string[];
  tagNames: string[];
}

export interface AssetImportDependencies {
  vault: VaultClient;
  shell: DesktopShellAdapter;
  getStandaloneImportDefaults: () => StandaloneImportDefaults;
  syncSnapshot: () => Promise<void>;
  setError: (message: string | null) => void;
}

export class AssetImport {
  isImporting = $state(false);
  pendingTrashOriginals = $state<PendingTrashOriginals | null>(null);
  moveNotice = $state<ImportMoveNotice | null>(null);
  isTrashingOriginals = $state(false);

  private generation = 0;

  constructor(private readonly deps: AssetImportDependencies) {}

  reset(): void {
    this.generation += 1;
    this.isImporting = false;
    this.pendingTrashOriginals = null;
    this.moveNotice = null;
    this.isTrashingOriginals = false;
  }

  async pickAndImport(options: {
    lessonId?: string | null;
    groupId?: string | null;
    moveOriginals?: boolean;
  } = {}): Promise<ImportAssetsResult | null> {
    this.deps.setError(null);
    const moveOriginals = Boolean(options.moveOriginals);
    try {
      const title = moveOriginals
        ? options.groupId
          ? 'Choose files to move into this Asset Group (originals → Trash)'
          : options.lessonId
            ? 'Choose files to move into this Lesson (originals → Trash)'
            : 'Choose files to move into Vault (originals → Trash)'
        : options.groupId
          ? 'Choose files to copy into this Asset Group'
          : options.lessonId
            ? 'Choose files to copy into this Lesson'
            : 'Choose files to copy into Vault';
      const selectedPaths = await this.deps.shell.pickFiles({ title });
      if (selectedPaths.length === 0) {
        return null;
      }
      return await this.importFiles({
        lessonId: options.lessonId ?? null,
        groupId: options.groupId ?? null,
        sourcePaths: selectedPaths,
        moveOriginals,
      });
    } catch (err) {
      this.deps.setError(formatError(err));
      return null;
    }
  }

  async importFiles(options: {
    lessonId?: string | null;
    groupId?: string | null;
    sourcePaths: string[];
    moveOriginals?: boolean;
  }): Promise<ImportAssetsResult | null> {
    if (options.sourcePaths.length === 0) {
      return null;
    }

    const lessonId = options.lessonId ?? null;
    const groupId = options.groupId ?? null;
    const moveOriginals = Boolean(options.moveOriginals);
    const generation = this.generation;

    const defaults =
      lessonId === null && groupId === null
        ? this.deps.getStandaloneImportDefaults()
        : { themeIds: [], tagNames: [] };

    this.deps.setError(null);
    this.isImporting = true;
    try {
      const result = await this.deps.vault.mutate({
        op: 'importFileAssets',
        input: {
          sourcePaths: options.sourcePaths,
          themeIds: defaults.themeIds,
          tagNames: defaults.tagNames,
          lessonId,
          groupId,
          moveOriginals,
        },
      });

      await this.deps.syncSnapshot();

      if (generation === this.generation) {
        if (moveOriginals) {
          this.pendingTrashOriginals = null;
          this.moveNotice = {
            importedCount: result.assets.length,
            trashedCount: result.trashedOriginalCount,
          };
        } else {
          this.moveNotice = null;
          this.pendingTrashOriginals =
            result.verifiedOriginalPaths.length > 0
              ? {
                  lessonId,
                  importedCount: result.assets.length,
                  originalPaths: result.verifiedOriginalPaths,
                }
              : null;
        }
      }

      return result;
    } catch (err) {
      if (generation === this.generation) {
        this.deps.setError(formatError(err));
      }
      return null;
    } finally {
      if (generation === this.generation) {
        this.isImporting = false;
      }
    }
  }

  async trashPendingOriginals(): Promise<boolean> {
    const pending = this.pendingTrashOriginals;
    if (!pending || pending.originalPaths.length === 0) {
      return false;
    }

    const generation = this.generation;
    this.deps.setError(null);
    this.isTrashingOriginals = true;
    try {
      await this.deps.vault.mutate({ op: 'trashOriginalFiles', paths: pending.originalPaths });
      if (generation === this.generation) {
        this.pendingTrashOriginals = null;
      }
      return true;
    } catch (err) {
      if (generation === this.generation) {
        this.deps.setError(formatError(err));
      }
      return false;
    } finally {
      if (generation === this.generation) {
        this.isTrashingOriginals = false;
      }
    }
  }

  setPendingTrashOriginals(pending: PendingTrashOriginals | null): void {
    this.moveNotice = null;
    this.pendingTrashOriginals = pending;
  }

  dismissTrashToast(): void {
    this.pendingTrashOriginals = null;
  }

  dismissMoveNotice(): void {
    this.moveNotice = null;
  }
}
