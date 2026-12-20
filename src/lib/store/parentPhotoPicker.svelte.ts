import type { ClassroomPhotosHost } from '$lib/store/classroomCoordinator.svelte';
import { formatError } from '$lib/store/storeUtils';
import type { CopyPhotosIntoFolderResult } from '$lib/types';
import {
  buildParentAlbumGroupedRows,
  computeInitialParentRowOrder,
  type ParentAlbumGroupedRows,
} from '$lib/utils/parentAlbumRows';

export class ParentPhotoPickerController {
  // Ephemeral "Pick for Parents" single-album selection (zero vault.db persistence)
  parentPickMode = $state<boolean>(false);
  parentSelectedPhotoIds = $state<string[]>([]);
  parentRowOrder = $state<string[]>([]);
  parentUncoveredOnly = $state<boolean>(false);
  lastParentExportResult = $state<CopyPhotosIntoFolderResult | null>(null);

  parentSelectedPhotoIdSet = $derived(new Set(this.parentSelectedPhotoIds));

  /**
   * Rostered students who have at least one tagged photo in the active Activity,
   * i.e. the photographed children who can be represented in the parent album.
   */
  photographedRosterStudentIds = $derived.by(() => {
    const ids = new Set<string>();
    for (const entry of this.photos.activeActivityDetail?.roster ?? []) {
      if (entry.taggedPhotoCount > 0) {
        ids.add(entry.studentId);
      }
    }
    return ids;
  });

  /**
   * Every student tagged on at least one currently selected "Pick for Parents" photo
   * (including multi-student group photos).
   */
  parentCoveredStudentIds = $derived.by(() => {
    const covered = new Set<string>();
    const selected = this.parentSelectedPhotoIdSet;
    for (const tag of this.photos.activeActivityDetail?.tags ?? []) {
      if (selected.has(tag.photoId)) {
        covered.add(tag.studentId);
      }
    }
    return covered;
  });

  parentCoveredCount = $derived.by(() => {
    let count = 0;
    for (const studentId of this.photographedRosterStudentIds) {
      if (this.parentCoveredStudentIds.has(studentId)) {
        count += 1;
      }
    }
    return count;
  });

  parentTotalPhotographedKids = $derived(this.photographedRosterStudentIds.size);

  uncoveredPhotographedStudentIds = $derived.by(() => {
    const uncovered = new Set<string>();
    for (const studentId of this.photographedRosterStudentIds) {
      if (!this.parentCoveredStudentIds.has(studentId)) {
        uncovered.add(studentId);
      }
    }
    return uncovered;
  });

  parentGroupedRows = $derived.by((): ParentAlbumGroupedRows => {
    const detail = this.photos.activeActivityDetail;
    if (!detail) {
      return { studentRows: [], untaggedPhotos: [], untaggedStudents: [] };
    }
    return buildParentAlbumGroupedRows({
      photos: detail.photos,
      roster: detail.roster,
      tagsByPhotoId: this.photos.tagsByPhotoId,
      studentById: this.photos.host.studentById,
      selectedPhotoIds: this.parentSelectedPhotoIdSet,
      rowOrder: this.parentRowOrder,
      uncoveredOnly: this.parentUncoveredOnly,
    });
  });

  constructor(private readonly photos: ClassroomPhotosHost) {}

  reset(): void {
    this.parentPickMode = false;
    this.parentSelectedPhotoIds = [];
    this.parentRowOrder = [];
    this.parentUncoveredOnly = false;
    this.lastParentExportResult = null;
  }

  reconcileWithDetailPhotos(validPhotoIds: ReadonlySet<string>): void {
    if (this.parentSelectedPhotoIds.some((id) => !validPhotoIds.has(id))) {
      this.parentSelectedPhotoIds = this.parentSelectedPhotoIds.filter((id) =>
        validPhotoIds.has(id)
      );
    }
    if (this.parentPickMode && this.parentRowOrder.length === 0) {
      this.parentRowOrder = this.computeCurrentParentRowOrder();
    }
  }

  removeSelectedPhotos(removedPhotoIds: ReadonlySet<string>): void {
    this.parentSelectedPhotoIds = this.parentSelectedPhotoIds.filter(
      (id) => !removedPhotoIds.has(id)
    );
  }

  private computeCurrentParentRowOrder(): string[] {
    const detail = this.photos.activeActivityDetail;
    if (!detail) {
      return [];
    }
    return computeInitialParentRowOrder(
      detail.roster,
      this.photos.tagsByPhotoId,
      detail.photos,
      this.photos.host.studentById,
      this.parentSelectedPhotoIdSet
    );
  }

  toggleParentPickMode(): void {
    if (!this.parentPickMode && !this.photos.hasAvailablePhotos) {
      return;
    }
    this.parentPickMode = !this.parentPickMode;
    this.lastParentExportResult = null;
    if (this.parentPickMode) {
      this.parentUncoveredOnly = false;
      this.parentRowOrder = this.computeCurrentParentRowOrder();
    } else {
      this.parentSelectedPhotoIds = [];
      this.parentRowOrder = [];
      this.parentUncoveredOnly = false;
    }
  }

  toggleParentUncoveredOnly(): void {
    this.parentUncoveredOnly = !this.parentUncoveredOnly;
  }

  setParentUncoveredOnly(value: boolean): void {
    this.parentUncoveredOnly = value;
  }

  toggleParentPhotoPick(photoId: string): void {
    const photo = this.photos.activeActivityDetail?.photos.find((p) => p.id === photoId);
    if (photo && photo.fileState !== 'available') {
      return;
    }
    if (this.parentSelectedPhotoIds.includes(photoId)) {
      this.parentSelectedPhotoIds = this.parentSelectedPhotoIds.filter((id) => id !== photoId);
    } else {
      this.parentSelectedPhotoIds = [...this.parentSelectedPhotoIds, photoId];
    }
    this.lastParentExportResult = null;
  }

  clearParentPicks(): void {
    this.parentSelectedPhotoIds = [];
    this.lastParentExportResult = null;
  }

  async exportParentPicksToFolder(): Promise<CopyPhotosIntoFolderResult | null> {
    if (this.parentSelectedPhotoIds.length === 0) {
      return null;
    }
    const generation = this.photos.host.getVaultGeneration();
    const photoIds = [...this.parentSelectedPhotoIds];
    const destDir = await this.photos.host.shell.pickFolder({
      title: 'Export Selected Photos to Folder',
    });
    if (!destDir || generation !== this.photos.host.getVaultGeneration()) {
      return null;
    }
    return await this.photos.runPhotoMutation(async (mutGen) => {
      const result = await this.photos.host.vault.mutate({
        op: 'copyClassroomPhotosIntoFolder',
        input: {
          photoIds,
          destinationDir: destDir,
        },
      });
      if (mutGen !== this.photos.host.getVaultGeneration()) {
        return result;
      }
      this.lastParentExportResult = result;
      const missingNote =
        result.missingFilenames.length > 0
          ? ` (${result.missingFilenames.length} missing)`
          : '';
      this.photos.host.showCaptureToast(
        `Exported ${result.copiedCount} photo${result.copiedCount === 1 ? '' : 's'} to folder${missingNote}.`
      );
      return result;
    });
  }

  async revealLastParentExportInFinder(): Promise<void> {
    const result = this.lastParentExportResult;
    if (!result) {
      return;
    }
    const targetPath = result.copiedPaths[0] ?? result.destinationDir;
    try {
      await this.photos.host.shell.revealPathInFinder(targetPath);
    } catch (err) {
      this.photos.setErrorMessage(formatError(err));
    }
  }

  async copyParentPicksToClipboard(): Promise<boolean> {
    if (this.parentSelectedPhotoIds.length === 0) {
      return false;
    }
    const res = await this.photos.runPhotoMutation(async () => {
      const outcome = await this.photos.host.shell.copyClassroomPhotosToClipboard([
        ...this.parentSelectedPhotoIds,
      ]);
      const missingNote =
        outcome.skippedMissingCount > 0 ? ` (${outcome.skippedMissingCount} missing)` : '';
      this.photos.host.showCaptureToast(
        `Copied ${outcome.itemCount} photo${outcome.itemCount === 1 ? '' : 's'} to clipboard${missingNote}.`
      );
      return true;
    });
    return res === true;
  }
}
