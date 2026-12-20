<script lang="ts">
  import { Archive, ArrowLeft, Check, FolderInput, Plus, Trash2, Upload } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { PhotoActivity } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import CachedPhotoImage from './CachedPhotoImage.svelte';
  import FileDropOverlay from './FileDropOverlay.svelte';
  import PhotoActivityFormModal from './PhotoActivityFormModal.svelte';

  const classroom = useClassroomStore();
  const photos = classroom.photos;

  let targetActivityId = $state<string>('');
  let activeModal = $state<'newActivity' | 'delete' | null>(null);

  const selectedSet = $derived(new Set(photos.unassignedSelectedIds));
  const selectedCount = $derived(photos.unassignedSelectedIds.length);
  const allSelected = $derived(
    photos.unassignedPhotos.length > 0 && selectedCount === photos.unassignedPhotos.length
  );

  $effect(() => {
    const firstId = photos.activities[0]?.activity.id ?? '';
    if (!targetActivityId || !photos.activities.some((a) => a.activity.id === targetActivityId)) {
      targetActivityId = firstId;
    }
  });

  async function handleMoveToExisting() {
    if (!targetActivityId || selectedCount === 0) {
      return;
    }
    await photos.movePhotos([...photos.unassignedSelectedIds], targetActivityId);
  }

  async function handleCreatedActivityAndMove(created: PhotoActivity) {
    if (selectedCount > 0) {
      await photos.movePhotos([...photos.unassignedSelectedIds], created.id);
    }
  }

  async function handleConfirmDelete() {
    const ids = [...photos.unassignedSelectedIds];
    activeModal = null;
    await photos.deletePhotos(ids);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (
      activeModal === 'delete' &&
      event.key === 'Escape' &&
      !event.defaultPrevented &&
      !photos.isMutating
    ) {
      event.preventDefault();
      event.stopPropagation();
      activeModal = null;
    }
  }

  async function handleDropFiles(paths: string[]) {
    await photos.importPhotos(paths, null);
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<FileDropOverlay
  scopeLabel="Unassigned Photos"
  allowCommandMove={false}
  onDropFiles={(paths) => handleDropFiles(paths)}
/>

<div
  data-testid="unassigned-photos-view"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
>
  <!-- Toolbar -->
  <div
    class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-white px-5 py-3"
  >
    <div class="flex items-center gap-3">
      <button
        type="button"
        onclick={() => photos.closeUnassigned()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-50 hover:text-slate-900"
      >
        <ArrowLeft class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Back</span>
      </button>
      <div>
        <h2 class="text-sm font-semibold text-slate-900">
          Unassigned Photos ({photos.unassignedCount})
        </h2>
        <p class="text-[11px] text-slate-500">
          Select photos to file into an existing or new Photo Activity, or move them to Trash.
        </p>
      </div>
    </div>

    <div class="flex items-center gap-2">
      {#if photos.unassignedPhotos.length > 0}
        <button
          type="button"
          onclick={() => (allSelected ? photos.clearUnassignedSelection() : photos.selectAllUnassigned())}
          class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
        >
          {allSelected ? 'Clear Selection' : 'Select All'}
        </button>
      {/if}
      <button
        type="button"
        disabled={photos.isMutating}
        onclick={() => void photos.pickAndImportPhotos(null)}
        class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
      >
        <Upload class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Import Photos</span>
      </button>
    </div>
  </div>

  <!-- Batch action bar -->
  {#if selectedCount > 0}
    <div
      data-testid="unassigned-action-bar"
      class="flex flex-wrap items-center justify-between gap-3 border-b border-emerald-200 bg-emerald-50/70 px-5 py-2.5"
    >
      <span class="text-xs font-semibold text-emerald-900 tabular-nums">
        {selectedCount} photo{selectedCount === 1 ? '' : 's'} selected
      </span>

      <div class="flex flex-wrap items-center gap-2">
        {#if photos.activities.length > 0}
          <select
            aria-label="Destination Photo Activity"
            bind:value={targetActivityId}
            class="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-800"
          >
            {#each photos.activities as item (item.activity.id)}
              <option value={item.activity.id}>
                {item.activity.name} ({item.activity.activityDate})
              </option>
            {/each}
          </select>
          <button
            type="button"
            data-testid="unassigned-move-to-activity-button"
            disabled={photos.isMutating || !targetActivityId}
            onclick={() => void handleMoveToExisting()}
            class="inline-flex h-8 items-center gap-1.5 rounded-lg bg-slate-900 px-3 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
          >
            <FolderInput class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Move to Activity</span>
          </button>
        {/if}

        {#if classroom.activeClass && classroom.activeSemester}
          <button
            type="button"
            data-testid="unassigned-move-to-new-activity-button"
            disabled={photos.isMutating}
            onclick={() => (activeModal = 'newActivity')}
            class="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-semibold text-slate-700 hover:bg-slate-50 disabled:opacity-60"
          >
            <Plus class="h-3.5 w-3.5" aria-hidden="true" />
            <span>New Activity…</span>
          </button>
        {/if}

        <button
          type="button"
          data-testid="unassigned-delete-selected-button"
          disabled={photos.isMutating}
          onclick={() => (activeModal = 'delete')}
          class="inline-flex h-8 items-center gap-1.5 rounded-lg border border-rose-200 bg-white px-2.5 text-xs font-semibold text-rose-700 hover:bg-rose-50 disabled:opacity-60"
        >
          <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Move to Trash</span>
        </button>
      </div>
    </div>
  {/if}

  <!-- Grid -->
  <div class="flex-1 overflow-y-auto p-5">
    <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
      {#each photos.unassignedPhotos as photo (photo.id)}
        {@const checked = selectedSet.has(photo.id)}
        {@const isPruned = photo.fileState === 'pruned'}
        {@const imgUrl = photo.fileState === 'available' ? classroom.resolveMediaUrl(photo.relativePath) : ''}
        <button
          type="button"
          data-testid="unassigned-photo-card-{photo.id}"
          aria-pressed={checked}
          onclick={() => photos.toggleUnassignedSelection(photo.id)}
          class="group relative overflow-hidden rounded-xl border bg-white text-left transition {checked
            ? 'border-emerald-500 ring-2 ring-emerald-500/30'
            : 'border-slate-200 hover:border-slate-300'}"
        >
          <div class="relative aspect-square w-full overflow-hidden bg-slate-100">
            {#if isPruned}
              <div class="flex h-full flex-col items-center justify-center gap-1 bg-slate-100/90 px-2 text-center text-slate-500">
                <Archive class="h-4 w-4 text-slate-400" aria-hidden="true" />
                <span class="rounded-full bg-slate-200/80 px-1.5 py-0.5 text-[9px] font-semibold text-slate-600">
                  Archived externally
                </span>
              </div>
            {:else if imgUrl}
              <CachedPhotoImage
                relativePath={photo.relativePath}
                fallbackUrl={imgUrl}
                alt={photo.originalFilename}
                imgClass="h-full w-full object-cover"
              />
            {:else}
              <div class="flex h-full items-center justify-center text-xs text-slate-400">
                No preview
              </div>
            {/if}
            <span
              class="absolute top-2 left-2 flex h-5 w-5 items-center justify-center rounded-md border text-white transition {checked
                ? 'border-emerald-600 bg-emerald-600'
                : 'border-white/80 bg-slate-900/40 group-hover:bg-slate-900/60'}"
            >
              {#if checked}
                <Check class="h-3.5 w-3.5" aria-hidden="true" />
              {/if}
            </span>
          </div>
          <div class="truncate px-2.5 py-2 text-[11px] font-medium text-slate-700">
            {photo.originalFilename}
          </div>
        </button>
      {/each}
    </div>
  </div>
</div>

{#if activeModal === 'newActivity' && classroom.activeClass && classroom.activeSemester}
  <PhotoActivityFormModal
    mode="create"
    classId={classroom.activeClass.id}
    semesterId={classroom.activeSemester.id}
    onCreated={handleCreatedActivityAndMove}
    onClose={() => (activeModal = null)}
  />
{/if}

{#if activeModal === 'delete'}
  <div
    class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
  >
    <div
      use:focusTrap={{ trap: true }}
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="confirm-delete-unassigned-title"
      tabindex="-1"
      class="lv-modal-enter w-full max-w-md rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl"
    >
      <h3 id="confirm-delete-unassigned-title" class="text-sm font-semibold text-slate-900">
        Move {selectedCount} photo{selectedCount === 1 ? '' : 's'} to macOS Trash?
      </h3>
      <p class="mt-1.5 text-xs text-slate-600">
        These Unassigned Classroom Photos will be removed from Cubby and moved to macOS Trash where
        they can be restored if needed.
      </p>
      <div class="mt-4 flex items-center justify-end gap-2">
        <button
          type="button"
          onclick={() => (activeModal = null)}
          class="rounded-xl px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100"
        >
          Cancel
        </button>
        <button
          type="button"
          data-testid="confirm-delete-unassigned-button"
          onclick={() => void handleConfirmDelete()}
          class="rounded-xl bg-rose-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-rose-700"
        >
          Move to Trash
        </button>
      </div>
    </div>
  </div>
{/if}
