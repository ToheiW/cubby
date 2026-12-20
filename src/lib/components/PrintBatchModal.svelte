<script lang="ts">
  import { untrack } from 'svelte';
  import {
    AlertTriangle,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronUp,
    ExternalLink,
    Loader2,
    Printer,
    RefreshCw,
    RotateCcw,
    X,
  } from 'lucide-svelte';
  import { useDesktopShell, useVaultStore } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import {
    FOCUS_RING,
    PrintBatchSession,
    WEEKDAY_SHORT_LABELS,
  } from '$lib/store/printBatchSession.svelte';
  import type { PrintBatchSlotContext, ResolvePrintBatchInput } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { formatWeekDateRange } from '$lib/utils/timetableDate';
  import PrintBatchPreflightBanner from './PrintBatchPreflightBanner.svelte';
  import PrintBatchRow from './PrintBatchRow.svelte';

  interface Props {
    input: ResolvePrintBatchInput;
    isBackgrounded?: boolean;
    printersRefreshToken?: number;
    onClose: () => void;
  }

  let {
    input,
    isBackgrounded = false,
    printersRefreshToken = 0,
    onClose,
  }: Props = $props();

  const vaultStore = useVaultStore();
  const desktopShell = useDesktopShell();
  const shellModals = useShellModals();

  const session = new PrintBatchSession({ vaultStore, desktopShell });

  $effect(() => {
    void session.load(input);
  });

  let lastPrintersRefreshToken = untrack(() => printersRefreshToken);
  $effect(() => {
    const token = printersRefreshToken;
    if (token > lastPrintersRefreshToken) {
      lastPrintersRefreshToken = token;
      untrack(() => session.handlePrintersRefreshed());
    }
  });

  function scrollToSkippedSection() {
    const el = document.getElementById('skipped-items-section');
    el?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  }

  function requestClose() {
    if (session.isBusy) {
      return;
    }
    if (session.canRetryRemaining) {
      session.pendingDiscardConfirm = true;
      return;
    }
    onClose();
  }

  function handleKeydown(event: KeyboardEvent) {
    if (isBackgrounded) {
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (session.isBusy) {
        return;
      }
      if (session.pendingDiscardConfirm) {
        session.cancelDiscardConfirm();
        return;
      }
      if (session.pendingLargeBatchConfirm) {
        session.cancelLargeBatchConfirm();
        return;
      }
      requestClose();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      if (session.isBusy || session.isBatchCompleted) {
        return;
      }
      if (session.canRetryRemaining && session.canExecuteRetry) {
        event.preventDefault();
        void session.retryRemaining(false);
      } else if (!session.canRetryRemaining && session.canSubmit) {
        event.preventDefault();
        session.triggerPrintFlow();
      }
    }
  }
</script>

{#snippet slotBadges(contexts: PrintBatchSlotContext[], testId: string)}
  {#if contexts.length > 0}
    <div class="mt-1 flex flex-wrap items-center gap-1" data-testid={testId}>
      {#each contexts as ctx}
        <span
          class="inline-flex items-center gap-1 rounded-full bg-indigo-50 px-2 py-0.5 text-[11px] font-medium text-indigo-800 ring-1 ring-indigo-200/70"
        >
          {#if session.showWeekdayInSlotBadges && WEEKDAY_SHORT_LABELS[ctx.weekday]}
            <span class="font-semibold text-indigo-900">{WEEKDAY_SHORT_LABELS[ctx.weekday]}</span>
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
{/snippet}

<svelte:window onkeydown={handleKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget && !isBackgrounded) {
      requestClose();
    }
  }}
>
  <div
    role="dialog"
    aria-modal="true"
    aria-labelledby="print-batch-modal-title"
    data-testid="print-batch-modal"
    use:focusTrap={{ trap: !isBackgrounded }}
    class="lv-modal-enter flex max-h-[90vh] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <header class="flex items-start justify-between gap-4 border-b border-slate-200 px-5 py-4">
      <div class="min-w-0">
        <div class="flex min-w-0 items-center gap-2">
          <Printer class="h-4 w-4 shrink-0 text-slate-700" />
          <h2
            id="print-batch-modal-title"
            title={session.batch ? `Print Batch — ${session.batch.title}` : 'Print Batch'}
            class="truncate text-base font-semibold text-slate-900"
          >
            Print Batch{session.batch ? ` — ${session.batch.title}` : ''}
          </h2>
        </div>
        {#if session.batch?.weekStartDate}
          <p data-testid="print-batch-week-range" class="mt-0.5 text-xs text-slate-600">
            Week of {formatWeekDateRange(session.batch.weekStartDate)}
          </p>
        {/if}
      </div>
      <button
        type="button"
        aria-label="Close Print Batch"
        disabled={session.isBusy}
        onclick={requestClose}
        class="lv-press shrink-0 rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40 {FOCUS_RING}"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <!-- Body -->
    <div class="flex-1 space-y-4 overflow-y-auto px-5 py-4">
      {#if session.isLoading}
        <div
          role="status"
          aria-live="polite"
          aria-atomic="true"
          class="flex items-center justify-center gap-2 py-12 text-sm text-slate-600"
        >
          <Loader2 class="h-4 w-4 animate-spin" />
          <span>Loading Assets and printers…</span>
        </div>
      {:else if session.loadError}
        <div
          role="alert"
          class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-xs text-rose-800"
        >
          <span class="min-w-0 flex-1 break-words">{session.loadError}</span>
          <button
            type="button"
            onclick={() => void session.load()}
            class="lv-press inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-rose-300 bg-white px-2.5 py-1 text-xs font-semibold text-rose-800 hover:bg-rose-100 {FOCUS_RING}"
          >
            <RefreshCw class="h-3.5 w-3.5" />
            <span>Retry</span>
          </button>
        </div>
      {:else}
        <!-- Persistent Phase-1 Asset skip alert banner -->
        {#if session.phase1SkippedNoticeCount > 0}
          <div
            role="alert"
            data-testid="phase1-skipped-alert"
            class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-900"
          >
            <div class="flex min-w-0 items-center gap-2 font-medium">
              <AlertTriangle class="h-4 w-4 shrink-0 text-amber-700" />
              <span>
                {session.phase1SkippedNoticeCount}
                {session.phase1SkippedNoticeCount === 1 ? 'Asset' : 'Assets'} couldn't be prepared and moved to Skipped / Print manually.
              </span>
            </div>
            <div class="flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                onclick={scrollToSkippedSection}
                class="lv-press rounded-lg border border-amber-300 bg-white px-2.5 py-1 text-xs font-semibold text-amber-900 hover:bg-amber-100 {FOCUS_RING}"
              >
                View skipped
              </button>
              <button
                type="button"
                aria-label="Dismiss skipped notice"
                onclick={() => session.dismissPhase1SkippedNotice()}
                class="rounded-md p-1 text-amber-800 hover:bg-amber-100 {FOCUS_RING}"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        {/if}

        <!-- Target Printer & Live Status Banner (hidden on Day Off or empty) -->
        {#if session.showPrinterSection}
          <PrintBatchPreflightBanner
            {session}
            onOpenPrinterSettings={() => shellModals.openSettings('printers')}
          />
        {/if}

        <!-- Safety-cap warning / override confirmation -->
        {#if !session.isBatchCompleted && (session.safetyCapErrorMessage || session.activeSafetyCapExceedance)}
          {@const capSheets = session.canRetryRemaining
            ? session.remainingRetrySheets
            : session.totalEstimatedSheets}
          <div
            role="alert"
            data-testid="safety-cap-banner"
            class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-300 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-900"
          >
            <div class="flex min-w-0 items-start gap-2">
              <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-700" />
              <span class="min-w-0 break-words font-medium">
                {session.safetyCapErrorMessage ?? session.activeSafetyCapExceedance}
              </span>
            </div>
            <button
              type="button"
              disabled={session.isBusy ||
                (session.canRetryRemaining ? !session.canExecuteRetry : !session.canSubmit)}
              onclick={() => session.requestSafetyCapOverride()}
              class="lv-press shrink-0 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-amber-700 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
            >
              {#if session.safetyCapErrorMessage}
                Print anyway (exceeds limit)
              {:else}
                Print all {capSheets} {capSheets === 1 ? 'sheet' : 'sheets'} anyway
              {/if}
            </button>
          </div>
        {/if}

        {#if session.prepSyncWarning}
          <div
            role="status"
            data-testid="print-prep-sync-warning"
            class="flex items-start gap-2 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-900"
          >
            <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-700" aria-hidden="true" />
            <span>{session.prepSyncWarning}</span>
          </div>
        {/if}

        {#if session.executionError}
          <div
            role="alert"
            class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-800 break-words"
          >
            {session.executionError}
          </div>
        {/if}

        {#if session.batch?.isDayOff}
          <div class="rounded-xl border border-amber-200 bg-amber-50 px-4 py-6 text-center text-xs text-amber-900">
            This day is marked as a Day Off{session.batch.dayOffReason
              ? ` (${session.batch.dayOffReason})`
              : ''}.
            No scheduled Assets to print.
          </div>
        {:else if session.rows.length === 0 && session.skippedItems.length === 0}
          <div class="rounded-xl border border-dashed border-slate-200 px-4 py-8 text-center text-xs text-slate-600">
            No Assets found to print for this selection.
          </div>
        {/if}

        <!-- Printable Assets List -->
        {#if session.rows.length > 0}
          <section aria-label="Printable Assets" class="space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2.5">
                {#if !session.hasAlreadyPreppedRows}
                  <label class="inline-flex cursor-pointer items-center gap-1.5 text-xs font-medium text-slate-700">
                    <input
                      type="checkbox"
                      aria-label="Select all Assets"
                      checked={session.allRowsSelected}
                      indeterminate={session.someRowsSelected && !session.allRowsSelected}
                      disabled={session.isBusy || session.selectableRows.length === 0}
                      onchange={(e) => session.setAllRowsSelected(e.currentTarget.checked)}
                      class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
                    />
                    <span>Select all</span>
                  </label>
                {/if}
                <h3 class="text-xs font-semibold uppercase tracking-wide text-slate-600 tabular-nums">
                  Printable Assets ({session.checkedRows.length}/{session.rows.length})
                </h3>
                {#if session.hasAlreadyPreppedRows}
                  <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Batch selection">
                    {#if session.needsPrintRows.length > 0}
                      <button
                        type="button"
                        data-testid="print-batch-select-needed-btn"
                        disabled={session.isBusy || session.selectableNeedsPrintRows.length === 0}
                        onclick={() => session.selectNeededRows()}
                        class="lv-press inline-flex min-h-6 items-center rounded-md border border-slate-200 bg-white px-2 py-0.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-45 {FOCUS_RING}"
                      >
                        Select needed
                      </button>
                    {/if}
                    <button
                      type="button"
                      data-testid="print-batch-select-all-prepped-btn"
                      disabled={session.isBusy || session.selectableRows.length === 0}
                      onclick={() => session.selectAllIncludingPrepped()}
                      class="lv-press inline-flex min-h-6 items-center rounded-md px-2 py-0.5 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-45 {FOCUS_RING}"
                    >
                      Select all (incl. prepped)
                    </button>
                    <button
                      type="button"
                      data-testid="print-batch-deselect-all-btn"
                      disabled={session.isBusy || !session.someRowsSelected}
                      onclick={() => session.deselectAllRows()}
                      class="lv-press inline-flex min-h-6 items-center rounded-md px-2 py-0.5 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-45 {FOCUS_RING}"
                    >
                      Deselect all
                    </button>
                  </div>
                {/if}
              </div>

              <label class="inline-flex cursor-pointer items-center gap-1.5 text-xs font-medium text-slate-700">
                <input
                  type="checkbox"
                  aria-label="Set all Assets to Grayscale"
                  checked={session.allRowsGrayscale}
                  indeterminate={session.someRowsGrayscale && !session.allRowsGrayscale}
                  disabled={session.isBusy || session.editableGrayscaleScopeRows.length === 0}
                  onchange={(e) => session.setAllRowsGrayscale(e.currentTarget.checked)}
                  class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
                />
                <span>
                  Grayscale{session.checkedRows.length > 0 &&
                  session.checkedRows.length < session.rows.length
                    ? ' (selected)'
                    : ''}
                </span>
              </label>
            </div>

            {#if session.showAllPreppedNotice}
              <div
                role="status"
                data-testid="print-batch-all-prepped-notice"
                class="flex items-start gap-2 rounded-xl border border-emerald-200 bg-emerald-50 px-3.5 py-2.5 text-xs text-emerald-900"
              >
                <CheckCircle2 class="mt-0.5 h-4 w-4 shrink-0 text-emerald-600" aria-hidden="true" />
                <span>
                  Everything here is already printed, Already Made, or marked No print needed. Check
                  any Asset below to reprint it.
                </span>
              </div>
            {/if}

            {#if !session.hasAlreadyPreppedRows}
              <div class="space-y-2.5">
                {#each session.rows as row (row.assetId)}
                  <PrintBatchRow {session} {row} />
                {/each}
              </div>
            {:else}
              {#if session.needsPrintRows.length > 0}
                <div data-testid="print-batch-needs-print-section" class="space-y-2">
                  <h4 class="text-xs font-semibold text-slate-700 tabular-nums">
                    Needs printing ({session.needsPrintRows.length})
                  </h4>
                  <div class="space-y-2.5">
                    {#each session.needsPrintRows as row (row.assetId)}
                      <PrintBatchRow {session} {row} />
                    {/each}
                  </div>
                </div>
              {/if}

              <div
                data-testid="print-batch-already-prepped-section"
                data-expanded={session.alreadyPreppedExpanded ? 'true' : 'false'}
                class="rounded-xl border border-slate-200/80 bg-slate-50/50"
              >
                <button
                  type="button"
                  data-testid="print-batch-already-prepped-toggle"
                  aria-expanded={session.alreadyPreppedExpanded}
                  aria-controls="print-batch-already-prepped-list"
                  onclick={() => session.toggleAlreadyPreppedExpanded()}
                  class="flex w-full items-center justify-between gap-2 rounded-xl px-3.5 py-2.5 text-left text-xs font-semibold text-slate-700 transition hover:bg-slate-100/70 {FOCUS_RING}"
                >
                  <span class="flex min-w-0 flex-wrap items-center gap-2">
                    <span class="tabular-nums">
                      Already prepped / No print needed ({session.alreadyPreppedRows.length})
                    </span>
                    {#if session.checkedAlreadyPreppedCount > 0}
                      <span
                        class="rounded-full bg-slate-200/80 px-2 py-0.5 text-[11px] font-medium text-slate-700 tabular-nums"
                      >
                        {session.checkedAlreadyPreppedCount} selected
                      </span>
                    {/if}
                  </span>
                  <span class="inline-flex shrink-0 items-center gap-1 text-[11px] font-medium text-slate-600">
                    <span>{session.alreadyPreppedExpanded ? 'Hide' : 'Show'}</span>
                    {#if session.alreadyPreppedExpanded}
                      <ChevronUp class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                    {:else}
                      <ChevronDown class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                    {/if}
                  </span>
                </button>

                {#if session.alreadyPreppedExpanded}
                  <div
                    id="print-batch-already-prepped-list"
                    class="space-y-2.5 border-t border-slate-200/70 p-3"
                  >
                    {#each session.alreadyPreppedRows as row (row.assetId)}
                      <PrintBatchRow {session} {row} />
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          </section>
        {/if}

        <!-- Skipped / Print manually section -->
        {#if session.skippedItems.length > 0}
          <section
            id="skipped-items-section"
            aria-label="Skipped / Print manually"
            data-testid="skipped-items-section"
            class="space-y-2 rounded-xl border border-amber-200/80 bg-amber-50/40 p-3.5"
          >
            <h3 class="text-xs font-semibold uppercase tracking-wide text-amber-900 tabular-nums">
              Skipped / Print manually ({session.skippedItems.length})
            </h3>
            <ul class="space-y-2">
              {#each session.skippedItems as skipped (skipped.assetId)}
                <li
                  data-testid="skipped-item-row"
                  data-asset-id={skipped.assetId}
                  class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-200/70 bg-white px-3 py-2 text-xs"
                >
                  <div class="min-w-0 flex-1 space-y-1">
                    <div class="font-semibold text-slate-900 break-words [overflow-wrap:anywhere]">
                      {skipped.title}
                    </div>
                    {@render slotBadges(skipped.slotContexts, 'skipped-slot-badges')}
                    <div class="text-slate-600 break-words [overflow-wrap:anywhere]">
                      {skipped.reason}
                    </div>
                  </div>
                  {#if skipped.fileExists}
                    <button
                      type="button"
                      onclick={() => void session.openSkippedAsset(skipped.assetId)}
                      class="lv-press inline-flex shrink-0 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 {FOCUS_RING}"
                    >
                      <ExternalLink class="h-3.5 w-3.5" />
                      <span>Open in Default App</span>
                    </button>
                  {/if}
                </li>
              {/each}
            </ul>
          </section>
        {/if}
      {/if}
    </div>

    <!-- Footer -->
    <footer class="flex flex-wrap items-center justify-between gap-3 border-t border-slate-200 bg-slate-50/80 px-5 py-3.5">
      <div
        role="status"
        aria-live="polite"
        aria-atomic="true"
        class="flex min-w-0 flex-wrap items-center gap-2 text-xs text-slate-600"
      >
        {#if session.executionPhase === 'preparing'}
          <span class="inline-flex items-center gap-1.5 font-medium text-slate-800">
            <Loader2 class="h-3.5 w-3.5 animate-spin" />
            <span>Preparing Assets &amp; converting Office documents…</span>
          </span>
        {:else if session.executionPhase === 'submitting'}
          <span class="inline-flex items-center gap-1.5 font-medium text-slate-800">
            <Loader2 class="h-3.5 w-3.5 animate-spin" />
            <span>Sending to {session.selectedPrinter?.name ?? 'printer'}…</span>
          </span>
        {:else if session.lastReport}
          {#if session.lastReport.haltedOnError}
            <span class="inline-flex flex-wrap items-center gap-2">
              <span class="font-medium text-rose-700 tabular-nums">
                Halted on error — {session.remainingOutcomeCount} remaining
              </span>
              {#if session.prepMarkedAssetIds.length > 0}
                <span
                  data-testid="print-prep-marked-note"
                  class="rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 ring-1 ring-emerald-200/80"
                >
                  Marked Print done for {session.prepMarkedAssetIds.length}
                </span>
              {/if}
            </span>
          {:else}
            <span class="inline-flex flex-wrap items-center gap-1.5 font-medium text-emerald-700 tabular-nums">
              <CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
              <span>
                Sent {session.totalSubmittedCount} {session.totalSubmittedCount === 1 ? 'job' : 'jobs'} to {session.lastReport.printerName}
              </span>
              {#if session.prepMarkedAssetIds.length > 0}
                <span
                  data-testid="print-prep-marked-note"
                  class="rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 ring-1 ring-emerald-200/80"
                >
                  Marked Print done
                </span>
              {/if}
            </span>
          {/if}
        {:else if session.showPrinterSection}
          <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
            {#if session.selectedPrinter}
              <span class="font-medium text-slate-800">→ {session.selectedPrinter.name}</span>
              <span class="text-slate-500">·</span>
            {/if}
            <span class="tabular-nums" data-testid="total-estimated-sheets">
              ~{session.totalEstimatedSheets} {session.totalEstimatedSheets === 1 ? 'sheet' : 'sheets'}
            </span>
            {#if session.checkedRows.length > 0}
              <span class="text-slate-600 tabular-nums">
                ({#if session.checkedGrayscaleCount > 0 && session.checkedColorCount > 0}
                  {session.checkedGrayscaleCount} Grayscale, {session.checkedColorCount} Color
                {:else if session.checkedGrayscaleCount > 0}
                  {session.checkedGrayscaleCount} Grayscale
                {:else}
                  {session.checkedColorCount} Color
                {/if})
              </span>
            {/if}
            {#if session.bypassTrayCount > 0}
              <span
                data-testid="bypass-tray-reminder"
                class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-semibold text-amber-900 tabular-nums"
              >
                <AlertTriangle class="h-3 w-3 shrink-0 text-amber-700" />
                <span>Load Bypass Tray for {session.bypassTrayCount} {session.bypassTrayCount === 1 ? 'Asset' : 'Assets'}</span>
              </span>
            {/if}
            {#if session.a3PaperCount > 0}
              <span
                data-testid="a3-paper-reminder"
                class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-semibold text-amber-900 tabular-nums"
              >
                <AlertTriangle class="h-3 w-3 shrink-0 text-amber-700" />
                <span>A3 paper needed ({session.a3PaperCount})</span>
              </span>
            {/if}
          </div>
        {:else}
          <span class="tabular-nums">
            {session.checkedRows.length} {session.checkedRows.length === 1 ? 'Asset' : 'Assets'}
          </span>
        {/if}
      </div>

      <div class="flex flex-wrap items-center gap-2">
        {#if session.pendingDiscardConfirm && session.canRetryRemaining}
          <div
            data-testid="discard-remaining-confirm"
            class="flex items-center gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1 text-xs text-amber-900"
          >
            <span class="font-medium">Discard remaining unsent jobs?</span>
            <button
              type="button"
              onclick={() => session.cancelDiscardConfirm()}
              class="lv-press rounded-md border border-slate-200 bg-white px-2 py-0.5 text-xs font-medium text-slate-700 hover:bg-slate-50 {FOCUS_RING}"
            >
              Keep open
            </button>
            <button
              type="button"
              onclick={onClose}
              class="lv-press rounded-md bg-rose-600 px-2 py-0.5 text-xs font-semibold text-white hover:bg-rose-700 {FOCUS_RING}"
            >
              Discard &amp; close
            </button>
          </div>
        {:else if session.pendingLargeBatchConfirm && !session.canRetryRemaining && !session.isBatchCompleted}
          <div
            data-testid="large-batch-confirm"
            class="flex items-center gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1 text-xs text-amber-900"
          >
            <span class="font-medium tabular-nums">
              Send ~{session.totalEstimatedSheets} sheets?
            </span>
            <button
              type="button"
              onclick={() => session.cancelLargeBatchConfirm()}
              class="lv-press rounded-md border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 {FOCUS_RING}"
            >
              Cancel
            </button>
            <button
              type="button"
              onclick={() => session.confirmLargeBatchAndPrint()}
              class="lv-press rounded-md bg-amber-600 px-3 py-1 text-xs font-semibold text-white hover:bg-amber-700 tabular-nums {FOCUS_RING}"
            >
              Confirm {session.totalEstimatedSheets} sheets
            </button>
          </div>
        {:else if session.isBatchCompleted}
          <button
            type="button"
            onclick={() => session.resetExecutionState()}
            class="lv-press inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 {FOCUS_RING}"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            <span>Print again</span>
          </button>
          <button
            type="button"
            onclick={onClose}
            class="lv-press inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-4 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-slate-800 {FOCUS_RING}"
          >
            <Check class="h-3.5 w-3.5" />
            <span>Done</span>
          </button>
        {:else}
          <button
            type="button"
            disabled={session.isBusy}
            onclick={requestClose}
            class="lv-press rounded-lg border border-slate-200 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-40 {FOCUS_RING}"
          >
            Close
          </button>

          {#if session.canRetryRemaining}
            <button
              type="button"
              disabled={!session.canExecuteRetry}
              onclick={() => void session.retryRemaining(false)}
              class="lv-press inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-amber-700 disabled:cursor-not-allowed disabled:opacity-40 tabular-nums {FOCUS_RING}"
            >
              <RotateCcw class="h-3.5 w-3.5" />
              <span>Retry remaining ({session.remainingRetryRows.length})</span>
            </button>
          {:else}
            <button
              type="button"
              disabled={!session.canSubmit}
              onclick={() => session.triggerPrintFlow()}
              class="lv-press inline-flex items-center gap-1.5 rounded-lg px-4 py-1.5 text-xs font-semibold text-white shadow-xs disabled:cursor-not-allowed disabled:opacity-40 tabular-nums {session.isPreflightBlocked &&
              session.overridePreflight
                ? 'bg-amber-600 hover:bg-amber-700'
                : 'bg-slate-900 hover:bg-slate-800'} {FOCUS_RING}"
            >
              <Printer class="h-3.5 w-3.5" />
              <span>
                {session.executionPhase === 'preparing'
                  ? 'Preparing…'
                  : session.executionPhase === 'submitting'
                    ? 'Printing…'
                    : session.isPreflightBlocked && session.overridePreflight
                      ? `Print anyway (${session.checkedRows.length})`
                      : `Print (${session.checkedRows.length})`}
              </span>
            </button>
          {/if}
        {/if}
      </div>
    </footer>
  </div>
</div>
