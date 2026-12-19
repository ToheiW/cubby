import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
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
import { isAvailablePhotoState } from '$lib/utils/classroomStorageDisplay';
import { planBatchAcceptPhotoFaces } from '$lib/utils/faceTaggingShortcuts';
import {
  buildParentAlbumGroupedRows,
  computeInitialParentRowOrder,
  type ParentAlbumGroupedRows,
} from '$lib/utils/parentAlbumRows';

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

  // Ephemeral "Pick for Parents" single-album selection (zero vault.db persistence)
  parentPickMode = $state<boolean>(false);
  parentSelectedPhotoIds = $state<string[]>([]);
  parentRowOrder = $state<string[]>([]);
  parentUncoveredOnly = $state<boolean>(false);
  lastParentExportResult = $state<CopyPhotosIntoFolderResult | null>(null);

  // On-device CoreML Face Analysis, Suggestions & Review Queue state
  activityFaceState = $state<ActivityFaceState | null>(null);
  reviewBarExpanded = $state<boolean>(false);
  reviewIndex = $state<number>(0);

  private overviewSeq = 0;
  private detailSeq = 0;
  private faceStateSeq = 0;
  private facePollTimer: ReturnType<typeof setTimeout> | null = null;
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

  parentSelectedPhotoIdSet = $derived(new Set(this.parentSelectedPhotoIds));

  /**
   * Rostered students who have at least one tagged photo in the active Activity,
   * i.e. the photographed children who can be represented in the parent album.
   */
  photographedRosterStudentIds = $derived.by(() => {
    const ids = new Set<string>();
    for (const entry of this.activeActivityDetail?.roster ?? []) {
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
    for (const tag of this.activeActivityDetail?.tags ?? []) {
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
    const detail = this.activeActivityDetail;
    const studentById = this.deps.getStudentById?.() ?? new Map<string, Student>();
    if (!detail) {
      return { studentRows: [], untaggedPhotos: [], untaggedStudents: [] };
    }
    return buildParentAlbumGroupedRows({
      photos: detail.photos,
      roster: detail.roster,
      tagsByPhotoId: this.tagsByPhotoId,
      studentById,
      selectedPhotoIds: this.parentSelectedPhotoIdSet,
      rowOrder: this.parentRowOrder,
      uncoveredOnly: this.parentUncoveredOnly,
    });
  });

  suggestionsByPhotoId = $derived.by(() => {
    const map = new Map<string, ActivityFaceSuggestion[]>();
    for (const sug of this.activityFaceState?.evaluation.suggestions ?? []) {
      const existing = map.get(sug.photoId);
      if (existing) {
        existing.push(sug);
      } else {
        map.set(sug.photoId, [sug]);
      }
    }
    return map;
  });

  reviewQueue = $derived<ActivityReviewQueueItem[]>(
    this.activityFaceState?.evaluation.reviewQueue ?? []
  );

  reviewByPhotoId = $derived.by(() => {
    const map = new Map<string, ActivityReviewQueueItem[]>();
    for (const item of this.reviewQueue) {
      const existing = map.get(item.photoId);
      if (existing) {
        existing.push(item);
      } else {
        map.set(item.photoId, [item]);
      }
    }
    return map;
  });

  pendingFacePhotoIds = $derived.by(() => {
    const ids = new Set<string>();
    const availableIds = new Set(
      (this.activeActivityDetail?.photos ?? [])
        .filter((photo) => isAvailablePhotoState(photo.fileState))
        .map((photo) => photo.id)
    );
    for (const photoId of this.suggestionsByPhotoId.keys()) {
      if (availableIds.has(photoId)) {
        ids.add(photoId);
      }
    }
    for (const photoId of this.reviewByPhotoId.keys()) {
      if (availableIds.has(photoId)) {
        ids.add(photoId);
      }
    }
    return ids;
  });

  faceBoxesByPhotoId = $derived.by(() => {
    const map = new Map<string, ActivityPhotoFaceBox[]>();
    for (const box of this.activityFaceState?.photoFaces ?? []) {
      const existing = map.get(box.photoId);
      if (existing) {
        existing.push(box);
      } else {
        map.set(box.photoId, [box]);
      }
    }
    return map;
  });

  unreadableByPhotoId = $derived.by(() => {
    const map = new Map<string, string>();
    for (const info of this.activityFaceState?.unreadablePhotos ?? []) {
      map.set(info.photoId, info.reason);
    }
    return map;
  });

  activeFaceJobProgress = $derived<ActivityFaceJobProgress | null>(
    this.activityFaceState?.evaluation.jobProgress ?? null
  );

  isFaceAnalysisRunning = $derived(
    this.activeFaceJobProgress?.job?.status === 'running'
  );

  isFaceAnalysisPaused = $derived(
    this.activeFaceJobProgress?.job?.status === 'paused'
  );

  showFaceProgressStrip = $derived.by(() => {
    const state = this.activityFaceState;
    if (!state || !state.eligibleForAnalysis) {
      return false;
    }
    const progress = state.evaluation.jobProgress;
    const status = progress.job?.status;
    return (
      status === 'running' ||
      status === 'paused' ||
      status === 'failed' ||
      progress.pendingPhotos > 0 ||
      progress.unreadablePhotos > 0
    );
  });

  constructor(private readonly deps: ClassroomPhotosStoreDeps) {}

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

  private clearFacePollTimer(): void {
    if (this.facePollTimer !== null) {
      clearTimeout(this.facePollTimer);
      this.facePollTimer = null;
    }
  }

  resetAllTransientState(): void {
    this.faceStateSeq += 1;
    this.clearFacePollTimer();
    this.viewingUnassigned = false;
    this.unassignedSelectedIds = [];
    this.activeActivityId = null;
    this.activeActivityDetail = null;
    this.activityFaceState = null;
    this.reviewBarExpanded = false;
    this.reviewIndex = 0;
    this.missingOnlyFilter = false;
    this.activityPhotoFilter = { kind: 'all' };
    this.lightboxPhotoId = null;
    this.lightboxInitialFaceId = null;
    this.parentPickMode = false;
    this.parentSelectedPhotoIds = [];
    this.parentRowOrder = [];
    this.parentUncoveredOnly = false;
    this.lastParentExportResult = null;
  }

  resetForClassSwitch(): void {
    this.categoryFilter = null;
    this.resetAllTransientState();
    this.activities = [];
  }

  reset(): void {
    this.overviewSeq += 1;
    this.detailSeq += 1;
    this.faceStateSeq += 1;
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
    const faceSeq = ++this.faceStateSeq;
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
      if (this.parentSelectedPhotoIds.some((id) => !photoIds.has(id))) {
        this.parentSelectedPhotoIds = this.parentSelectedPhotoIds.filter((id) => photoIds.has(id));
      }
      if (this.parentPickMode && this.parentRowOrder.length === 0) {
        this.parentRowOrder = this.computeCurrentParentRowOrder();
      }
      if (this.lightboxPhotoId && !photoIds.has(this.lightboxPhotoId)) {
        this.lightboxPhotoId = null;
      }
      if (
        this.activityPhotoFilter.kind === 'student' &&
        !detail.roster.some((entry) => entry.studentId === this.filteredStudentId)
      ) {
        this.activityPhotoFilter = { kind: 'all' };
      }
      if (faces && faceSeq === this.faceStateSeq) {
        this.applyActivityFaceState(activityId, faces);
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
    this.clearFacePollTimer();
    this.viewingUnassigned = false;
    this.unassignedSelectedIds = [];
    this.activeActivityId = activityId;
    this.activityFaceState = null;
    this.reviewBarExpanded = false;
    this.reviewIndex = 0;
    this.missingOnlyFilter = false;
    this.activityPhotoFilter = { kind: 'all' };
    this.lightboxPhotoId = null;
    this.lightboxInitialFaceId = null;
    this.parentPickMode = false;
    this.parentSelectedPhotoIds = [];
    this.parentRowOrder = [];
    this.parentUncoveredOnly = false;
    this.lastParentExportResult = null;
    await this.loadActivityDetail(activityId);
    if (this.activeActivityId === activityId) {
      await this.loadActivityFaceState(activityId, { autoStart: true });
    }
  }

  closeActivity(): void {
    this.clearFacePollTimer();
    this.activeActivityId = null;
    this.activeActivityDetail = null;
    this.activityFaceState = null;
    this.reviewBarExpanded = false;
    this.reviewIndex = 0;
    this.missingOnlyFilter = false;
    this.activityPhotoFilter = { kind: 'all' };
    this.lightboxPhotoId = null;
    this.lightboxInitialFaceId = null;
    this.parentPickMode = false;
    this.parentSelectedPhotoIds = [];
    this.parentRowOrder = [];
    this.parentUncoveredOnly = false;
    this.lastParentExportResult = null;
    this.detailSeq += 1;
    this.faceStateSeq += 1;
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
      this.parentSelectedPhotoIds = this.parentSelectedPhotoIds.filter((id) => !movedSet.has(id));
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
      this.parentSelectedPhotoIds = this.parentSelectedPhotoIds.filter((id) => !deletedSet.has(id));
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

  private computeCurrentParentRowOrder(): string[] {
    const detail = this.activeActivityDetail;
    const studentById = this.deps.getStudentById?.() ?? new Map<string, Student>();
    if (!detail) {
      return [];
    }
    return computeInitialParentRowOrder(
      detail.roster,
      this.tagsByPhotoId,
      detail.photos,
      studentById,
      this.parentSelectedPhotoIdSet
    );
  }

  toggleParentPickMode(): void {
    if (!this.parentPickMode && !this.hasAvailablePhotos) {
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
    const photo = this.activeActivityDetail?.photos.find((p) => p.id === photoId);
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
    const generation = this.deps.getVaultGeneration();
    const photoIds = [...this.parentSelectedPhotoIds];
    const destDir = await this.deps.shell.pickFolder({
      title: 'Export Selected Photos to Folder',
    });
    if (!destDir || generation !== this.deps.getVaultGeneration()) {
      return null;
    }
    return await this.runMutation(async (mutGen) => {
      const result = await this.deps.vault.mutate({
        op: 'copyClassroomPhotosIntoFolder',
        input: {
          photoIds,
          destinationDir: destDir,
        },
      });
      if (mutGen !== this.deps.getVaultGeneration()) {
        return result;
      }
      this.lastParentExportResult = result;
      const missingNote =
        result.missingFilenames.length > 0
          ? ` (${result.missingFilenames.length} missing)`
          : '';
      this.deps.notifyToast(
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
      await this.deps.shell.revealPathInFinder(targetPath);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async copyParentPicksToClipboard(): Promise<boolean> {
    if (this.parentSelectedPhotoIds.length === 0) {
      return false;
    }
    const res = await this.runMutation(async () => {
      const outcome = await this.deps.shell.copyClassroomPhotosToClipboard([
        ...this.parentSelectedPhotoIds,
      ]);
      const missingNote =
        outcome.skippedMissingCount > 0 ? ` (${outcome.skippedMissingCount} missing)` : '';
      this.deps.notifyToast(
        `Copied ${outcome.itemCount} photo${outcome.itemCount === 1 ? '' : 's'} to clipboard${missingNote}.`
      );
      return true;
    });
    return res === true;
  }

  // ── On-Device CoreML Face Analysis, Chips & Review Queue ──

  subscribeToFaceAnalysisUpdates(): () => void {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    void this.deps.shell
      .onFaceAnalysisUpdated((activityId) => {
        if (disposed || this.activeActivityId !== activityId) {
          return;
        }
        void this.loadActivityFaceState(activityId, { autoStart: false });
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
      unlisten = null;
      this.clearFacePollTimer();
    };
  }

  private scheduleFacePollIfRunning(activityId: string, state: ActivityFaceState): void {
    this.clearFacePollTimer();
    if (
      this.activeActivityId !== activityId ||
      state.evaluation.jobProgress.job?.status !== 'running'
    ) {
      return;
    }
    const generation = this.deps.getVaultGeneration();
    this.facePollTimer = setTimeout(() => {
      this.facePollTimer = null;
      if (
        generation !== this.deps.getVaultGeneration() ||
        this.activeActivityId !== activityId
      ) {
        return;
      }
      void this.loadActivityFaceState(activityId, { autoStart: false });
    }, 120);
  }

  private applyActivityFaceState(activityId: string, state: ActivityFaceState): void {
    if (!structuralEqual(this.activityFaceState, state)) {
      this.activityFaceState = state;
    }
    const len = state.evaluation.reviewQueue.length;
    if (len === 0) {
      this.reviewIndex = 0;
      this.reviewBarExpanded = false;
    } else if (this.reviewIndex >= len) {
      this.reviewIndex = len - 1;
    }
    this.scheduleFacePollIfRunning(activityId, state);
  }

  async loadActivityFaceState(
    activityId: string,
    options: { autoStart?: boolean } = {}
  ): Promise<ActivityFaceState | null> {
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.faceStateSeq;
    try {
      const state = await this.deps.vault.query({
        op: 'getActivityFaceState',
        activityId,
      });
      if (
        generation !== this.deps.getVaultGeneration() ||
        seq !== this.faceStateSeq ||
        this.activeActivityId !== activityId
      ) {
        return null;
      }
      this.applyActivityFaceState(activityId, state);

      const status = state.evaluation.jobProgress.job?.status;
      if (
        options.autoStart &&
        this.hasAvailablePhotos &&
        state.eligibleForAnalysis &&
        state.evaluation.jobProgress.pendingPhotos > 0 &&
        status !== 'paused' &&
        status !== 'running'
      ) {
        return await this.startOrResumeFaceAnalysis(activityId);
      }
      return state;
    } catch {
      return null;
    }
  }

  async startOrResumeFaceAnalysis(activityId: string): Promise<ActivityFaceState | null> {
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.faceStateSeq;
    try {
      const state = await this.deps.vault.mutate({
        op: 'startActivityFaceAnalysis',
        activityId,
      });
      if (
        generation !== this.deps.getVaultGeneration() ||
        seq !== this.faceStateSeq ||
        this.activeActivityId !== activityId
      ) {
        return null;
      }
      this.applyActivityFaceState(activityId, state);
      return state;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && seq === this.faceStateSeq) {
        this.errorMessage = formatError(err);
      }
      return null;
    }
  }

  async pauseFaceAnalysis(activityId: string): Promise<ActivityFaceState | null> {
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.faceStateSeq;
    this.clearFacePollTimer();
    try {
      const state = await this.deps.vault.mutate({
        op: 'pauseActivityFaceAnalysis',
        activityId,
      });
      if (
        generation !== this.deps.getVaultGeneration() ||
        seq !== this.faceStateSeq ||
        this.activeActivityId !== activityId
      ) {
        return null;
      }
      this.applyActivityFaceState(activityId, state);
      return state;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && seq === this.faceStateSeq) {
        this.errorMessage = formatError(err);
      }
      return null;
    }
  }

  async acceptFaceChip(suggestion: ActivityFaceSuggestion): Promise<boolean> {
    const res = await this.runMutation(async (generation) => {
      const accepted = await this.deps.vault.mutate({
        op: 'acceptFaceMatch',
        input: {
          photoId: suggestion.photoId,
          studentId: suggestion.studentId,
          faceBox: suggestion.faceBox,
          source: 'face chip',
          rejectedCandidateStudentIds: [],
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.onReportsMayHaveChanged?.();
      if (generation === this.deps.getVaultGeneration() && this.activeActivityId) {
        await this.loadActivityDetail(this.activeActivityId);
      }
      if (generation === this.deps.getVaultGeneration() && accepted.addedReference) {
        this.deps.onFaceReferencesChanged?.();
      }
      return true;
    });
    return res === true;
  }

  async rejectFaceSuggestion(
    photoId: string,
    studentId: string,
    faceBox: NormalizedFaceBox
  ): Promise<boolean> {
    const res = await this.runMutation(async (generation) => {
      await this.deps.vault.mutate({
        op: 'rejectFaceSuggestion',
        input: {
          photoId,
          studentId,
          faceBox,
        },
      });
      if (generation === this.deps.getVaultGeneration() && this.activeActivityId) {
        await this.loadActivityFaceState(this.activeActivityId, { autoStart: false });
      }
      return true;
    });
    return res === true;
  }

  async acceptReviewCandidate(
    item: ActivityReviewQueueItem,
    studentId: string
  ): Promise<boolean> {
    const res = await this.runMutation(async (generation) => {
      const accepted = await this.deps.vault.mutate({
        op: 'acceptFaceMatch',
        input: {
          photoId: item.photoId,
          studentId,
          faceBox: item.faceBox,
          source: 'review queue',
          rejectedCandidateStudentIds: [],
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.onReportsMayHaveChanged?.();
      if (generation === this.deps.getVaultGeneration() && this.activeActivityId) {
        await this.loadActivityDetail(this.activeActivityId);
      }
      if (generation === this.deps.getVaultGeneration() && accepted.addedReference) {
        this.deps.onFaceReferencesChanged?.();
      }
      return true;
    });
    return res === true;
  }

  async acceptNotListedReview(
    item: ActivityReviewQueueItem,
    studentId: string
  ): Promise<boolean> {
    const rejectedIds = item.candidates
      .map((c) => c.studentId)
      .filter((id) => id !== studentId);
    const res = await this.runMutation(async (generation) => {
      const accepted = await this.deps.vault.mutate({
        op: 'acceptFaceMatch',
        input: {
          photoId: item.photoId,
          studentId,
          faceBox: item.faceBox,
          source: 'review queue',
          rejectedCandidateStudentIds: rejectedIds,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.onReportsMayHaveChanged?.();
      if (generation === this.deps.getVaultGeneration() && this.activeActivityId) {
        await this.loadActivityDetail(this.activeActivityId);
      }
      if (generation === this.deps.getVaultGeneration() && accepted.addedReference) {
        this.deps.onFaceReferencesChanged?.();
      }
      return true;
    });
    return res === true;
  }

  async dismissReviewFace(item: ActivityReviewQueueItem): Promise<boolean> {
    const res = await this.runMutation(async () => {
      await this.deps.vault.mutate({
        op: 'dismissFaceBox',
        input: {
          photoId: item.photoId,
          faceBox: item.faceBox,
        },
      });
      if (this.activeActivityId) {
        await this.loadActivityFaceState(this.activeActivityId, { autoStart: false });
      }
      return true;
    });
    return res === true;
  }

  async acceptAllPhotoFaceSuggestions(photoId: string): Promise<number> {
    const photo = this.activeActivityDetail?.photos.find((p) => p.id === photoId) ?? null;
    if (!photo || !isAvailablePhotoState(photo.fileState)) {
      return 0;
    }

    const existingTaggedIds = new Set(
      (this.tagsByPhotoId.get(photoId) ?? []).map((tag) => tag.studentId)
    );
    const suggestions = this.suggestionsByPhotoId.get(photoId) ?? [];
    const reviews = this.reviewByPhotoId.get(photoId) ?? [];
    const plan = planBatchAcceptPhotoFaces(suggestions, reviews, existingTaggedIds);
    const totalPlanned = plan.suggestionsToAccept.length + plan.reviewsToAccept.length;
    if (totalPlanned === 0) {
      return 0;
    }

    const acceptedCount = await this.runMutation(async (generation) => {
      let count = 0;
      let anyAddedReference = false;

      for (const suggestion of plan.suggestionsToAccept) {
        if (generation !== this.deps.getVaultGeneration()) {
          return count;
        }
        const accepted = await this.deps.vault.mutate({
          op: 'acceptFaceMatch',
          input: {
            photoId: suggestion.photoId,
            studentId: suggestion.studentId,
            faceBox: suggestion.faceBox,
            source: 'face chip',
            rejectedCandidateStudentIds: [],
          },
        });
        count += 1;
        if (accepted.addedReference) {
          anyAddedReference = true;
        }
      }

      for (const { review, studentId } of plan.reviewsToAccept) {
        if (generation !== this.deps.getVaultGeneration()) {
          return count;
        }
        const accepted = await this.deps.vault.mutate({
          op: 'acceptFaceMatch',
          input: {
            photoId: review.photoId,
            studentId,
            faceBox: review.faceBox,
            source: 'review queue',
            rejectedCandidateStudentIds: [],
          },
        });
        count += 1;
        if (accepted.addedReference) {
          anyAddedReference = true;
        }
      }

      if (generation !== this.deps.getVaultGeneration()) {
        return count;
      }

      await this.deps.onReportsMayHaveChanged?.();
      if (generation === this.deps.getVaultGeneration() && this.activeActivityId) {
        await this.loadActivityDetail(this.activeActivityId);
      }
      if (generation === this.deps.getVaultGeneration() && anyAddedReference) {
        this.deps.onFaceReferencesChanged?.();
      }
      if (generation === this.deps.getVaultGeneration() && count > 0) {
        const suffix =
          plan.skippedConflicts > 0
            ? ` (${plan.skippedConflicts} duplicate skipped)`
            : '';
        this.deps.notifyToast(
          `Accepted ${count} face ${count === 1 ? 'tag' : 'tags'}${suffix}`
        );
      }
      return count;
    });

    return acceptedCount ?? 0;
  }

  toggleReviewBar(): void {
    this.reviewBarExpanded = !this.reviewBarExpanded;
  }

  setReviewIndex(index: number): void {
    const len = this.reviewQueue.length;
    if (len === 0) {
      this.reviewIndex = 0;
      return;
    }
    this.reviewIndex = ((index % len) + len) % len;
  }
}
