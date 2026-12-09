<script lang="ts">
  import { AlertTriangle, CheckCircle2, RefreshCw, X, XCircle } from 'lucide-svelte';
  import type { PrinterState, PrinterStatus } from '$lib/types';

  interface Props {
    status?: PrinterStatus | null;
    error?: string | null;
    errorTitle?: string;
    errorHint?: string | null;
    timestamp?: string | null;
    onDismiss?: () => void;
    onRetry?: () => void;
    retryDisabled?: boolean;
    showPreflightOverride?: boolean;
    overridePreflight?: boolean;
    overrideDisabled?: boolean;
    showSectionLabels?: boolean;
    testId?: string;
    errorTestId?: string;
    traysTestId?: string;
    markersTestId?: string;
    class?: string;
  }

  let {
    status = null,
    error = null,
    errorTitle = 'Couldn\u2019t reach this printer',
    errorHint = null,
    timestamp = null,
    onDismiss,
    onRetry,
    retryDisabled = false,
    showPreflightOverride = false,
    overridePreflight = $bindable(false),
    overrideDisabled = false,
    showSectionLabels = false,
    testId = 'ipp-status-banner',
    errorTestId,
    traysTestId = 'ipp-input-trays',
    markersTestId = 'ipp-markers',
    class: className = '',
  }: Props = $props();

  const resolvedErrorTestId = $derived(errorTestId ?? `${testId}-error`);

  const isBlocked = $derived(Boolean(status && status.blockingErrors.length > 0));
  const hasWarnings = $derived(Boolean(status && !isBlocked && status.warnings.length > 0));
  const statusLevel = $derived<'blocked' | 'warning' | 'ready'>(
    isBlocked ? 'blocked' : hasWarnings ? 'warning' : 'ready'
  );

  const bannerSubLabelClass = $derived(
    isBlocked ? 'text-rose-800' : hasWarnings ? 'text-amber-800' : 'text-emerald-800'
  );

  function formatPrinterState(state: PrinterState): string {
    switch (state) {
      case 'idle':
        return 'Ready';
      case 'processing':
        return 'Printing';
      case 'stopped':
        return 'Paused / Needs attention';
      default:
        return 'Unknown';
    }
  }
</script>

{#if error}
  <div
    role="alert"
    data-testid={resolvedErrorTestId}
    class="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2.5 text-xs text-rose-900 {className}"
  >
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div class="flex min-w-0 flex-1 items-start gap-2">
        <XCircle class="mt-0.5 h-4 w-4 shrink-0 text-rose-600" />
        <div class="min-w-0 space-y-0.5">
          <p class="font-semibold text-rose-900">{errorTitle}</p>
          {#if errorHint}
            <p class="text-rose-800">{errorHint}</p>
          {/if}
          <p class="break-words text-[11px] text-rose-800/90">{error}</p>
        </div>
      </div>

      <div class="flex shrink-0 items-center gap-1.5">
        {#if timestamp}
          <span class="text-[11px] text-rose-800/80">{timestamp}</span>
        {/if}
        {#if onRetry}
          <button
            type="button"
            disabled={retryDisabled}
            onclick={onRetry}
            class="lv-press inline-flex shrink-0 items-center gap-1 rounded-md border border-rose-300 bg-white px-2 py-1 text-[11px] font-semibold text-rose-800 hover:bg-rose-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/40 focus-visible:ring-offset-1 disabled:opacity-50"
          >
            <RefreshCw class="h-3 w-3" />
            <span>Retry</span>
          </button>
        {/if}
        {#if onDismiss}
          <button
            type="button"
            aria-label="Dismiss connection test result"
            title="Dismiss"
            onclick={onDismiss}
            class="inline-flex h-6 w-6 items-center justify-center rounded-md text-rose-700 transition hover:bg-rose-100 hover:text-rose-950 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        {/if}
      </div>
    </div>
  </div>
{:else if status}
  {@const stateLabel = formatPrinterState(status.state)}
  <div
    role="status"
    aria-live="polite"
    data-testid={testId}
    data-status-level={statusLevel}
    class="space-y-2 rounded-lg border px-3 py-2.5 text-xs {isBlocked
      ? 'border-rose-200 bg-rose-50 text-rose-900'
      : hasWarnings
        ? 'border-amber-200 bg-amber-50 text-amber-950'
        : 'border-emerald-200 bg-emerald-50 text-emerald-950'} {className}"
  >
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div class="flex items-center gap-2 font-semibold">
        {#if isBlocked}
          <XCircle class="h-4 w-4 shrink-0 text-rose-600" />
          <span>Unavailable · {stateLabel}</span>
        {:else if hasWarnings}
          <AlertTriangle class="h-4 w-4 shrink-0 text-amber-700" />
          <span class="tabular-nums">
            Ready with warnings · {stateLabel} · {status.queuedJobCount} queued
          </span>
        {:else}
          <CheckCircle2 class="h-4 w-4 shrink-0 text-emerald-600" />
          <span class="tabular-nums">
            Connected · {stateLabel} · {status.queuedJobCount} queued
          </span>
        {/if}
      </div>

      {#if timestamp || onDismiss}
        <div class="flex shrink-0 items-center gap-1.5">
          {#if timestamp}
            <span
              class="text-[11px] {isBlocked
                ? 'text-rose-800/80'
                : hasWarnings
                  ? 'text-amber-900/80'
                  : 'text-emerald-800/80'}"
            >
              {timestamp}
            </span>
          {/if}
          {#if onDismiss}
            <button
              type="button"
              aria-label="Dismiss connection test result"
              title="Dismiss"
              onclick={onDismiss}
              class="inline-flex h-6 w-6 items-center justify-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 {isBlocked
                ? 'text-rose-700 hover:bg-rose-100 hover:text-rose-950'
                : hasWarnings
                  ? 'text-amber-800 hover:bg-amber-100 hover:text-amber-950'
                  : 'text-emerald-800 hover:bg-emerald-100 hover:text-emerald-950'}"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          {/if}
        </div>
      {/if}
    </div>

    {#if status.blockingErrors.length > 0}
      <ul class="list-disc space-y-0.5 pl-5 text-rose-900">
        {#each status.blockingErrors as blockErr}
          <li>{blockErr}</li>
        {/each}
      </ul>
    {/if}

    {#if status.warnings.length > 0}
      <ul class="list-disc space-y-0.5 pl-5 text-amber-950">
        {#each status.warnings as warn}
          <li>{warn}</li>
        {/each}
      </ul>
    {/if}

    {#if status.inputTrays.length > 0}
      <div class="flex flex-wrap items-center gap-1.5 pt-0.5" data-testid={traysTestId}>
        {#if showSectionLabels}
          <span class="text-[11px] font-semibold uppercase tracking-wide {bannerSubLabelClass}">
            Trays:
          </span>
        {/if}
        {#each status.inputTrays as tray}
          {@const isEmpty = tray.level === 0}
          <span
            class="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium tabular-nums ring-1 {isEmpty
              ? 'bg-rose-100 text-rose-900 ring-rose-300'
              : 'bg-white/90 text-slate-800 ring-slate-900/10'}"
          >
            {#if isEmpty}
              <AlertTriangle class="h-3 w-3 shrink-0 text-rose-700" />
            {/if}
            <span>{tray.name}:</span>
            <span>
              {#if isEmpty}
                Empty
              {:else if tray.level != null && tray.level > 0 && tray.maxCapacity != null && tray.maxCapacity > 0}
                {tray.level}/{tray.maxCapacity} sheets
              {:else if tray.level === -3}
                Ready
              {:else}
                Unknown
              {/if}
            </span>
          </span>
        {/each}
      </div>
    {/if}

    {#if status.markers.length > 0}
      <div class="flex flex-wrap items-center gap-2 pt-0.5" data-testid={markersTestId}>
        {#if showSectionLabels}
          <span class="text-[11px] font-semibold uppercase tracking-wide {bannerSubLabelClass}">
            Toner:
          </span>
        {/if}
        {#each status.markers as marker}
          {@const pct =
            marker.level != null && marker.level >= 0
              ? Math.max(
                  0,
                  Math.min(
                    100,
                    marker.highLevel && marker.highLevel > 0
                      ? Math.round((marker.level / marker.highLevel) * 100)
                      : marker.level
                  )
                )
              : null}
          <div
            class="inline-flex items-center gap-1.5 rounded bg-white/90 px-2 py-0.5 text-[11px] text-slate-800 ring-1 ring-slate-900/10"
          >
            <span class="font-medium">{marker.name}</span>
            {#if pct != null}
              <div class="h-1.5 w-10 overflow-hidden rounded-full bg-slate-200">
                <div
                  class="h-full rounded-full {pct <= 15
                    ? 'bg-rose-500'
                    : pct <= 30
                      ? 'bg-amber-500'
                      : 'bg-emerald-500'}"
                  style="width: {pct}%"
                ></div>
              </div>
              <span class="tabular-nums font-medium">{pct}%</span>
            {:else}
              <span class="text-slate-600">N/A</span>
            {/if}
          </div>
        {/each}
      </div>
    {/if}

    {#if showPreflightOverride && isBlocked}
      <label class="mt-1 inline-flex cursor-pointer items-center gap-2 text-xs font-medium text-rose-900">
        <input
          type="checkbox"
          disabled={overrideDisabled}
          bind:checked={overridePreflight}
          class="h-3.5 w-3.5 rounded border-rose-300 text-rose-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/40 focus-visible:ring-offset-1 disabled:cursor-not-allowed disabled:opacity-50"
        />
        <span>Print anyway (ignore printer alert)</span>
      </label>
    {/if}
  </div>
{/if}
