<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    Download,
    FolderOpen,
    Info,
    Loader2,
    X,
  } from 'lucide-svelte';
  import { useTimetableStore } from '$lib/context/appContext';
  import { getBundleSizeTierMeta } from '$lib/utils/bundleTier';
  import { formatBytes } from '$lib/utils/format';

  interface Props {
    section: 'controls' | 'banners';
  }

  let { section }: Props = $props();

  const timetable = useTimetableStore();

  const tierMeta = $derived(getBundleSizeTierMeta(timetable.bundleSizeTier));

  const activeMissingWarnings = $derived(
    timetable.lastExport && timetable.lastExport.missingAssets.length > 0
      ? timetable.lastExport.missingAssets
      : timetable.bundleEstimate.missingAssets
  );
</script>

{#if section === 'controls'}
  <div class="flex flex-wrap items-center gap-2">
    {#if timetable.excludedInactiveItemCount > 0}
      <span
        data-testid="timetable-excluded-items-notice"
        title="Items on Days Off or hidden rows are excluded from weekly Bundle export."
        class="inline-flex items-center gap-1 rounded-lg border border-amber-200/90 bg-amber-50 px-2 py-1 text-[11px] font-medium text-amber-800"
      >
        <Info class="h-3 w-3 shrink-0 text-amber-600" aria-hidden="true" />
        <span>
          {timetable.excludedInactiveItemCount}
          {timetable.excludedInactiveItemCount === 1 ? 'item' : 'items'} on Day Off / hidden rows skipped
        </span>
      </span>
    {/if}

    {#if timetable.hasExportableItems}
      <div
        data-testid="timetable-bundle-size-indicator"
        data-tier={timetable.bundleSizeTier}
        title={tierMeta.hint}
        class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] transition {tierMeta.containerClass}"
      >
        <span class="font-semibold tabular-nums">
          Est. {formatBytes(timetable.bundleEstimate.totalBytes)}
        </span>
        <span class="rounded-full px-1.5 py-0.5 text-[10px] font-semibold {tierMeta.badgeClass}">
          {tierMeta.label}
        </span>
      </div>
    {/if}

    <!-- Never disabled by > 200 MB advisory warning -->
    <button
      type="button"
      disabled={!timetable.hasExportableItems || timetable.isExporting}
      onclick={() => void timetable.exportWeekBundle()}
      class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-emerald-700 disabled:cursor-not-allowed disabled:opacity-50"
    >
      {#if timetable.isExporting}
        <Loader2 class="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
        <span>Exporting…</span>
      {:else}
        <Download class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Export Week as Bundle</span>
      {/if}
    </button>
  </div>
{:else if activeMissingWarnings.length > 0 || timetable.exportError || timetable.lastExport}
  <div class="shrink-0 space-y-2 border-b border-slate-200/80 bg-white/90 px-6 py-2.5">
    {#if activeMissingWarnings.length > 0}
      <div
        role="alert"
        data-testid="timetable-bundle-missing-warnings"
        class="flex flex-wrap items-start gap-2 rounded-xl border border-amber-300 bg-amber-50 px-3 py-2 text-xs text-amber-900"
      >
        <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600" aria-hidden="true" />
        <div class="min-w-0 flex-1">
          <span class="font-semibold">
            {activeMissingWarnings.length} missing
            {activeMissingWarnings.length === 1 ? 'file' : 'files'} skipped on export:
          </span>
          <span class="ml-1 text-[11px] text-amber-800">
            {#each activeMissingWarnings as warning, idx (`${warning.lessonId}:${warning.assetId}:${idx}`)}
              {#if idx > 0}, {/if}
              <span class="font-medium">{warning.filename}</span>
              <span class="opacity-75">
                {#if warning.assetGroupTitle}
                  ({warning.lessonTitle} · {warning.assetGroupTitle})
                {:else}
                  ({warning.lessonTitle})
                {/if}
              </span>
            {/each}
          </span>
        </div>
      </div>
    {/if}

    {#if timetable.exportError}
      <div
        role="alert"
        data-testid="timetable-bundle-export-error"
        class="flex items-start justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
      >
        <span>{timetable.exportError}</span>
        <button
          type="button"
          onclick={() => timetable.clearExportError()}
          class="shrink-0 font-semibold text-rose-700 hover:text-rose-900"
        >
          Dismiss
        </button>
      </div>
    {/if}

    {#if timetable.lastExport}
      <div
        role="status"
        data-testid="timetable-bundle-export-success"
        class="flex items-center justify-between gap-3 rounded-xl border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs text-emerald-900"
      >
        <div class="flex min-w-0 flex-wrap items-center gap-2">
          <CheckCircle2 class="h-3.5 w-3.5 shrink-0 text-emerald-600" aria-hidden="true" />
          <span class="font-semibold" title={timetable.lastExport.zipFilename}>
            Exported {timetable.lastExport.zipFilename}
          </span>
          <span class="text-[11px] text-emerald-700">
            {#if timetable.lastExportRevealed}
              Saved to Downloads &amp; revealed in Finder.
            {:else}
              Saved to Downloads.
            {/if}
          </span>
          <button
            type="button"
            onclick={() => void timetable.revealLastExport()}
            class="inline-flex items-center gap-1 rounded-md border border-emerald-300/80 bg-white px-2 py-0.5 text-[11px] font-medium text-emerald-800 transition hover:bg-emerald-100/60"
          >
            <FolderOpen class="h-3 w-3 shrink-0" aria-hidden="true" />
            <span>Reveal in Finder</span>
          </button>
        </div>
        <button
          type="button"
          aria-label="Dismiss export notification"
          onclick={() => timetable.dismissExportResult()}
          class="shrink-0 rounded p-0.5 text-emerald-700 hover:bg-emerald-100"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
    {/if}
  </div>
{/if}
