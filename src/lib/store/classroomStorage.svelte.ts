import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type {
  ClassroomStorageSummary,
  ClearLocalFaceCacheResult,
  ExportSemesterArchiveResult,
  PruneSemesterPhotosResult,
  PruneSemesterPreview,
  PruneSemesterScope,
  Semester,
} from '$lib/types';

export interface ClassroomStorageStoreDeps {
  vault: VaultClient;
  shell: DesktopShellAdapter;
  getVaultGeneration: () => number;
  notifyToast: (message: string) => void;
  onSemestersChanged?: () => Promise<void>;
  onPhotosPruned?: () => Promise<void>;
  onFaceCacheCleared?: () => Promise<void>;
}

export class ClassroomStorageStore {
  summary = $state<ClassroomStorageSummary | null>(null);
  isLoading = $state<boolean>(false);
  private mutatingCount = $state<number>(0);
  isMutating = $derived(this.mutatingCount > 0);
  errorMessage = $state<string | null>(null);

  activePrunePreview = $state<PruneSemesterPreview | null>(null);
  isLoadingPrunePreview = $state<boolean>(false);
  lastArchiveExportResult = $state<ExportSemesterArchiveResult | null>(null);
  lastPruneResult = $state<PruneSemesterPhotosResult | null>(null);
  lastClearCacheResult = $state<ClearLocalFaceCacheResult | null>(null);

  private summarySeq = 0;
  private previewSeq = 0;

  constructor(private readonly deps: ClassroomStorageStoreDeps) {}

  clearError(): void {
    this.errorMessage = null;
  }

  private async runMutation<T>(fn: (generation: number) => Promise<T>): Promise<T | null> {
    const generation = this.deps.getVaultGeneration();
    this.errorMessage = null;
    this.mutatingCount += 1;
    try {
      const result = await fn(generation);
      if (generation !== this.deps.getVaultGeneration()) {
        return null;
      }
      return result;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.mutatingCount = Math.max(0, this.mutatingCount - 1);
      }
    }
  }

  async loadSummary(): Promise<ClassroomStorageSummary | null> {
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.summarySeq;
    this.isLoading = true;
    this.errorMessage = null;
    try {
      const summary = await this.deps.vault.query({ op: 'getClassroomStorageSummary' });
      if (generation !== this.deps.getVaultGeneration() || seq !== this.summarySeq) {
        return null;
      }
      this.summary = summary;
      return summary;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && seq === this.summarySeq) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.summarySeq) {
        this.isLoading = false;
      }
    }
  }

  async setSemesterArchived(semesterId: string, archived: boolean): Promise<Semester | null> {
    return await this.runMutation(async (generation) => {
      const updated = await this.deps.vault.mutate({
        op: 'setSemesterArchived',
        semesterId,
        archived,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return updated;
      }
      await this.loadSummary();
      if (generation !== this.deps.getVaultGeneration()) {
        return updated;
      }
      await this.deps.onSemestersChanged?.();
      return updated;
    });
  }

  async chooseFolderAndExportArchive(
    semesterId: string,
    includeSemesterReports: boolean
  ): Promise<ExportSemesterArchiveResult | null> {
    const generation = this.deps.getVaultGeneration();
    const destinationDir = await this.deps.shell.pickFolder({
      title: 'Export Semester Archive to Folder',
    });
    if (!destinationDir || generation !== this.deps.getVaultGeneration()) {
      return null;
    }
    return await this.runMutation(async (mutGen) => {
      const result = await this.deps.vault.mutate({
        op: 'exportSemesterArchive',
        semesterId,
        destinationDir,
        includeSemesterReports,
      });
      if (mutGen !== this.deps.getVaultGeneration()) {
        return result;
      }
      this.lastArchiveExportResult = result;
      const warnSuffix =
        result.missingFilenames.length > 0
          ? ` (${result.missingFilenames.length} missing)`
          : '';
      this.deps.notifyToast(
        `Exported ${result.exportedPhotoCount} photo${result.exportedPhotoCount === 1 ? '' : 's'} for ${result.semesterName}${warnSuffix}.`
      );
      return result;
    });
  }

  async revealArchiveExportInFinder(
    result: ExportSemesterArchiveResult | null = this.lastArchiveExportResult
  ): Promise<void> {
    if (!result) {
      return;
    }
    try {
      await this.deps.shell.revealPathInFinder(result.destinationDir);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async openPrunePreview(semesterId: string): Promise<PruneSemesterPreview | null> {
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.previewSeq;
    this.isLoadingPrunePreview = true;
    this.activePrunePreview = null;
    this.lastArchiveExportResult = null;
    this.errorMessage = null;
    try {
      const preview = await this.deps.vault.query({
        op: 'getPruneSemesterPreview',
        semesterId,
      });
      if (generation !== this.deps.getVaultGeneration() || seq !== this.previewSeq) {
        return null;
      }
      this.activePrunePreview = preview;
      return preview;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && seq === this.previewSeq) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.previewSeq) {
        this.isLoadingPrunePreview = false;
      }
    }
  }

  closePruneModal(): void {
    this.previewSeq += 1;
    this.activePrunePreview = null;
    this.isLoadingPrunePreview = false;
  }

  async pruneSemesterPhotos(
    semesterId: string,
    scope: PruneSemesterScope
  ): Promise<PruneSemesterPhotosResult | null> {
    return await this.runMutation(async (generation) => {
      const result = await this.deps.vault.mutate({
        op: 'pruneSemesterPhotos',
        semesterId,
        scope,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      this.lastPruneResult = result;
      try {
        await this.loadSummary();
        if (generation === this.deps.getVaultGeneration()) {
          await this.deps.onPhotosPruned?.();
        }
      } finally {
        if (generation === this.deps.getVaultGeneration()) {
          this.activePrunePreview = null;
        }
      }
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      this.deps.notifyToast(
        `Moved ${result.trashedFileCount} photo${result.trashedFileCount === 1 ? '' : 's'} to macOS Trash.`
      );
      return result;
    });
  }

  async clearLocalFaceCache(): Promise<ClearLocalFaceCacheResult | null> {
    return await this.runMutation(async (generation) => {
      const result = await this.deps.vault.mutate({ op: 'clearLocalFaceCache' });
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      this.lastClearCacheResult = result;
      await this.loadSummary();
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      await this.deps.onFaceCacheCleared?.();
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      this.deps.notifyToast('Cleared device-local Face Cache.');
      return result;
    });
  }

  reset(): void {
    this.summarySeq += 1;
    this.previewSeq += 1;
    this.summary = null;
    this.isLoading = false;
    this.mutatingCount = 0;
    this.errorMessage = null;
    this.activePrunePreview = null;
    this.isLoadingPrunePreview = false;
    this.lastArchiveExportResult = null;
    this.lastPruneResult = null;
    this.lastClearCacheResult = null;
  }
}
