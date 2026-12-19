<script lang="ts">
  import {
    AlertTriangle,
    Pencil,
    RefreshCw,
    Star,
    Trash2,
    Wifi,
    XCircle,
  } from 'lucide-svelte';
  import type {
    PrinterConfig,
    PrinterPreflightDiagnostics,
    PrinterStatus,
  } from '$lib/types';
  import InlineConfirmBanner from './InlineConfirmBanner.svelte';
  import PrinterStatusBanner from './PrinterStatusBanner.svelte';
  import { formatFriendlyQueueName } from './printerSettingsHelpers';

  let {
    printer,
    status,
    testError,
    testTimestamp,
    isTesting,
    isEditingCard,
    isDeletingCard,
    deletingPrinter,
    nextDefaultAfterDelete,
    isHighlightedCard,
    isSaving,
    isDeleting,
    deleteError,
    preflight,
    onTestConnection,
    onSetDefault,
    onEdit,
    onRequestDelete,
    onDismissTestStatus,
    onDismissDeleteError,
    onCancelDelete,
    onConfirmDelete,
  }: {
    printer: PrinterConfig;
    status: PrinterStatus | undefined;
    testError: string | undefined;
    testTimestamp: string | undefined;
    isTesting: boolean;
    isEditingCard: boolean;
    isDeletingCard: boolean;
    deletingPrinter: PrinterConfig | null;
    nextDefaultAfterDelete: PrinterConfig | null;
    isHighlightedCard: boolean;
    isSaving: boolean;
    isDeleting: boolean;
    deleteError: string | null;
    preflight: PrinterPreflightDiagnostics | undefined;
    onTestConnection: (printer: PrinterConfig) => void;
    onSetDefault: (printerId: string) => void;
    onEdit: (printer: PrinterConfig) => void;
    onRequestDelete: (printer: PrinterConfig) => void;
    onDismissTestStatus: (printerId: string) => void;
    onDismissDeleteError: () => void;
    onCancelDelete: () => void;
    onConfirmDelete: () => void;
  } = $props();

  let deleteConfirmRef: InlineConfirmBanner | null = $state(null);

  const friendlyQueue = $derived(formatFriendlyQueueName(printer.cupsQueue));

  const authProblem = $derived(
    preflight &&
      preflight.auth.status !== 'ready' &&
      preflight.auth.status !== 'notRequired'
      ? preflight.auth
      : null
  );

  const queueProblem = $derived(
    preflight?.cupsQueue && (preflight.cupsQueue.blockingErrors?.length ?? 0) > 0
      ? preflight.cupsQueue
      : null
  );

  export function scrollDeleteConfirmIntoView() {
    deleteConfirmRef?.scrollIntoView();
  }

  export function focusDeleteConfirmCancel() {
    deleteConfirmRef?.focusCancel();
  }
</script>

<li
  data-testid="printer-card"
  data-printer-id={printer.id}
  data-editing={isEditingCard ? 'true' : undefined}
  class="rounded-xl border border-slate-200 p-3.5 shadow-2xs transition-colors duration-300 {isEditingCard
    ? 'bg-slate-50/60 ring-1 ring-inset ring-slate-300'
    : isHighlightedCard
      ? 'bg-emerald-50/60'
      : 'bg-white'}"
>
  <div class="flex items-start justify-between gap-3">
    <div class="min-w-0 flex-1 space-y-1.5">
      <div class="flex flex-wrap items-center gap-2">
        <span class="break-words text-sm font-semibold text-slate-900">{printer.name}</span>
        {#if printer.isDefault}
          <span
            class="inline-flex shrink-0 items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-800 ring-1 ring-emerald-200"
          >
            <Star class="h-3 w-3 fill-emerald-600 text-emerald-600" />
            <span>Default</span>
          </span>
        {/if}
        {#if isEditingCard}
          <span
            class="shrink-0 rounded-full bg-slate-900 px-2 py-0.5 text-[11px] font-medium text-white"
          >
            Editing
          </span>
        {/if}
      </div>

      <div class="space-y-0.5 text-xs text-slate-600">
        <div class="flex flex-wrap items-baseline gap-x-3 gap-y-0.5">
          <span class="break-words">
            macOS Printer:
            {#if friendlyQueue.toLowerCase() !== printer.name.trim().toLowerCase()}
              <span class="font-medium text-slate-800">{friendlyQueue}</span>
              {#if friendlyQueue !== printer.cupsQueue}
                <code
                  class="ml-1 break-all font-mono text-[11px] text-slate-600"
                  title={printer.cupsQueue}
                >
                  {printer.cupsQueue}
                </code>
              {/if}
            {:else}
              <code
                class="break-all font-mono text-[11px] text-slate-700"
                title={printer.cupsQueue}
              >
                {printer.cupsQueue}
              </code>
            {/if}
          </span>
          {#if printer.macosPresetName}
            <span class="break-words">
              macOS Auth:
              <strong class="font-medium text-slate-800">{printer.macosPresetName}</strong>
            </span>
          {/if}
        </div>

        <div class="flex flex-wrap items-baseline gap-x-3 gap-y-0.5">
          {#if printer.ippUri}
            <span class="break-all">
              Status address:
              <code class="font-mono text-[11px] text-slate-700" title={printer.ippUri}>
                {printer.ippUri}
              </code>
            </span>
          {:else}
            <span class="text-slate-600">
              Add a Network Status Address to check live ink &amp; paper
            </span>
          {/if}
          <span class="tabular-nums">
            Safety limits: up to {printer.maxCopiesPerItem ?? 100} copies ·
            {printer.maxTotalSheetsPerBatch ?? 500} sheets/batch
          </span>
        </div>
      </div>
    </div>

    <div class="flex shrink-0 items-center gap-1">
      {#if printer.ippUri}
        <button
          type="button"
          disabled={isTesting}
          onclick={() => onTestConnection(printer)}
          class="lv-press inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
        >
          {#if isTesting}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />
            <span>Testing…</span>
          {:else}
            <Wifi class="h-3.5 w-3.5" />
            <span>Test Connection</span>
          {/if}
        </button>
      {/if}
      {#if !printer.isDefault}
        <button
          type="button"
          disabled={isSaving || isDeleting}
          onclick={() => onSetDefault(printer.id)}
          class="lv-press rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
        >
          Set Default
        </button>
      {/if}
      <button
        type="button"
        aria-label="Edit {printer.name}"
        title="Edit printer"
        onclick={() => onEdit(printer)}
        class="inline-flex h-8 w-8 items-center justify-center rounded-lg text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <Pencil class="h-4 w-4" />
      </button>
      <span class="mx-0.5 h-4 w-px bg-slate-200" aria-hidden="true"></span>
      <button
        type="button"
        aria-label="Delete {printer.name}"
        title="Delete printer"
        disabled={isSaving || isDeleting}
        onclick={() => onRequestDelete(printer)}
        class="inline-flex h-8 w-8 items-center justify-center rounded-lg text-slate-500 transition hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        <Trash2 class="h-4 w-4" />
      </button>
    </div>
  </div>

  {#if authProblem || queueProblem}
    {@const isHardAuth = Boolean(
      authProblem &&
        (authProblem.status === 'presetNotFound' ||
          authProblem.status === 'noAuthSettings' ||
          authProblem.status === 'authDisabled' ||
          authProblem.status === 'incompleteCredentials')
    )}
    {@const isDanger = isHardAuth || Boolean(queueProblem)}
    <div
      role="alert"
      data-testid="printer-card-preflight-alert"
      class="mt-2.5 rounded-lg border px-3 py-2 text-xs {isDanger
        ? 'border-rose-200 bg-rose-50 text-rose-900'
        : 'border-amber-200 bg-amber-50 text-amber-950'}"
    >
      <div class="flex flex-wrap items-start justify-between gap-2">
        <div class="min-w-0 flex-1 space-y-1">
          {#if authProblem}
            <div class="flex items-start gap-1.5 font-medium">
              {#if isHardAuth}
                <XCircle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600" />
              {:else}
                <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-700" />
              {/if}
              <span>{authProblem.summary}</span>
            </div>
            {#if (authProblem.fixHints?.length ?? 0) > 0}
              <ul class="list-disc space-y-0.5 pl-5 text-[11px] opacity-90">
                {#each authProblem.fixHints ?? [] as hint}
                  <li>{hint}</li>
                {/each}
              </ul>
            {/if}
          {/if}
          {#if queueProblem}
            <div class="flex items-start gap-1.5 font-medium">
              <XCircle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600" />
              <span>{(queueProblem.blockingErrors ?? []).join(' · ')}</span>
            </div>
            {#if (queueProblem.fixHints?.length ?? 0) > 0}
              <ul class="list-disc space-y-0.5 pl-5 text-[11px] opacity-90">
                {#each queueProblem.fixHints ?? [] as hint}
                  <li>{hint}</li>
                {/each}
              </ul>
            {/if}
          {/if}
        </div>
        {#if authProblem && !isEditingCard}
          <button
            type="button"
            onclick={() => onEdit(printer)}
            class="lv-press shrink-0 rounded-md border bg-white px-2 py-1 text-[11px] font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 {isDanger
              ? 'border-rose-300 text-rose-900 hover:bg-rose-100'
              : 'border-amber-300 text-amber-950 hover:bg-amber-100'}"
          >
            Fix Auth Setup
          </button>
        {/if}
      </div>
    </div>
  {/if}

  {#if status || testError}
    <PrinterStatusBanner
      {status}
      error={testError}
      errorHint="Check that your Mac is on the same Wi-Fi as the printer and verify the status address."
      timestamp={testTimestamp}
      testId="printer-test-status"
      traysTestId="printer-test-trays"
      markersTestId="printer-test-markers"
      onDismiss={() => onDismissTestStatus(printer.id)}
      class="mt-2.5"
    />
  {/if}

  {#if isDeletingCard && deletingPrinter}
    <InlineConfirmBanner
      bind:this={deleteConfirmRef}
      tone="danger"
      ariaLabel="Confirm delete printer"
      testId="delete-printer-confirm"
      title={`Delete \u201C${deletingPrinter.name}\u201D?`}
      confirmLabel="Delete Printer"
      busyLabel="Deleting…"
      isBusy={isDeleting}
      error={deleteError}
      errorTestId="delete-printer-error"
      onDismissError={onDismissDeleteError}
      onCancel={onCancelDelete}
      onConfirm={onConfirmDelete}
      class="mt-3"
    >
      {#if deletingPrinter.isDefault && nextDefaultAfterDelete}
        This is your current Default printer. Deleting it will automatically make
        <strong class="font-semibold">&ldquo;{nextDefaultAfterDelete.name}&rdquo;</strong>
        your new Default printer.
      {:else if deletingPrinter.isDefault}
        This is your only configured printer on this Mac. You can add another printer
        anytime.
      {:else}
        This removes the printer from Cubby on this Mac only. Your macOS System Settings
        and Vault are unchanged.
      {/if}
    </InlineConfirmBanner>
  {/if}
</li>
