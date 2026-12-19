import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { ClassroomFaceReviewController } from '$lib/store/classroomFaceReview.svelte';
import { ParentPhotoPickerController } from '$lib/store/parentPhotoPicker.svelte';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  ActivityCategory,
  ActivityFaceJobProgress,
  ActivityFaceState,
  ActivityFaceSuggestion,
  ActivityPhotoFaceBox,
  ActivityReviewQueueItem,
  ActivityRosterEntry,
  ClassroomPhoto,
  CopyPhotosIntoFolderResult,
  CreatePhotoActivityInput,
  CreateSemesterInput,
  DeletePhotoActivityResult,
  ImportClassroomPhotosResult,
  NormalizedFaceBox,
  PhotoActivity,
  PhotoActivityDetail,
  PhotoActivitySummary,
  PhotoTag,
  Semester,
  Student,
  UpdatePhotoActivityInput,
  UpdateSemesterInput,
} from '$lib/types';
import { readPreferredSemesterId, writePreferredSemesterId } from '$lib/types/classroomCatalog';
import type { ParentAlbumGroupedRows } from '$lib/utils/parentAlbumRows';

export interface ClassroomPhotosStoreDeps {
  vault: VaultClient;
  shell: DesktopShellAdapter;
  getVaultPath: () => string | null;
  getVaultGeneration: () => number;
  getActiveClassId: () => string | null;
  getStudentById?: () => ReadonlyMap<string, Student>;
  notifyToast: (message: string) => void;
  onFaceReferencesChanged?: () => void;
  onToggleReportPhoto?: (
    studentId: string,
    photoId: string,
    isCurrentlySelected: boolean,
    options?: { studentName?: string; activityName?: string }
  ) => Promise<boolean>;
  onReportsMayHaveChanged?: () => Promise<void>;
}

export class ClassroomPhotosStore {
  // Semesters & Overview state
  semesters = $state<Semester[]>([]);
  activeSemester = $state<Semester | null>(null);
  preferredSemesterId = $state<string | null>(null);
  activities = $state<PhotoActivitySummary[]>([]);
  unassignedPhotos = $state<ClassroomPhoto[]>([]);
  categoryFilter = $state<ActivityCategory | null>(null);

  hasLoaded = $state<boolean>(false);
  isLoading = $state<boolean>(false);
  isLoadingDetail = $state<boolean>(false);
  private mutatingCount = $state<number>(0);
  isMutating = $derived(this.mutatingCount > 0);
  errorMessage = $state<string | null>(null);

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

  private readonly parentPicker: ParentPhotoPickerController;
  private readonly faceReview: ClassroomFaceReviewController;

  private overviewSeq = 0;
  private detailSeq = 0;
  private boundVaultPath: string | null = null;

  unarchivedSemesters = $derived(this.semesters.filter((s) => !s.archived));
  archivedSemesters = $derived(this.semesters.filter((s) => s.archived));
  hasMultipleSemesters = $derived(this.semesters.length > 1);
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

  // Ephemeral "Pick for Parents" delegated state & derived getters
  get parentPickMode(): boolean {
    return this.parentPicker.parentPickMode;
  }
  set parentPickMode(value: boolean) {
    this.parentPicker.parentPickMode = value;
  }

  get parentSelectedPhotoIds(): string[] {
    return this.parentPicker.parentSelectedPhotoIds;
  }
  set parentSelectedPhotoIds(value: string[]) {
    this.parentPicker.parentSelectedPhotoIds = value;
  }

  get parentRowOrder(): string[] {
    return this.parentPicker.parentRowOrder;
  }
  set parentRowOrder(value: string[]) {
    this.parentPicker.parentRowOrder = value;
  }

  get parentUncoveredOnly(): boolean {
    return this.parentPicker.parentUncoveredOnly;
  }
  set parentUncoveredOnly(value: boolean) {
    this.parentPicker.parentUncoveredOnly = value;
  }

  get lastParentExportResult(): CopyPhotosIntoFolderResult | null {
    return this.parentPicker.lastParentExportResult;
  }
  set lastParentExportResult(value: CopyPhotosIntoFolderResult | null) {
    this.parentPicker.lastParentExportResult = value;
  }

  get parentSelectedPhotoIdSet(): Set<string> {
    return this.parentPicker.parentSelectedPhotoIdSet;
  }

  get photographedRosterStudentIds(): Set<string> {
    return this.parentPicker.photographedRosterStudentIds;
  }

  get parentCoveredStudentIds(): Set<string> {
    return this.parentPicker.parentCoveredStudentIds;
  }

  get parentCoveredCount(): number {
    return this.parentPicker.parentCoveredCount;
  }

  get parentTotalPhotographedKids(): number {
    return this.parentPicker.parentTotalPhotographedKids;
  }

  get uncoveredPhotographedStudentIds(): Set<string> {
    return this.parentPicker.uncoveredPhotographedStudentIds;
  }

  get parentGroupedRows(): ParentAlbumGroupedRows {
    return this.parentPicker.parentGroupedRows;
  }

  // On-device CoreML Face Analysis, Suggestions & Review Queue delegated state & derived getters
  get activityFaceState(): ActivityFaceState | null {
    return this.faceReview.activityFaceState;
  }
  set activityFaceState(value: ActivityFaceState | null) {
    this.faceReview.activityFaceState = value;
  }

  get reviewBarExpanded(): boolean {
    return this.faceReview.reviewBarExpanded;
  }
  set reviewBarExpanded(value: boolean) {
    this.faceReview.reviewBarExpanded = value;
  }

  get reviewIndex(): number {
    return this.faceReview.reviewIndex;
  }
  set reviewIndex(value: number) {
    this.faceReview.reviewIndex = value;
  }

  get suggestionsByPhotoId(): Map<string, ActivityFaceSuggestion[]> {
    return this.faceReview.suggestionsByPhotoId;
  }

  get reviewQueue(): ActivityReviewQueueItem[] {
    return this.faceReview.reviewQueue;
  }

  get reviewByPhotoId(): Map<string, ActivityReviewQueueItem[]> {
    return this.faceReview.reviewByPhotoId;
  }

  get pendingFacePhotoIds(): Set<string> {
    return this.faceReview.pendingFacePhotoIds;
  }

  get faceBoxesByPhotoId(): Map<string, ActivityPhotoFaceBox[]> {
    return this.faceReview.faceBoxesByPhotoId;
  }

  get unreadableByPhotoId(): Map<string, string> {
    return this.faceReview.unreadableByPhotoId;
  }

  get activeFaceJobProgress(): ActivityFaceJobProgress | null {
    return this.faceReview.activeFaceJobProgress;
  }

  get isFaceAnalysisRunning(): boolean {
    return this.faceReview.isFaceAnalysisRunning;
  }

  get isFaceAnalysisPaused(): boolean {
    return this.faceReview.isFaceAnalysisPaused;
  }

  get showFaceProgressStrip(): boolean {
    return this.faceReview.showFaceProgressStrip;
  }

  constructor(private readonly deps: ClassroomPhotosStoreDeps) {
    this.parentPicker = new ParentPhotoPickerController({
      vault: deps.vault,
      shell: deps.shell,
      getVaultGeneration: deps.getVaultGeneration,
      getActiveActivityDetail: () => this.activeActivityDetail,
      getTagsByPhotoId: () => this.tagsByPhotoId,
      getHasAvailablePhotos: () => this.hasAvailablePhotos,
      getStudentById: deps.getStudentById,
      runMutation: (fn) => this.runMutation(fn),
      setErrorMessage: (message) => {
        this.errorMessage = message;
      },
      notifyToast: deps.notifyToast,
    });

    this.faceReview = new ClassroomFaceReviewController({
      vault: deps.vault,
      shell: deps.shell,
      getVaultGeneration: deps.getVaultGeneration,
      getActiveActivityId: () => this.activeActivityId,
      getActiveActivityDetail: () => this.activeActivityDetail,
      getTagsByPhotoId: () => this.tagsByPhotoId,
      getHasAvailablePhotos: () => this.hasAvailablePhotos,
      loadActivityDetail: (activityId) => this.loadActivityDetail(activityId),
      runMutation: (fn) => this.runMutation(fn),
      setErrorMessage: (message) => {
        this.errorMessage = message;
      },
      notifyToast: deps.notifyToast,
      onFaceReferencesChanged: deps.onFaceReferencesChanged,
      onReportsMayHaveChanged: deps.onReportsMayHaveChanged,
    });
  }

  private ensureVaultBound(): void {
    const vaultPath = this.deps.getVaultPath();
    if (vaultPath !== this.boundVaultPath) {
      this.boundVaultPath = vaultPath;
      this.preferredSemesterId = readPreferredSemesterId(vaultPath);
      this.resetAllTransientState();
    }
  }

  private persistPreferredSemesterIfNeeded(activeSemesterId: string | null): void {
    const vaultPath = this.deps.getVaultPath();
    if (!vaultPath) {
      return;
    }
    if (this.unarchivedSemesters.length > 1 && activeSemesterId) {
      writePreferredSemesterId(vaultPath, activeSemesterId);
    } else {
      writePreferredSemesterId(vaultPath, null);
    }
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

  clearError(): void {
    this.errorMessage = null;
  }

  resolveMediaUrl(relativePath: string | null | undefined): string {
    const vaultRoot = this.deps.getVaultPath();
    if (!vaultRoot || !relativePath) {
      return '';
    }
    return this.deps.shell.resolveClassroomPhotoUrl(vaultRoot, relativePath);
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
    this.boundVaultPath = null;
    this.semesters = [];
    this.activeSemester = null;
    this.preferredSemesterId = null;
    this.unassignedPhotos = [];
    this.hasLoaded = false;
    this.isLoading = false;
    this.isLoadingDetail = false;
    this.mutatingCount = 0;
    this.errorMessage = null;
    this.resetForClassSwitch();
  }

  async loadSemestersOnly(): Promise<void> {
    this.ensureVaultBound();
    const generation = this.deps.getVaultGeneration();
    try {
      const list = await this.deps.vault.query({
        op: 'listSemesters',
        includeArchived: true,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return;
      }
      this.semesters = reconcileListByKey(this.semesters, list, (s) => s.id);
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
    }
  }

  async loadOverview(): Promise<void> {
    this.ensureVaultBound();
    const classId = this.deps.getActiveClassId();
    if (!classId) {
      await this.loadSemestersOnly();
      this.activities = [];
      this.unassignedPhotos = [];
      this.activeActivityId = null;
      this.activeActivityDetail = null;
      return;
    }

    const generation = this.deps.getVaultGeneration();
    const seq = ++this.overviewSeq;
    if (!this.hasLoaded) {
      this.isLoading = true;
    }

    try {
      const overview = await this.deps.vault.query({
        op: 'getPhotoActivitiesOverview',
        input: {
          classId,
          preferredSemesterId: this.preferredSemesterId,
          category: this.categoryFilter,
        },
      });
      if (
        generation !== this.deps.getVaultGeneration() ||
        seq !== this.overviewSeq ||
        this.deps.getActiveClassId() !== classId
      ) {
        return;
      }

      this.semesters = reconcileListByKey(this.semesters, overview.semesters, (s) => s.id);
      if (!structuralEqual(this.activeSemester, overview.activeSemester)) {
        this.activeSemester = overview.activeSemester;
      }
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

      const resolvedSemId = overview.activeSemester?.id ?? null;
      this.preferredSemesterId = resolvedSemId;
      this.persistPreferredSemesterIfNeeded(resolvedSemId);
      this.hasLoaded = true;

      if (this.activeActivityId) {
        await this.loadActivityDetail(this.activeActivityId);
      }
    } catch (err) {
      if (generation !== this.deps.getVaultGeneration() || seq !== this.overviewSeq) {
        return;
      }
      this.errorMessage = formatError(err);
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.overviewSeq) {
        this.isLoading = false;
      }
    }
  }

  async loadActivityDetail(activityId: string): Promise<void> {
    const generation = this.deps.getVaultGeneration();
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
        this.deps.vault.query({ op: 'getPhotoActivityDetail', activityId }),
        this.deps.vault.query({ op: 'getActivityFaceState', activityId }).catch(() => null),
      ]);
      if (
        generation !== this.deps.getVaultGeneration() ||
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
      if (generation !== this.deps.getVaultGeneration() || seq !== this.detailSeq) {
        return;
      }
      const message = formatError(err);
      if (message.toLowerCase().includes('not found')) {
        this.closeActivity();
      } else {
        this.errorMessage = message;
      }
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.detailSeq) {
        this.isLoadingDetail = false;
      }
    }
  }

  async selectSemester(semesterId: string): Promise<void> {
    this.preferredSemesterId = semesterId;
    this.persistPreferredSemesterIfNeeded(semesterId);
    this.closeActivity();
    this.viewingUnassigned = false;
    await this.loadOverview();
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
      await this.loadActivityFaceState(activityId, { autoStart: true });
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

  // ── Semesters CRUD ──

  async createSemester(input: CreateSemesterInput): Promise<Semester | null> {
    return await this.runMutation(async (generation) => {
      const created = await this.deps.vault.mutate({ op: 'createSemester', input });
      if (generation !== this.deps.getVaultGeneration()) {
        return created;
      }
      this.preferredSemesterId = created.id;
      await this.loadOverview();
      if (generation === this.deps.getVaultGeneration()) {
        await this.deps.onReportsMayHaveChanged?.();
      }
      return created;
    });
  }

  async updateSemester(input: UpdateSemesterInput): Promise<Semester | null> {
    return await this.runMutation(async (generation) => {
      const updated = await this.deps.vault.mutate({ op: 'updateSemester', input });
      if (generation !== this.deps.getVaultGeneration()) {
        return updated;
      }
      await this.loadOverview();
      if (generation === this.deps.getVaultGeneration()) {
        await this.deps.onReportsMayHaveChanged?.();
      }
      return updated;
    });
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
      await this.loadOverview();
      if (generation === this.deps.getVaultGeneration()) {
        await this.deps.onReportsMayHaveChanged?.();
      }
      return updated;
    });
  }

  async deleteSemester(semesterId: string): Promise<boolean> {
    const result = await this.runMutation(async (generation) => {
      await this.deps.vault.mutate({ op: 'deleteSemester', semesterId });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      if (this.preferredSemesterId === semesterId) {
        this.preferredSemesterId = null;
      }
      await this.loadOverview();
      if (generation === this.deps.getVaultGeneration()) {
        await this.deps.onReportsMayHaveChanged?.();
      }
      return true;
    });
    return result === true;
  }

  // ── Photo Activities CRUD & Roster ──

  async createActivity(input: CreatePhotoActivityInput): Promise<PhotoActivity | null> {
    return await this.runMutation(async (generation) => {
      const created = await this.deps.vault.mutate({ op: 'createPhotoActivity', input });
      if (generation !== this.deps.getVaultGeneration()) {
        return created;
      }
      await this.loadOverview();
      if (generation === this.deps.getVaultGeneration()) {
        await this.deps.onReportsMayHaveChanged?.();
      }
      return created;
    });
  }

  async updateActivity(input: UpdatePhotoActivityInput): Promise<PhotoActivity | null> {
    return await this.runMutation(async () => {
      const updated = await this.deps.vault.mutate({ op: 'updatePhotoActivity', input });
      await this.loadOverview();
      await this.deps.onReportsMayHaveChanged?.();
      return updated;
    });
  }

  async deleteActivity(activityId: string): Promise<DeletePhotoActivityResult | null> {
    return await this.runMutation(async () => {
      const result = await this.deps.vault.mutate({ op: 'deletePhotoActivity', activityId });
      if (this.activeActivityId === activityId) {
        this.closeActivity();
      }
      await this.loadOverview();
      await this.deps.onReportsMayHaveChanged?.();
      if (result.unassignedPhotoCount > 0) {
        this.deps.notifyToast(
          `Activity deleted — moved ${result.unassignedPhotoCount} photo${result.unassignedPhotoCount === 1 ? '' : 's'} to Unassigned.`
        );
      } else {
        this.deps.notifyToast('Photo Activity deleted.');
      }
      return result;
    });
  }

  async setCoverFromPicker(activityId: string): Promise<PhotoActivity | null> {
    const generation = this.deps.getVaultGeneration();
    const chosen = await this.deps.shell.pickImageFile({
      title: 'Choose Photo Activity Cover',
    });
    if (!chosen || generation !== this.deps.getVaultGeneration()) {
      return null;
    }
    return await this.runMutation(async (mutGen) => {
      const updated = await this.deps.vault.mutate({
        op: 'setPhotoActivityCoverFromFile',
        activityId,
        sourcePath: chosen,
      });
      if (mutGen === this.deps.getVaultGeneration()) {
        await this.loadOverview();
      }
      return updated;
    });
  }

  async setCoverFromPhoto(activityId: string, photoId: string): Promise<PhotoActivity | null> {
    return await this.runMutation(async () => {
      const updated = await this.deps.vault.mutate({
        op: 'setPhotoActivityCoverFromPhoto',
        activityId,
        photoId,
      });
      await this.loadOverview();
      this.deps.notifyToast('Updated Activity cover photo.');
      return updated;
    });
  }

  async clearCover(activityId: string): Promise<PhotoActivity | null> {
    return await this.runMutation(async () => {
      const updated = await this.deps.vault.mutate({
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
      const updated = await this.deps.vault.mutate({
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
      const updated = await this.deps.vault.mutate({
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
      const result = await this.deps.vault.mutate({
        op: 'syncActivityTagCounts',
        activityId,
      });
      await this.loadOverview();
      if (result.updatedStudentCount > 0) {
        this.deps.notifyToast(
          `Synced counts upward for ${result.updatedStudentCount} student${result.updatedStudentCount === 1 ? '' : 's'}.`
        );
      } else {
        this.deps.notifyToast('All manual counts are already at or above tagged counts.');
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
      const result = await this.deps.vault.mutate({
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
        this.deps.notifyToast(
          `Imported ${result.imported.length} photo${result.imported.length === 1 ? '' : 's'}${skippedSuffix}.`
        );
        if (activityId && this.activeActivityId === activityId) {
          await this.loadActivityFaceState(activityId, { autoStart: true });
        }
      } else if (result.skipped.length > 0) {
        const duplicateCount = result.skipped.filter(
          (item) => item.reason === 'Already in this Photo Activity.'
        ).length;
        if (duplicateCount === result.skipped.length) {
          this.deps.notifyToast(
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
    const generation = this.deps.getVaultGeneration();
    const paths = await this.deps.shell.pickImageFiles({
      title: activityId ? 'Import Photos into Activity' : 'Import Unassigned Photos',
    });
    if (paths.length === 0 || generation !== this.deps.getVaultGeneration()) {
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
      const results = await this.deps.vault.mutate({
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
        await this.deps.onReportsMayHaveChanged?.();
      }
      if (movedIds.length > 0) {
        const dupSuffix =
          duplicateCount > 0
            ? ` (${duplicateCount} duplicate${duplicateCount === 1 ? '' : 's'} skipped)`
            : '';
        this.deps.notifyToast(
          destinationActivityId
            ? `Moved ${movedIds.length} photo${movedIds.length === 1 ? '' : 's'}${dupSuffix}.`
            : `Moved ${movedIds.length} photo${movedIds.length === 1 ? '' : 's'} to Unassigned.`
        );
      } else if (duplicateCount > 0) {
        this.deps.notifyToast(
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
      await this.deps.vault.mutate({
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
      await this.deps.onReportsMayHaveChanged?.();
      this.deps.notifyToast(
        `Moved ${photoIds.length} photo${photoIds.length === 1 ? '' : 's'} to Trash.`
      );
      return true;
    });
    return res === true;
  }

  async toggleReportPhoto(
    photoId: string,
    studentId: string,
    options?: { studentName?: string; activityName?: string }
  ): Promise<boolean> {
    const isCurrentlySelected = this.reportSelectionsByPhotoId.get(photoId)?.has(studentId) ?? false;
    if (!this.deps.onToggleReportPhoto) {
      return false;
    }
    return await this.deps.onToggleReportPhoto(studentId, photoId, isCurrentlySelected, options);
  }

  async toggleManualTag(photoId: string, studentId: string): Promise<boolean> {
    const existing = this.tagsByPhotoId
      .get(photoId)
      ?.some((tag) => tag.studentId === studentId);

    const res = await this.runMutation(async (generation) => {
      if (existing) {
        await this.deps.vault.mutate({
          op: 'removePhotoTag',
          photoId,
          studentId,
        });
      } else {
        await this.deps.vault.mutate({
          op: 'upsertPhotoTag',
          input: {
            photoId,
            studentId,
            source: 'manual',
          },
        });
      }
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.onReportsMayHaveChanged?.();
      if (generation === this.deps.getVaultGeneration() && this.activeActivityId) {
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

  // ── Ephemeral "Pick for Parents" Single-Album Mode ──

  toggleParentPickMode(): void {
    this.parentPicker.toggleParentPickMode();
  }

  toggleParentUncoveredOnly(): void {
    this.parentPicker.toggleParentUncoveredOnly();
  }

  setParentUncoveredOnly(value: boolean): void {
    this.parentPicker.setParentUncoveredOnly(value);
  }

  toggleParentPhotoPick(photoId: string): void {
    this.parentPicker.toggleParentPhotoPick(photoId);
  }

  clearParentPicks(): void {
    this.parentPicker.clearParentPicks();
  }

  async exportParentPicksToFolder(): Promise<CopyPhotosIntoFolderResult | null> {
    return await this.parentPicker.exportParentPicksToFolder();
  }

  async revealLastParentExportInFinder(): Promise<void> {
    await this.parentPicker.revealLastParentExportInFinder();
  }

  async copyParentPicksToClipboard(): Promise<boolean> {
    return await this.parentPicker.copyParentPicksToClipboard();
  }

  // ── On-Device CoreML Face Analysis, Chips & Review Queue ──

  subscribeToFaceAnalysisUpdates(): () => void {
    return this.faceReview.subscribeToFaceAnalysisUpdates();
  }

  async loadActivityFaceState(
    activityId: string,
    options: { autoStart?: boolean } = {}
  ): Promise<ActivityFaceState | null> {
    return await this.faceReview.loadActivityFaceState(activityId, options);
  }

  async startOrResumeFaceAnalysis(activityId: string): Promise<ActivityFaceState | null> {
    return await this.faceReview.startOrResumeFaceAnalysis(activityId);
  }

  async pauseFaceAnalysis(activityId: string): Promise<ActivityFaceState | null> {
    return await this.faceReview.pauseFaceAnalysis(activityId);
  }

  async acceptFaceChip(suggestion: ActivityFaceSuggestion): Promise<boolean> {
    return await this.faceReview.acceptFaceChip(suggestion);
  }

  async rejectFaceSuggestion(
    photoId: string,
    studentId: string,
    faceBox: NormalizedFaceBox
  ): Promise<boolean> {
    return await this.faceReview.rejectFaceSuggestion(photoId, studentId, faceBox);
  }

  async acceptReviewCandidate(
    item: ActivityReviewQueueItem,
    studentId: string
  ): Promise<boolean> {
    return await this.faceReview.acceptReviewCandidate(item, studentId);
  }

  async acceptNotListedReview(
    item: ActivityReviewQueueItem,
    studentId: string
  ): Promise<boolean> {
    return await this.faceReview.acceptNotListedReview(item, studentId);
  }

  async dismissReviewFace(item: ActivityReviewQueueItem): Promise<boolean> {
    return await this.faceReview.dismissReviewFace(item);
  }

  async acceptAllPhotoFaceSuggestions(photoId: string): Promise<number> {
    return await this.faceReview.acceptAllPhotoFaceSuggestions(photoId);
  }

  toggleReviewBar(): void {
    this.faceReview.toggleReviewBar();
  }

  setReviewIndex(index: number): void {
    this.faceReview.setReviewIndex(index);
  }
}
