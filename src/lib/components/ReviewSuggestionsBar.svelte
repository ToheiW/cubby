<script lang="ts">
  import {
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    Eye,
    Sparkles,
    UserCheck,
    X,
  } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import {
    faceBoxCropStyle,
    formatMatchConfidencePercent,
  } from '$lib/types/classroomCatalog';
  import CachedPhotoImage from './CachedPhotoImage.svelte';

  const classroom = useClassroomStore();
  const photosStore = classroom.photos;

  let notListedOpen = $state(false);

  const queue = $derived(photosStore.reviewQueue);
  const currentItem = $derived(
    queue.length > 0 ? queue[Math.min(photosStore.reviewIndex, queue.length - 1)] : null
  );
  const currentPhoto = $derived(
    currentItem
      ? (photosStore.activeActivityDetail?.photos.find((p) => p.id === currentItem.photoId) ?? null)
      : null
  );
  const currentPhotoUrl = $derived(
    currentPhoto ? photosStore.resolveMediaUrl(currentPhoto.relativePath) : ''
  );
  const currentPhotoTaggedIds = $derived(
    new Set((currentItem ? (photosStore.tagsByPhotoId.get(currentItem.photoId) ?? []) : []).map((t) => t.studentId))
  );
  const notListedOptions = $derived.by(() => {
    const detail = photosStore.activeActivityDetail;
    if (!detail || !currentItem) {
      return [];
    }
    const candidateIds = new Set(currentItem.candidates.map((c) => c.studentId));
    return detail.roster
      .map((entry) => classroom.studentById.get(entry.studentId))
      .filter(
        (stu): stu is NonNullable<typeof stu> =>
          stu !== undefined && !currentPhotoTaggedIds.has(stu.id) && !candidateIds.has(stu.id)
      );
  });

  // Reset inline `Not listed` picker whenever the active review face changes
  $effect(() => {
    void currentItem?.faceId;
    notListedOpen = false;
  });
</script>

{#if queue.length > 0 && currentItem}
  <div
    data-testid="review-suggestions-bar"
    class="border-b border-amber-200/80 bg-amber-50/70"
  >
    <!-- Collapsible header -->
    <div class="flex items-center justify-between gap-2 px-5 py-2">
      <button
        type="button"
        data-testid="review-suggestions-toggle"
        aria-expanded={photosStore.reviewBarExpanded}
        onclick={() => photosStore.toggleReviewBar()}
        class="flex min-w-0 flex-1 items-center gap-2 text-left text-xs font-semibold text-amber-950"
      >
        <Sparkles class="h-3.5 w-3.5 shrink-0 text-amber-600" aria-hidden="true" />
        <span>Review Suggestions ({queue.length})</span>
        <span class="hidden truncate font-normal text-amber-800/85 sm:inline">
          — borderline matches waiting for a quick pick
        </span>
      </button>

      <button
        type="button"
        aria-label={photosStore.reviewBarExpanded ? 'Collapse Review Suggestions' : 'Expand Review Suggestions'}
        onclick={() => photosStore.toggleReviewBar()}
        class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-semibold text-amber-900 hover:bg-amber-100/80"
      >
        <span>{photosStore.reviewBarExpanded ? 'Hide' : 'Review'}</span>
        {#if photosStore.reviewBarExpanded}
          <ChevronUp class="h-3.5 w-3.5" aria-hidden="true" />
        {:else}
          <ChevronDown class="h-3.5 w-3.5" aria-hidden="true" />
        {/if}
      </button>
    </div>

    <!-- Collapsible Review Card -->
    {#if photosStore.reviewBarExpanded}
      <div
        data-testid="review-suggestions-tray"
        class="border-t border-amber-200/70 bg-white/90 px-5 py-3"
      >
        <div class="flex flex-wrap items-center gap-4">
          <!-- Face crop thumbnail -->
          <div class="flex shrink-0 items-center gap-2.5">
            <button
              type="button"
              data-testid="review-face-crop"
              title="Open photo in Lightbox"
              onclick={() => photosStore.openLightbox(currentItem.photoId)}
              class="relative h-14 w-14 overflow-hidden rounded-xl border border-amber-300 bg-slate-100 shadow-2xs transition hover:ring-2 hover:ring-amber-400"
            >
              {#if currentPhotoUrl}
                <CachedPhotoImage
                  relativePath={currentPhoto?.relativePath}
                  fallbackUrl={currentPhotoUrl}
                  alt={currentPhoto?.originalFilename ?? 'Borderline face crop'}
                  bucket="inspector"
                  eager
                  imgStyle={faceBoxCropStyle(currentItem.faceBox)}
                  imgClass="h-full w-full object-cover"
                />
              {:else}
                <div class="flex h-full items-center justify-center text-[10px] text-slate-400">
                  Face
                </div>
              {/if}
            </button>

            <div class="text-[11px] text-slate-600">
              <div class="font-semibold text-slate-900">
                Who is this?
              </div>
              <div class="mt-0.5 flex items-center gap-1.5 text-[10px] text-slate-500 tabular-nums">
                <span>{photosStore.reviewIndex + 1} / {queue.length}</span>
                {#if queue.length > 1}
                  <button
                    type="button"
                    aria-label="Previous review face"
                    onclick={() => photosStore.setReviewIndex(photosStore.reviewIndex - 1)}
                    class="rounded p-0.5 hover:bg-slate-100"
                  >
                    <ChevronLeft class="h-3 w-3" />
                  </button>
                  <button
                    type="button"
                    aria-label="Next review face"
                    onclick={() => photosStore.setReviewIndex(photosStore.reviewIndex + 1)}
                    class="rounded p-0.5 hover:bg-slate-100"
                  >
                    <ChevronRight class="h-3 w-3" />
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => photosStore.openLightbox(currentItem.photoId)}
                  class="inline-flex items-center gap-0.5 font-medium text-slate-600 hover:text-slate-900"
                >
                  <Eye class="h-3 w-3" aria-hidden="true" />
                  <span>Photo</span>
                </button>
              </div>
            </div>
          </div>

          <!-- Top-3 candidate chips + Not listed + Dismiss -->
          <div class="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
            {#each currentItem.candidates as candidate (candidate.studentId)}
              {@const stu = classroom.studentById.get(candidate.studentId)}
              {#if stu}
                <button
                  type="button"
                  data-testid="review-candidate-{stu.id}"
                  disabled={photosStore.isMutating}
                  onclick={() => void photosStore.acceptReviewCandidate(currentItem, stu.id)}
                  class="inline-flex items-center gap-1.5 rounded-full border border-emerald-300 bg-emerald-50 px-3 py-1 text-xs font-semibold text-emerald-900 transition hover:bg-emerald-100 disabled:opacity-50"
                >
                  <UserCheck class="h-3 w-3 text-emerald-600" aria-hidden="true" />
                  <span>{stu.shortName}</span>
                  <span class="text-[10px] font-medium text-emerald-700/80 tabular-nums">
                    {formatMatchConfidencePercent(candidate.score)}
                  </span>
                </button>
              {/if}
            {/each}

            <button
              type="button"
              data-testid="review-not-listed-button"
              aria-expanded={notListedOpen}
              disabled={photosStore.isMutating}
              onclick={() => (notListedOpen = !notListedOpen)}
              class="inline-flex items-center rounded-full border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
            >
              Not listed
            </button>

            <button
              type="button"
              data-testid="review-dismiss-button"
              disabled={photosStore.isMutating}
              onclick={() => void photosStore.dismissReviewFace(currentItem)}
              class="inline-flex items-center gap-1 rounded-full border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-500 transition hover:border-rose-200 hover:bg-rose-50 hover:text-rose-700 disabled:opacity-50"
            >
              <X class="h-3 w-3" aria-hidden="true" />
              <span>Dismiss</span>
            </button>
          </div>
        </div>

        <!-- Inline manual roster picker for `Not listed` (rejects top-3 candidates) -->
        {#if notListedOpen}
          <div
            data-testid="review-not-listed-picker"
            class="mt-2.5 flex flex-wrap items-center gap-1.5 border-t border-slate-100 pt-2.5"
          >
            <span class="text-[11px] font-medium text-slate-500">Pick from roster:</span>
            {#if notListedOptions.length === 0}
              <span class="text-[11px] text-slate-400">
                All other rostered students are already tagged on this photo.
              </span>
            {:else}
              {#each notListedOptions as stu (stu.id)}
                <button
                  type="button"
                  data-testid="review-not-listed-student-{stu.id}"
                  disabled={photosStore.isMutating}
                  onclick={() => void photosStore.acceptNotListedReview(currentItem, stu.id)}
                  class="rounded-full border border-slate-200 bg-slate-50 px-2.5 py-0.5 text-xs font-medium text-slate-700 transition hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-900 disabled:opacity-50"
                >
                  {stu.shortName}
                </button>
              {/each}
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  </div>
{/if}
