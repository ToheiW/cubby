<script lang="ts">
  import {
    Check,
    ChevronLeft,
    ChevronRight,
    FolderInput,
    Image,
    Star,
    Tag,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ClassroomPhoto, PhotoActivityDetail } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';

  interface Props {
    photo: ClassroomPhoto;
    detail: PhotoActivityDetail;
    photosList: ClassroomPhoto[];
    onSelectPhoto: (photoId: string) => void;
    onClose: () => void;
  }

  let { photo, detail, photosList, onSelectPhoto, onClose }: Props = $props();

  const classroom = useClassroomStore();
  const photosStore = classroom.photos;

  let moveDestination = $state<string>('__unassigned__');
  let confirmingDelete = $state(false);

  const photoIndex = $derived(photosList.findIndex((p) => p.id === photo.id));
  const prevPhoto = $derived(photoIndex > 0 ? photosList[photoIndex - 1] : null);
  const nextPhoto = $derived(
    photoIndex >= 0 && photoIndex < photosList.length - 1 ? photosList[photoIndex + 1] : null
  );

  const imgUrl = $derived(photosStore.resolveMediaUrl(photo.relativePath));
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

  const otherActivities = $derived(
    photosStore.activities.filter((a) => a.activity.id !== detail.activity.id)
  );

  $effect(() => {
    // Reset local delete confirmation when changing photo
    void photo.id;
    confirmingDelete = false;
  });

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (confirmingDelete) {
        confirmingDelete = false;
        return;
      }
      onClose();
      return;
    }
    const target = event.target as HTMLElement | null;
    if (target && (target.tagName === 'INPUT' || target.tagName === 'SELECT' || target.tagName === 'TEXTAREA')) {
      return;
    }
    if (event.key === 'ArrowLeft' && prevPhoto) {
      event.preventDefault();
      onSelectPhoto(prevPhoto.id);
    } else if (event.key === 'ArrowRight' && nextPhoto) {
      event.preventDefault();
      onSelectPhoto(nextPhoto.id);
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

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/75 p-4 backdrop-blur-xs"
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="photo-lightbox-title"
    data-testid="classroom-photo-lightbox"
    tabindex="-1"
    class="lv-modal-enter flex h-[86vh] w-full max-w-5xl overflow-hidden rounded-2xl border border-slate-700/40 bg-white shadow-2xl"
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

      {#if imgUrl}
        <img
          src={imgUrl}
          alt={photo.originalFilename}
          class="max-h-full max-w-full rounded-lg object-contain"
        />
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
              {@const tagged = taggedStudentIds.has(entry.studentId)}
              {#if student}
                <button
                  type="button"
                  data-testid="lightbox-tag-toggle-{student.id}"
                  aria-pressed={tagged}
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
                  <button
                    type="button"
                    data-testid="lightbox-report-star-{student.id}"
                    aria-pressed={starred}
                    disabled={photosStore.isMutating || classroom.semesterReports.isMutating}
                    onclick={() =>
                      void photosStore.toggleReportPhoto(photo.id, student.id, {
                        studentName: student.shortName,
                        activityName: detail.activity.name,
                      })}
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
            disabled={photosStore.isMutating}
            onclick={() => void photosStore.setCoverFromPhoto(detail.activity.id, photo.id)}
            class="flex w-full items-center justify-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-60"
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
