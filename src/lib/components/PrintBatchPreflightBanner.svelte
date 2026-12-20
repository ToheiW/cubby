<script lang="ts">
  import { AlertTriangle, Loader2, RefreshCw, Settings, XCircle } from 'lucide-svelte';
  import { FOCUS_RING } from '$lib/store/printBatchCalculations';
  import type { PrintBatchSession } from '$lib/store/printBatchSession.svelte';
  import PrinterStatusBanner from './PrinterStatusBanner.svelte';

  interface Props {
    session: PrintBatchSession;
    onOpenPrinterSettings: () => void;
  }

  let { session, onOpenPrinterSettings }: Props = $props();
</script>

<section
  aria-label="Target Printer and Status"
  class="space-y-3 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5"
>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-center gap-2">
      <label for="print-batch-printer-select" class="text-xs font-semibold text-slate-700">
        Printer
      </label>
      {#if session.printers.length > 0}
        <select
          id="print-batch-printer-select"
          value={session.selectedPrinter?.id ?? ''}
          disabled={session.isBusy}
          onchange={(e) => session.handlePrinterChange(e.currentTarget.value)}
          class="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-900 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {FOCUS_RING}"
        >
          {#each session.printers as printer (printer.id)}
            <option value={printer.id}>
              {printer.name}{printer.isDefault ? ' (Default)' : ''}
            </option>
          {/each}
        </select>
        {#if session.selectedPrinter?.ippUri}
          <button
            type="button"
            disabled={session.isCheckingStatus || session.isBusy}
            onclick={() => void session.refreshPrinterStatus(session.selectedPrinter)}
            class="lv-press inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
          >
            <RefreshCw class="h-3.5 w-3.5 {session.isCheckingStatus ? 'animate-spin' : ''}" />
            <span>{session.isCheckingStatus ? 'Checking…' : 'Refresh'}</span>
          </button>
        {/if}
        {#if session.isCheckingStatus && !session.printerStatus && !session.statusError}
          <span
            role="status"
            aria-live="polite"
            data-testid="printer-checking-pill"
            class="inline-flex items-center gap-1.5 rounded-full border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-600"
          >
            <Loader2 class="h-3 w-3 animate-spin text-slate-500" />
            <span>Checking printer…</span>
          </span>
        {/if}
      {:else}
        <span class="text-xs font-medium text-amber-800">No printers configured yet.</span>
      {/if}
    </div>

    <button
      type="button"
      disabled={session.isBusy}
      onclick={onOpenPrinterSettings}
      class="lv-press inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
    >
      <Settings class="h-3.5 w-3.5" />
      <span>Printer Settings</span>
    </button>
  </div>

  {#if session.hasHardAuthBlock || session.hasMissingPresetBlock || session.hasCupsQueueBlock}
    {@const isDangerAlert = session.hasHardAuthBlock || session.hasCupsQueueBlock}
    <div
      role="alert"
      data-testid="auth-preflight-alert"
      data-auth-status={session.authDiagnostic?.status ?? 'none'}
      class="space-y-2 rounded-lg border px-3 py-2.5 text-xs {isDangerAlert
        ? 'border-rose-200 bg-rose-50 text-rose-900'
        : 'border-amber-200 bg-amber-50 text-amber-950'}"
    >
      <div class="flex flex-wrap items-start justify-between gap-2">
        <div class="flex min-w-0 flex-1 items-start gap-2">
          {#if isDangerAlert}
            <XCircle class="mt-0.5 h-4 w-4 shrink-0 text-rose-600" />
          {:else}
            <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-700" />
          {/if}
          <div class="min-w-0 space-y-1">
            {#if session.hasHardAuthBlock || session.hasMissingPresetBlock}
              <p class="font-semibold">
                {#if session.hasHardAuthBlock}
                  Printer authentication preset will cause jobs to fail
                {:else}
                  No school copier authentication preset selected
                {/if}
              </p>
              <p class="leading-relaxed">{session.authDiagnostic?.summary}</p>
              {#if (session.authDiagnostic?.fixHints?.length ?? 0) > 0}
                <ul class="list-disc space-y-0.5 pl-5 text-[11px] opacity-90">
                  {#each session.authDiagnostic?.fixHints ?? [] as hint}
                    <li>{hint}</li>
                  {/each}
                </ul>
              {/if}
            {/if}

            {#if session.hasCupsQueueBlock && session.cupsQueueDiagnostic}
              <p class="font-semibold">Local macOS print queue needs attention</p>
              <ul class="list-disc space-y-0.5 pl-5">
                {#each session.cupsQueueDiagnostic.blockingErrors ?? [] as err}
                  <li>{err}</li>
                {/each}
              </ul>
              {#if (session.cupsQueueDiagnostic.fixHints?.length ?? 0) > 0}
                <ul class="list-disc space-y-0.5 pl-5 text-[11px] opacity-90">
                  {#each session.cupsQueueDiagnostic.fixHints ?? [] as hint}
                    <li>{hint}</li>
                  {/each}
                </ul>
              {/if}
            {/if}
          </div>
        </div>

        <button
          type="button"
          disabled={session.isBusy}
          onclick={onOpenPrinterSettings}
          class="lv-press inline-flex shrink-0 items-center gap-1.5 rounded-md border bg-white px-2.5 py-1 text-[11px] font-semibold transition disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING} {isDangerAlert
            ? 'border-rose-300 text-rose-900 hover:bg-rose-100'
            : 'border-amber-300 text-amber-950 hover:bg-amber-100'}"
        >
          <Settings class="h-3 w-3" />
          <span>Open Printer Settings</span>
        </button>
      </div>

      {#if !session.hasHardAuthBlock && !session.hasIppBlock && (session.hasMissingPresetBlock || session.hasCupsQueueBlock)}
        <label
          class="inline-flex cursor-pointer items-center gap-2 text-xs font-medium {isDangerAlert
            ? 'text-rose-900'
            : 'text-amber-950'}"
        >
          <input
            type="checkbox"
            disabled={session.isBusy}
            bind:checked={session.overridePreflight}
            class="h-3.5 w-3.5 rounded border-amber-400 text-amber-800 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
          />
          <span>
            {session.hasCupsQueueBlock
              ? 'Print anyway (ignore local queue alert)'
              : 'Print anyway without an auth preset'}
          </span>
        </label>
      {/if}
    </div>
  {/if}

  {#if session.statusError || session.printerStatus}
    <PrinterStatusBanner
      status={session.printerStatus}
      error={session.statusError}
      errorTitle={`Couldn't check ${session.selectedPrinter?.name ?? 'printer'}`}
      onRetry={() => void session.refreshPrinterStatus(session.selectedPrinter)}
      retryDisabled={session.isCheckingStatus || session.isBusy}
      showPreflightOverride={true}
      bind:overridePreflight={session.overridePreflight}
      overrideDisabled={session.isBusy}
      showSectionLabels={true}
      testId="ipp-status-banner"
      errorTestId="ipp-status-banner"
      traysTestId="ipp-input-trays"
      markersTestId="ipp-markers"
    />
  {/if}
</section>
