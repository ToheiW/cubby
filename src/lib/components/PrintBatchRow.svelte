<script lang="ts">
  import {
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    PackageCheck,
    RotateCcw,
    Save,
    SlidersHorizontal,
    XCircle,
  } from 'lucide-svelte';
  import type { BatchItemOutcome, PrintProfile, PrintSettings } from '$lib/types';
  import {
    DUPLEX_MODE_OPTIONS,
    PAPER_SIZE_OPTIONS,
    PAPER_SOURCE_OPTIONS,
    SCALING_MODE_OPTIONS,
    formatDuplexMode,
    formatPaperSize,
    formatPaperSource,
    formatScalingMode,
  } from '$lib/utils/printSettingsFormat';
  import {
    FOCUS_RING,
    WEEKDAY_SHORT_LABELS,
    defaultScalingForKind,
    estimateRowSheets,
    getPrepPrintStateBadge,
    getRowValidation,
    hasUnknownPageCount,
    isProfileEdited,
    isRowDirty,
    type EditableBatchRow,
  } from './printBatchHelpers';

  interface Props {
    row: EditableBatchRow;
    outcome: BatchItemOutcome | undefined;
    rowSubmitted: boolean;
    isBusy: boolean;
    rowExpanded: boolean;
    printProfiles: PrintProfile[];
    showWeekdayInSlotBadges: boolean;
    onToggleChecked: (checked: boolean) => void;
    onToggleOptions: () => void;
    onCopiesInput: (nextText: string) => void;
    onApplyProfile: (profileId: string) => void;
    onResetRow: () => void;
    onSaveRowAsDefault: () => void;
    onUpdateSettings: (patch: Partial<PrintSettings>) => void;
  }

  let {
    row,
    outcome,
    rowSubmitted,
    isBusy,
    rowExpanded,
    printProfiles,
    showWeekdayInSlotBadges,
    onToggleChecked,
    onToggleOptions,
    onCopiesInput,
    onApplyProfile,
    onResetRow,
    onSaveRowAsDefault,
    onUpdateSettings,
  }: Props = $props();

  const rowControlsDisabled = $derived(isBusy || rowSubmitted);
  const dirty = $derived(isRowDirty(row));
  const profileEdited = $derived(isProfileEdited(row, printProfiles));
  const validation = $derived(getRowValidation(row));
  const rowSheets = $derived(estimateRowSheets(row));
  const trimmedRange = $derived((row.settings.pageRange ?? '').trim());
  const nonDefaultScaling = $derived(
    row.settings.scalingMode !== defaultScalingForKind(row.kind)
  );
  const hasSecondaryException = $derived(
    row.settings.paperSize !== 'a4' ||
      row.settings.paperSource !== 'auto' ||
      row.settings.duplexMode !== 'oneSided' ||
      trimmedRange.length > 0 ||
      nonDefaultScaling
  );
  const prepBadge = $derived(getPrepPrintStateBadge(row.prepPrintState));
</script>

<div
  data-testid="print-batch-row"
  data-asset-id={row.assetId}
  class="rounded-xl border p-3 transition {!row.checked
    ? 'border-slate-200/80 bg-slate-50/80'
    : rowSubmitted
      ? 'border-emerald-200/80 bg-emerald-50/30'
      : 'border-slate-200 bg-white'}"
>
  <!-- Row Header -->
  <div class="flex items-start justify-between gap-2">
    <div class="flex min-w-0 flex-1 items-start gap-2.5">
      <input
        type="checkbox"
        aria-label="Include {row.title}"
        checked={row.checked}
        disabled={rowControlsDisabled}
        onchange={(e) => onToggleChecked(e.currentTarget.checked)}
        class="mt-0.5 h-4 w-4 shrink-0 rounded border-slate-300 text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
      />
      <div class="min-w-0 flex-1">
        <div class="flex min-w-0 items-center gap-1.5">
          <span
            title={row.filename ? `${row.title} (${row.filename})` : row.title}
            class="min-w-0 truncate text-sm font-semibold {!row.checked
              ? 'text-slate-500'
              : 'text-slate-900'}"
          >
            {row.title}
          </span>
          <span
            class="shrink-0 rounded bg-slate-100 px-1.5 py-0.5 text-[11px] font-semibold uppercase text-slate-600"
          >
            {row.kind}
          </span>
          {#if prepBadge}
            <span
              data-testid="row-prep-status-badge"
              data-prep-state={row.prepPrintState}
              title={prepBadge.title}
              class="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {prepBadge.classes}"
            >
              {#if prepBadge.icon === 'printed'}
                <Check class="h-3 w-3 shrink-0" aria-hidden="true" />
              {:else if prepBadge.icon === 'alreadyMade'}
                <PackageCheck class="h-3 w-3 shrink-0" aria-hidden="true" />
              {/if}
              <span>{prepBadge.label}</span>
            </span>
          {/if}
          {#if hasUnknownPageCount(row) && !trimmedRange}
            <span
              data-testid="row-page-estimate"
              title="Exact page count is determined when converted for printing"
              class="shrink-0 text-[11px] text-slate-600 tabular-nums"
            >
              ? pages · Estimated on print
            </span>
          {:else}
            <span
              data-testid="row-page-estimate"
              class="shrink-0 text-[11px] text-slate-600 tabular-nums"
            >
              ~{rowSheets} {rowSheets === 1 ? 'sheet' : 'sheets'}
            </span>
          {/if}
        </div>
        {#if row.slotContexts.length > 0}
          <div class="mt-1 flex flex-wrap items-center gap-1" data-testid="slot-badges">
            {#each row.slotContexts as ctx}
              <span
                class="inline-flex items-center gap-1 rounded-full bg-indigo-50 px-2 py-0.5 text-[11px] font-medium text-indigo-800 ring-1 ring-indigo-200/70"
              >
                {#if showWeekdayInSlotBadges && WEEKDAY_SHORT_LABELS[ctx.weekday]}
                  <span class="font-semibold text-indigo-900">
                    {WEEKDAY_SHORT_LABELS[ctx.weekday]}
                  </span>
                  <span class="text-indigo-400">·</span>
                {/if}
                <span>{ctx.slotLabel ?? ctx.timeLabel}</span>
                {#if ctx.slotLabel && ctx.timeLabel}
                  <span class="text-indigo-700">· {ctx.timeLabel}</span>
                {/if}
              </span>
            {/each}
          </div>
        {/if}
      </div>
    </div>

    <div class="flex shrink-0 items-center gap-1.5">
      {#if outcome}
        <span
          data-testid="row-outcome"
          data-status={outcome.status}
          class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold {outcome.status ===
          'submitted'
            ? 'bg-emerald-50 text-emerald-800 ring-1 ring-emerald-200'
            : outcome.status === 'failed'
              ? 'bg-rose-50 text-rose-800 ring-1 ring-rose-200'
              : 'bg-slate-100 text-slate-700 ring-1 ring-slate-200'}"
        >
          {#if outcome.status === 'submitted'}
            <CheckCircle2 class="h-3 w-3 shrink-0" />
            <span>Sent</span>
            {#if outcome.cupsJobId}
              <span class="font-normal text-emerald-800 tabular-nums">· {outcome.cupsJobId}</span>
            {/if}
          {:else if outcome.status === 'failed'}
            <XCircle class="h-3 w-3 shrink-0" />
            <span>Failed</span>
          {:else}
            <span>Unsent</span>
          {/if}
        </span>
      {/if}

      {#if dirty && !rowSubmitted}
        <button
          type="button"
          disabled={rowControlsDisabled}
          aria-label="Reset settings for {row.title}"
          onclick={onResetRow}
          class="lv-press inline-flex h-7 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 text-[11px] font-medium text-slate-600 hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
        >
          <RotateCcw class="h-3 w-3" />
          <span>Reset</span>
        </button>
        <button
          type="button"
          title="Save these settings as this Asset's default in your Vault"
          disabled={row.isSavingDefault || rowControlsDisabled || validation.hasError}
          onclick={onSaveRowAsDefault}
          class="lv-press inline-flex h-7 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 text-[11px] font-semibold text-slate-700 hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
        >
          <Save class="h-3 w-3" />
          <span>{row.isSavingDefault ? 'Saving…' : 'Save as default'}</span>
        </button>
      {:else if row.savedDefaultFeedback}
        <span
          role="status"
          aria-live="polite"
          aria-atomic="true"
          class="inline-flex items-center gap-1 text-[11px] font-medium text-emerald-700"
        >
          <Check class="h-3 w-3" />
          <span>Saved as default</span>
        </span>
      {/if}
    </div>
  </div>

  <!-- F13: Full-width inline failure callout below row header -->
  {#if outcome?.status === 'failed' && outcome.error}
    <div
      role="alert"
      data-testid="row-error-callout"
      class="mt-2 flex items-start gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
    >
      <XCircle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600" />
      <span class="min-w-0 break-words [overflow-wrap:anywhere]">{outcome.error}</span>
    </div>
  {/if}

  <!-- F4: Proportional primary row + collapsible Options drawer (hidden when unchecked) -->
  {#if row.checked}
    <div class="mt-2.5 flex flex-wrap items-end gap-2.5">
      <!-- Print Profile -->
      <label class="min-w-[150px] max-w-[230px] flex-1 space-y-1">
        <span class="flex items-center gap-1.5 text-[11px] font-medium text-slate-600">
          <span>Print Profile</span>
          {#if profileEdited}
            <span
              class="rounded bg-amber-100 px-1.5 py-0.5 text-[11px] font-medium text-amber-800"
            >
              Edited
            </span>
          {/if}
        </span>
        <select
          aria-label="Print Profile for {row.title}"
          value={row.printProfileId ?? ''}
          disabled={rowControlsDisabled}
          onchange={(e) => onApplyProfile(e.currentTarget.value)}
          class="h-7 w-full rounded-md border border-slate-200 bg-white px-2 text-xs text-slate-800 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {FOCUS_RING}"
        >
          <option value="">Custom</option>
          {#each printProfiles as profile (profile.id)}
            <option value={profile.id}>{profile.name}</option>
          {/each}
        </select>
      </label>

      <!-- Copies -->
      <div class="w-20 space-y-1">
        <label
          for="copies-{row.assetId}"
          class="block text-[11px] font-medium text-slate-600"
        >
          Copies
        </label>
        <input
          id="copies-{row.assetId}"
          type="number"
          aria-label="Copies for {row.title}"
          aria-invalid={validation.copies.valid ? undefined : 'true'}
          aria-describedby={validation.copies.error
            ? `copies-error-${row.assetId}`
            : undefined}
          min="1"
          max="999"
          step="1"
          disabled={rowControlsDisabled}
          value={row.copiesText}
          oninput={(e) => onCopiesInput(e.currentTarget.value)}
          class="h-7 w-full rounded-md border px-2 text-xs tabular-nums disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {validation
            .copies.valid
            ? 'border-slate-200 bg-white text-slate-800'
            : 'border-rose-400 bg-rose-50/50 text-rose-900'} {FOCUS_RING}"
        />
      </div>

      <!-- Color / Grayscale -->
      <div class="space-y-1">
        <span class="block text-[11px] font-medium text-slate-600">Color</span>
        <label
          class="flex h-7 cursor-pointer items-center gap-1.5 rounded-md border border-slate-200 bg-white px-2.5 text-xs text-slate-800 {rowControlsDisabled
            ? 'cursor-not-allowed bg-slate-100 text-slate-500'
            : ''}"
        >
          <input
            type="checkbox"
            aria-label="Grayscale for {row.title}"
            disabled={rowControlsDisabled}
            checked={row.settings.colorMode === 'grayscale'}
            onchange={(e) =>
              onUpdateSettings({
                colorMode: e.currentTarget.checked ? 'grayscale' : 'color',
              })}
            class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
          />
          <span>Grayscale</span>
        </label>
      </div>

      <!-- Scannable secondary settings summary + Options toggle -->
      <div class="ml-auto flex min-w-0 flex-wrap items-center gap-1.5 pt-4">
        <button
          type="button"
          data-testid="row-settings-summary"
          aria-expanded={rowExpanded}
          aria-controls="row-options-{row.assetId}"
          disabled={isBusy}
          onclick={onToggleOptions}
          class="inline-flex h-7 max-w-full items-center gap-1.5 rounded-md border px-2.5 text-[11px] transition disabled:cursor-not-allowed disabled:opacity-60 {!validation
            .page.valid
            ? 'border-rose-300 bg-rose-50 text-rose-800 hover:bg-rose-100'
            : hasSecondaryException
              ? 'border-amber-200 bg-amber-50/60 text-slate-700 hover:bg-amber-50'
              : 'border-slate-200 bg-slate-50 text-slate-600 hover:bg-slate-100'} {FOCUS_RING}"
        >
          <span class="truncate">
            <span
              class={row.settings.paperSize !== 'a4'
                ? 'font-semibold text-amber-800'
                : 'text-slate-600'}
            >
              {formatPaperSize(row.settings.paperSize ?? 'a4')}
            </span>
            <span class="mx-1 text-slate-500">·</span>
            <span
              class={row.settings.paperSource !== 'auto'
                ? 'font-semibold text-amber-800'
                : 'text-slate-600'}
            >
              {formatPaperSource(row.settings.paperSource ?? 'auto')}
            </span>
            <span class="mx-1 text-slate-500">·</span>
            <span
              class={row.settings.duplexMode !== 'oneSided'
                ? 'font-semibold text-indigo-700'
                : 'text-slate-600'}
            >
              {formatDuplexMode(row.settings.duplexMode ?? 'oneSided')}
            </span>
            <span class="mx-1 text-slate-500">·</span>
            {#if !validation.page.valid}
              <span class="font-semibold text-rose-700">Invalid pages</span>
            {:else if trimmedRange}
              <span class="font-semibold text-indigo-700 tabular-nums">
                p. {trimmedRange}
              </span>
            {:else}
              <span class="text-slate-600">All</span>
            {/if}
            {#if nonDefaultScaling}
              <span class="mx-1 text-slate-500">·</span>
              <span class="font-semibold text-slate-800">
                {formatScalingMode(
                  row.settings.scalingMode ?? defaultScalingForKind(row.kind)
                )}
              </span>
            {/if}
          </span>
        </button>

        <button
          type="button"
          aria-expanded={rowExpanded}
          aria-controls="row-options-{row.assetId}"
          aria-label="{rowExpanded ? 'Hide' : 'Show'} options for {row.title}"
          disabled={isBusy}
          onclick={onToggleOptions}
          class="lv-press inline-flex h-7 items-center gap-1 rounded-md border border-slate-200 bg-white px-2 text-[11px] font-medium text-slate-700 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
        >
          <SlidersHorizontal class="h-3 w-3 text-slate-500" />
          <span>Options</span>
          {#if rowExpanded}
            <ChevronUp class="h-3 w-3 text-slate-500" />
          {:else}
            <ChevronDown class="h-3 w-3 text-slate-500" />
          {/if}
        </button>
      </div>
    </div>

    {#if validation.copies.error}
      <p
        id="copies-error-{row.assetId}"
        role="alert"
        class="mt-1 text-[11px] font-medium text-rose-700"
      >
        {validation.copies.error}
      </p>
    {/if}

    <!-- Expandable Options Sub-panel -->
    {#if rowExpanded}
      <div
        id="row-options-{row.assetId}"
        data-testid="row-options-panel"
        class="mt-2.5 grid grid-cols-2 gap-2.5 rounded-lg border border-slate-200/80 bg-slate-50/70 p-2.5 sm:grid-cols-3 lg:grid-cols-5"
      >
        <label class="block space-y-1">
          <span class="text-[11px] font-medium text-slate-600">Paper Size</span>
          <select
            aria-label="Paper Size for {row.title}"
            disabled={rowControlsDisabled}
            value={row.settings.paperSize}
            onchange={(e) =>
              onUpdateSettings({
                paperSize: e.currentTarget.value as PrintSettings['paperSize'],
              })}
            class="h-7 w-full rounded-md border border-slate-200 bg-white px-2 text-xs text-slate-800 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {FOCUS_RING}"
          >
            {#each PAPER_SIZE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </label>

        <label class="block space-y-1">
          <span class="text-[11px] font-medium text-slate-600">Tray</span>
          <select
            aria-label="Tray for {row.title}"
            disabled={rowControlsDisabled}
            value={row.settings.paperSource}
            onchange={(e) =>
              onUpdateSettings({
                paperSource: e.currentTarget.value as PrintSettings['paperSource'],
              })}
            class="h-7 w-full rounded-md border border-slate-200 bg-white px-2 text-xs text-slate-800 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {FOCUS_RING}"
          >
            {#each PAPER_SOURCE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </label>

        <label class="block space-y-1">
          <span class="text-[11px] font-medium text-slate-600">Sides</span>
          <select
            aria-label="Duplex Mode for {row.title}"
            disabled={rowControlsDisabled}
            value={row.settings.duplexMode}
            onchange={(e) =>
              onUpdateSettings({
                duplexMode: e.currentTarget.value as PrintSettings['duplexMode'],
              })}
            class="h-7 w-full rounded-md border border-slate-200 bg-white px-2 text-xs text-slate-800 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {FOCUS_RING}"
          >
            {#each DUPLEX_MODE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </label>

        <div class="block space-y-1">
          <label
            for="pages-{row.assetId}"
            class="block text-[11px] font-medium text-slate-600"
          >
            Pages
          </label>
          <input
            id="pages-{row.assetId}"
            type="text"
            aria-label="Page Range for {row.title}"
            aria-invalid={validation.page.valid ? undefined : 'true'}
            aria-describedby={validation.page.error
              ? `page-error-${row.assetId}`
              : undefined}
            disabled={rowControlsDisabled}
            placeholder="All (e.g. 1-3, 5)"
            value={row.settings.pageRange ?? ''}
            oninput={(e) =>
              onUpdateSettings({
                pageRange: e.currentTarget.value || null,
              })}
            class="h-7 w-full rounded-md border px-2 text-xs placeholder:text-slate-500 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {validation
              .page.valid
              ? 'border-slate-200 bg-white text-slate-800'
              : 'border-rose-400 bg-rose-50/50 text-rose-900'} {FOCUS_RING}"
          />
          {#if validation.page.error}
            <p
              id="page-error-{row.assetId}"
              role="alert"
              class="text-[11px] font-medium text-rose-700"
            >
              {validation.page.error}
            </p>
          {/if}
        </div>

        <label class="block space-y-1">
          <span class="text-[11px] font-medium text-slate-600">Scaling</span>
          <select
            aria-label="Scaling for {row.title}"
            disabled={rowControlsDisabled}
            value={row.settings.scalingMode}
            onchange={(e) =>
              onUpdateSettings({
                scalingMode: e.currentTarget.value as PrintSettings['scalingMode'],
              })}
            class="h-7 w-full rounded-md border border-slate-200 bg-white px-2 text-xs text-slate-800 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {FOCUS_RING}"
          >
            {#each SCALING_MODE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </label>
      </div>
    {/if}
  {/if}
</div>
