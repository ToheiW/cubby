<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    FolderOpen,
    ShieldCheck,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { PruneSemesterPreview, PruneSemesterScope } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { formatBytes } from '$lib/utils/format';

  interface Props {
    preview: PruneSemesterPreview;
    onClose: () => void;
  }

  let { preview, onClose }: Props = $props();

  const classroom = useClassroomStore();
  const storage = classroom.storage;

  let step = $state<1 | 2>(1);
  let includeSemesterReports = $state(true);
  let selectedScope = $state<PruneSemesterScope>('allPhotos');

  const exportResult = $derived(
    storage.lastArchiveExportResult?.semesterId === preview.semesterId
      ? storage.lastArchiveExportResult
      : null
  );

  const selectedPhotoCount = $derived(
    selectedScope === 'allPhotos' ? preview.allPhotosCount : preview.unselectedPhotosCount
  );
  const selectedBytes = $derived(
    selectedScope === 'allPhotos' ? preview.allPhotosBytes : preview.unselectedPhotosBytes
  );
  const selectedFaceRefCount = $derived(
    selectedScope === 'allPhotos'
      ? preview.allPhotoBackedFaceReferenceCount
      : preview.unselectedPhotoBackedFaceReferenceCount
  );

  async function handleExportArchive() {
    await storage.chooseFolderAndExportArchive(preview.semesterId, includeSemesterReports);
  }

  async function handleConfirmPrune() {
    if (selectedPhotoCount === 0) {
      return;
    }
    const res = await storage.pruneSemesterPhotos(preview.semesterId, selectedScope);
    if (res) {
      onClose();
    }
  }
</script>

<div
  class="lv-backdrop-enter fixed inset-0 z-60 flex items-center justify-center bg-slate-950/55 p-4 backdrop-blur-[2px]"
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="prune-semester-modal-title"
    data-testid="prune-semester-modal"
    tabindex="-1"
    class="lv-modal-enter flex max-h-[88vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <header class="flex items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
      <div>
        <div class="text-[11px] font-semibold uppercase tracking-wide text-slate-400">
          Step {step} of 2
        </div>
        <h2 id="prune-semester-modal-title" class="text-base font-semibold text-slate-900">
          Export &amp; Prune Photos — {preview.semesterName}
        </h2>
      </div>
      <button
        type="button"
        aria-label="Close Export & Prune modal"
        disabled={storage.isMutating}
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 disabled:opacity-50"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <div class="flex-1 space-y-4 overflow-y-auto p-5">
      {#if storage.errorMessage}
        <div
          role="alert"
          class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-800"
        >
          {storage.errorMessage}
        </div>
      {/if}

      {#if step === 1}
        <div class="space-y-4">
          <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5 text-xs text-slate-600">
            <p class="font-semibold text-slate-900">Back up this Semester before pruning</p>
            <p class="mt-1">
              Export copies all {preview.allPhotosCount} non-pruned photo{preview.allPhotosCount ===
              1
                ? ''
                : 's'} ({formatBytes(preview.allPhotosBytes)}) into organized Activity folders outside
              your Vault.
            </p>
          </div>

          <label
            class="flex cursor-pointer items-start gap-2.5 rounded-xl border border-slate-200 bg-white px-3.5 py-3 text-xs"
          >
            <input
              type="checkbox"
              bind:checked={includeSemesterReports}
              disabled={storage.isMutating}
              class="mt-0.5 accent-emerald-600"
            />
            <div>
              <div class="font-semibold text-slate-900">Include Semester Reports</div>
              <div class="mt-0.5 text-[11px] text-slate-500">
                Also copies selected Semester Photo Reports into
                <code class="rounded bg-slate-100 px-1 py-0.5">Semester Reports/</code> inside the
                archive folder.
              </div>
            </div>
          </label>

          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              data-testid="export-archive-step1-button"
              disabled={storage.isMutating}
              onclick={() => void handleExportArchive()}
              class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60"
            >
              <FolderOpen class="h-3.5 w-3.5" aria-hidden="true" />
              <span>{storage.isMutating ? 'Exporting…' : 'Export Semester Archive to Folder…'}</span>
            </button>

            <button
              type="button"
              data-testid="skip-export-to-prune-button"
              disabled={storage.isMutating}
              onclick={() => (step = 2)}
              class="rounded-xl px-3 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 disabled:opacity-50"
            >
              Skip export — I already have a backup
            </button>
          </div>

          {#if exportResult}
            <div
              data-testid="archive-export-result-banner"
              class="space-y-2.5 rounded-xl border {exportResult.missingFilenames.length > 0
                ? 'border-amber-200 bg-amber-50/70'
                : 'border-emerald-200 bg-emerald-50/70'} p-3.5"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2 text-xs font-semibold text-slate-900">
                  {#if exportResult.missingFilenames.length > 0}
                    <AlertTriangle class="h-4 w-4 text-amber-600" aria-hidden="true" />
                  {:else}
                    <CheckCircle2 class="h-4 w-4 text-emerald-600" aria-hidden="true" />
                  {/if}
                  <span>
                    Exported {exportResult.exportedPhotoCount} photo{exportResult.exportedPhotoCount ===
                    1
                      ? ''
                      : 's'} ({formatBytes(exportResult.exportedBytes)})
                    {#if exportResult.exportedReportPhotoCount > 0}
                      · {exportResult.exportedReportPhotoCount} report photo{exportResult.exportedReportPhotoCount ===
                      1
                        ? ''
                        : 's'}
                    {/if}
                  </span>
                </div>

                <button
                  type="button"
                  data-testid="reveal-archive-export-button"
                  onclick={() => void storage.revealArchiveExportInFinder(exportResult)}
                  class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 hover:bg-slate-50"
                >
                  <FolderOpen class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
                  <span>Reveal in Finder</span>
                </button>
              </div>

              {#if exportResult.warnings.length > 0}
                <ul class="list-disc space-y-0.5 pl-4 text-[11px] text-amber-900">
                  {#each exportResult.warnings as warning, idx (idx)}
                    <li>{warning}</li>
                  {/each}
                </ul>
              {/if}

              <div class="flex justify-end pt-1">
                <button
                  type="button"
                  data-testid="continue-to-prune-step2-button"
                  onclick={() => (step = 2)}
                  class="rounded-xl bg-emerald-700 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-800"
                >
                  Continue to Prune →
                </button>
              </div>
            </div>
          {/if}
        </div>
      {:else}
        <div class="space-y-4">
          <fieldset class="space-y-2.5">
            <legend class="text-xs font-semibold text-slate-800">Choose what to prune</legend>

            <label
              class="flex cursor-pointer items-start justify-between gap-3 rounded-xl border px-3.5 py-3 transition {selectedScope ===
              'allPhotos'
                ? 'border-emerald-500 bg-emerald-50/50'
                : 'border-slate-200 bg-white hover:border-slate-300'}"
            >
              <div class="flex items-start gap-2.5">
                <input
                  type="radio"
                  name="prune-semester-scope"
                  value="allPhotos"
                  data-testid="prune-scope-allPhotos"
                  checked={selectedScope === 'allPhotos'}
                  disabled={storage.isMutating}
                  onchange={() => (selectedScope = 'allPhotos')}
                  class="mt-0.5 accent-emerald-600"
                />
                <div>
                  <div class="text-xs font-semibold text-slate-900">
                    Prune all photos in this Semester
                  </div>
                  <div class="mt-0.5 text-[11px] text-slate-500">
                    Moves every raw photo file in {preview.semesterName} to macOS Trash and syncs the
                    tombstone across devices.
                  </div>
                </div>
              </div>
              <span
                class="shrink-0 rounded-full bg-slate-100 px-2.5 py-0.5 text-[11px] font-semibold tabular-nums text-slate-700"
              >
                {preview.allPhotosCount} · {formatBytes(preview.allPhotosBytes)}
              </span>
            </label>

            <label
              class="flex items-start justify-between gap-3 rounded-xl border px-3.5 py-3 transition {preview.unselectedPhotosCount ===
              0
                ? 'cursor-not-allowed border-slate-200 bg-slate-50 opacity-55'
                : selectedScope === 'keepReportSelections'
                  ? 'cursor-pointer border-emerald-500 bg-emerald-50/50'
                  : 'cursor-pointer border-slate-200 bg-white hover:border-slate-300'}"
            >
              <div class="flex items-start gap-2.5">
                <input
                  type="radio"
                  name="prune-semester-scope"
                  value="keepReportSelections"
                  data-testid="prune-scope-keepReportSelections"
                  checked={selectedScope === 'keepReportSelections'}
                  disabled={storage.isMutating || preview.unselectedPhotosCount === 0}
                  onchange={() => (selectedScope = 'keepReportSelections')}
                  class="mt-0.5 accent-emerald-600"
                />
                <div>
                  <div class="text-xs font-semibold text-slate-900">
                    Prune unselected photos only (keep Semester Report Selections)
                  </div>
                  <div class="mt-0.5 text-[11px] text-slate-500">
                    Keeps {preview.reportSelectedPhotoCount} starred report photo{preview.reportSelectedPhotoCount ===
                    1
                      ? ''
                      : 's'} ({formatBytes(preview.reportSelectedOnDiskBytes)}) in your Vault while
                    pruning the rest.
                  </div>
                </div>
              </div>
              <span
                class="shrink-0 rounded-full bg-slate-100 px-2.5 py-0.5 text-[11px] font-semibold tabular-nums text-slate-700"
              >
                {preview.unselectedPhotosCount} · {formatBytes(preview.unselectedPhotosBytes)}
              </span>
            </label>
          </fieldset>

          <div
            data-testid="prune-face-refs-notice"
            class="flex items-start gap-2.5 rounded-xl border border-amber-200 bg-amber-50/70 px-3.5 py-3 text-xs text-amber-950"
          >
            <ShieldCheck class="mt-0.5 h-4 w-4 shrink-0 text-amber-700" aria-hidden="true" />
            <div class="space-y-1">
              <p class="font-semibold">
                {selectedFaceRefCount} photo-backed face reference{selectedFaceRefCount === 1
                  ? ''
                  : 's'} will be removed
              </p>
              <p class="text-[11px] text-amber-900/90">
                Enrolment portraits, confirmed Photo Tags, Activity Roster counts, and Semester
                Report Selections stay completely intact across Mac and iPhone.
              </p>
            </div>
          </div>

          <div class="flex items-center justify-between gap-2 pt-1">
            <button
              type="button"
              disabled={storage.isMutating}
              onclick={() => (step = 1)}
              class="rounded-xl px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100 disabled:opacity-50"
            >
              ← Back
            </button>

            <div class="flex items-center gap-2">
              <button
                type="button"
                disabled={storage.isMutating}
                onclick={onClose}
                class="rounded-xl px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100 disabled:opacity-50"
              >
                Cancel
              </button>
              <button
                type="button"
                data-testid="confirm-prune-semester-button"
                disabled={storage.isMutating || selectedPhotoCount === 0}
                onclick={() => void handleConfirmPrune()}
                class="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-rose-700 disabled:opacity-50"
              >
                <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
                <span>
                  {storage.isMutating
                    ? 'Moving to Trash…'
                    : `Move ${selectedPhotoCount} Photo${selectedPhotoCount === 1 ? '' : 's'} to Trash (${formatBytes(selectedBytes)})`}
                </span>
              </button>
            </div>
          </div>
        </div>
      {/if}
    </div>
  </div>
</div>
