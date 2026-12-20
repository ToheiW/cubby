import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type { Class, PhotoActivityDetail, PhotoTag, Semester, Student } from '$lib/types';

export interface ClassroomCoordinator {
  readonly vault: VaultClient;
  readonly shell: DesktopShellAdapter;
  readonly activeClass: Class | null;
  readonly students: Student[];
  readonly studentById: ReadonlyMap<string, Student>;
  readonly semesters: Semester[];
  readonly activeSemester: Semester | null;
  readonly preferredSemesterId: string | null;

  getVaultPath(): string | null;
  getVaultGeneration(): number;
  ensureVaultBound(): void;
  resolveMediaUrl(relativePath: string | null | undefined): string;
  showCaptureToast(message: string): void;
  setErrorMessage(message: string | null): void;
  activateDailyLogTab(): void;
  runMutation<T>(fn: () => Promise<T>): Promise<T | null>;
  runTrackedMutation<T>(
    fn: () => Promise<T>,
    afterMutate: () => Promise<void>
  ): Promise<T | null>;

  applySemesterOverview(semesters: Semester[], activeSemester: Semester | null): void;
  loadSemestersOnly(): Promise<void>;

  notifySemestersChanged(options?: { skipStorageSummary?: boolean }): Promise<void>;
  notifyPhotoReportsChanged(): Promise<void>;
  notifyReportSelectionChanged(): Promise<void>;
  notifyFaceReferencesChanged(): void;
  notifyPhotosPruned(): Promise<void>;
  notifyFaceCacheCleared(): Promise<void>;
}

export interface ClassroomPhotosHost {
  readonly host: ClassroomCoordinator;
  readonly activeActivityId: string | null;
  readonly activeActivityDetail: PhotoActivityDetail | null;
  readonly tagsByPhotoId: Map<string, PhotoTag[]>;
  readonly hasAvailablePhotos: boolean;

  loadActivityDetail(activityId: string): Promise<void>;
  setErrorMessage(message: string | null): void;
  runPhotoMutation<T>(fn: (generation: number) => Promise<T>): Promise<T | null>;
}

export abstract class ClassroomMutationStore {
  private mutatingCount = $state<number>(0);
  isMutating = $derived(this.mutatingCount > 0);
  errorMessage = $state<string | null>(null);

  constructor(readonly host: ClassroomCoordinator) {}

  clearError(): void {
    this.errorMessage = null;
  }

  protected resetMutationState(): void {
    this.mutatingCount = 0;
    this.errorMessage = null;
  }

  protected async runMutation<T>(fn: (generation: number) => Promise<T>): Promise<T | null> {
    const generation = this.host.getVaultGeneration();
    this.errorMessage = null;
    this.mutatingCount += 1;
    try {
      const result = await fn(generation);
      if (generation !== this.host.getVaultGeneration()) {
        return null;
      }
      return result;
    } catch (err) {
      if (generation === this.host.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.host.getVaultGeneration()) {
        this.mutatingCount = Math.max(0, this.mutatingCount - 1);
      }
    }
  }
}
