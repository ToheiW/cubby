<script lang="ts">
  import {
    AlertTriangle,
    Check,
    CheckCircle2,
    ClipboardCheck,
    Plus,
    Printer,
    RotateCcw,
    Sparkles,
    X,
  } from 'lucide-svelte';
  import type {
    PrepChecklistAssetItem,
    PrepChecklistDaySummary,
    TimetableWeekPrepChecklist,
  } from '$lib/types';
  import { formatDayPrepPill, formatRemainingPrepCounts } from '$lib/utils/prepDisplay';
  import { formatDayHeaderDate } from '$lib/utils/timetableDate';

  interface Props {
    checklist: TimetableWeekPrepChecklist;
    scope: 'all' | 'unscheduled' | number;
    statusFilter: 'remaining' | 'all';
    focusedAssetId?: string | null;
    onChangeScope: (scope: 'all' | 'unscheduled' | number) => void;
    onChangeStatusFilter: (filter: 'remaining' | 'all') => void;
    onToggleStep: (assetId: string, step: string) => Promise<void>;
    onUpdateWeekSteps: (
      assetId: string,
      options: { addSteps?: string[]; removeSteps?: string[] }
    ) => Promise<boolean>;
    onToggleAlreadyMade: (assetId: string, alreadyMade: boolean) => Promise<void>;
    onInspectAsset: (assetId: string) => void;
    onPrintDay: (weekday: number) => void;
    onPrintWeek: () => void;
    onClose: () => void;
  }

  let {
    checklist,
    scope,
    statusFilter,
    focusedAssetId = null,
    onChangeScope,
    onChangeStatusFilter,
    onToggleStep,
    onUpdateWeekSteps,
    onToggleAlreadyMade,
    onInspectAsset,
    onPrintDay,
    onPrintWeek,
    onClose,
  }: Props = $props();

  const FOCUS_RING =
    'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50';

  const BUILTIN_LABELS: Record<string, string> = {
    print: 'Print',
    laminate: 'Laminate',
    cut: 'Cut',
  };

  function formatStepLabel(step: string): string {
    return BUILTIN_LABELS[step.toLocaleLowerCase()] ?? step;
  }

  let addingStepRowKey = $state<string | null>(null);
  let weekStepDraft = $state('');
  let weekStepError = $state<string | null>(null);
  let busyAssetKeys = $state<Record<string, boolean>>({});
  let lastWeekStart = $state<string | null>(null);

  $effect(() => {
    if (checklist.weekStartDate !== lastWeekStart) {
      lastWeekStart = checklist.weekStartDate;
      addingStepRowKey = null;
      weekStepDraft = '';
      weekStepError = null;
    }
  });

  const assetsById = $derived.by((): Map<string, PrepChecklistAssetItem> => {
    const map = new Map<string, PrepChecklistAssetItem>();
    for (const item of checklist.items) {
      map.set(item.assetId, item);
    }
    return map;
  });

  const activeDays = $derived(checklist.days.filter((day) => !day.isDayOff));

  const effectiveScope = $derived.by((): 'all' | 'unscheduled' | number => {
    if (scope === 'unscheduled') {
      return checklist.unscheduledAssetIds.length > 0 ? 'unscheduled' : 'all';
    }
    if (typeof scope === 'number') {
      return activeDays.some((day) => day.weekday === scope) ? scope : 'all';
    }
    return 'all';
  });

  const selectedDaySummary = $derived(
    typeof effectiveScope === 'number'
      ? (activeDays.find((day) => day.weekday === effectiveScope) ?? null)
      : null
  );

  const visibleDays = $derived.by((): PrepChecklistDaySummary[] => {
    if (effectiveScope === 'unscheduled') {
      return [];
    }
    if (typeof effectiveScope === 'number') {
      return activeDays.filter((day) => day.weekday === effectiveScope);
    }
    return activeDays.filter((day) => day.assetIds.length > 0);
  });

  const showUnscheduledSection = $derived(
    (effectiveScope === 'all' || effectiveScope === 'unscheduled') &&
      checklist.unscheduledAssetIds.length > 0
  );

  function filterItems(assetIds: string[]): PrepChecklistAssetItem[] {
    const result: PrepChecklistAssetItem[] = [];
    for (const id of assetIds) {
      const item = assetsById.get(id);
      if (!item) {
        continue;
      }
      if (statusFilter === 'all' || !item.isReady || focusedAssetId === item.assetId) {
        result.push(item);
      }
    }
    return result;
  }

  const visibleDaySections = $derived.by(() =>
    visibleDays
      .map((day) => ({
        day,
        items: filterItems(day.assetIds),
      }))
      .filter((section) => typeof effectiveScope === 'number' || section.items.length > 0)
  );

  const visibleUnscheduledItems = $derived(
    showUnscheduledSection ? filterItems(checklist.unscheduledAssetIds) : []
  );

  const hasAnyVisibleRows = $derived(
    visibleDaySections.some((section) => section.items.length > 0) ||
      visibleUnscheduledItems.length > 0
  );

  const weekSummaryLabel = $derived.by(() => {
    if (checklist.totalAssets === 0) {
      return 'No printable Assets';
    }
    if (checklist.isWeekReady) {
      return 'Ready';
    }
    return (
      formatRemainingPrepCounts(
        checklist.remainingPrintCount,
        checklist.remainingOtherPrepCount
      ) || `${checklist.remainingTotalCount} to prep`
    );
  });

  function formatItemContextHint(item: PrepChecklistAssetItem): string | null {
    const sources = Array.from(
      new Set(
        item.placements
          .filter((ref) => ref.sourceKind !== 'asset')
          .map((ref) => ref.sourceTitle)
      )
    );
    const dayLabels = Array.from(
      new Set(
        item.placements
          .map((ref) => ref.dayName?.slice(0, 3) ?? null)
          .filter((label): label is string => Boolean(label))
      )
    );
    const parts: string[] = [];
    if (dayLabels.length > 1) {
      parts.push(`Used ${dayLabels.join(', ')}`);
    }
    if (sources.length > 0) {
      const shown = sources.slice(0, 2).join(', ');
      const extra = sources.length > 2 ? ` +${sources.length - 2}` : '';
      parts.push(`via ${shown}${extra}`);
    }
    return parts.length > 0 ? parts.join(' · ') : null;
  }

  async function runAssetAction(key: string, fn: () => Promise<void>) {
    if (busyAssetKeys[key]) {
      return;
    }
    busyAssetKeys = { ...busyAssetKeys, [key]: true };
    try {
      await fn();
    } finally {
      const next = { ...busyAssetKeys };
      delete next[key];
      busyAssetKeys = next;
    }
  }

  async function handleSubmitWeekStep(assetId: string, event: Event) {
    event.preventDefault();
    const trimmed = weekStepDraft.trim().replace(/\s+/g, ' ');
    if (!trimmed) {
      weekStepError = 'Enter a Prep Step label.';
      return;
    }
    if (trimmed.length > 80) {
      weekStepError = 'Prep Step label must be 80 characters or fewer.';
      return;
    }
    weekStepError = null;
    await runAssetAction(`week-step:${assetId}`, async () => {
      const ok = await onUpdateWeekSteps(assetId, { addSteps: [trimmed] });
      if (ok) {
        weekStepDraft = '';
        addingStepRowKey = null;
      } else {
        weekStepError = 'Could not add Prep Step. Please try again.';
      }
    });
  }

  function handleDrawerKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      if (addingStepRowKey !== null) {
        event.preventDefault();
        event.stopPropagation();
        addingStepRowKey = null;
        weekStepDraft = '';
        weekStepError = null;
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }
</script>

{#snippet assetChecklistRow(item: PrepChecklistAssetItem, sectionKey: string)}
  {@const contextHint = formatItemContextHint(item)}
  {@const isFocused = focusedAssetId === item.assetId}
  {@const rowKey = `${sectionKey}:${item.assetId}`}
  {@const isAddingStep = addingStepRowKey === rowKey}
  {@const removedDefaultSteps = item.removedDefaultSteps ?? []}
  <div
    data-testid="prep-asset-row"
    data-asset-id={item.assetId}
    data-ready={item.isReady ? 'true' : 'false'}
    class="rounded-xl border p-3 transition {isFocused
      ? 'border-emerald-400 bg-emerald-50/30 ring-2 ring-emerald-200/70'
      : item.isReady
        ? 'border-slate-200/70 bg-slate-50/50'
        : 'border-slate-200 bg-white shadow-2xs'}"
  >
    <div class="flex items-start justify-between gap-2">
      <div class="min-w-0 flex-1">
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onclick={() => onInspectAsset(item.assetId)}
            title="Inspect {item.title}"
            class="truncate text-left text-xs font-semibold transition {FOCUS_RING} {item.isReady
              ? 'text-slate-600 hover:text-slate-900'
              : 'text-slate-900 hover:text-emerald-700'}"
          >
            {item.title}
          </button>
          <span
            class="shrink-0 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold uppercase text-slate-600"
          >
            {item.kind}
          </span>
          {#if item.isMissing}
            <span
              data-testid="prep-row-missing-file-badge"
              title="Source file is missing from the Vault"
              class="inline-flex shrink-0 items-center gap-1 rounded-full bg-rose-50 px-1.5 py-0.5 text-[10px] font-semibold text-rose-700 ring-1 ring-rose-200/80"
            >
              <AlertTriangle class="h-2.5 w-2.5" aria-hidden="true" />
              <span>Missing file</span>
            </span>
          {/if}
        </div>
        {#if contextHint}
          <p class="mt-0.5 truncate text-[11px] text-slate-500" title={contextHint}>
            {contextHint}
          </p>
        {/if}
      </div>

      <button
        type="button"
        data-testid="prep-row-already-made-btn"
        aria-pressed={item.alreadyMade}
        disabled={Boolean(busyAssetKeys[`already:${item.assetId}`])}
        title={item.alreadyMade
          ? 'Clear Already Made flag'
          : 'Mark as Already Made (keeps ready across future Timetable Weeks)'}
        onclick={() =>
          void runAssetAction(`already:${item.assetId}`, () =>
            onToggleAlreadyMade(item.assetId, !item.alreadyMade)
          )}
        class="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium transition disabled:opacity-50 {FOCUS_RING} {item.alreadyMade
          ? 'bg-emerald-50 text-emerald-800 ring-1 ring-emerald-200 hover:bg-emerald-100'
          : 'border border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
      >
        <Sparkles class="h-3 w-3" aria-hidden="true" />
        <span>Already Made</span>
      </button>
    </div>

    <!-- Prep Step checkboxes & restore chips -->
    {#if item.steps.length > 0 || (!item.alreadyMade && removedDefaultSteps.length > 0)}
      <div class="mt-2.5 flex flex-wrap items-center gap-1.5">
        {#each item.steps as step (step.step)}
          {@const stepBusy = Boolean(busyAssetKeys[`step:${item.assetId}:${step.step}`])}
          {@const satisfiedByAlreadyMade = step.satisfiedByAlreadyMade || item.alreadyMade}
          {@const checked = step.isCompleted || satisfiedByAlreadyMade}
          <div
            class="inline-flex items-center rounded-lg border text-xs transition {satisfiedByAlreadyMade
              ? 'border-emerald-200/80 bg-emerald-50/50 text-emerald-800/85'
              : checked
                ? 'border-emerald-200 bg-emerald-50/70 text-emerald-800'
                : 'border-slate-200 bg-white text-slate-700'}"
          >
            <label
              class="inline-flex items-center gap-1.5 px-2 py-1 {satisfiedByAlreadyMade
                ? 'cursor-default'
                : 'cursor-pointer'}"
            >
              <input
                type="checkbox"
                data-testid="prep-step-checkbox"
                data-step={step.step}
                data-satisfied-by-already-made={satisfiedByAlreadyMade ? 'true' : 'false'}
                {checked}
                disabled={satisfiedByAlreadyMade || stepBusy}
                aria-label="{step.label} for {item.title}"
                onchange={() =>
                  void runAssetAction(`step:${item.assetId}:${step.step}`, () =>
                    onToggleStep(item.assetId, step.step)
                  )}
                class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600/40 disabled:cursor-not-allowed"
              />
              <span
                class="font-medium {checked && !satisfiedByAlreadyMade
                  ? 'line-through decoration-emerald-500/60'
                  : ''}"
              >
                {step.label}
              </span>
              {#if step.isWeekOnly}
                <span class="rounded bg-slate-100 px-1 py-0.2 text-[10px] font-medium text-slate-500">
                  week
                </span>
              {/if}
            </label>
            {#if !satisfiedByAlreadyMade}
              <button
                type="button"
                aria-label={step.isWeekOnly
                  ? `Remove one-off ${step.label} Prep Step for ${item.title}`
                  : `Skip ${step.label} Prep Step for ${item.title} this week`}
                title={step.isWeekOnly ? 'Remove for this week' : 'Skip for this week'}
                disabled={stepBusy}
                onclick={() =>
                  void runAssetAction(`step:${item.assetId}:${step.step}`, async () => {
                    await onUpdateWeekSteps(item.assetId, { removeSteps: [step.step] });
                  })}
                class="mr-1 rounded p-0.5 text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700 disabled:opacity-40 {FOCUS_RING}"
              >
                <X class="h-3 w-3" aria-hidden="true" />
              </button>
            {/if}
          </div>
        {/each}

        {#if !item.alreadyMade}
          {#each removedDefaultSteps as removedStep (removedStep)}
            {@const restoreLabel = formatStepLabel(removedStep)}
            {@const restoreBusy = Boolean(busyAssetKeys[`restore:${item.assetId}:${removedStep}`])}
            <button
              type="button"
              data-testid="prep-restore-default-step-btn"
              data-step={removedStep}
              disabled={restoreBusy}
              aria-label="Restore {restoreLabel} Prep Step for {item.title} this week"
              title="Restore skipped default Prep Step for this week"
              onclick={() =>
                void runAssetAction(`restore:${item.assetId}:${removedStep}`, async () => {
                  await onUpdateWeekSteps(item.assetId, { addSteps: [removedStep] });
                })}
              class="inline-flex items-center gap-1 rounded-lg border border-dashed border-slate-300 bg-slate-50/80 px-2 py-1 text-[11px] font-medium text-slate-500 transition hover:border-emerald-300 hover:bg-emerald-50/60 hover:text-emerald-800 disabled:opacity-40 {FOCUS_RING}"
            >
              <RotateCcw class="h-3 w-3" aria-hidden="true" />
              <span>Restore {restoreLabel}</span>
            </button>
          {/each}
        {/if}

        {#if !item.alreadyMade && !isAddingStep}
          <button
            type="button"
            data-testid="prep-add-week-step-btn"
            onclick={() => {
              addingStepRowKey = rowKey;
              weekStepDraft = '';
              weekStepError = null;
            }}
            class="inline-flex items-center gap-1 rounded-lg border border-dashed border-slate-300 px-2 py-1 text-[11px] font-medium text-slate-500 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-800 {FOCUS_RING}"
          >
            <Plus class="h-3 w-3" aria-hidden="true" />
            <span>Step</span>
          </button>
        {/if}
      </div>
    {:else if item.prepNoPrepNeeded}
      <p class="mt-2 text-[11px] text-slate-500">No prep needed</p>
    {:else if !item.alreadyMade && !isAddingStep}
      <div class="mt-2">
        <button
          type="button"
          data-testid="prep-add-week-step-btn"
          onclick={() => {
            addingStepRowKey = rowKey;
            weekStepDraft = '';
            weekStepError = null;
          }}
          class="inline-flex items-center gap-1 rounded-lg border border-dashed border-slate-300 px-2 py-1 text-[11px] font-medium text-slate-500 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-800 {FOCUS_RING}"
        >
          <Plus class="h-3 w-3" aria-hidden="true" />
          <span>Add week Prep Step</span>
        </button>
      </div>
    {/if}

    {#if isAddingStep}
      <form
        onsubmit={(e) => void handleSubmitWeekStep(item.assetId, e)}
        class="mt-2 flex items-center gap-1.5"
      >
        <input
          type="text"
          bind:value={weekStepDraft}
          maxlength={80}
          aria-label="Add one-off Prep Step for {item.title}"
          data-testid="prep-week-step-input"
          placeholder="One-off Prep Step for this week…"
          oninput={() => {
            if (weekStepError) {
              weekStepError = null;
            }
          }}
          class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-900 placeholder:text-slate-400 focus-visible:border-slate-400 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
        />
        <button
          type="submit"
          data-testid="prep-week-step-submit-btn"
          disabled={weekStepDraft.trim().length === 0 ||
            Boolean(busyAssetKeys[`week-step:${item.assetId}`])}
          class="rounded-lg bg-slate-900 px-2.5 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-50 {FOCUS_RING}"
        >
          Add
        </button>
        <button
          type="button"
          aria-label="Cancel adding Prep Step"
          onclick={() => {
            addingStepRowKey = null;
            weekStepDraft = '';
            weekStepError = null;
          }}
          class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 {FOCUS_RING}"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </form>
      {#if weekStepError}
        <p role="alert" class="mt-1 text-[11px] font-medium text-rose-600">
          {weekStepError}
        </p>
      {/if}
    {/if}
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
  id="timetable-prep-drawer"
  aria-label="Weekly Prep Checklist"
  data-testid="timetable-prep-drawer"
  onkeydown={handleDrawerKeydown}
  class="absolute inset-y-0 right-0 z-30 flex w-96 max-w-[min(24rem,calc(100%-1rem))] shrink-0 flex-col border-l border-slate-200 bg-white shadow-xl xl:static xl:z-auto xl:max-w-none xl:shadow-none"
>
  <!-- Drawer header -->
  <div class="border-b border-slate-200 px-4 py-3">
    <div class="flex items-center justify-between gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <ClipboardCheck class="h-4 w-4 shrink-0 text-slate-500" aria-hidden="true" />
        <h2 class="truncate text-xs font-semibold text-slate-900">Prep Checklist</h2>
        <span
          data-testid="prep-drawer-summary-badge"
          class="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums {checklist.totalAssets ===
          0
            ? 'bg-slate-100 text-slate-600'
            : checklist.isWeekReady
              ? 'bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200/80'
              : 'bg-amber-50 text-amber-800 ring-1 ring-amber-200/90'}"
        >
          {#if checklist.isWeekReady && checklist.totalAssets > 0}
            <Check class="h-3 w-3" aria-hidden="true" />
          {/if}
          <span>{weekSummaryLabel}</span>
        </span>
      </div>
      <button
        type="button"
        aria-label="Close Prep Checklist drawer"
        onclick={onClose}
        class="rounded-md p-1 text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 {FOCUS_RING}"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <div class="mt-2.5 flex items-center justify-between gap-2">
      <!-- Status filter segmented control -->
      <div
        role="group"
        aria-label="Prep status filter"
        class="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-0.5"
      >
        <button
          type="button"
          data-testid="prep-filter-remaining"
          aria-pressed={statusFilter === 'remaining'}
          onclick={() => onChangeStatusFilter('remaining')}
          class="rounded-md px-2.5 py-1 text-[11px] font-semibold transition {FOCUS_RING} {statusFilter ===
          'remaining'
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-600 hover:text-slate-900'}"
        >
          Still to do
        </button>
        <button
          type="button"
          data-testid="prep-filter-all"
          aria-pressed={statusFilter === 'all'}
          onclick={() => onChangeStatusFilter('all')}
          class="rounded-md px-2.5 py-1 text-[11px] font-semibold transition {FOCUS_RING} {statusFilter ===
          'all'
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-600 hover:text-slate-900'}"
        >
          All
        </button>
      </div>

      <button
        type="button"
        data-testid="prep-drawer-print-week-btn"
        disabled={checklist.remainingPrintCount === 0}
        onclick={onPrintWeek}
        class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-2.5 py-1.5 text-[11px] font-semibold text-white shadow-2xs transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:bg-slate-200 disabled:text-slate-500 {FOCUS_RING}"
      >
        <Printer class="h-3.5 w-3.5" aria-hidden="true" />
        <span>
          Print remaining{checklist.remainingPrintCount > 0
            ? ` (${checklist.remainingPrintCount})`
            : ''}
        </span>
      </button>
    </div>

    <!-- Day / scope filter chips -->
    <div
      role="group"
      aria-label="Day filter"
      class="mt-2.5 flex flex-wrap items-center gap-1"
    >
      <button
        type="button"
        data-testid="prep-scope-all"
        aria-pressed={effectiveScope === 'all'}
        onclick={() => onChangeScope('all')}
        class="rounded-full px-2.5 py-0.5 text-[11px] font-medium transition {FOCUS_RING} {effectiveScope ===
        'all'
          ? 'bg-slate-900 text-white'
          : 'bg-slate-100 text-slate-600 hover:bg-slate-200 hover:text-slate-900'}"
      >
        All days
      </button>

      {#each activeDays as day (day.weekday)}
        <button
          type="button"
          data-testid="prep-scope-day-{day.weekday}"
          aria-pressed={effectiveScope === day.weekday}
          onclick={() => onChangeScope(day.weekday)}
          class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium transition {FOCUS_RING} {effectiveScope ===
          day.weekday
            ? 'bg-slate-900 text-white'
            : 'bg-slate-100 text-slate-600 hover:bg-slate-200 hover:text-slate-900'}"
        >
          <span>{day.dayName.slice(0, 3)}</span>
          {#if day.remainingTotalCount > 0}
            <span
              class="rounded-full px-1 text-[10px] font-semibold tabular-nums {effectiveScope ===
              day.weekday
                ? 'bg-amber-400/25 text-amber-200'
                : 'bg-amber-100 text-amber-800'}"
            >
              {day.remainingTotalCount}
            </span>
          {/if}
        </button>
      {/each}

      {#if checklist.unscheduledAssetIds.length > 0}
        <button
          type="button"
          data-testid="prep-scope-unscheduled"
          aria-pressed={effectiveScope === 'unscheduled'}
          onclick={() => onChangeScope('unscheduled')}
          class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium transition {FOCUS_RING} {effectiveScope ===
          'unscheduled'
            ? 'bg-slate-900 text-white'
            : 'bg-slate-100 text-slate-600 hover:bg-slate-200 hover:text-slate-900'}"
        >
          <span>Unscheduled</span>
          {#if checklist.remainingUnscheduledTotalCount > 0}
            <span
              class="rounded-full px-1 text-[10px] font-semibold tabular-nums {effectiveScope ===
              'unscheduled'
                ? 'bg-amber-400/25 text-amber-200'
                : 'bg-amber-100 text-amber-800'}"
            >
              {checklist.remainingUnscheduledTotalCount}
            </span>
          {/if}
        </button>
      {/if}
    </div>
  </div>

  <!-- Scrollable checklist body -->
  <div class="flex-1 space-y-5 overflow-y-auto px-4 py-4">
    {#if checklist.totalAssets === 0}
      <div
        data-testid="prep-drawer-empty"
        class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 px-4 py-8 text-center"
      >
        <ClipboardCheck class="mx-auto h-6 w-6 text-slate-400" aria-hidden="true" />
        <p class="mt-2 text-xs font-semibold text-slate-700">No printable Assets scheduled</p>
        <p class="mt-1 text-[11px] text-slate-500">
          Add PDF, Office, or image Assets (or Lessons with Assets) to your Timetable Week to track
          weekly Prep Steps.
        </p>
      </div>
    {:else if selectedDaySummary && selectedDaySummary.totalAssets === 0}
      <div
        data-testid="prep-drawer-empty-day"
        class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 px-4 py-7 text-center"
      >
        <ClipboardCheck class="mx-auto h-6 w-6 text-slate-400" aria-hidden="true" />
        <p class="mt-2 text-xs font-semibold text-slate-700">
          No printable Assets scheduled for {selectedDaySummary.dayName}
        </p>
        <p class="mt-1 text-[11px] text-slate-500">
          Schedule a PDF, Office, or image Asset on {selectedDaySummary.dayName} to track its Prep
          Steps here.
        </p>
      </div>
    {:else if !hasAnyVisibleRows}
      <div
        data-testid="prep-drawer-all-ready"
        class="rounded-xl border border-emerald-200/80 bg-emerald-50/60 px-4 py-7 text-center"
      >
        <CheckCircle2 class="mx-auto h-6 w-6 text-emerald-600" aria-hidden="true" />
        <p class="mt-2 text-xs font-semibold text-emerald-900">
          {selectedDaySummary
            ? `All prepped for ${selectedDaySummary.dayName}!`
            : effectiveScope === 'unscheduled'
              ? 'All Unscheduled Tray items are prepped!'
              : 'All prepped for this week!'}
        </p>
        <p class="mt-1 text-[11px] text-emerald-800/80">
          Every printable Asset in this view has zero remaining Prep Steps.
        </p>
        {#if statusFilter === 'remaining'}
          <button
            type="button"
            onclick={() => onChangeStatusFilter('all')}
            class="mt-3 rounded-lg border border-emerald-300 bg-white px-3 py-1 text-[11px] font-semibold text-emerald-800 transition hover:bg-emerald-50 {FOCUS_RING}"
          >
            Show all Assets
          </button>
        {/if}
      </div>
    {:else}
      {#each visibleDaySections as section (section.day.weekday)}
        {@const pill = formatDayPrepPill(section.day)}
        <section
          aria-label="{section.day.dayName} Prep Checklist"
          data-testid="prep-day-section"
          data-weekday={section.day.weekday}
          class="space-y-2"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex min-w-0 items-center gap-2">
              <h3 class="truncate text-xs font-semibold text-slate-900">
                {section.day.dayName}
              </h3>
              <span class="text-[11px] text-slate-500">
                {formatDayHeaderDate(section.day.date)}
              </span>
              {#if pill}
                <span
                  class="rounded-full px-1.5 py-0.5 text-[10px] font-semibold tabular-nums {pill.isReady
                    ? 'bg-emerald-50 text-emerald-700'
                    : 'bg-amber-50 text-amber-800'}"
                >
                  {pill.label}
                </span>
              {/if}
            </div>

            {#if section.day.remainingPrintCount > 0}
              <button
                type="button"
                data-testid="prep-drawer-print-day-btn"
                onclick={() => onPrintDay(section.day.weekday)}
                class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
              >
                <Printer class="h-3 w-3" aria-hidden="true" />
                <span>Print ({section.day.remainingPrintCount})</span>
              </button>
            {/if}
          </div>

          {#if section.items.length > 0}
            <div class="space-y-2">
              {#each section.items as item (item.assetId)}
                {@render assetChecklistRow(item, `day-${section.day.weekday}`)}
              {/each}
            </div>
          {:else}
            <p class="rounded-lg bg-emerald-50/50 px-3 py-2 text-[11px] text-emerald-800">
              All prepped for {section.day.dayName}.
            </p>
          {/if}
        </section>
      {/each}

      {#if visibleUnscheduledItems.length > 0}
        <section
          aria-label="Unscheduled Tray Prep Checklist"
          data-testid="prep-unscheduled-section"
          class="space-y-2"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <h3 class="text-xs font-semibold text-slate-900">Unscheduled Tray</h3>
              <span class="rounded-full bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-slate-600">
                {visibleUnscheduledItems.length}
              </span>
            </div>
          </div>

          <div class="space-y-2">
            {#each visibleUnscheduledItems as item (item.assetId)}
              {@render assetChecklistRow(item, 'unscheduled')}
            {/each}
          </div>
        </section>
      {/if}
    {/if}
  </div>
</aside>
