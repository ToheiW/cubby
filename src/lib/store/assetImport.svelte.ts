import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type {
  ImportAssetsResult,
  ImportMoveNotice,
  IncomingDuplicateCheckItem,
  PendingTrashOriginals,
} from '$lib/types';
import {
  buildInitialDuplicateDecisions,
  getPrimaryDuplicateMatch,
  hasStandaloneMetadataToMerge,
  summarizeDuplicateReviewPlan,
  type DuplicateAction,
} from '$lib/utils/duplicateDetection';

export interface StandaloneImportDefaults {
  themeIds: string[];
  tagNames: string[];
}

export interface PendingDuplicateReview {
  lessonId: string | null;
  groupId: string | null;
  moveOriginals: boolean;
  defaults: StandaloneImportDefaults;
  duplicateItems: IncomingDuplicateCheckItem[];
  nonDuplicatePaths: string[];
  decisions: Record<string, DuplicateAction>;
  trashRedundantOriginals: boolean;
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
  pendingDuplicateReview = $state<PendingDuplicateReview | null>(null);
  isResolvingDuplicates = $state(false);

  private generation = 0;

  constructor(private readonly deps: AssetImportDependencies) {}

  reset(): void {
    this.generation += 1;
    this.isImporting = false;
    this.pendingTrashOriginals = null;
    this.moveNotice = null;
    this.isTrashingOriginals = false;
    this.pendingDuplicateReview = null;
    this.isResolvingDuplicates = false;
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
    const uniqueSourcePaths: string[] = [];
    const seenSourcePaths = new Set<string>();
    for (const sourcePath of options.sourcePaths) {
      if (!seenSourcePaths.has(sourcePath)) {
        seenSourcePaths.add(sourcePath);
        uniqueSourcePaths.push(sourcePath);
      }
    }
    if (uniqueSourcePaths.length === 0) {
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
      const checks = await this.deps.vault.query({
        op: 'checkFileDuplicates',
        sourcePaths: uniqueSourcePaths,
      });

      if (generation !== this.generation) {
        return null;
      }

      const duplicateItems = checks.filter((item) => item.matches.length > 0);
      if (duplicateItems.length > 0) {
        const duplicatePathSet = new Set(duplicateItems.map((item) => item.sourcePath));
        const nonDuplicatePaths = uniqueSourcePaths.filter((p) => !duplicatePathSet.has(p));
        this.pendingDuplicateReview = {
          lessonId,
          groupId,
          moveOriginals,
          defaults,
          duplicateItems,
          nonDuplicatePaths,
          decisions: buildInitialDuplicateDecisions(duplicateItems, {
            lessonId,
            groupId,
            hasStandaloneMetadata: hasStandaloneMetadataToMerge(defaults),
          }),
          trashRedundantOriginals: moveOriginals,
        };
        return null;
      }

      return await this.executeImport({
        sourcePaths: uniqueSourcePaths,
        lessonId,
        groupId,
        moveOriginals,
        defaults,
        generation,
      });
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

  private async executeImport(options: {
    sourcePaths: string[];
    lessonId: string | null;
    groupId: string | null;
    moveOriginals: boolean;
    defaults: StandaloneImportDefaults;
    generation: number;
  }): Promise<ImportAssetsResult | null> {
    if (options.sourcePaths.length === 0) {
      await this.deps.syncSnapshot();
      return null;
    }

    const result = await this.deps.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: options.sourcePaths,
        themeIds: options.defaults.themeIds,
        tagNames: options.defaults.tagNames,
        lessonId: options.lessonId,
        groupId: options.groupId,
        moveOriginals: options.moveOriginals,
      },
    });

    await this.deps.syncSnapshot();

    if (options.generation === this.generation) {
      if (options.moveOriginals) {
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
                lessonId: options.lessonId,
                importedCount: result.assets.length,
                originalPaths: result.verifiedOriginalPaths,
              }
            : null;
      }
    }

    return result;
  }

  setDuplicateDecision(sourcePath: string, action: DuplicateAction): void {
    const pending = this.pendingDuplicateReview;
    if (!pending) {
      return;
    }
    this.pendingDuplicateReview = {
      ...pending,
      decisions: {
        ...pending.decisions,
        [sourcePath]: action,
      },
    };
  }

  setTrashRedundantOriginals(checked: boolean): void {
    const pending = this.pendingDuplicateReview;
    if (!pending) {
      return;
    }
    this.pendingDuplicateReview = {
      ...pending,
      trashRedundantOriginals: checked,
    };
  }

  cancelDuplicateReview(): void {
    if (this.isResolvingDuplicates) {
      return;
    }
    this.pendingDuplicateReview = null;
  }

  async confirmDuplicateReview(): Promise<boolean> {
    const pending = this.pendingDuplicateReview;
    if (!pending || this.isResolvingDuplicates) {
      return false;
    }

    const generation = this.generation;
    this.deps.setError(null);
    this.isResolvingDuplicates = true;
    let anyMutated = false;

    try {
      const pathsToImport = [...pending.nonDuplicatePaths];
      const reuseTasks: Array<{
        assetId: string;
        allowMoveFromGroup: boolean;
      }> = [];

      for (const item of pending.duplicateItems) {
        const action = pending.decisions[item.sourcePath] ?? 'skip';
        if (action === 'import_copy') {
          pathsToImport.push(item.sourcePath);
        } else if (action === 'reuse' || action === 'move_to_group') {
          const primary = getPrimaryDuplicateMatch(item.matches);
          if (primary) {
            reuseTasks.push({
              assetId: primary.assetId,
              allowMoveFromGroup: action === 'move_to_group',
            });
          }
        }
      }

      for (const task of reuseTasks) {
        await this.deps.vault.mutate({
          op: 'reuseExistingAsset',
          input: {
            assetId: task.assetId,
            lessonId: pending.lessonId,
            themeIds: pending.defaults.themeIds,
            tagNames: pending.defaults.tagNames,
            groupId: pending.groupId,
            allowMoveFromGroup: task.allowMoveFromGroup,
          },
        });
        anyMutated = true;
      }

      let importedResult: ImportAssetsResult | null = null;
      if (pathsToImport.length > 0) {
        importedResult = await this.deps.vault.mutate({
          op: 'importFileAssets',
          input: {
            sourcePaths: pathsToImport,
            themeIds: pending.defaults.themeIds,
            tagNames: pending.defaults.tagNames,
            lessonId: pending.lessonId,
            groupId: pending.groupId,
            moveOriginals: pending.moveOriginals,
          },
        });
        anyMutated = true;
      }

      const plan = summarizeDuplicateReviewPlan(
        pending.nonDuplicatePaths.length,
        pending.duplicateItems,
        pending.decisions
      );

      let trashedRedundantCount = 0;
      if (pending.trashRedundantOriginals && plan.redundantPaths.length > 0) {
        await this.deps.vault.mutate({
          op: 'trashOriginalFiles',
          paths: plan.redundantPaths,
        });
        anyMutated = true;
        trashedRedundantCount = plan.redundantPaths.length;
      }

      await this.deps.syncSnapshot();

      if (generation === this.generation) {
        this.pendingDuplicateReview = null;
        if (pending.moveOriginals) {
          this.pendingTrashOriginals = null;
          const totalTrashed =
            (importedResult?.trashedOriginalCount ?? 0) + trashedRedundantCount;
          if ((importedResult?.assets.length ?? 0) > 0 || totalTrashed > 0) {
            this.moveNotice = {
              importedCount: importedResult?.assets.length ?? 0,
              trashedCount: totalTrashed,
            };
          }
        } else if (importedResult && importedResult.verifiedOriginalPaths.length > 0) {
          this.moveNotice = null;
          this.pendingTrashOriginals = {
            lessonId: pending.lessonId,
            importedCount: importedResult.assets.length,
            originalPaths: importedResult.verifiedOriginalPaths,
          };
        }
      }

      return true;
    } catch (err) {
      if (anyMutated) {
        if (generation === this.generation) {
          this.pendingDuplicateReview = null;
        }
        try {
          await this.deps.syncSnapshot();
        } catch {
          // Preserve original mutation error below.
        }
      }
      if (generation === this.generation) {
        this.deps.setError(formatError(err));
      }
      return false;
    } finally {
      if (generation === this.generation) {
        this.isResolvingDuplicates = false;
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
