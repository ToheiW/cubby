import {
  ClassroomMutationStore,
  type ClassroomCoordinator,
  type ClassroomPhotosHost,
} from '$lib/store/classroomCoordinator.svelte';
import { ClassroomFaceReviewController } from '$lib/store/classroomFaceReview.svelte';
import { ParentPhotoPickerController } from '$lib/store/parentPhotoPicker.svelte';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  ActivityCategory,
  ActivityRosterEntry,
  ClassroomPhoto,
  CreatePhotoActivityInput,
  DeletePhotoActivityResult,
  ImportClassroomPhotosResult,
  PhotoActivity,
  PhotoActivityDetail,
  PhotoActivitySummary,
  PhotoTag,
  UpdatePhotoActivityInput,
} from '$lib/types';

export class ClassroomPhotosStore extends ClassroomMutationStore implements ClassroomPhotosHost {
  activities = $state<PhotoActivitySummary[]>([]);
  unassignedPhotos = $state<ClassroomPhoto[]>([]);
  categoryFilter = $state<ActivityCategory | null>(null);

  hasLoaded = $state<boolean>(false);
  isLoading = $state<boolean>(false);
  isLoadingDetail = $state<boolean>(false);

  // Navigation within Photo Activities tab
  viewingUnassigned = $state<boolean>(false);
  unassignedSelectedIds = $state<string[]>([]);
  activeActivityId = $state<string | null>(null);
  activeActivityDetail = $state<PhotoActivityDetail | null>(null);

  // Two-pane Activity workspace transient state
  missingOnlyFilter = $state<boolean>(false);
  activityPhotoFilter = $state<
    { kind: 'all' } | { kind: 'untagged' } | { kind: 'student'; studentId: string }
  >({ kind: 'all' });
  lightboxPhotoId = $state<string | null>(null);
  lightboxInitialFaceId = $state<string | null>(null);

  readonly parentPicker: ParentPhotoPickerController;
  readonly faceReview: ClassroomFaceReviewController;

  private overviewSeq = 0;
  private detailSeq = 0;

  unassignedCount = $derived(this.unassignedPhotos.length);

  tagsByPhotoId = $derived.by(() => {
    const map = new Map<string, PhotoTag[]>();
    for (const tag of this.activeActivityDetail?.tags ?? []) {
      const existing = map.get(tag.photoId);
      if (existing) {
        existing.push(tag);
      } else {
        map.set(tag.photoId, [tag]);
      }
    }
    return map;
  });

  reportSelectionsByPhotoId = $derived.by(() => {
    const map = new Map<string, Set<string>>();
    for (const sel of this.activeActivityDetail?.reportSelections ?? []) {
      let set = map.get(sel.photoId);
      if (!set) {
        set = new Set<string>();
        map.set(sel.photoId, set);
      }
      set.add(sel.studentId);
    }
    return map;
  });

  visibleRoster = $derived.by(() => {
    const roster = this.activeActivityDetail?.roster ?? [];
    if (this.missingOnlyFilter) {
      return roster.filter((entry) => entry.photoCount === 0);
    }
    return roster;
  });

  filteredStudentId = $derived(
    this.activityPhotoFilter.kind === 'student' ? this.activityPhotoFilter.studentId : null
  );

  untaggedOnlyFilter = $derived(this.activityPhotoFilter.kind === 'untagged');

  untaggedActivityPhotos = $derived.by(() => {
    const photos = this.activeActivityDetail?.photos ?? [];
    return photos.filter((photo) => (this.tagsByPhotoId.get(photo.id)?.length ?? 0) === 0);
  });

  untaggedPhotoCount = $derived(this.untaggedActivityPhotos.length);

  visibleActivityPhotos = $derived.by(() => {
    const photos = this.activeActivityDetail?.photos ?? [];
    const filter = this.activityPhotoFilter;
    if (filter.kind === 'student') {
      return photos.filter((photo) => {
        const tags = this.tagsByPhotoId.get(photo.id);
        return tags ? tags.some((t) => t.studentId === filter.studentId) : false;
      });
    }
    if (filter.kind === 'untagged') {
      return photos.filter((photo) => (this.tagsByPhotoId.get(photo.id)?.length ?? 0) === 0);
    }
    // In "all" mode, sort untagged photos to the top (preserving relative order within
    // untagged and tagged groups) so any untagged photo is immediately visible.
    const untagged: ClassroomPhoto[] = [];
    const tagged: ClassroomPhoto[] = [];
    for (const photo of photos) {
      if ((this.tagsByPhotoId.get(photo.id)?.length ?? 0) === 0) {
        untagged.push(photo);
      } else {
        tagged.push(photo);
      }
    }
    return [...untagged, ...tagged];
  });

  hasAvailablePhotos = $derived(
    (this.activeActivityDetail?.photos ?? []).some((p) => p.fileState === 'available')
  );

  lightboxPhoto = $derived.by(() => {
    if (!this.lightboxPhotoId) {
      return null;
    }
    return (
      this.activeActivityDetail?.photos.find((p) => p.id === this.lightboxPhotoId) ??
      this.unassignedPhotos.find((p) => p.id === this.lightboxPhotoId) ??
      null
    );
  });

  constructor(host: ClassroomCoordinator) {
    super(host);
    this.parentPicker = new ParentPhotoPickerController(this);
    this.faceReview = new ClassroomFaceReviewController(this);
  }

  setErrorMessage(message: string | null): void {
    this.errorMessage = message;
  }

  runPhotoMutation<T>(fn: (generation: number) => Promise<T>): Promise<T | null> {
    return this.runMutation(fn);
  }

  resetAllTransientState(): void {
    this.faceReview.reset({ bumpSeq: true });
    this.viewingUnassigned = false;
    this.unassignedSelectedIds = [];
    this.activeActivityId = null;
    this.activeActivityDetail = null;
    this.missingOnlyFilter = false;
    this.activityPhotoFilter = { kind: 'all' };
    this.lightboxPhotoId = null;
    this.lightboxInitialFaceId = null;
    this.parentPicker.reset();
  }

  resetForClassSwitch(): void {
    this.categoryFilter = null;
    this.resetAllTransientState();
    this.activities = [];
  }

  reset(): void {
    this.overviewSeq += 1;
    this.detailSeq += 1;
    this.unassignedPhotos = [];
    this.hasLoaded = false;
    this.isLoading = false;
    this.isLoadingDetail = false;
    this.resetMutationState();
    this.resetForClassSwitch();
  }

  async loadOverview(): Promise<void> {
    this.host.ensureVaultBound();
    const classId = this.host.activeClass?.id ?? null;
    if (!classId) {
      await this.host.loadSemestersOnly();
      this.activities = [];
      this.unassignedPhotos = [];
      this.activeActivityId = null;
      this.activeActivityDetail = null;
      return;
    }

    const generation = this.host.getVaultGeneration();
    const seq = ++this.overviewSeq;
    if (!this.hasLoaded) {
      this.isLoading = true;
    }

    try {
      const overview = await this.host.vault.query({
        op: 'getPhotoActivitiesOverview',
        input: {
          classId,
          preferredSemesterId: this.host.preferredSemesterId,
          category: this.categoryFilter,
        },
      });
      if (
        generation !== this.host.getVaultGeneration() ||
        seq !== this.overviewSeq ||
        this.host.activeClass?.id !== classId
      ) {
        return;
      }

      this.host.applySemesterOverview(overview.semesters, overview.activeSemester);
      this.activities = reconcileListByKey(
        this.activities,
        overview.activities,
        (item) => item.activity.id
      );
      this.unassignedPhotos = reconcileListByKey(
        this.unassignedPhotos,
        overview.unassignedPhotos,
        (p) => p.id
      );
      const unassignedIdSet = new Set(this.unassignedPhotos.map((p) => p.id));
      this.unassignedSelectedIds = this.unassignedSelectedIds.filter((id) =>
        unassignedIdSet.has(id)
      );
      if (this.unassignedPhotos.length === 0 && this.viewingUnassigned) {
        this.viewingUnassigned = false;
      }

      this.hasLoaded = true;

      if (this.activeActivityId) {
        await this.loadActivityDetail(this.activeActivityId);
      }
    } catch (err) {
      if (generation !== this.host.getVaultGeneration() || seq !== this.overviewSeq) {
        return;
      }
      this.errorMessage = formatError(err);
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.overviewSeq) {
        this.isLoading = false;
      }
    }
  }

  async loadActivityDetail(activityId: string): Promise<void> {
    const generation = this.host.getVaultGeneration();
    const seq = ++this.detailSeq;
    const faceSeq = this.faceReview.beginFaceStateFetch();
    const isSame = this.activeActivityDetail?.activity.id === activityId;
    if (!isSame) {
      this.isLoadingDetail = true;
    }

    try {
      // Publish confirmed tags and the next keyboard target in one update.
      // Face analysis is optional and must not block access if the query fails.
      const [detail, faces] = await Promise.all([
        this.host.vault.query({ op: 'getPhotoActivityDetail', activityId }),
        this.host.vault.query({ op: 'getActivityFaceState', activityId }).catch(() => null),
      ]);
      if (
        generation !== this.host.getVaultGeneration() ||
        seq !== this.detailSeq ||
        this.activeActivityId !== activityId
      ) {
        return;
      }
      if (!structuralEqual(this.activeActivityDetail, detail)) {
        this.activeActivityDetail = detail;
      }
      // Prune stale ephemeral selections / lightbox / student filters if items were deleted externally
      const photoIds = new Set(detail.photos.map((p) => p.id));
      this.parentPicker.reconcileWithDetailPhotos(photoIds);
      if (this.lightboxPhotoId && !photoIds.has(this.lightboxPhotoId)) {
        this.lightboxPhotoId = null;
      }
      if (
        this.activityPhotoFilter.kind === 'student' &&
        !detail.roster.some((entry) => entry.studentId === this.filteredStudentId)
      ) {
        this.activityPhotoFilter = { kind: 'all' };
      }
      if (faces) {
        this.faceReview.applyFetchedFaceState(activityId, faceSeq, faces);
      }
    } catch (err) {
      if (generation !== this.host.getVaultGeneration() || seq !== this.detailSeq) {
        return;
      }
      const message = formatError(err);
      if (message.toLowerCase().includes('not found')) {
        this.closeActivity();
      } else {
        this.errorMessage = message;
      }
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.detailSeq) {
        this.isLoadingDetail = false;
      }
    }
  }

  setCategoryFilter(category: ActivityCategory | null): void {
    this.categoryFilter = category;
    void this.loadOverview();
  }

  async openActivity(activityId: string): Promise<void> {
    this.faceReview.reset({ bumpSeq: false });
    this.viewingUnassigned = false;
    this.unassignedSelectedIds = [];
    this.activeActivityId = activityId;
    this.missingOnlyFilter = false;
    this.activityPhotoFilter = { kind: 'all' };
    this.lightboxPhotoId = null;
    this.lightboxInitialFaceId = null;
    this.parentPicker.reset();
    await this.loadActivityDetail(activityId);
    if (this.activeActivityId === activityId) {
      await this.faceReview.loadActivityFaceState(activityId, { autoStart: true });
    }
  }

  closeActivity(): void {
    this.faceReview.reset({ bumpSeq: true });
    this.activeActivityId = null;
    this.activeActivityDetail = null;
    this.missingOnlyFilter = false;
    this.activityPhotoFilter = { kind: 'all' };
    this.lightboxPhotoId = null;
    this.lightboxInitialFaceId = null;
    this.parentPicker.reset();
    this.detailSeq += 1;
  }

  openUnassigned(): void {
    this.closeActivity();
    this.viewingUnassigned = true;
    this.unassignedSelectedIds = [];
  }

  closeUnassigned(): void {
    this.viewingUnassigned = false;
    this.unassignedSelectedIds = [];
  }

  toggleUnassignedSelection(photoId: string): void {
    if (this.unassignedSelectedIds.includes(photoId)) {
      this.unassignedSelectedIds = this.unassignedSelectedIds.filter((id) => id !== photoId);
    } else {
      this.unassignedSelectedIds = [...this.unassignedSelectedIds, photoId];
    }
  }

  selectAllUnassigned(): void {
    this.unassignedSelectedIds = this.unassignedPhotos.map((p) => p.id);
  }

  clearUnassignedSelection(): void {
    this.unassignedSelectedIds = [];
  }

  // ── Photo Activities CRUD & Roster ──

  async createActivity(input: CreatePhotoActivityInput): Promise<PhotoActivity | null> {
    return await this.runMutation(async (generation) => {
      const created = await this.host.vault.mutate({ op: 'createPhotoActivity', input });
      if (generation !== this.host.getVaultGeneration()) {
        return created;
      }
      await this.loadOverview();
      if (generation === this.host.getVaultGeneration()) {
        await this.host.notifyPhotoReportsChanged();
      }
      return created;
    });
  }

  async updateActivity(input: UpdatePhotoActivityInput): Promise<PhotoActivity | null> {
    return await this.runMutation(async () => {
      const updated = await this.host.vault.mutate({ op: 'updatePhotoActivity', input });
      await this.loadOverview();
      await this.host.notifyPhotoReportsChanged();
      return updated;
    });
  }

  async deleteActivity(activityId: string): Promise<DeletePhotoActivityResult | null> {
    return await this.runMutation(async () => {
      const result = await this.host.vault.mutate({ op: 'deletePhotoActivity', activityId });
      if (this.activeActivityId === activityId) {
        this.closeActivity();
      }
      await this.loadOverview();
      await this.host.notifyPhotoReportsChanged();
      if (result.unassignedPhotoCount > 0) {
        this.host.showCaptureToast(
          `Activity deleted — moved ${result.unassignedPhotoCount} photo${result.unassignedPhotoCount === 1 ? '' : 's'} to Unassigned.`
        );
      } else {
        this.host.showCaptureToast('Photo Activity deleted.');
      }
      return result;
    });
  }

  async setCoverFromPicker(activityId: string): Promise<PhotoActivity | null> {
    const generation = this.host.getVaultGeneration();
    const chosen = await this.host.shell.pickImageFile({
      title: 'Choose Photo Activity Cover',
    });
    if (!chosen || generation !== this.host.getVaultGeneration()) {
      return null;
    }
    return await this.runMutation(async (mutGen) => {
      const updated = await this.host.vault.mutate({
        op: 'setPhotoActivityCoverFromFile',
        activityId,
        sourcePath: chosen,
      });
      if (mutGen === this.host.getVaultGeneration()) {
        await this.loadOverview();
      }
      return updated;
    });
  }

  async setCoverFromPhoto(activityId: string, photoId: string): Promise<PhotoActivity | null> {
    return await this.runMutation(async () => {
      const updated = await this.host.vault.mutate({
        op: 'setPhotoActivityCoverFromPhoto',
        activityId,
        photoId,
      });
      await this.loadOverview();
      this.host.showCaptureToast('Updated Activity cover photo.');
      return updated;
    });
  }

  async clearCover(activityId: string): Promise<PhotoActivity | null> {
    return await this.runMutation(async () => {
      const updated = await this.host.vault.mutate({
        op: 'clearPhotoActivityCover',
        activityId,
      });
      await this.loadOverview();
      return updated;
    });
  }

  async updateRoster(
    activityId: string,
    studentIds: string[]
  ): Promise<ActivityRosterEntry[] | null> {
    return await this.runMutation(async () => {
      const updated = await this.host.vault.mutate({
        op: 'updateActivityRoster',
        activityId,
        studentIds,
      });
      await this.loadOverview();
      return updated;
    });
  }

  async setPhotoCount(
    activityId: string,
    studentId: string,
    photoCount: number
  ): Promise<ActivityRosterEntry | null> {
    const clamped = Math.max(0, Math.floor(photoCount));
    return await this.runMutation(async () => {
      const updated = await this.host.vault.mutate({
        op: 'setActivityPhotoCount',
        activityId,
        studentId,
        photoCount: clamped,
      });
      await this.loadOverview();
      return updated;
    });
  }

  async syncTagCounts(activityId: string): Promise<number | null> {
    return await this.runMutation(async () => {
      const result = await this.host.vault.mutate({
        op: 'syncActivityTagCounts',
        activityId,
      });
      await this.loadOverview();
      if (result.updatedStudentCount > 0) {
        this.host.showCaptureToast(
          `Synced counts upward for ${result.updatedStudentCount} student${result.updatedStudentCount === 1 ? '' : 's'}.`
        );
      } else {
        this.host.showCaptureToast('All manual counts are already at or above tagged counts.');
      }
      return result.updatedStudentCount;
    });
  }

  // ── Classroom Photos & Manual Tags ──

  async importPhotos(
    sourcePaths: string[],
    activityId: string | null
  ): Promise<ImportClassroomPhotosResult | null> {
    if (sourcePaths.length === 0) {
      return null;
    }
    return await this.runMutation(async () => {
      const result = await this.host.vault.mutate({
        op: 'importClassroomPhotos',
        sourcePaths,
        activityId,
      });
      await this.loadOverview();
      if (result.imported.length > 0) {
        const duplicateCount = result.skipped.filter(
          (item) => item.reason === 'Already in this Photo Activity.'
        ).length;
        let skippedSuffix = '';
        if (result.skipped.length > 0) {
          if (duplicateCount === result.skipped.length) {
            skippedSuffix = ` (${duplicateCount} duplicate${duplicateCount === 1 ? '' : 's'} skipped)`;
          } else {
            skippedSuffix = ` (${result.skipped.length} skipped)`;
          }
        }
        this.host.showCaptureToast(
          `Imported ${result.imported.length} photo${result.imported.length === 1 ? '' : 's'}${skippedSuffix}.`
        );
        if (activityId && this.activeActivityId === activityId) {
          await this.faceReview.loadActivityFaceState(activityId, { autoStart: true });
        }
      } else if (result.skipped.length > 0) {
        const duplicateCount = result.skipped.filter(
          (item) => item.reason === 'Already in this Photo Activity.'
        ).length;
        if (duplicateCount === result.skipped.length) {
          this.host.showCaptureToast(
            duplicateCount === 1
              ? 'Skipped 1 duplicate photo already in this activity.'
              : `Skipped ${duplicateCount} duplicate photos already in this activity.`
          );
        } else {
          this.errorMessage = `Could not import ${result.skipped.length} file${result.skipped.length === 1 ? '' : 's'}: ${result.skipped[0].reason}`;
        }
      }
      return result;
    });
  }

  async pickAndImportPhotos(activityId: string | null): Promise<ImportClassroomPhotosResult | null> {
    const generation = this.host.getVaultGeneration();
    const paths = await this.host.shell.pickImageFiles({
      title: activityId ? 'Import Photos into Activity' : 'Import Unassigned Photos',
    });
    if (paths.length === 0 || generation !== this.host.getVaultGeneration()) {
      return null;
    }
    return await this.importPhotos(paths, activityId);
  }

  async movePhotos(
    photoIds: string[],
    destinationActivityId: string | null
  ): Promise<boolean> {
    if (photoIds.length === 0) {
      return false;
    }
    const res = await this.runMutation(async () => {
      const results = await this.host.vault.mutate({
        op: 'moveClassroomPhotos',
        photoIds,
        destinationActivityId,
      });
      const movedIds = results
        .filter((item) => !item.skippedAsDuplicate)
        .map((item) => item.photo.id);
      const duplicateCount = results.length - movedIds.length;
      const movedSet = new Set(movedIds);
      this.unassignedSelectedIds = this.unassignedSelectedIds.filter((id) => !movedSet.has(id));
      this.parentPicker.removeSelectedPhotos(movedSet);
      if (this.lightboxPhotoId && movedSet.has(this.lightboxPhotoId)) {
        this.lightboxPhotoId = null;
      }
      await this.loadOverview();
      if (movedIds.length > 0) {
        await this.host.notifyPhotoReportsChanged();
      }
      if (movedIds.length > 0) {
        const dupSuffix =
          duplicateCount > 0
            ? ` (${duplicateCount} duplicate${duplicateCount === 1 ? '' : 's'} skipped)`
            : '';
        this.host.showCaptureToast(
          destinationActivityId
            ? `Moved ${movedIds.length} photo${movedIds.length === 1 ? '' : 's'}${dupSuffix}.`
            : `Moved ${movedIds.length} photo${movedIds.length === 1 ? '' : 's'} to Unassigned.`
        );
      } else if (duplicateCount > 0) {
        this.host.showCaptureToast(
          duplicateCount === 1
            ? 'Photo is already in that activity.'
            : `${duplicateCount} photos are already in that activity.`
        );
      }
      return movedIds.length > 0;
    });
    return res === true;
  }

  async deletePhotos(photoIds: string[]): Promise<boolean> {
    if (photoIds.length === 0) {
      return false;
    }
    const res = await this.runMutation(async () => {
      await this.host.vault.mutate({
        op: 'deleteClassroomPhotos',
        photoIds,
      });
      const deletedSet = new Set(photoIds);
      this.unassignedSelectedIds = this.unassignedSelectedIds.filter((id) => !deletedSet.has(id));
      this.parentPicker.removeSelectedPhotos(deletedSet);
      if (this.lightboxPhotoId && deletedSet.has(this.lightboxPhotoId)) {
        this.lightboxPhotoId = null;
      }
      await this.loadOverview();
      await this.host.notifyPhotoReportsChanged();
      this.host.showCaptureToast(
        `Moved ${photoIds.length} photo${photoIds.length === 1 ? '' : 's'} to Trash.`
      );
      return true;
    });
    return res === true;
  }

  async toggleManualTag(photoId: string, studentId: string): Promise<boolean> {
    const existing = this.tagsByPhotoId
      .get(photoId)
      ?.some((tag) => tag.studentId === studentId);

    const res = await this.runMutation(async (generation) => {
      if (existing) {
        await this.host.vault.mutate({
          op: 'removePhotoTag',
          photoId,
          studentId,
        });
      } else {
        await this.host.vault.mutate({
          op: 'upsertPhotoTag',
          input: {
            photoId,
            studentId,
            source: 'manual',
          },
        });
      }
      if (generation !== this.host.getVaultGeneration()) {
        return false;
      }
      await this.host.notifyPhotoReportsChanged();
      if (generation === this.host.getVaultGeneration() && this.activeActivityId) {
        await this.loadActivityDetail(this.activeActivityId);
      }
      return true;
    });
    return res === true;
  }

  // ── Two-Pane Filtering & Lightbox ──

  toggleMissingOnlyFilter(): void {
    this.missingOnlyFilter = !this.missingOnlyFilter;
  }

  toggleFilteredStudent(studentId: string): void {
    this.activityPhotoFilter =
      this.activityPhotoFilter.kind === 'student' &&
      this.activityPhotoFilter.studentId === studentId
        ? { kind: 'all' }
        : { kind: 'student', studentId };
  }

  toggleUntaggedOnlyFilter(): void {
    this.activityPhotoFilter =
      this.activityPhotoFilter.kind === 'untagged' ? { kind: 'all' } : { kind: 'untagged' };
  }

  clearFilteredStudent(): void {
    this.activityPhotoFilter = { kind: 'all' };
  }

  openFirstUntaggedPhoto(): void {
    const first = this.untaggedActivityPhotos[0];
    if (first) {
      this.openLightbox(first.id);
    }
  }

  openLightbox(photoId: string, options?: { focusFaceId?: string | null }): void {
    this.lightboxPhotoId = photoId;
    this.lightboxInitialFaceId = options?.focusFaceId ?? null;
  }

  closeLightbox(): void {
    this.lightboxPhotoId = null;
    this.lightboxInitialFaceId = null;
  }
}
