<script lang="ts">
  import {
    AlertTriangle,
    BookOpen,
    CheckCircle2,
    Download,
    FolderOpen,
    Info,
    Loader2,
    Package,
    X,
  } from 'lucide-svelte';
  import {
    useAssetInspector,
    useTimetableStore,
    useLessonEditor,
    useVaultStore,
  } from '$lib/context/appContext';
  import type { Asset, AssetGroup, MissingAssetWarning } from '$lib/types';
  import { getBundleSizeTierMeta } from '$lib/utils/bundleTier';
  import { formatBytes } from '$lib/utils/format';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';

  interface Props {
    section: 'controls' | 'banners';
    propsPopoverOpen?: boolean;
  }

  let { section, propsPopoverOpen = $bindable(false) }: Props = $props();

  const vaultStore = useVaultStore();
  const lessonEditor = useLessonEditor();
  const inspector = useAssetInspector();
  const timetable = useTimetableStore();

  const DIRECT_ASSET_OWNER_IDS = new Set(['timetable-assets', 'unscheduled-assets']);

  function findPlacedAssetOrGroup(
    assetId: string,
    assetGroupId?: string | null
  ): { asset?: Asset; group?: AssetGroup } {
    const week = timetable.week;
    if (week) {
      const allItems = [
        ...week.unscheduledItems,
        ...week.rows.flatMap((row) => row.slots.flatMap((slot) => slot.items)),
      ];
      for (const placed of allItems) {
        if (placed.target.itemKind === 'asset' && placed.target.asset.id === assetId) {
          return { asset: placed.target.asset };
        }
        if (placed.target.itemKind === 'assetGroup') {
          if (assetGroupId && placed.target.group.id === assetGroupId) {
            return { group: placed.target.group };
          }
          const member = placed.target.group.assets.find((a) => a.id === assetId);
          if (member) {
            return { group: placed.target.group, asset: member };
          }
        }
      }
    }
    if (assetGroupId) {
      for (const item of vaultStore.assetLibraryItems) {
        if (item.itemKind === 'group' && item.group.id === assetGroupId) {
          return { group: item.group };
        }
      }
    }
    const standalone = vaultStore.assets.find((a) => a.id === assetId);
    if (standalone) {
      return { asset: standalone };
    }
    return {};
  }

  function handleOpenMissingWarning(warning: MissingAssetWarning) {
    if (warning.lessonId && !DIRECT_ASSET_OWNER_IDS.has(warning.lessonId)) {
      void lessonEditor.open(warning.lessonId);
      return;
    }
    const found = findPlacedAssetOrGroup(warning.assetId, warning.assetGroupId);
    if (found.group) {
      void inspector.openGroup(found.group);
    } else if (found.asset) {
      void inspector.open(found.asset);
    }
  }

  let lastWeekStart = $state<string | null>(null);

  $effect(() => {
    const currentWeekStart = timetable.displayedWeekStart;
    if (currentWeekStart !== lastWeekStart) {
      lastWeekStart = currentWeekStart;
      propsPopoverOpen = false;
    }
  });

  const tierMeta = $derived(getBundleSizeTierMeta(timetable.bundleSizeTier));
  const slotReadiness = $derived(timetable.slotReadiness);
  const allTeachingSlotsPlanned = $derived(
    slotReadiness.total > 0 && slotReadiness.planned === slotReadiness.total
  );
  const propsSummary = $derived(timetable.weeklyPropsSummary);
  const showPropsPill = $derived(
    propsSummary.totalPropCount > 0 || timetable.hasExportableItems
  );

  const activeMissingWarnings = $derived(
    timetable.lastExport && timetable.lastExport.missingAssets.length > 0
      ? timetable.lastExport.missingAssets
      : timetable.bundleEstimate.missingAssets
  );

  const exportDisabledReason = $derived.by(() => {
    if (timetable.hasExportableItems) {
      return undefined;
    }
    if (timetable.excludedInactiveItemCount > 0) {
      return 'All placed items are currently on Days Off or hidden rows — restore a row or clear a Day Off to export';
    }
    return 'Schedule a Lesson, Asset, or Asset Group (or add one to the Unscheduled Tray) to export';
  });

  const exportSummaryText = $derived.by(() => {
    const result = timetable.lastExport;
    if (!result) {
      return '';
    }
    const parts: string[] = [formatBytes(result.totalBytes)];
    if (result.lessonCount > 0) {
      parts.push(`${result.lessonCount} ${result.lessonCount === 1 ? 'Lesson' : 'Lessons'}`);
    }
    if (result.assetCount > 0) {
      parts.push(`${result.assetCount} ${result.assetCount === 1 ? 'Asset' : 'Assets'}`);
    }
    if (propsSummary.totalPropCount > 0) {
      parts.push(
        `${propsSummary.totalPropCount} ${propsSummary.totalPropCount === 1 ? 'Prop' : 'Props'}`
      );
    }
    parts.push('Printable Weekly Prep Guide PDF included');
    return parts.join(' · ');
  });
</script>

{#if section === 'controls'}
  <div class="flex w-full flex-wrap items-center justify-between gap-x-4 gap-y-2">
    <div class="flex min-w-0 flex-wrap items-center gap-2">
      {#if slotReadiness.total > 0}
        <span
          data-testid="timetable-slot-readiness"
          data-complete={allTeachingSlotsPlanned ? 'true' : 'false'}
          title="Planned active teaching Slots out of total teaching Slots this week (excluding Days Off, hidden rows, and No plan needed Slots)."
          class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] font-medium tabular-nums {allTeachingSlotsPlanned
            ? 'border-emerald-200 bg-emerald-50/90 text-emerald-800'
            : 'border-slate-200 bg-slate-50 text-slate-700'}"
        >
          {#if allTeachingSlotsPlanned}
            <CheckCircle2 class="h-3 w-3 shrink-0 text-emerald-600" aria-hidden="true" />
          {/if}
          <span>{slotReadiness.planned}/{slotReadiness.total} Slots planned</span>
        </span>
      {/if}

      {#if showPropsPill}
        <button
          type="button"
          data-testid="timetable-props-preview-trigger"
          data-popover-trigger="timetable-props-preview"
          aria-expanded={propsPopoverOpen}
          aria-haspopup="dialog"
          onclick={() => (propsPopoverOpen = !propsPopoverOpen)}
          class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] font-medium tabular-nums transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {propsPopoverOpen
            ? 'border-slate-900 bg-slate-900 text-white'
            : propsSummary.totalPropCount > 0
              ? 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
              : 'border-slate-200/90 bg-slate-50 text-slate-600 hover:border-slate-300 hover:bg-slate-100/80'}"
        >
          <Package
            class="h-3 w-3 shrink-0 {propsPopoverOpen
              ? 'text-emerald-400'
              : propsSummary.totalPropCount > 0
                ? 'text-slate-600'
                : 'text-slate-500'}"
            aria-hidden="true"
          />
          <span>
            {propsSummary.totalPropCount}
            {propsSummary.totalPropCount === 1 ? 'Prop' : 'Props'}
          </span>
        </button>

        {#if propsPopoverOpen}
          <div
            use:portalPopover={{ triggerKey: 'timetable-props-preview', preferUpward: true }}
            use:popoverDismiss={{
              onClose: () => (propsPopoverOpen = false),
              triggerKey: 'timetable-props-preview',
              stopEscapePropagation: true,
            }}
            use:focusTrap={{ trap: false }}
            role="dialog"
            aria-label="Weekly Props checklist preview"
            data-testid="timetable-props-popover"
            class="lv-popover-up-enter origin-bottom-left fixed z-50 flex w-80 max-w-[calc(100vw-1rem)] flex-col overflow-hidden rounded-xl border border-slate-200 bg-white shadow-xl ring-1 ring-slate-900/5"
          >
            <div class="flex items-center justify-between gap-2 border-b border-slate-100 px-3.5 py-2.5">
              <div class="flex items-center gap-2">
                <Package class="h-3.5 w-3.5 shrink-0 text-slate-600" aria-hidden="true" />
                <span class="text-xs font-semibold text-slate-900">Weekly Props</span>
                <span
                  class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-semibold tabular-nums text-slate-700"
                >
                  {propsSummary.totalPropCount}
                </span>
              </div>
              <button
                type="button"
                aria-label="Close Weekly Props preview"
                onclick={() => (propsPopoverOpen = false)}
                class="flex h-6 w-6 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            </div>

            <div class="min-h-0 flex-1 overflow-y-auto px-3.5 py-2.5">
              {#if propsSummary.groups.length === 0}
                <p class="py-3 text-center text-xs text-slate-600">
                  No physical Props listed for this week's active Lessons.
                </p>
              {:else}
                <div class="space-y-3">
                  {#each propsSummary.groups as group (group.lessonId)}
                    <div>
                      <div class="flex items-center gap-1.5">
                        <BookOpen class="h-3 w-3 shrink-0 text-indigo-600" aria-hidden="true" />
                        <span class="truncate text-xs font-semibold text-slate-800">
                          {group.lessonTitle}
                        </span>
                        {#if group.inUnscheduledTray}
                          <span
                            class="shrink-0 rounded bg-slate-100 px-1.5 py-0.5 text-[11px] font-medium text-slate-700"
                          >
                            Unscheduled Tray
                          </span>
                        {/if}
                      </div>
                      <ul class="mt-1 space-y-1 pl-4.5">
                        {#each group.props as propLabel, idx (`${group.lessonId}:${idx}`)}
                          <li class="flex items-start gap-1.5 text-xs text-slate-700">
                            <span
                              aria-hidden="true"
                              class="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-slate-400"
                            ></span>
                            <span class="min-w-0 break-words">{propLabel}</span>
                          </li>
                        {/each}
                      </ul>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>

            <div class="border-t border-slate-100 bg-slate-50/90 px-3.5 py-2 text-xs leading-snug text-slate-600">
              Checkable boxes appear in the printable Weekly Prep Guide PDF inside your exported Bundle.
            </div>
          </div>
        {/if}
      {/if}

      {#if timetable.excludedInactiveItemCount > 0}
        <span
          data-testid="timetable-excluded-items-notice"
          title="Items on Days Off or hidden rows are excluded from weekly Bundle export."
          class="inline-flex items-center gap-1 rounded-lg border border-amber-200/90 bg-amber-50 px-2 py-1 text-[11px] font-medium text-amber-900"
        >
          <Info class="h-3 w-3 shrink-0 text-amber-700" aria-hidden="true" />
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
          <span class="rounded-full px-1.5 py-0.5 text-[11px] font-semibold {tierMeta.badgeClass}">
            {tierMeta.label}
          </span>
        </div>
      {:else if timetable.excludedInactiveItemCount === 0}
        <span class="text-xs text-slate-500">
          Schedule items in Slots or the Unscheduled Tray to export a weekly Bundle.
        </span>
      {/if}
    </div>

    <!-- Never disabled by > 200 MB advisory warning -->
    <button
      type="button"
      disabled={!timetable.hasExportableItems || timetable.isExporting}
      title={exportDisabledReason}
      onclick={() => void timetable.exportWeekBundle()}
      class="lv-press inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg bg-emerald-700 px-3 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 focus-visible:ring-offset-1 disabled:cursor-not-allowed disabled:opacity-50"
    >
      {#if timetable.isExporting}
        <Loader2 class="h-3.5 w-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />
        <span>Exporting…</span>
      {:else}
        <Download class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Export Week as Bundle</span>
      {/if}
    </button>
  </div>
{:else if activeMissingWarnings.length > 0 || timetable.exportError || timetable.lastExport}
  <div class="shrink-0 space-y-2 border-t border-slate-200/80 bg-white/95 px-4 py-2.5 lg:px-6">
    {#if activeMissingWarnings.length > 0}
      <div
        role="alert"
        data-testid="timetable-bundle-missing-warnings"
        class="flex flex-wrap items-start gap-2 rounded-xl border border-amber-300 bg-amber-50 px-3 py-2 text-xs text-amber-900"
      >
        <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-700" aria-hidden="true" />
        <div class="min-w-0 flex-1">
          <span class="font-semibold">
            {activeMissingWarnings.length} missing
            {activeMissingWarnings.length === 1 ? 'Asset' : 'Assets'} skipped on export:
          </span>
          <span class="ml-1 inline-flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[11px] text-amber-800">
            {#each activeMissingWarnings as warning, idx (`${warning.lessonId}:${warning.assetId}:${idx}`)}
              {#if idx > 0}<span aria-hidden="true">,</span>{/if}
              <button
                type="button"
                onclick={() => handleOpenMissingWarning(warning)}
                class="inline-flex items-baseline gap-1 rounded text-left underline decoration-amber-500/70 underline-offset-2 transition hover:text-amber-950 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-amber-500/50"
              >
                <span class="font-medium">{warning.filename}</span>
                <span class="opacity-75">
                  {#if warning.assetGroupTitle}
                    ({warning.lessonTitle} · {warning.assetGroupTitle})
                  {:else}
                    ({warning.lessonTitle})
                  {/if}
                </span>
              </button>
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
          class="shrink-0 rounded font-semibold text-rose-700 hover:text-rose-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500/40"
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
        <div class="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <CheckCircle2 class="h-3.5 w-3.5 shrink-0 text-emerald-600" aria-hidden="true" />
          <span class="font-semibold" title={timetable.lastExport.zipFilename}>
            Exported {timetable.lastExport.zipFilename}
          </span>
          <span
            data-testid="timetable-bundle-export-summary"
            class="text-[11px] font-medium tabular-nums text-emerald-800"
          >
            {exportSummaryText}
          </span>
          <span class="text-[11px] text-emerald-800">
            ·
            {#if timetable.lastExportRevealed}
              Saved to Downloads &amp; revealed in Finder.
            {:else}
              Saved to Downloads.
            {/if}
          </span>
          <button
            type="button"
            onclick={() => void timetable.revealLastExport()}
            class="inline-flex items-center gap-1 rounded-md border border-emerald-300/80 bg-white px-2 py-0.5 text-[11px] font-medium text-emerald-800 transition hover:bg-emerald-100/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
          >
            <FolderOpen class="h-3 w-3 shrink-0" aria-hidden="true" />
            <span>Reveal in Finder</span>
          </button>
        </div>
        <button
          type="button"
          aria-label="Dismiss export notification"
          onclick={() => timetable.dismissExportResult()}
          class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-emerald-800 transition hover:bg-emerald-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
    {/if}
  </div>
{/if}
