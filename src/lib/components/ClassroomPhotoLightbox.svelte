<script lang="ts">
  import {
    Archive,
    Check,
    ChevronLeft,
    ChevronRight,
    FolderInput,
    Image,
    ScanFace,
    Star,
    Tag,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { isTextInputElement } from '$lib/commands/shortcuts';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ClassroomPhoto, PhotoActivityDetail } from '$lib/types';
  import {
    faceBoxOverlayStyle,
    formatMatchConfidencePercent,
    formatPhotoTagSourceLabel,
  } from '$lib/types/classroomCatalog';
  import { isAvailablePhotoState, isPrunedPhotoState } from '$lib/utils/classroomStorageDisplay';
  import {
    buildOrderedPendingFaces,
    filterRosterStudents,
    findAdjacentPendingPhotoId,
    planBatchAcceptPhotoFaces,
    resolveNextFocusedFaceId,
  } from '$lib/utils/faceTaggingShortcuts';
  import { focusTrap } from '$lib/utils/focusTrap';

  interface Props {
    photo: ClassroomPhoto;
    detail: PhotoActivityDetail;
    photosList: ClassroomPhoto[];
    initialFaceId?: string | null;
    onSelectPhoto: (photoId: string) => void;
    onClose: () => void;
  }

  let {
    photo,
    detail,
    photosList: visiblePhotos,
    initialFaceId = null,
    onSelectPhoto,
    onClose,
  }: Props = $props();

  const classroom = useClassroomStore();
  const photosStore = classroom.photos;
  const faceReview = photosStore.faceReview;

  let dialogEl = $state<HTMLDivElement | null>(null);
  let moveDestination = $state<string>('__unassigned__');
  let confirmingDelete = $state(false);
  let activeFaceId = $state<string | null>(null);
  let lastFocusedFaceIndex = $state(0);
  let lastPhotoId = $state<string | null>(null);
  let lightboxNotListedFaceId = $state<string | null>(null);
  let lightboxNotListedQuery = $state('');
  let notListedInputEl = $state<HTMLInputElement | null>(null);

  // The grid moves tagged photos to the end. Keep this visit's navigation
  // order, but use fresh records and drop photos removed from the activity.
  const openingOrder = untrack(() => visiblePhotos.map(item => item.id));
  const photosList = $derived.by(() => {
    const byId = new Map(detail.photos.map(item => [item.id, item]));
    const ids = new Set(openingOrder);
    for (const item of visiblePhotos) ids.add(item.id);
    return Array.from(ids, id => byId.get(id)).filter((item): item is ClassroomPhoto => !!item);
  });

  const photoIndex = $derived(photosList.findIndex((p) => p.id === photo.id));
  const prevPhoto = $derived(photoIndex > 0 ? photosList[photoIndex - 1] : null);
  const nextPhoto = $derived(
    photoIndex >= 0 && photoIndex < photosList.length - 1 ? photosList[photoIndex + 1] : null
  );

  const isPruned = $derived(isPrunedPhotoState(photo.fileState));
  const isAvailable = $derived(isAvailablePhotoState(photo.fileState));
  const imgUrl = $derived(isAvailable ? classroom.resolveMediaUrl(photo.relativePath) : '');
  const photoTags = $derived(photosStore.tagsByPhotoId.get(photo.id) ?? []);
  const taggedStudentIds = $derived(new Set(photoTags.map((t) => t.studentId)));
  const reportSelectedStudentIds = $derived(
    photosStore.reportSelectionsByPhotoId.get(photo.id) ?? new Set<string>()
  );

  const reportCandidateStudents = $derived.by(() => {
    const ids: string[] = [];
    const seen = new Set<string>();
    const filteredId = photosStore.filteredStudentId;
    if (filteredId) {
      seen.add(filteredId);
      ids.push(filteredId);
    }
    for (const tag of photoTags) {
      if (!seen.has(tag.studentId)) {
        seen.add(tag.studentId);
        ids.push(tag.studentId);
      }
    }
    for (const selectedId of reportSelectedStudentIds) {
      if (!seen.has(selectedId)) {
        seen.add(selectedId);
        ids.push(selectedId);
      }
    }
    return ids
      .map((id) => classroom.studentById.get(id))
      .filter((s): s is NonNullable<typeof s> => Boolean(s));
  });

  const photoSuggestions = $derived(
    isAvailable ? (faceReview.suggestionsByPhotoId.get(photo.id) ?? []) : []
  );
  const photoReviews = $derived(
    isAvailable ? (faceReview.reviewByPhotoId.get(photo.id) ?? []) : []
  );
  const pendingFaces = $derived(buildOrderedPendingFaces(photoSuggestions, photoReviews));
  const focusedFaceIndex = $derived(
    activeFaceId ? pendingFaces.findIndex((item) => item.faceId === activeFaceId) : -1
  );
  const focusedFace = $derived(
    focusedFaceIndex >= 0 ? pendingFaces[focusedFaceIndex] : (pendingFaces[0] ?? null)
  );
  const batchAcceptPlan = $derived(
    planBatchAcceptPhotoFaces(photoSuggestions, photoReviews, taggedStudentIds)
  );
  const batchAcceptCount = $derived(
    batchAcceptPlan.suggestionsToAccept.length + batchAcceptPlan.reviewsToAccept.length
  );
  const prevPendingPhotoId = $derived(
    findAdjacentPendingPhotoId(photosList, photoIndex, -1, faceReview.pendingFacePhotoIds)
  );
  const nextPendingPhotoId = $derived(
    findAdjacentPendingPhotoId(photosList, photoIndex, 1, faceReview.pendingFacePhotoIds)
  );
  const faceBoundTags = $derived(photoTags.filter((t) => t.faceBox !== null));
  const tagByStudentId = $derived.by(() => {
    const map = new Map<string, (typeof photoTags)[number]>();
    for (const tag of photoTags) {
      map.set(tag.studentId, tag);
    }
    return map;
  });

  const otherActivities = $derived(
    photosStore.activities.filter((a) => a.activity.id !== detail.activity.id)
  );

  function getNotListedStudentsForReview(review: (typeof photoReviews)[number]) {
    const candidateIds = new Set(review.candidates.map((c) => c.studentId));
    const eligible = detail.roster
      .map((entry) => classroom.studentById.get(entry.studentId))
      .filter(
        (stu): stu is NonNullable<typeof stu> =>
          stu !== undefined && !taggedStudentIds.has(stu.id) && !candidateIds.has(stu.id)
      );
    return filterRosterStudents(eligible, lightboxNotListedQuery);
  }

  function focusFace(faceId: string) {
    const idx = pendingFaces.findIndex((item) => item.faceId === faceId);
    if (idx >= 0) {
      activeFaceId = faceId;
      lastFocusedFaceIndex = idx;
    }
  }

  function closeNotListedPicker(restoreDialogFocus = false) {
    lightboxNotListedFaceId = null;
    lightboxNotListedQuery = '';
    if (restoreDialogFocus) {
      dialogEl?.focus();
    }
  }

  $effect(() => {
    // Reset local state when navigating to a different photo
    const currentId = photo.id;
    const requestedFaceId = initialFaceId;
    if (currentId !== lastPhotoId) {
      lastPhotoId = currentId;
      confirmingDelete = false;
      lightboxNotListedFaceId = null;
      lightboxNotListedQuery = '';
      lastFocusedFaceIndex = 0;
      activeFaceId = requestedFaceId;
    }
  });

  $effect(() => {
    // Reconcile active face focus when pendingFaces updates (auto-focus first or auto-advance)
    const nextId = resolveNextFocusedFaceId(pendingFaces, activeFaceId, lastFocusedFaceIndex);
    if (nextId !== activeFaceId) {
      activeFaceId = nextId;
    }
    if (nextId) {
      const nextIdx = pendingFaces.findIndex((item) => item.faceId === nextId);
      if (nextIdx >= 0) {
        lastFocusedFaceIndex = nextIdx;
      }
    } else {
      lastFocusedFaceIndex = 0;
    }
    if (
      lightboxNotListedFaceId &&
      !pendingFaces.some((item) => item.kind === 'review' && item.faceId === lightboxNotListedFaceId)
    ) {
      lightboxNotListedFaceId = null;
      lightboxNotListedQuery = '';
    }
    if (
      typeof document !== 'undefined' &&
      dialogEl &&
      (!document.activeElement || !dialogEl.contains(document.activeElement))
    ) {
      dialogEl.focus();
    }
  });

  $effect(() => {
    if (lightboxNotListedFaceId && notListedInputEl) {
      notListedInputEl.focus();
    }
  });

  function handleLightboxKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing || classroom.semesterReports.pendingFourthPhoto) {
      return;
    }

    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (lightboxNotListedFaceId !== null) {
        closeNotListedPicker(true);
        return;
      }
      if (confirmingDelete) {
        confirmingDelete = false;
        return;
      }
      onClose();
      return;
    }

    const inTextInput = isTextInputElement(event.target);

    // ⌘↵ (or Ctrl+Enter): Accept all remaining suggestions & #1 borderline candidates on this photo
    if (
      !inTextInput &&
      (event.metaKey || event.ctrlKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key === 'Enter'
    ) {
      if (!photosStore.isMutating && batchAcceptCount > 0) {
        event.preventDefault();
        event.stopPropagation();
        void faceReview.acceptAllPhotoFaceSuggestions(photo.id);
      }
      return;
    }

    if (inTextInput) {
      return;
    }

    const hasModifiers = event.metaKey || event.ctrlKey || event.altKey;
    if (hasModifiers) {
      return;
    }

    if (event.key === 'ArrowLeft') {
      if (event.shiftKey) {
        if (prevPendingPhotoId) {
          event.preventDefault();
          event.stopPropagation();
          onSelectPhoto(prevPendingPhotoId);
        }
      } else if (prevPhoto) {
        event.preventDefault();
        event.stopPropagation();
        onSelectPhoto(prevPhoto.id);
      }
      return;
    }

    if (event.key === 'ArrowRight') {
      if (event.shiftKey) {
        if (nextPendingPhotoId) {
          event.preventDefault();
          event.stopPropagation();
          onSelectPhoto(nextPendingPhotoId);
        }
      } else if (nextPhoto) {
        event.preventDefault();
        event.stopPropagation();
        onSelectPhoto(nextPhoto.id);
      }
      return;
    }

    if (pendingFaces.length === 0) {
      return;
    }

    if (event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      const baseIndex = focusedFaceIndex >= 0 ? focusedFaceIndex : 0;
      const step = event.shiftKey ? -1 : 1;
      const nextIndex = (baseIndex + step + pendingFaces.length) % pendingFaces.length;
      activeFaceId = pendingFaces[nextIndex].faceId;
      lastFocusedFaceIndex = nextIndex;
      if (lightboxNotListedFaceId !== null) {
        closeNotListedPicker(false);
      }
      dialogEl?.focus();
      return;
    }

    if (photosStore.isMutating || !focusedFace || event.shiftKey) {
      return;
    }

    const keyLower = event.key.toLowerCase();

    if (event.key === '1' || event.key === '2' || event.key === '3') {
      if (focusedFace.kind === 'suggestion') {
        if (event.key === '1') {
          event.preventDefault();
          event.stopPropagation();
          void faceReview.acceptFaceChip(focusedFace.suggestion);
        }
      } else {
        const candidate = focusedFace.review.candidates[Number(event.key) - 1];
        if (candidate) {
          event.preventDefault();
          event.stopPropagation();
          void faceReview.acceptReviewCandidate(focusedFace.review, candidate.studentId);
        }
      }
      return;
    }

    if (event.key === 'Enter' && focusedFace.kind === 'suggestion') {
      event.preventDefault();
      event.stopPropagation();
      void faceReview.acceptFaceChip(focusedFace.suggestion);
      return;
    }

    if (keyLower === 'x' || event.key === 'Backspace') {
      event.preventDefault();
      event.stopPropagation();
      if (focusedFace.kind === 'suggestion') {
        void faceReview.rejectFaceSuggestion(
          focusedFace.suggestion.photoId,
          focusedFace.suggestion.studentId,
          focusedFace.suggestion.faceBox
        );
      } else {
        void faceReview.dismissReviewFace(focusedFace.review);
      }
      return;
    }

    if (keyLower === 'n' && focusedFace.kind === 'review') {
      event.preventDefault();
      event.stopPropagation();
      if (lightboxNotListedFaceId === focusedFace.faceId) {
        closeNotListedPicker(true);
      } else {
        lightboxNotListedFaceId = focusedFace.faceId;
        lightboxNotListedQuery = '';
      }
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (dialogEl && event.target instanceof Node && dialogEl.contains(event.target)) {
      return;
    }
    handleLightboxKeydown(event);
  }

  function handleNotListedInputKeydown(
    event: KeyboardEvent,
    review: (typeof photoReviews)[number]
  ) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      closeNotListedPicker(true);
      return;
    }
    if (event.key === 'Enter' && !event.metaKey && !event.ctrlKey && !event.altKey) {
      const topMatch = getNotListedStudentsForReview(review)[0];
      if (topMatch && !photosStore.isMutating) {
        event.preventDefault();
        event.stopPropagation();
        closeNotListedPicker(true);
        void faceReview.acceptNotListedReview(review, topMatch.id);
      }
    }
  }

  async function handleMove() {
    const destId = moveDestination === '__unassigned__' ? null : moveDestination;
    await photosStore.movePhotos([photo.id], destId);
  }

  async function handleDelete() {
    confirmingDelete = false;
    await photosStore.deletePhotos([photo.id]);
  }
</script>

<svelte:window onkeydowncapture={handleWindowKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/75 p-4 backdrop-blur-xs"
>
  <div
    bind:this={dialogEl}
    use:focusTrap={{ trap: true }}
    onkeydown={handleLightboxKeydown}
    role="dialog"
    aria-modal="true"
    aria-labelledby="photo-lightbox-title"
    data-testid="classroom-photo-lightbox"
    tabindex="-1"
    class="lv-modal-enter flex h-[86vh] w-full max-w-5xl overflow-hidden rounded-2xl border border-slate-700/40 bg-white shadow-2xl focus:outline-none"
  >
    <!-- Image stage -->
    <div class="relative flex min-w-0 flex-1 items-center justify-center bg-slate-950 p-4">
      {#if prevPhoto}
        <button
          type="button"
          aria-label="Previous photo"
          onclick={() => onSelectPhoto(prevPhoto.id)}
          class="absolute left-3 z-10 flex h-9 w-9 items-center justify-center rounded-full bg-white/15 text-white transition hover:bg-white/25"
        >
          <ChevronLeft class="h-5 w-5" />
        </button>
      {/if}

      {#if isPruned}
        <div
          data-testid="lightbox-pruned-placeholder"
          class="flex max-w-sm flex-col items-center gap-2 rounded-2xl border border-slate-700/60 bg-slate-900/90 px-6 py-8 text-center text-slate-200"
        >
          <Archive class="h-8 w-8 text-slate-400" aria-hidden="true" />
          <span class="rounded-full bg-slate-800 px-2.5 py-0.5 text-xs font-semibold text-slate-200">
            Archived externally
          </span>
          <p class="text-xs text-slate-400">
            {photo.originalFilename} was exported and pruned from this Vault. Confirmed Photo Tags,
            Activity Roster counts, and Semester Report selections are preserved.
          </p>
        </div>
      {:else if imgUrl}
        <div
          data-testid="lightbox-image-stage"
          class="relative inline-flex max-h-full max-w-full items-center justify-center"
        >
          <img
            src={imgUrl}
            alt={photo.originalFilename}
            class="block max-h-[78vh] max-w-full rounded-lg object-contain"
          />

          <!-- Interactive Face Bounding Boxes Overlay -->
          {#each faceBoundTags as tag (tag.studentId)}
            {@const stu = classroom.studentById.get(tag.studentId)}
            {#if stu && tag.faceBox}
              <div
                data-testid="lightbox-face-box-tag-{stu.id}"
                style={faceBoxOverlayStyle(tag.faceBox)}
                class="pointer-events-none absolute rounded-md border-2 border-emerald-400 shadow-xs"
              >
                <span
                  class="absolute -bottom-5 left-0 whitespace-nowrap rounded bg-emerald-600 px-1.5 py-0.5 text-[10px] font-semibold text-white shadow-xs"
                >
                  {stu.shortName}
                </span>
              </div>
            {/if}
          {/each}

          {#each photoSuggestions as suggestion (suggestion.faceId)}
            {@const stu = classroom.studentById.get(suggestion.studentId)}
            {@const isFocused = focusedFace?.faceId === suggestion.faceId}
            {#if stu}
              <div
                data-testid="lightbox-face-box-suggestion-{stu.id}"
                data-focused={isFocused ? 'true' : 'false'}
                style={faceBoxOverlayStyle(suggestion.faceBox)}
                onclick={() => focusFace(suggestion.faceId)}
                role="presentation"
                class="absolute rounded-md border-2 border-dashed transition {isFocused
                  ? 'border-teal-200 bg-teal-400/20 ring-2 ring-teal-300/80'
                  : 'border-teal-300 bg-teal-400/10'}"
              >
                <div
                  class="absolute -bottom-6 left-0 flex items-center overflow-hidden rounded-full bg-teal-600 text-[10px] font-semibold text-white shadow-md"
                >
                  <button
                    type="button"
                    data-testid="lightbox-box-accept-{stu.id}"
                    disabled={photosStore.isMutating}
                    onclick={(e) => {
                      e.stopPropagation();
                      void faceReview.acceptFaceChip(suggestion);
                    }}
                    class="px-2 py-0.5 whitespace-nowrap hover:bg-teal-500 disabled:opacity-50"
                  >
                    {stu.shortName} ✓
                  </button>
                  <button
                    type="button"
                    data-testid="lightbox-box-reject-{stu.id}"
                    aria-label="Reject {stu.shortName} on photo"
                    disabled={photosStore.isMutating}
                    onclick={(e) => {
                      e.stopPropagation();
                      void faceReview.rejectFaceSuggestion(
                        suggestion.photoId,
                        suggestion.studentId,
                        suggestion.faceBox
                      );
                    }}
                    class="border-l border-teal-400/50 px-1.5 py-0.5 hover:bg-rose-600 disabled:opacity-50"
                  >
                    ×
                  </button>
                </div>
              </div>
            {/if}
          {/each}

          {#each photoReviews as review (review.faceId)}
            {@const isFocused = focusedFace?.faceId === review.faceId}
            {@const topCandidate = review.candidates[0]}
            {@const topStudent = topCandidate
              ? classroom.studentById.get(topCandidate.studentId)
              : undefined}
            <button
              type="button"
              data-testid="lightbox-face-box-review-{review.faceId}"
              data-focused={isFocused ? 'true' : 'false'}
              aria-label={topStudent
                ? `Review detected face (${topStudent.shortName}?)`
                : 'Review detected face'}
              style={faceBoxOverlayStyle(review.faceBox)}
              onclick={() => focusFace(review.faceId)}
              class="absolute rounded-md border-2 border-dashed transition {isFocused
                ? 'border-amber-300 bg-amber-400/25 ring-2 ring-amber-300/80'
                : 'border-amber-400 bg-amber-400/10 hover:bg-amber-400/20'}"
            >
              <span
                class="absolute -bottom-5 left-0 whitespace-nowrap rounded bg-amber-500 px-1.5 py-0.5 text-[10px] font-semibold text-slate-950 shadow-xs"
              >
                {topStudent ? `${topStudent.shortName}?` : '?'}
              </span>
            </button>
          {/each}
        </div>
      {:else}
        <div class="text-sm text-slate-400">Photo preview unavailable</div>
      {/if}

      {#if nextPhoto}
        <button
          type="button"
          aria-label="Next photo"
          onclick={() => onSelectPhoto(nextPhoto.id)}
          class="absolute right-3 z-10 flex h-9 w-9 items-center justify-center rounded-full bg-white/15 text-white transition hover:bg-white/25"
        >
          <ChevronRight class="h-5 w-5" />
        </button>
      {/if}

      <div
        class="absolute bottom-3 left-1/2 -translate-x-1/2 rounded-full bg-slate-900/80 px-3 py-1 text-[11px] font-medium text-slate-200 tabular-nums"
      >
        {photoIndex >= 0 ? `${photoIndex + 1} / ${photosList.length}` : ''}
      </div>
    </div>

    <!-- Side inspector panel -->
    <aside class="flex w-80 shrink-0 flex-col border-l border-slate-200 bg-white">
      <div class="flex items-center justify-between gap-2 border-b border-slate-200 px-4 py-3">
        <div class="min-w-0">
          <h2 id="photo-lightbox-title" class="truncate text-sm font-semibold text-slate-900">
            {photo.originalFilename}
          </h2>
          <p class="text-[11px] text-slate-500">{detail.activity.name}</p>
        </div>
        <button
          type="button"
          aria-label="Close lightbox"
          onclick={onClose}
          class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="flex-1 space-y-5 overflow-y-auto p-4">
        <!-- On-device Face Suggestions & Review for this Photo -->
        {#if pendingFaces.length > 0}
          <div
            data-testid="lightbox-face-suggestions"
            class="space-y-2.5 rounded-xl border border-emerald-200/80 bg-emerald-50/40 p-3"
          >
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-900">
                <ScanFace class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
                <span>Face Suggestions</span>
              </div>
              {#if batchAcceptCount > 0}
                <button
                  type="button"
                  data-testid="lightbox-accept-all-suggestions"
                  disabled={photosStore.isMutating}
                  onclick={() => void faceReview.acceptAllPhotoFaceSuggestions(photo.id)}
                  class="inline-flex items-center gap-1 rounded-md border border-emerald-300 bg-white px-2 py-0.5 text-[10px] font-semibold text-emerald-800 shadow-2xs transition hover:bg-emerald-50 disabled:opacity-50"
                >
                  <span>Accept all</span>
                  <kbd class="rounded bg-emerald-100/90 px-1 font-sans text-[9px] font-semibold text-emerald-900">⌘↵</kbd>
                </button>
              {/if}
            </div>

            <div class="space-y-2">
              {#each pendingFaces as faceItem, faceIdx (faceItem.faceId)}
                {@const isFocused = focusedFace?.faceId === faceItem.faceId}
                {#if faceItem.kind === 'suggestion'}
                  {@const suggestion = faceItem.suggestion}
                  {@const stu = classroom.studentById.get(suggestion.studentId)}
                  {#if stu}
                    <div
                      data-testid="lightbox-suggestion-item-{suggestion.faceId}"
                      data-focused={isFocused ? 'true' : 'false'}
                      onclick={() => focusFace(suggestion.faceId)}
                      role="presentation"
                      class="flex items-center justify-between gap-2 rounded-lg border bg-white p-2 transition {isFocused
                        ? 'border-emerald-400 ring-2 ring-emerald-300/70'
                        : 'border-emerald-200'}"
                    >
                      <span
                        class="inline-flex items-center overflow-hidden rounded-full border border-dashed border-emerald-400 bg-emerald-50/60 text-xs font-semibold text-emerald-900"
                      >
                        <button
                          type="button"
                          disabled={photosStore.isMutating}
                          onclick={(e) => {
                            e.stopPropagation();
                            void faceReview.acceptFaceChip(suggestion);
                          }}
                          class="inline-flex items-center gap-1 px-2.5 py-0.5 hover:bg-emerald-100 disabled:opacity-50"
                        >
                          {#if isFocused}
                            <kbd class="rounded bg-emerald-200/80 px-1 font-sans text-[9px] font-bold text-emerald-950">1</kbd>
                          {/if}
                          <span>{stu.shortName} ✓</span>
                        </button>
                        <button
                          type="button"
                          aria-label="Reject {stu.shortName} suggestion"
                          disabled={photosStore.isMutating}
                          onclick={(e) => {
                            e.stopPropagation();
                            void faceReview.rejectFaceSuggestion(
                              suggestion.photoId,
                              suggestion.studentId,
                              suggestion.faceBox
                            );
                          }}
                          class="inline-flex items-center gap-0.5 border-l border-emerald-200 px-1.5 py-0.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600 disabled:opacity-50"
                        >
                          <span>×</span>
                          {#if isFocused}
                            <kbd class="rounded bg-slate-100 px-1 font-sans text-[9px] font-semibold text-slate-500">X</kbd>
                          {/if}
                        </button>
                      </span>
                      <span class="text-[10px] font-medium text-slate-400 tabular-nums">
                        {faceIdx + 1}/{pendingFaces.length}
                      </span>
                    </div>
                  {/if}
                {:else}
                  {@const review = faceItem.review}
                  {@const filteredNotListed = getNotListedStudentsForReview(review)}
                  <div
                    data-testid="lightbox-review-item-{review.faceId}"
                    data-focused={isFocused ? 'true' : 'false'}
                    onclick={() => focusFace(review.faceId)}
                    role="presentation"
                    class="space-y-1.5 rounded-lg border bg-white p-2 transition {isFocused
                      ? 'border-amber-400 ring-2 ring-amber-300/80'
                      : 'border-amber-200'}"
                  >
                    <div class="flex items-center justify-between gap-2 text-[11px] font-semibold text-amber-950">
                      <span>Borderline face match</span>
                      <span class="text-[10px] font-medium text-slate-400 tabular-nums">
                        {faceIdx + 1}/{pendingFaces.length}
                      </span>
                    </div>
                    <div class="flex flex-wrap gap-1">
                      {#each review.candidates as cand, candIdx (cand.studentId)}
                        {@const stu = classroom.studentById.get(cand.studentId)}
                        {#if stu}
                          <button
                            type="button"
                            disabled={photosStore.isMutating}
                            onclick={(e) => {
                              e.stopPropagation();
                              void faceReview.acceptReviewCandidate(review, stu.id);
                            }}
                            class="inline-flex items-center gap-1 rounded-full border border-emerald-300 bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-900 hover:bg-emerald-100 disabled:opacity-50"
                          >
                            {#if isFocused && candIdx < 3}
                              <kbd class="rounded bg-emerald-200/80 px-1 font-sans text-[9px] font-bold text-emerald-950">{candIdx + 1}</kbd>
                            {/if}
                            <span>{stu.shortName} ({formatMatchConfidencePercent(cand.score)})</span>
                          </button>
                        {/if}
                      {/each}
                      <button
                        type="button"
                        data-testid="lightbox-not-listed-button-{review.faceId}"
                        disabled={photosStore.isMutating}
                        onclick={(e) => {
                          e.stopPropagation();
                          focusFace(review.faceId);
                          if (lightboxNotListedFaceId === review.faceId) {
                            closeNotListedPicker(false);
                          } else {
                            lightboxNotListedFaceId = review.faceId;
                            lightboxNotListedQuery = '';
                          }
                        }}
                        class="inline-flex items-center gap-1 rounded-full border border-slate-200 px-2 py-0.5 text-[11px] font-medium text-slate-700 hover:bg-slate-50"
                      >
                        <span>Not listed</span>
                        {#if isFocused}
                          <kbd class="rounded bg-slate-100 px-1 font-sans text-[9px] font-semibold text-slate-500">N</kbd>
                        {/if}
                      </button>
                      <button
                        type="button"
                        disabled={photosStore.isMutating}
                        onclick={(e) => {
                          e.stopPropagation();
                          void faceReview.dismissReviewFace(review);
                        }}
                        class="inline-flex items-center gap-1 rounded-full border border-slate-200 px-2 py-0.5 text-[11px] font-medium text-slate-500 hover:bg-rose-50 hover:text-rose-700"
                      >
                        <span>Dismiss</span>
                        {#if isFocused}
                          <kbd class="rounded bg-slate-100 px-1 font-sans text-[9px] font-semibold text-slate-500">X</kbd>
                        {/if}
                      </button>
                    </div>

                    {#if lightboxNotListedFaceId === review.faceId}
                      <div
                        data-testid="lightbox-not-listed-picker-{review.faceId}"
                        class="space-y-1.5 border-t border-slate-100 pt-1.5"
                      >
                        <input
                          bind:this={notListedInputEl}
                          bind:value={lightboxNotListedQuery}
                          type="text"
                          data-testid="lightbox-not-listed-search-{review.faceId}"
                          placeholder="Filter students… (↵ to tag)"
                          onkeydown={(e) => handleNotListedInputKeydown(e, review)}
                          class="w-full rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-[11px] text-slate-800 placeholder:text-slate-400 focus:border-emerald-400 focus:bg-white focus:outline-none"
                        />
                        <div class="flex flex-wrap gap-1">
                          {#if filteredNotListed.length === 0}
                            <span class="text-[10px] text-slate-400">No matching students.</span>
                          {:else}
                            {#each filteredNotListed as stu, idx (stu.id)}
                              <button
                                type="button"
                                data-testid="lightbox-not-listed-student-{stu.id}"
                                disabled={photosStore.isMutating}
                                onclick={(e) => {
                                  e.stopPropagation();
                                  closeNotListedPicker(true);
                                  void faceReview.acceptNotListedReview(review, stu.id);
                                }}
                                class="rounded-full border px-2 py-0.5 text-[10px] font-medium transition {idx === 0 && lightboxNotListedQuery.trim().length > 0
                                  ? 'border-emerald-400 bg-emerald-50 text-emerald-900'
                                  : 'border-slate-200 bg-slate-50 text-slate-700 hover:bg-emerald-50 hover:text-emerald-900'}"
                              >
                                {stu.shortName}
                              </button>
                            {/each}
                          {/if}
                        </div>
                      </div>
                    {/if}
                  </div>
                {/if}
              {/each}
            </div>

            {#if pendingFaces.length > 1}
              <p class="text-[10px] text-slate-500">
                <kbd class="rounded bg-white px-1 py-0.5 font-sans font-semibold text-slate-600 shadow-2xs">Tab</kbd>
                next face ·
                <kbd class="rounded bg-white px-1 py-0.5 font-sans font-semibold text-slate-600 shadow-2xs">⇧→</kbd>
                next pending photo
              </p>
            {/if}
          </div>
        {/if}

        <!-- Manual Photo Tags (never bumps photo_count) -->
        <div>
          <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-800">
            <Tag class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
            <span>Tagged Students</span>
          </div>
          <p class="mt-0.5 text-[11px] text-slate-500">
            Toggle Students in this photo. Manual coverage counts stay under your control.
          </p>
          <div data-testid="lightbox-student-tags" class="mt-2.5 flex flex-wrap gap-1.5">
            {#each detail.roster as entry (entry.studentId)}
              {@const student = classroom.studentById.get(entry.studentId)}
              {@const tag = tagByStudentId.get(entry.studentId)}
              {@const tagged = Boolean(tag)}
              {#if student}
                <button
                  type="button"
                  data-testid="lightbox-tag-toggle-{student.id}"
                  aria-pressed={tagged}
                  title={tag ? `Source: ${formatPhotoTagSourceLabel(tag.source)}` : undefined}
                  disabled={photosStore.isMutating}
                  onclick={() => void photosStore.toggleManualTag(photo.id, student.id)}
                  class="inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs font-medium transition disabled:opacity-60 {tagged
                    ? 'border-emerald-300 bg-emerald-50 text-emerald-800'
                    : 'border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50'}"
                >
                  {#if tagged}
                    <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
                  {/if}
                  <span>{student.shortName}</span>
                  {#if tag && tag.source !== 'manual'}
                    <span class="text-[9px] font-normal text-emerald-700/75">
                      · {formatPhotoTagSourceLabel(tag.source)}
                    </span>
                  {/if}
                </button>
              {/if}
            {/each}
          </div>
        </div>

        <!-- ★ Semester Report toggle (categorized Activities only) -->
        {#if detail.activity.category !== null}
          <div
            data-testid="lightbox-semester-report-section"
            class="border-t border-slate-100 pt-4"
          >
            <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-800">
              <Star class="h-3.5 w-3.5 text-amber-500" aria-hidden="true" />
              <span>Semester Report</span>
            </div>

            {#if classroom.semesterReports.errorMessage}
              <div
                role="alert"
                class="mt-2 rounded-lg border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-[11px] text-rose-800"
              >
                {classroom.semesterReports.errorMessage}
              </div>
            {/if}

            {#if reportCandidateStudents.length === 0}
              <p class="mt-1 text-[11px] text-slate-500">
                Tag a Student above to star this photo for their Semester Report.
              </p>
            {:else}
              <div class="mt-2 flex flex-wrap gap-1.5">
                {#each reportCandidateStudents as student (student.id)}
                  {@const starred = reportSelectedStudentIds.has(student.id)}
                  {@const starDisabled =
                    photosStore.isMutating ||
                    classroom.semesterReports.isMutating ||
                    (!starred && !isAvailable)}
                  <button
                    type="button"
                    data-testid="lightbox-report-star-{student.id}"
                    aria-pressed={starred}
                    disabled={starDisabled}
                    title={!starred && !isAvailable
                      ? 'Unavailable because photo is archived externally'
                      : undefined}
                    onclick={() =>
                      void classroom.semesterReports.toggleReportPhoto(
                        student.id,
                        photo.id,
                        starred,
                        {
                          studentName: student.shortName,
                          activityName: detail.activity.name,
                        }
                      )}
                    class="inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs font-medium transition disabled:opacity-60 {starred
                      ? 'border-amber-300 bg-amber-50 text-amber-900'
                      : 'border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50'}"
                  >
                    <Star
                      class="h-3 w-3 {starred ? 'fill-amber-400 text-amber-500' : 'text-slate-400'}"
                      aria-hidden="true"
                    />
                    <span>{student.shortName} · Semester Report</span>
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {/if}

        <!-- Set as Cover -->
        <div class="border-t border-slate-100 pt-4">
          <button
            type="button"
            data-testid="lightbox-set-cover-button"
            disabled={photosStore.isMutating || !isAvailable}
            title={!isAvailable ? 'Unavailable because photo is archived externally' : undefined}
            onclick={() => void photosStore.setCoverFromPhoto(detail.activity.id, photo.id)}
            class="flex w-full items-center justify-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50"
          >
            <Image class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
            <span>Set as Activity Cover</span>
          </button>
        </div>

        <!-- Move to Activity / Unassigned -->
        <div class="space-y-2 border-t border-slate-100 pt-4">
          <label for="lightbox-move-select" class="block text-xs font-semibold text-slate-700">
            Move Photo
          </label>
          <div class="flex gap-2">
            <select
              id="lightbox-move-select"
              bind:value={moveDestination}
              class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
            >
              <option value="__unassigned__">Unassigned</option>
              {#each otherActivities as item (item.activity.id)}
                <option value={item.activity.id}>{item.activity.name}</option>
              {/each}
            </select>
            <button
              type="button"
              data-testid="lightbox-move-button"
              disabled={photosStore.isMutating}
              onclick={() => void handleMove()}
              class="inline-flex shrink-0 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-50 disabled:opacity-60"
            >
              <FolderInput class="h-3.5 w-3.5" aria-hidden="true" />
              <span>Move</span>
            </button>
          </div>
        </div>

        <!-- Delete to Trash -->
        <div class="border-t border-slate-100 pt-4">
          {#if !confirmingDelete}
            <button
              type="button"
              data-testid="lightbox-delete-photo-button"
              disabled={photosStore.isMutating}
              onclick={() => (confirmingDelete = true)}
              class="flex w-full items-center justify-center gap-1.5 rounded-xl border border-rose-200 bg-white px-3 py-2 text-xs font-semibold text-rose-700 transition hover:bg-rose-50 disabled:opacity-60"
            >
              <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
              <span>Move Photo to Trash</span>
            </button>
          {:else}
            <div class="space-y-2 rounded-xl border border-rose-200 bg-rose-50/70 p-3">
              <p class="text-xs font-medium text-rose-900">
                Move this photo to macOS Trash?
              </p>
              <div class="flex items-center justify-end gap-2">
                <button
                  type="button"
                  onclick={() => (confirmingDelete = false)}
                  class="rounded-lg px-2.5 py-1 text-xs font-medium text-slate-600 hover:bg-white/80"
                >
                  Cancel
                </button>
                <button
                  type="button"
                  data-testid="lightbox-confirm-delete-button"
                  disabled={photosStore.isMutating}
                  onclick={() => void handleDelete()}
                  class="rounded-lg bg-rose-600 px-3 py-1 text-xs font-semibold text-white hover:bg-rose-700 disabled:opacity-60"
                >
                  Move to Trash
                </button>
              </div>
            </div>
          {/if}
        </div>
      </div>
    </aside>
  </div>
</div>
