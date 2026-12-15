<script lang="ts">
  import {
    Archive,
    ArchiveRestore,
    CheckCircle2,
    FolderOpen,
    HardDrive,
    RefreshCw,
    Sparkles,
    Trash2,
  } from 'lucide-svelte';
  import { onDestroy, onMount } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import {
    buildStorageBarSegments,
    canExportSemesterArchive,
    canPruneSemesterPhotos,
    getSemesterUnprunedCount,
  } from '$lib/utils/classroomStorageDisplay';
  import { formatBytes } from '$lib/utils/format';
  import PruneSemesterModal from './PruneSemesterModal.svelte';
  import { tryUseSettingsTabGuard } from './SettingsModal.svelte';

  const classroom = useClassroomStore();
  const storage = classroom.storage;
  const registerTabGuard = tryUseSettingsTabGuard();

  const summary = $derived(storage.summary);
  const segments = $derived(summary ? buildStorageBarSegments(summary) : []);
  const semesterPhotosBytes = $derived(
    summary ? summary.semesters.reduce((acc, sem) => acc + sem.onDiskBytes, 0) : 0
  );

  onMount(() => {
    void storage.loadSummary();
  });

  const unregisterGuard = registerTabGuard?.({
    handleEscape: () => {
      if (storage.activePrunePreview) {
        if (!storage.isMutating) {
          storage.closePruneModal();
        }
        return true;
      }
      return false;
    },
  });

  onDestroy(() => {
    unregisterGuard?.();
    storage.closePruneModal();
  });
</script>

<div data-testid="classroom-storage-panel" class="space-y-5">
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div>
      <h3 class="text-sm font-semibold text-slate-900">Classroom Storage</h3>
      <p class="mt-0.5 text-xs text-slate-500">
        Inspect Vault storage by Semester, export external backups, prune old Semesters to macOS
        Trash, or clear the device-local Face Cache.
      </p>
    </div>
    <button
      type="button"
      disabled={storage.isLoading || storage.isMutating}
      onclick={() => void storage.loadSummary()}
      class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
    >
      <RefreshCw class="h-3.5 w-3.5 {storage.isLoading ? 'animate-spin' : ''}" aria-hidden="true" />
      <span>Refresh</span>
    </button>
  </div>

  {#if storage.errorMessage}
    <div
      role="alert"
      class="flex items-center justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-800"
    >
      <span>{storage.errorMessage}</span>
      <button
        type="button"
        onclick={() => storage.clearError()}
        class="font-semibold text-rose-700 hover:text-rose-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  {#if storage.isLoading && !summary}
    <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-6 text-center text-xs text-slate-500">
      Calculating Classroom Storage…
    </div>
  {:else if summary}
    <!-- Total Vault Storage & Breakdown Bar -->
    <div class="space-y-3 rounded-2xl border border-slate-200 bg-slate-50/60 p-4">
      <div class="flex flex-wrap items-baseline justify-between gap-2">
        <div class="flex items-center gap-2">
          <HardDrive class="h-4 w-4 text-slate-500" aria-hidden="true" />
          <span class="text-xs font-semibold text-slate-700">Total Vault Size</span>
        </div>
        <span
          data-testid="total-vault-storage-bytes"
          class="text-base font-bold tabular-nums text-slate-900"
        >
          {formatBytes(summary.totalVaultBytes)}
        </span>
      </div>

      <div
        data-testid="classroom-storage-breakdown-bar"
        class="flex h-3 w-full overflow-hidden rounded-full bg-slate-200"
      >
        {#each segments as seg (seg.id)}
          <div
            title="{seg.label}: {formatBytes(seg.bytes)}"
            style="width: {seg.percent}%"
            class="h-full {seg.colorClass} transition-all"
          ></div>
        {/each}
      </div>

      {#if segments.length > 0}
        <div class="flex flex-wrap gap-x-4 gap-y-1.5 text-[11px] text-slate-600">
          {#each segments as seg (seg.id)}
            <div class="flex items-center gap-1.5">
              <span class="h-2 w-2 rounded-full {seg.colorClass}"></span>
              <span>{seg.label}</span>
              <span class="font-semibold tabular-nums text-slate-800">
                {formatBytes(seg.bytes)}
              </span>
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <!-- Category Breakdown Grid -->
    <div class="grid gap-2.5 sm:grid-cols-2">
      <div
        data-testid="storage-category-semester-photos"
        class="flex items-center justify-between rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-xs"
      >
        <span class="font-medium text-slate-700">Semester Photos</span>
        <span class="font-semibold tabular-nums text-slate-900">
          {formatBytes(semesterPhotosBytes)}
        </span>
      </div>

      <div
        data-testid="storage-category-unassigned"
        class="flex items-center justify-between rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-xs"
      >
        <span class="font-medium text-slate-700">Unassigned Photos</span>
        <span class="font-semibold tabular-nums text-slate-900">
          {summary.unassignedPhotoCount} photo{summary.unassignedPhotoCount === 1 ? '' : 's'} ·
          {formatBytes(summary.unassignedBytes)}
        </span>
      </div>

      <div
        data-testid="storage-category-avatars-covers"
        class="flex items-center justify-between rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-xs"
      >
        <span class="font-medium text-slate-700">Avatars &amp; Covers</span>
        <span class="font-semibold tabular-nums text-slate-900">
          {formatBytes(summary.avatarsBytes + summary.coversBytes)}
        </span>
      </div>

      <div
        data-testid="storage-category-enrolments"
        class="flex items-center justify-between rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-xs"
      >
        <span class="font-medium text-slate-700">Enrolment Portraits</span>
        <span class="font-semibold tabular-nums text-slate-900">
          {formatBytes(summary.enrolmentsBytes)}
        </span>
      </div>

      <div
        data-testid="storage-category-assets-inbox"
        class="flex items-center justify-between rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-xs"
      >
        <span class="font-medium text-slate-700">Assets &amp; Inbox</span>
        <span class="font-semibold tabular-nums text-slate-900">
          {formatBytes(summary.assetsBytes + summary.inboxBytes)}
        </span>
      </div>

      <div
        data-testid="storage-category-vault-db"
        class="flex items-center justify-between rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-xs"
      >
        <span class="font-medium text-slate-700">Vault Database</span>
        <span class="font-semibold tabular-nums text-slate-900">
          {formatBytes(summary.vaultDbBytes)}
        </span>
      </div>
    </div>

    <!-- Per-Semester Breakdown Table -->
    <div class="space-y-2.5">
      <h4 class="text-xs font-semibold text-slate-800">Semesters</h4>

      {#if summary.semesters.length === 0}
        <div
          class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-4 text-center text-xs text-slate-500"
        >
          No Semesters created yet.
        </div>
      {:else}
        <ul
          data-testid="storage-semesters-list"
          class="divide-y divide-slate-100 rounded-xl border border-slate-200 bg-white"
        >
          {#each summary.semesters as sem (sem.semesterId)}
            {@const unprunedCount = getSemesterUnprunedCount(sem)}
            {@const canExport = canExportSemesterArchive(sem)}
            {@const canPrune = canPruneSemesterPhotos(sem)}
            <li
              data-testid="storage-semester-row-{sem.semesterId}"
              class="flex flex-wrap items-center justify-between gap-3 px-3.5 py-3"
            >
              <div class="min-w-0 space-y-0.5">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="truncate text-xs font-semibold text-slate-900">{sem.name}</span>
                  <span
                    class="inline-flex items-center rounded-full px-2 py-0.5 text-[10px] font-semibold {sem.archived
                      ? 'bg-slate-200 text-slate-700'
                      : 'bg-emerald-50 text-emerald-700'}"
                  >
                    {sem.archived ? 'Archived' : 'Active'}
                  </span>
                </div>
                <div class="text-[11px] tabular-nums text-slate-500">
                  {sem.totalPhotoCount} photo{sem.totalPhotoCount === 1 ? '' : 's'} ·
                  {sem.onDiskPhotoCount} on disk ({formatBytes(sem.onDiskBytes)})
                  {#if sem.prunedPhotoCount > 0}
                    · {sem.prunedPhotoCount} pruned
                  {/if}
                  {#if sem.offloadedPhotoCount > 0}
                    · {sem.offloadedPhotoCount} offloaded
                  {/if}
                </div>
              </div>

              <div class="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  disabled={storage.isMutating}
                  onclick={() => void storage.setSemesterArchived(sem.semesterId, !sem.archived)}
                  class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
                >
                  {#if sem.archived}
                    <ArchiveRestore class="h-3 w-3 text-emerald-600" aria-hidden="true" />
                    <span>Unarchive</span>
                  {:else}
                    <Archive class="h-3 w-3 text-slate-500" aria-hidden="true" />
                    <span>Archive</span>
                  {/if}
                </button>

                <button
                  type="button"
                  data-testid="export-archive-semester-{sem.semesterId}"
                  disabled={storage.isMutating || !canExport}
                  onclick={() =>
                    void storage.chooseFolderAndExportArchive(sem.semesterId, true)}
                  class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-700 transition hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-45"
                >
                  <FolderOpen class="h-3 w-3" aria-hidden="true" />
                  <span>Export Semester Archive…</span>
                </button>

                <button
                  type="button"
                  data-testid="export-prune-semester-{sem.semesterId}"
                  title={!sem.archived
                    ? 'Archive this Semester before pruning photos'
                    : unprunedCount === 0
                      ? 'All photos in this Semester are already pruned'
                      : 'Export backup and prune raw photos to Trash'}
                  disabled={storage.isMutating || !canPrune}
                  onclick={() => void storage.openPrunePreview(sem.semesterId)}
                  class="inline-flex items-center gap-1 rounded-lg border border-rose-200 bg-white px-2.5 py-1 text-[11px] font-semibold text-rose-700 transition hover:bg-rose-50 disabled:cursor-not-allowed disabled:opacity-45"
                >
                  <Trash2 class="h-3 w-3" aria-hidden="true" />
                  <span>Export &amp; Prune Photos…</span>
                </button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}

      {#if storage.lastArchiveExportResult && !storage.activePrunePreview}
        <div
          data-testid="panel-archive-export-result-banner"
          class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-emerald-200 bg-emerald-50/70 px-3.5 py-2.5 text-xs text-emerald-950"
        >
          <span class="font-medium">
            Exported {storage.lastArchiveExportResult.exportedPhotoCount} photo{storage.lastArchiveExportResult.exportedPhotoCount ===
            1
              ? ''
              : 's'} for {storage.lastArchiveExportResult.semesterName}.
          </span>
          <button
            type="button"
            onclick={() => void storage.revealArchiveExportInFinder()}
            class="inline-flex items-center gap-1 rounded-lg border border-emerald-300 bg-white px-2.5 py-1 text-[11px] font-semibold text-emerald-900 hover:bg-emerald-50"
          >
            <FolderOpen class="h-3 w-3" aria-hidden="true" />
            <span>Reveal in Finder</span>
          </button>
        </div>
      {/if}
    </div>

    <!-- Device-local Face Cache -->
    <div
      data-testid="storage-category-face-cache"
      class="space-y-2.5 rounded-2xl border border-slate-200 bg-white p-4"
    >
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="min-w-0">
          <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-900">
            <Sparkles class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
            <span>Device-Local Face Cache</span>
            <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-semibold tabular-nums text-slate-700">
              {formatBytes(summary.faceCacheBytes)}
            </span>
          </div>
          <p class="mt-0.5 text-[11px] text-slate-500">
            Stored strictly on this Mac outside your Vault. Clearing reclaims SQLite space without
            touching consent flags or Reference Galleries.
          </p>
        </div>

        <button
          type="button"
          data-testid="clear-local-face-cache-button"
          disabled={storage.isMutating}
          onclick={() => void storage.clearLocalFaceCache()}
          class="shrink-0 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
        >
          Clear Local Face Cache
        </button>
      </div>

      {#if storage.lastClearCacheResult}
        <div
          data-testid="clear-face-cache-result-banner"
          class="flex items-center gap-2 rounded-xl border border-emerald-200 bg-emerald-50/70 px-3 py-2 text-[11px] font-medium text-emerald-900"
        >
          <CheckCircle2 class="h-3.5 w-3.5 shrink-0 text-emerald-600" aria-hidden="true" />
          <span>
            Cleared {storage.lastClearCacheResult.deletedPhotoFaceCount} cached photo face{storage.lastClearCacheResult.deletedPhotoFaceCount ===
            1
              ? ''
              : 's'} and reclaimed {formatBytes(storage.lastClearCacheResult.bytesReclaimed)}.
          </span>
        </div>
      {/if}
    </div>
  {/if}
</div>

{#if storage.activePrunePreview}
  <PruneSemesterModal
    preview={storage.activePrunePreview}
    onClose={() => storage.closePruneModal()}
  />
{/if}
