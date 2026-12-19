<script lang="ts">
  import {
    AlertTriangle,
    Check,
    CheckCheck,
    ExternalLink,
    File,
    FileText,
    Image,
    Loader2,
    PackageCheck,
    Plus,
    RotateCcw,
    SlidersHorizontal,
    X,
  } from 'lucide-svelte';
  import type { PrepChecklistAssetItem } from '$lib/types';
  import { formatAssetBadgeLabel, getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import { formatStepLabel, type TimetablePrep } from '$lib/utils/timetablePrep.svelte';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';
  import { formatItemContextHint } from './prepDrawerProjection';

  interface Props {
    item: PrepChecklistAssetItem;
    sectionKey: string;
    highlightStepKey?: string | null;
    alsoDayLabels?: string[];
    isFocused: boolean;
    isAddingStep: boolean;
    isCustomizingRow: boolean;
    weekStepDraft: string;
    weekStepError: string | null;
    prep: TimetablePrep;
    onInspectAsset: (assetId: string) => void;
    onToggleAlreadyMade: (item: PrepChecklistAssetItem, rowKey: string) => void | Promise<void>;
    onOpenAddWeekStepForm: (rowKey: string) => void;
    onCloseAddWeekStepForm: (rowKey: string, fallbackAssetId?: string) => void;
    onSubmitWeekStep: (assetId: string, rowKey: string, event: Event) => void | Promise<void>;
    onChangeWeekStepDraft: (value: string) => void;
    onClearWeekStepError: () => void;
    onToggleCustomize: (rowKey: string, isCurrentlyCustomizing: boolean) => void;
  }

  let {
    item,
    sectionKey,
    highlightStepKey = null,
    alsoDayLabels = [],
    isFocused,
    isAddingStep,
    isCustomizingRow,
    weekStepDraft,
    weekStepError,
    prep,
    onInspectAsset,
    onToggleAlreadyMade,
    onOpenAddWeekStepForm,
    onCloseAddWeekStepForm,
    onSubmitWeekStep,
    onChangeWeekStepDraft,
    onClearWeekStepError,
    onToggleCustomize,
  }: Props = $props();

  const FOCUS_RING =
    'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50';

  function focusOnMount(node: HTMLInputElement) {
    if (node.isConnected) {
      node.focus({ preventScroll: true });
    }
  }

  const contextHint = $derived(
    formatItemContextHint(item, {
      includeSingleDay: highlightStepKey !== null || sectionKey === 'stepless',
      suppressDays: alsoDayLabels.length > 0,
    })
  );
  const rowKey = $derived(`${sectionKey}:${item.assetId}`);
  const removedDefaultSteps = $derived(item.removedDefaultSteps ?? []);
  const isSkippedForWeek = $derived(
    item.steps.length === 0 &&
      removedDefaultSteps.length > 0 &&
      !item.alreadyMade &&
      !item.prepNoPrepNeeded
  );
  const activeHighlightStep = $derived(
    highlightStepKey
      ? (item.steps.find((s) => s.step.toLocaleLowerCase() === highlightStepKey) ?? null)
      : null
  );
  const isRecentlyDone = $derived(
    activeHighlightStep
      ? prep.isStepInGraceState(item, activeHighlightStep)
      : prep.isItemInGraceState(item)
  );
  const isCustomizing = $derived(isCustomizingRow && !item.alreadyMade && !item.prepNoPrepNeeded);
  const remainingSteps = $derived(
    item.steps.filter((s) => !s.isCompleted && !s.satisfiedByAlreadyMade)
  );
  const canMarkAllDone = $derived(
    !item.alreadyMade && !item.prepNoPrepNeeded && remainingSteps.length >= 2
  );
  const alreadyMadeBusy = $derived(prep.isSavingAlreadyMade(item.assetId));
  const isMarkingAllDone = $derived(prep.isMarkingAll(item.assetId));
  const isAddingWeekStepBusy = $derived(prep.isAddingStep(item.assetId));
  const officeMeta = $derived(getOfficeFormatMeta(item));
  const fileBadgeLabel = $derived(formatAssetBadgeLabel(item, { imageLabel: 'IMG' }));
  const displayedSteps = $derived(
    activeHighlightStep
      ? [
          activeHighlightStep,
          ...item.steps.filter((s) => s.step.toLocaleLowerCase() !== highlightStepKey),
        ]
      : item.steps
  );
</script>

<div
  tabindex="-1"
  data-testid="prep-asset-row"
  data-row-key={rowKey}
  data-asset-id={item.assetId}
  data-ready={item.isReady ? 'true' : 'false'}
  data-recently-done={isRecentlyDone ? 'true' : 'false'}
  data-skipped-for-week={isSkippedForWeek ? 'true' : 'false'}
  class="rounded-xl border p-3 transition focus:outline-none {isFocused
    ? 'border-emerald-400 bg-emerald-50/30 ring-2 ring-emerald-200/70'
    : isSkippedForWeek
      ? 'border-slate-200 bg-slate-50/80'
      : isRecentlyDone
        ? 'border-slate-200/80 bg-slate-50/70 opacity-85'
        : item.isReady
          ? 'border-slate-200/70 bg-slate-50/50'
          : 'border-slate-200 bg-white shadow-2xs'}"
>
  <div class="flex items-start justify-between gap-2">
    <div class="min-w-0 flex-1">
      <div class="flex flex-wrap items-center gap-1.5">
        <div class="flex min-w-0 items-center gap-1">
          <span
            data-testid="prep-row-kind-icon"
            data-file-kind={officeMeta ? officeMeta.format : item.kind}
            class="inline-flex shrink-0 items-center"
            aria-hidden="true"
          >
            {#if item.kind === 'pdf'}
              <FileText class="h-3.5 w-3.5 text-sky-600" />
            {:else if item.kind === 'image'}
              <Image class="h-3.5 w-3.5 text-sky-600" />
            {:else if item.kind === 'office' && officeMeta}
              <OfficeFormatIcon format={officeMeta.format} class="h-3.5 w-3.5 text-sky-600" />
            {:else}
              <File class="h-3.5 w-3.5 text-sky-600" />
            {/if}
          </span>
          <button
            type="button"
            onclick={() => onInspectAsset(item.assetId)}
            title="Edit default Prep Steps & Print Settings for {item.title}"
            class="min-h-6 cursor-pointer truncate rounded text-left text-xs font-semibold underline-offset-2 transition hover:text-emerald-800 hover:underline {FOCUS_RING} {item.isReady
              ? 'text-slate-600'
              : 'text-slate-900'}"
          >
            {item.title}
          </button>
          <button
            type="button"
            data-testid="prep-inspect-asset-btn"
            title="Edit default Prep Steps & Print Settings"
            aria-label="Edit default Prep Steps for {item.title}"
            onclick={() => onInspectAsset(item.assetId)}
            class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-emerald-800 {FOCUS_RING}"
          >
            <ExternalLink class="h-3 w-3" aria-hidden="true" />
          </button>
        </div>
        <span
          data-testid="prep-row-kind-badge"
          class="shrink-0 rounded px-1.5 py-0.5 text-[11px] font-semibold uppercase {officeMeta
            ? officeMeta.pillClasses
            : 'bg-slate-100 text-slate-600'}"
        >
          {fileBadgeLabel}
        </span>
        {#if alsoDayLabels.length > 0}
          <span
            data-testid="prep-row-also-days-badge"
            title="Also scheduled on {alsoDayLabels.join(', ')}"
            class="inline-flex shrink-0 items-center rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600 ring-1 ring-slate-200/80"
          >
            Also {alsoDayLabels.join(', ')}
          </span>
        {/if}
        {#if isSkippedForWeek}
          <span
            data-testid="prep-row-skipped-pill"
            class="inline-flex shrink-0 items-center rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600 ring-1 ring-slate-200/80"
          >
            Skipped for week
          </span>
        {:else if isRecentlyDone}
          <span
            data-testid="prep-row-done-just-now-pill"
            class="inline-flex shrink-0 items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600 ring-1 ring-slate-200/80"
          >
            <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
            <span>Done just now</span>
          </span>
        {/if}
        {#if item.isMissing}
          <span
            data-testid="prep-row-missing-file-badge"
            title="Source file is missing from the Vault"
            class="inline-flex shrink-0 items-center gap-1 rounded-full bg-rose-50 px-1.5 py-0.5 text-[11px] font-semibold text-rose-700 ring-1 ring-rose-200/80"
          >
            <AlertTriangle class="h-3 w-3" aria-hidden="true" />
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
      aria-busy={alreadyMadeBusy ? 'true' : undefined}
      disabled={alreadyMadeBusy}
      title={item.alreadyMade
        ? 'Vault-wide: Clear Already Made across all Timetable Weeks'
        : 'Vault-wide: Mark as Already Made across all Timetable Weeks'}
      onclick={() => void onToggleAlreadyMade(item, rowKey)}
      class="inline-flex min-h-6 shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium transition disabled:opacity-60 {FOCUS_RING} {item.alreadyMade
        ? 'bg-emerald-50 text-emerald-800 ring-1 ring-emerald-200 hover:bg-emerald-100'
        : 'border border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
    >
      {#if alreadyMadeBusy}
        <Loader2
          data-testid="prep-already-made-busy-spinner"
          class="h-3 w-3 animate-spin motion-reduce:animate-none"
          aria-hidden="true"
        />
      {:else}
        <PackageCheck class="h-3 w-3" aria-hidden="true" />
      {/if}
      <span>Already Made</span>
    </button>
  </div>

  <!-- Prep Step checkboxes & week-only customize/restore controls -->
  {#if item.steps.length > 0 || (!item.alreadyMade && removedDefaultSteps.length > 0)}
    <div class="mt-2.5 flex flex-wrap items-center gap-1.5">
      {#each displayedSteps as step (step.step)}
        {@const satisfiedByAlreadyMade = step.satisfiedByAlreadyMade || item.alreadyMade}
        {@const checked = step.isCompleted || satisfiedByAlreadyMade}
        {@const stepBusy =
          prep.isSavingStep(item.assetId, step.step) ||
          alreadyMadeBusy ||
          (isMarkingAllDone && !checked)}
        {@const isHighlightedStationStep =
          highlightStepKey !== null && step.step.toLocaleLowerCase() === highlightStepKey}
        <div
          data-testid="prep-step-pill"
          data-step={step.step}
          data-busy={stepBusy ? 'true' : 'false'}
          aria-busy={stepBusy ? 'true' : undefined}
          class="inline-flex min-h-6 items-center rounded-lg border text-xs transition {stepBusy
            ? 'opacity-60'
            : ''} {satisfiedByAlreadyMade
            ? 'border-emerald-200/80 bg-emerald-50/50 text-emerald-800/85'
            : checked
              ? 'border-emerald-200 bg-emerald-50/70 text-emerald-800'
              : isHighlightedStationStep
                ? 'border-slate-300 bg-slate-50/80 text-slate-900'
                : 'border-slate-200 bg-white text-slate-700'}"
        >
          <label
            class="inline-flex min-h-6 items-center gap-1.5 px-2 py-1 {satisfiedByAlreadyMade ||
            stepBusy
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
              onchange={() => void prep.toggleStep(item, step.step)}
              class={stepBusy
                ? 'sr-only'
                : 'h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600/40 disabled:cursor-not-allowed'}
            />
            {#if stepBusy}
              <span
                data-testid="prep-step-busy-spinner"
                class="inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center"
                aria-hidden="true"
              >
                <Loader2 class="h-3 w-3 animate-spin motion-reduce:animate-none" />
              </span>
            {/if}
            <span
              class="font-medium {checked && !satisfiedByAlreadyMade
                ? 'line-through decoration-emerald-500/60'
                : ''}"
            >
              {step.label}
            </span>
            {#if step.isWeekOnly}
              <span
                data-testid="prep-step-week-only-badge"
                title="Added for this Timetable Week only"
                class="rounded bg-slate-100 px-1.5 py-0.5 text-[11px] font-medium leading-tight text-slate-600"
              >
                This week
              </span>
            {/if}
          </label>
          {#if isCustomizing && !satisfiedByAlreadyMade}
            <button
              type="button"
              data-testid="prep-skip-step-btn"
              data-step={step.step}
              aria-label={step.isWeekOnly
                ? `Remove one-off ${step.label} Prep Step for ${item.title}`
                : `Skip ${step.label} Prep Step for ${item.title} this week`}
              title={step.isWeekOnly ? 'Remove for this week' : 'Skip for this week'}
              disabled={stepBusy}
              onclick={() => void prep.removeStep(item, step.step)}
              class="flex h-6 w-6 shrink-0 items-center justify-center rounded-r-lg border-l border-slate-200/80 text-slate-500 transition hover:bg-rose-50 hover:text-rose-700 disabled:opacity-40 {FOCUS_RING}"
            >
              <X class="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          {/if}
        </div>
      {/each}

      {#if isCustomizing && !item.alreadyMade}
        {#each removedDefaultSteps as removedStep (removedStep)}
          {@const restoreLabel = formatStepLabel(removedStep)}
          {@const restoreBusy = prep.isRestoringStep(item.assetId, removedStep)}
          <button
            type="button"
            data-testid="prep-restore-default-step-btn"
            data-step={removedStep}
            aria-busy={restoreBusy ? 'true' : undefined}
            disabled={restoreBusy}
            aria-label="Restore {restoreLabel} Prep Step for {item.title} this week"
            title="Restore skipped default Prep Step for this week"
            onclick={() => void prep.restoreStep(item, removedStep)}
            class="inline-flex min-h-6 items-center gap-1 rounded-lg border border-dashed border-slate-300 bg-slate-50/80 px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-emerald-300 hover:bg-emerald-50/60 hover:text-emerald-800 disabled:opacity-60 {FOCUS_RING}"
          >
            {#if restoreBusy}
              <Loader2 class="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
            {:else}
              <RotateCcw class="h-3 w-3" aria-hidden="true" />
            {/if}
            <span>Restore {restoreLabel}</span>
          </button>
        {/each}
      {/if}

      {#if canMarkAllDone}
        <button
          type="button"
          data-testid="prep-mark-all-done-btn"
          aria-busy={isMarkingAllDone ? 'true' : undefined}
          disabled={isMarkingAllDone || alreadyMadeBusy}
          aria-label="Mark all remaining Prep Steps done for {item.title}"
          title="Mark all {remainingSteps.length} remaining Prep Steps done for this week"
          onclick={() =>
            void prep.markAllDone(
              item,
              remainingSteps.map((step) => step.step)
            )}
          class="inline-flex min-h-6 items-center gap-1 rounded-lg border border-emerald-200/90 bg-emerald-50/70 px-2 py-0.5 text-[11px] font-medium text-emerald-800 transition hover:border-emerald-300 hover:bg-emerald-100/80 hover:text-emerald-900 disabled:opacity-60 {FOCUS_RING}"
        >
          {#if isMarkingAllDone}
            <Loader2
              data-testid="prep-mark-all-busy-spinner"
              class="h-3 w-3 animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          {:else}
            <CheckCheck class="h-3 w-3" aria-hidden="true" />
          {/if}
          <span>Mark all done</span>
        </button>
      {/if}

      {#if !item.alreadyMade && !item.prepNoPrepNeeded && !isAddingStep}
        <button
          type="button"
          data-testid="prep-add-week-step-btn"
          title="Add a one-off Prep Step for this week only"
          aria-label="Add This week Prep Step for {item.title}"
          onclick={() => onOpenAddWeekStepForm(rowKey)}
          class="inline-flex min-h-6 items-center gap-1 rounded-lg border border-dashed border-slate-300 px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
        >
          <Plus class="h-3 w-3" aria-hidden="true" />
          <span>This week</span>
        </button>
      {/if}

      {#if !item.alreadyMade && !item.prepNoPrepNeeded}
        <button
          type="button"
          data-testid="prep-customize-steps-btn"
          aria-pressed={isCustomizing}
          aria-label={isCustomizing
            ? `Done customizing Prep Steps for ${item.title}`
            : `Customize Prep Steps for ${item.title} this week`}
          onclick={() => onToggleCustomize(rowKey, isCustomizing)}
          class="inline-flex min-h-6 items-center gap-1 rounded-lg px-2 py-0.5 text-[11px] font-medium transition {FOCUS_RING} {isCustomizing
            ? 'bg-slate-900 text-white hover:bg-slate-800'
            : 'border border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
        >
          <SlidersHorizontal class="h-3 w-3" aria-hidden="true" />
          <span>
            {isCustomizing
              ? 'Done'
              : removedDefaultSteps.length > 0
                ? `Customize (${removedDefaultSteps.length} skipped)`
                : 'Customize'}
          </span>
        </button>
      {/if}
    </div>
    {#if isCustomizing}
      <p class="mt-1.5 text-[11px] text-slate-500">
        Skip or restore steps for this week only.
      </p>
    {/if}
  {:else if item.prepNoPrepNeeded}
    <p class="mt-2 text-[11px] text-slate-500">No prep needed</p>
  {:else if !item.alreadyMade && !isAddingStep}
    <div class="mt-2">
      <button
        type="button"
        data-testid="prep-add-week-step-btn"
        title="Add a one-off Prep Step for this week only"
        aria-label="Add This week Prep Step for {item.title}"
        onclick={() => onOpenAddWeekStepForm(rowKey)}
        class="inline-flex min-h-6 items-center gap-1 rounded-lg border border-dashed border-slate-300 px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
      >
        <Plus class="h-3 w-3" aria-hidden="true" />
        <span>This week</span>
      </button>
    </div>
  {/if}

  {#if isAddingStep}
    <form
      data-testid="prep-week-step-form"
      onsubmit={(e) => void onSubmitWeekStep(item.assetId, rowKey, e)}
      class="mt-2 space-y-1"
    >
      <div class="flex items-center gap-1.5">
        <input
          use:focusOnMount
          type="text"
          value={weekStepDraft}
          maxlength={80}
          aria-label="Add one-off Prep Step for {item.title}"
          aria-describedby="prep-week-step-hint-{rowKey}"
          data-testid="prep-week-step-input"
          placeholder="One-off Prep Step for this week…"
          oninput={(e) => {
            onChangeWeekStepDraft(e.currentTarget.value);
            if (weekStepError) {
              onClearWeekStepError();
            }
          }}
          class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-900 placeholder:text-slate-500 focus-visible:border-slate-400 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
        />
        <button
          type="submit"
          data-testid="prep-week-step-submit-btn"
          aria-busy={isAddingWeekStepBusy ? 'true' : undefined}
          disabled={weekStepDraft.trim().length === 0 || isAddingWeekStepBusy}
          class="inline-flex min-h-6 items-center gap-1 rounded-lg bg-slate-900 px-2.5 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60 {FOCUS_RING}"
        >
          {#if isAddingWeekStepBusy}
            <Loader2 class="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
          {/if}
          <span>Add</span>
        </button>
        <button
          type="button"
          aria-label="Cancel adding Prep Step"
          onclick={() => onCloseAddWeekStepForm(rowKey, item.assetId)}
          class="flex h-6 w-6 items-center justify-center rounded-lg text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 {FOCUS_RING}"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
      <p
        id="prep-week-step-hint-{rowKey}"
        data-testid="prep-week-step-hint"
        class="text-[11px] text-slate-500"
      >
        Applies to this week only — edit defaults in Asset Inspector.
      </p>
    </form>
    {#if weekStepError}
      <p
        role="alert"
        data-testid="prep-week-step-error"
        class="mt-1 text-[11px] font-medium text-rose-700"
      >
        {weekStepError}
      </p>
    {/if}
  {/if}
</div>
