import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, structuralEqual } from '$lib/store/storeUtils';
import type {
  ActivityFaceJobProgress,
  ActivityFaceState,
  ActivityFaceSuggestion,
  ActivityPhotoFaceBox,
  ActivityReviewQueueItem,
  NormalizedFaceBox,
  PhotoActivityDetail,
  PhotoTag,
} from '$lib/types';
import { isAvailablePhotoState } from '$lib/utils/classroomStorageDisplay';
import { planBatchAcceptPhotoFaces } from '$lib/utils/faceTaggingShortcuts';

export interface ClassroomFaceReviewDeps {
  vault: VaultClient;
  shell: DesktopShellAdapter;
  getVaultGeneration: () => number;
  getActiveActivityId: () => string | null;
  getActiveActivityDetail: () => PhotoActivityDetail | null;
  getTagsByPhotoId: () => Map<string, PhotoTag[]>;
  getHasAvailablePhotos: () => boolean;
  loadActivityDetail: (activityId: string) => Promise<void>;
  runMutation: <T>(fn: (generation: number) => Promise<T>) => Promise<T | null>;
  setErrorMessage: (message: string | null) => void;
  notifyToast: (message: string) => void;
  onFaceReferencesChanged?: () => void;
  onReportsMayHaveChanged?: () => Promise<void>;
}

export class ClassroomFaceReviewController {
  // On-device CoreML Face Analysis, Suggestions & Review Queue state
  activityFaceState = $state<ActivityFaceState | null>(null);
  reviewBarExpanded = $state<boolean>(false);
  reviewIndex = $state<number>(0);

  private faceStateSeq = 0;
  private facePollTimer: ReturnType<typeof setTimeout> | null = null;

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
      (this.deps.getActiveActivityDetail()?.photos ?? [])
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

  constructor(private readonly deps: ClassroomFaceReviewDeps) {}

  private clearFacePollTimer(): void {
    if (this.facePollTimer !== null) {
      clearTimeout(this.facePollTimer);
      this.facePollTimer = null;
    }
  }

  reset(options: { bumpSeq?: boolean } = {}): void {
    if (options.bumpSeq !== false) {
      this.faceStateSeq += 1;
    }
    this.clearFacePollTimer();
    this.activityFaceState = null;
    this.reviewBarExpanded = false;
    this.reviewIndex = 0;
  }

  beginFaceStateFetch(): number {
    return ++this.faceStateSeq;
  }

  applyFetchedFaceState(activityId: string, faceSeq: number, state: ActivityFaceState): void {
    if (faceSeq === this.faceStateSeq) {
      this.applyActivityFaceState(activityId, state);
    }
  }

  subscribeToFaceAnalysisUpdates(): () => void {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    void this.deps.shell
      .onFaceAnalysisUpdated((activityId) => {
        if (disposed || this.deps.getActiveActivityId() !== activityId) {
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
      this.deps.getActiveActivityId() !== activityId ||
      state.evaluation.jobProgress.job?.status !== 'running'
    ) {
      return;
    }
    const generation = this.deps.getVaultGeneration();
    this.facePollTimer = setTimeout(() => {
      this.facePollTimer = null;
      if (
        generation !== this.deps.getVaultGeneration() ||
        this.deps.getActiveActivityId() !== activityId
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
        this.deps.getActiveActivityId() !== activityId
      ) {
        return null;
      }
      this.applyActivityFaceState(activityId, state);

      const status = state.evaluation.jobProgress.job?.status;
      if (
        options.autoStart &&
        this.deps.getHasAvailablePhotos() &&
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
        this.deps.getActiveActivityId() !== activityId
      ) {
        return null;
      }
      this.applyActivityFaceState(activityId, state);
      return state;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && seq === this.faceStateSeq) {
        this.deps.setErrorMessage(formatError(err));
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
        this.deps.getActiveActivityId() !== activityId
      ) {
        return null;
      }
      this.applyActivityFaceState(activityId, state);
      return state;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && seq === this.faceStateSeq) {
        this.deps.setErrorMessage(formatError(err));
      }
      return null;
    }
  }

  async acceptFaceChip(suggestion: ActivityFaceSuggestion): Promise<boolean> {
    const res = await this.deps.runMutation(async (generation) => {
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
      const activeActivityId = this.deps.getActiveActivityId();
      if (generation === this.deps.getVaultGeneration() && activeActivityId) {
        await this.deps.loadActivityDetail(activeActivityId);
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
    const res = await this.deps.runMutation(async (generation) => {
      await this.deps.vault.mutate({
        op: 'rejectFaceSuggestion',
        input: {
          photoId,
          studentId,
          faceBox,
        },
      });
      const activeActivityId = this.deps.getActiveActivityId();
      if (generation === this.deps.getVaultGeneration() && activeActivityId) {
        await this.loadActivityFaceState(activeActivityId, { autoStart: false });
      }
      return true;
    });
    return res === true;
  }

  async acceptReviewCandidate(
    item: ActivityReviewQueueItem,
    studentId: string
  ): Promise<boolean> {
    const res = await this.deps.runMutation(async (generation) => {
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
      const activeActivityId = this.deps.getActiveActivityId();
      if (generation === this.deps.getVaultGeneration() && activeActivityId) {
        await this.deps.loadActivityDetail(activeActivityId);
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
    const res = await this.deps.runMutation(async (generation) => {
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
      const activeActivityId = this.deps.getActiveActivityId();
      if (generation === this.deps.getVaultGeneration() && activeActivityId) {
        await this.deps.loadActivityDetail(activeActivityId);
      }
      if (generation === this.deps.getVaultGeneration() && accepted.addedReference) {
        this.deps.onFaceReferencesChanged?.();
      }
      return true;
    });
    return res === true;
  }

  async dismissReviewFace(item: ActivityReviewQueueItem): Promise<boolean> {
    const res = await this.deps.runMutation(async () => {
      await this.deps.vault.mutate({
        op: 'dismissFaceBox',
        input: {
          photoId: item.photoId,
          faceBox: item.faceBox,
        },
      });
      const activeActivityId = this.deps.getActiveActivityId();
      if (activeActivityId) {
        await this.loadActivityFaceState(activeActivityId, { autoStart: false });
      }
      return true;
    });
    return res === true;
  }

  async acceptAllPhotoFaceSuggestions(photoId: string): Promise<number> {
    const photo = this.deps.getActiveActivityDetail()?.photos.find((p) => p.id === photoId) ?? null;
    if (!photo || !isAvailablePhotoState(photo.fileState)) {
      return 0;
    }

    const existingTaggedIds = new Set(
      (this.deps.getTagsByPhotoId().get(photoId) ?? []).map((tag) => tag.studentId)
    );
    const suggestions = this.suggestionsByPhotoId.get(photoId) ?? [];
    const reviews = this.reviewByPhotoId.get(photoId) ?? [];
    const plan = planBatchAcceptPhotoFaces(suggestions, reviews, existingTaggedIds);
    const totalPlanned = plan.suggestionsToAccept.length + plan.reviewsToAccept.length;
    if (totalPlanned === 0) {
      return 0;
    }

    const acceptedCount = await this.deps.runMutation(async (generation) => {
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
      const activeActivityId = this.deps.getActiveActivityId();
      if (generation === this.deps.getVaultGeneration() && activeActivityId) {
        await this.deps.loadActivityDetail(activeActivityId);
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
