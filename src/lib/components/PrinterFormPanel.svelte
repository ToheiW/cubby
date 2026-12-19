<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    ChevronRight,
    Info,
    Printer,
    RefreshCw,
    Wifi,
    XCircle,
  } from 'lucide-svelte';
  import type {
    DriverDialect,
    MacOsPresetInfo,
    PresetAuthInspection,
    PrinterConfig,
    PrinterStatus,
  } from '$lib/types';
  import InlineConfirmBanner from './InlineConfirmBanner.svelte';
  import PrinterStatusBanner from './PrinterStatusBanner.svelte';
  import {
    CUSTOM_AUTH_SENTINEL,
    CUSTOM_QUEUE_SENTINEL,
    formatFriendlyQueueName,
    type FormMode,
  } from './printerSettingsHelpers';

  let {
    formMode,
    editingPrinter,
    hasC458Configured,
    prefilledC458,
    cupsQueues,
    isDiscoveringPrinters,
    printerDiscoveryError,
    macOsAuthSetups,
    macOsAuthPresetInfos,
    isDiscoveringAuthSetups,
    authDiscoveryError,
    name,
    cupsQueue,
    useCustomQueue,
    ippUri,
    macosPresetName,
    useCustomAuth,
    driverDialect,
    isDefault,
    mustBeDefault,
    maxCopiesText,
    maxSheetsText,
    advancedOpen,
    duplicateQueuePrinter,
    hasValidFormIppUri,
    formAuthDiagnostic,
    nameError,
    queueError,
    ippUriError,
    maxCopiesError,
    maxSheetsError,
    formError,
    isSaving,
    isTestingForm,
    formTestStatus,
    formTestError,
    formTestTimestamp,
    confirmDiscardOpen,
    onSubmit,
    onApplyC458Starter,
    onRefreshDiscovery,
    onQueueSelectChange,
    onQueueInput,
    onQueueChange,
    onNameInput,
    onDefaultChange,
    onTestConnection,
    onDismissFormTest,
    onAdvancedOpenChange,
    onIppUriInput,
    onAuthSelectChange,
    onAuthInput,
    onDriverDialectChange,
    onMaxCopiesInput,
    onMaxSheetsInput,
    onCancelDiscard,
    onConfirmDiscard,
    onRequestCancel,
  }: {
    formMode: Exclude<FormMode, null>;
    editingPrinter: PrinterConfig | null;
    hasC458Configured: boolean;
    prefilledC458: boolean;
    cupsQueues: string[];
    isDiscoveringPrinters: boolean;
    printerDiscoveryError: string | null;
    macOsAuthSetups: string[];
    macOsAuthPresetInfos: MacOsPresetInfo[];
    isDiscoveringAuthSetups: boolean;
    authDiscoveryError: string | null;
    name: string;
    cupsQueue: string;
    useCustomQueue: boolean;
    ippUri: string;
    macosPresetName: string;
    useCustomAuth: boolean;
    driverDialect: DriverDialect;
    isDefault: boolean;
    mustBeDefault: boolean;
    maxCopiesText: string;
    maxSheetsText: string;
    advancedOpen: boolean;
    duplicateQueuePrinter: PrinterConfig | null;
    hasValidFormIppUri: boolean;
    formAuthDiagnostic: PresetAuthInspection | null;
    nameError: string | null;
    queueError: string | null;
    ippUriError: string | null;
    maxCopiesError: string | null;
    maxSheetsError: string | null;
    formError: string | null;
    isSaving: boolean;
    isTestingForm: boolean;
    formTestStatus: PrinterStatus | null;
    formTestError: string | null;
    formTestTimestamp: string | null;
    confirmDiscardOpen: boolean;
    onSubmit: (event: SubmitEvent) => void;
    onApplyC458Starter: () => void;
    onRefreshDiscovery: () => void;
    onQueueSelectChange: (value: string) => void;
    onQueueInput: (value: string) => void;
    onQueueChange: () => void;
    onNameInput: (value: string) => void;
    onDefaultChange: (checked: boolean) => void;
    onTestConnection: () => void;
    onDismissFormTest: () => void;
    onAdvancedOpenChange: (open: boolean) => void;
    onIppUriInput: (value: string) => void;
    onAuthSelectChange: (value: string) => void;
    onAuthInput: (value: string) => void;
    onDriverDialectChange: (dialect: DriverDialect) => void;
    onMaxCopiesInput: (value: string) => void;
    onMaxSheetsInput: (value: string) => void;
    onCancelDiscard: () => void;
    onConfirmDiscard: () => void;
    onRequestCancel: () => void;
  } = $props();

  let formEl = $state<HTMLFormElement | null>(null);
  let queueSelectEl = $state<HTMLSelectElement | null>(null);
  let queueInputEl = $state<HTMLInputElement | null>(null);
  let nameInputEl = $state<HTMLInputElement | null>(null);
  let ippUriInputEl = $state<HTMLInputElement | null>(null);
  let authInputEl = $state<HTMLInputElement | null>(null);
  let maxCopiesInputEl = $state<HTMLInputElement | null>(null);
  let maxSheetsInputEl = $state<HTMLInputElement | null>(null);
  let discardConfirmRef: InlineConfirmBanner | null = $state(null);

  export function scrollIntoView() {
    formEl?.scrollIntoView?.({ block: 'nearest' });
  }

  export function focusFirstControl() {
    if (cupsQueues.length > 0 && !useCustomQueue && queueSelectEl) {
      queueSelectEl.focus();
    } else if (queueInputEl) {
      queueInputEl.focus();
    } else {
      nameInputEl?.focus();
    }
  }

  export function focusQueueInput() {
    queueInputEl?.focus();
  }

  export function focusNameInput() {
    nameInputEl?.focus();
  }

  export function focusIppUriInput() {
    ippUriInputEl?.focus();
  }

  export function focusAuthInput() {
    authInputEl?.focus();
  }

  export function focusMaxCopiesInput() {
    maxCopiesInputEl?.focus();
  }

  export function focusMaxSheetsInput() {
    maxSheetsInputEl?.focus();
  }

  export function focusDiscardCancel() {
    discardConfirmRef?.focusCancel();
  }
</script>

<form
  bind:this={formEl}
  novalidate
  onsubmit={onSubmit}
  data-testid="printer-form"
  class="space-y-4 rounded-xl border border-slate-200 bg-slate-50/70 p-4"
>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <h4 class="break-words text-sm font-semibold text-slate-900">
      {#if formMode === 'edit' && editingPrinter}
        Edit &ldquo;{editingPrinter.name}&rdquo;
      {:else}
        Add Printer
      {/if}
    </h4>
    {#if formMode === 'create' && !hasC458Configured && !prefilledC458}
      <button
        type="button"
        onclick={onApplyC458Starter}
        class="lv-press inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <Printer class="h-3.5 w-3.5 text-slate-500" />
        <span>Quick-fill Konica Minolta C458</span>
      </button>
    {/if}
  </div>

  {#if prefilledC458}
    <div
      data-testid="c458-prefill-notice"
      class="flex items-start gap-2 rounded-lg border border-sky-200 bg-sky-50/90 px-3 py-2 text-xs text-sky-900"
    >
      <Info class="mt-0.5 h-3.5 w-3.5 shrink-0 text-sky-600" />
      <p>
        Pre-filled defaults — verify the printer address on school Wi-Fi and test the
        connection.
      </p>
    </div>
  {/if}

  {#if formError}
    <div
      role="alert"
      class="flex items-start gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-900"
    >
      <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600" />
      <span>{formError}</span>
    </div>
  {/if}

  <!-- Tier 1: Essentials -->
  <div class="space-y-3.5">
    <!-- macOS Printer picker -->
    <div>
      <div class="flex items-center justify-between gap-2">
        <label for="printer-macos-queue" class="block text-xs font-medium text-slate-700">
          macOS Printer
        </label>
        <button
          type="button"
          disabled={isDiscoveringPrinters}
          onclick={onRefreshDiscovery}
          title="Re-scan printers installed on this Mac"
          class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-slate-600 transition hover:bg-slate-200/70 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
        >
          <RefreshCw class="h-3 w-3 {isDiscoveringPrinters ? 'animate-spin' : ''}" />
          <span>{isDiscoveringPrinters ? 'Checking…' : 'Refresh'}</span>
        </button>
      </div>

      {#if cupsQueues.length > 0}
        <select
          bind:this={queueSelectEl}
          id="printer-macos-queue"
          value={useCustomQueue ? CUSTOM_QUEUE_SENTINEL : cupsQueue}
          onchange={(e) => onQueueSelectChange(e.currentTarget.value)}
          aria-invalid={queueError && !useCustomQueue ? 'true' : undefined}
          aria-describedby={queueError
            ? 'printer-macos-queue-error'
            : 'printer-macos-queue-status'}
          class="mt-1 w-full rounded-lg border bg-white px-2.5 py-2 text-xs text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {queueError &&
          !useCustomQueue
            ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
            : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
        >
          <option value="">Choose a printer on this Mac…</option>
          {#each cupsQueues as queue (queue)}
            <option value={queue}>{formatFriendlyQueueName(queue)}</option>
          {/each}
          <option value={CUSTOM_QUEUE_SENTINEL}>Enter queue manually…</option>
        </select>
      {/if}

      {#if useCustomQueue || cupsQueues.length === 0}
        <input
          bind:this={queueInputEl}
          id={cupsQueues.length === 0 ? 'printer-macos-queue' : 'printer-macos-queue-custom'}
          type="text"
          aria-label={cupsQueues.length === 0 ? undefined : 'Custom macOS printer queue name'}
          value={cupsQueue}
          oninput={(e) => onQueueInput(e.currentTarget.value)}
          onchange={onQueueChange}
          placeholder="e.g. School_Copier"
          aria-invalid={queueError ? 'true' : undefined}
          aria-describedby={queueError
            ? 'printer-macos-queue-error'
            : 'printer-macos-queue-status'}
          class="{cupsQueues.length > 0
            ? 'mt-2'
            : 'mt-1'} w-full rounded-lg border bg-white px-2.5 py-2 font-mono text-xs text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {queueError
            ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
            : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
        />
      {/if}

      <div
        id="printer-macos-queue-status"
        class="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-slate-600"
      >
        {#if isDiscoveringPrinters}
          <span>Checking macOS settings…</span>
        {:else if printerDiscoveryError}
          <span class="text-amber-800">
            Couldn&rsquo;t scan macOS printers — you can enter a queue name manually.
          </span>
        {:else if cupsQueues.length > 0}
          <span class="tabular-nums">
            {cupsQueues.length}
            {cupsQueues.length === 1 ? 'printer' : 'printers'} found on this Mac
          </span>
        {:else}
          <span>No printers found on this Mac — enter a queue name manually.</span>
        {/if}

        {#if cupsQueue.trim() && !useCustomQueue}
          <span class="break-all">
            · Queue ID: <code class="font-mono text-slate-700">{cupsQueue.trim()}</code>
          </span>
        {/if}
      </div>

      {#if duplicateQueuePrinter}
        <p
          role="status"
          data-testid="duplicate-queue-warning"
          class="mt-1 flex items-center gap-1.5 text-xs text-amber-800"
        >
          <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-700" />
          <span>
            This macOS printer is already configured as &ldquo;{duplicateQueuePrinter.name}&rdquo;.
          </span>
        </p>
      {/if}

      {#if queueError}
        <p id="printer-macos-queue-error" role="alert" class="mt-1 text-xs text-rose-700">
          {queueError}
        </p>
      {/if}
    </div>

    <!-- Printer Name -->
    <div>
      <label for="printer-name" class="block text-xs font-medium text-slate-700">
        Printer Name
      </label>
      <input
        bind:this={nameInputEl}
        id="printer-name"
        type="text"
        value={name}
        oninput={(e) => onNameInput(e.currentTarget.value)}
        aria-invalid={nameError ? 'true' : undefined}
        aria-describedby={nameError ? 'printer-name-error' : undefined}
        placeholder="e.g. School Copier"
        class="mt-1 w-full rounded-lg border bg-white px-3 py-2 text-sm text-slate-900 shadow-2xs transition focus-visible:outline-none focus-visible:ring-2 {nameError
          ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
          : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
      />
      {#if nameError}
        <p id="printer-name-error" role="alert" class="mt-1 text-xs text-rose-700">
          {nameError}
        </p>
      {/if}
    </div>

    <!-- Set as default printer + inline Test Connection -->
    <div class="flex flex-wrap items-center justify-between gap-3 pt-0.5">
      <div>
        <label
          for="printer-default"
          class="inline-flex items-center gap-2 text-xs font-medium text-slate-700 {mustBeDefault
            ? 'cursor-not-allowed'
            : 'cursor-pointer'}"
        >
          <input
            id="printer-default"
            type="checkbox"
            checked={mustBeDefault ? true : isDefault}
            disabled={mustBeDefault}
            onchange={(e) => {
              if (!mustBeDefault) {
                onDefaultChange(e.currentTarget.checked);
              }
            }}
            class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
          />
          <span>Set as default printer</span>
        </label>
        {#if mustBeDefault}
          <p class="mt-0.5 pl-5.5 text-[11px] text-slate-600">
            Your only printer stays set as the default.
          </p>
        {/if}
      </div>

      {#if ippUri.trim().length > 0 || advancedOpen}
        <button
          type="button"
          data-testid="form-test-connection-btn"
          disabled={!hasValidFormIppUri || isTestingForm}
          onclick={onTestConnection}
          class="lv-press inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {#if isTestingForm}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />
            <span>Testing…</span>
          {:else}
            <Wifi class="h-3.5 w-3.5" />
            <span>Test Connection</span>
          {/if}
        </button>
      {/if}
    </div>

    {#if formTestStatus || formTestError}
      <PrinterStatusBanner
        status={formTestStatus}
        error={formTestError}
        errorHint="Check that your Mac is on the same Wi-Fi as the printer and verify the status address."
        timestamp={formTestTimestamp}
        testId="form-printer-test-status"
        traysTestId="printer-test-trays"
        markersTestId="printer-test-markers"
        onDismiss={onDismissFormTest}
        class="mt-2.5"
      />
    {/if}
  </div>

  <!-- Tier 2: Progressive disclosure for Advanced & Safety Limits -->
  <details
    open={advancedOpen}
    ontoggle={(e) => onAdvancedOpenChange(e.currentTarget.open)}
    data-testid="printer-advanced-details"
    class="border-t border-slate-200/80 pt-3"
  >
    <summary
      class="flex cursor-pointer list-none items-center justify-between gap-2 rounded-lg py-1 text-xs font-semibold text-slate-700 select-none hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 [&::-webkit-details-marker]:hidden"
    >
      <span class="inline-flex items-center gap-1.5">
        <ChevronRight
          class="h-3.5 w-3.5 text-slate-500 transition-transform duration-150 {advancedOpen
            ? 'rotate-90'
            : ''}"
        />
        <span>Advanced &amp; Safety Limits</span>
      </span>
      <span class="text-[11px] font-normal text-slate-600 tabular-nums">
        {ippUri.trim() ? 'Live status on' : 'Optional status'} · {maxCopiesText || '—'} copies /
        {maxSheetsText || '—'} sheets
      </span>
    </summary>

    <div class="mt-3 space-y-3.5">
      <!-- Network Status Address (optional) -->
      <div>
        <label for="printer-ipp-uri" class="block text-xs font-medium text-slate-700">
          Network Status Address (optional)
        </label>
        <input
          bind:this={ippUriInputEl}
          id="printer-ipp-uri"
          type="text"
          inputmode="url"
          value={ippUri}
          oninput={(e) => onIppUriInput(e.currentTarget.value)}
          aria-invalid={ippUriError ? 'true' : undefined}
          aria-describedby={ippUriError ? 'printer-ipp-uri-error' : 'printer-ipp-uri-help'}
          placeholder="e.g. http://192.168.1.50:631/ipp"
          class="mt-1 w-full rounded-lg border bg-white px-2.5 py-1.5 font-mono text-xs text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {ippUriError
            ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
            : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
        />
        <p id="printer-ipp-uri-help" class="mt-1 text-[11px] text-slate-600">
          Optional printer network address used to check live ink and paper trays before
          printing.
        </p>
        {#if ippUriError}
          <p id="printer-ipp-uri-error" role="alert" class="mt-1 text-xs text-rose-700">
            {ippUriError}
          </p>
        {/if}
      </div>

      <div class="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
        <!-- macOS Driver Auth Setup (optional) -->
        <div>
          <label for="printer-macos-auth" class="block text-xs font-medium text-slate-700">
            macOS Driver Auth Setup (optional)
          </label>

          {#if macOsAuthSetups.length > 0}
            <select
              id="printer-macos-auth"
              value={useCustomAuth ? CUSTOM_AUTH_SENTINEL : macosPresetName}
              onchange={(e) => onAuthSelectChange(e.currentTarget.value)}
              aria-describedby="printer-macos-auth-help"
              class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
            >
              <option value="">None</option>
              {#each macOsAuthSetups as setup (setup)}
                {@const info = macOsAuthPresetInfos.find((p) => p.name === setup)}
                <option value={setup}>
                  {#if driverDialect === 'konicaMinoltaC458' && info}
                    {info.auth.status === 'ready'
                      ? `${setup} — ${info.auth.summary}`
                      : `${setup} — Missing auth (will fail)`}
                  {:else}
                    {setup}
                  {/if}
                </option>
              {/each}
              <option value={CUSTOM_AUTH_SENTINEL}>Enter manually…</option>
            </select>
          {/if}

          {#if useCustomAuth || macOsAuthSetups.length === 0}
            <input
              bind:this={authInputEl}
              id={macOsAuthSetups.length === 0
                ? 'printer-macos-auth'
                : 'printer-macos-auth-custom'}
              type="text"
              aria-label={macOsAuthSetups.length === 0
                ? undefined
                : 'Custom macOS Driver Auth Setup name'}
              value={macosPresetName}
              oninput={(e) => onAuthInput(e.currentTarget.value)}
              placeholder="None (optional)"
              aria-describedby="printer-macos-auth-help"
              class="{macOsAuthSetups.length > 0
                ? 'mt-2'
                : 'mt-1'} w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
            />
          {/if}

          <p id="printer-macos-auth-help" class="mt-1 text-[11px] text-slate-600">
            {#if isDiscoveringAuthSetups}
              Checking macOS settings…
            {:else if authDiscoveryError}
              Couldn&rsquo;t read saved macOS setups — enter one manually if needed.
            {:else}
              Optional saved macOS dialog setting used only for printer login/department
              codes—separate from Cubby Print Profiles.
            {/if}
          </p>

          {#if formAuthDiagnostic}
            {@const isReady = formAuthDiagnostic.status === 'ready'}
            {@const isHard =
              formAuthDiagnostic.status === 'presetNotFound' ||
              formAuthDiagnostic.status === 'noAuthSettings' ||
              formAuthDiagnostic.status === 'authDisabled' ||
              formAuthDiagnostic.status === 'incompleteCredentials'}
            <div
              role={isReady ? 'status' : 'alert'}
              data-testid="form-auth-diagnostic"
              data-auth-status={formAuthDiagnostic.status}
              class="mt-2 rounded-lg border px-2.5 py-2 text-[11px] leading-relaxed {isReady
                ? 'border-emerald-200 bg-emerald-50 text-emerald-900'
                : isHard
                  ? 'border-rose-200 bg-rose-50 text-rose-900'
                  : 'border-amber-200 bg-amber-50 text-amber-950'}"
            >
              <div class="flex items-start gap-1.5 font-medium">
                {#if isReady}
                  <CheckCircle2 class="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-600" />
                {:else if isHard}
                  <XCircle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600" />
                {:else}
                  <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-700" />
                {/if}
                <span>{formAuthDiagnostic.summary}</span>
              </div>
              {#if (formAuthDiagnostic.fixHints?.length ?? 0) > 0}
                <ul class="mt-1.5 list-disc space-y-0.5 pl-5 text-[11px] opacity-90">
                  {#each formAuthDiagnostic.fixHints ?? [] as hint}
                    <li>{hint}</li>
                  {/each}
                </ul>
              {/if}
            </div>
          {/if}
        </div>

        <!-- Printer Compatibility -->
        <div>
          <label for="printer-compatibility" class="block text-xs font-medium text-slate-700">
            Printer Compatibility
          </label>
          <select
            id="printer-compatibility"
            value={driverDialect}
            onchange={(e) => onDriverDialectChange(e.currentTarget.value as DriverDialect)}
            aria-describedby="printer-compatibility-help"
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
          >
            <option value="konicaMinoltaC458">Konica Minolta bizhub C458</option>
            <option value="genericCups">Standard macOS Printer</option>
          </select>
          <p id="printer-compatibility-help" class="mt-1 text-[11px] text-slate-600">
            Controls paper tray and two-sided options sent to your printer driver.
          </p>
        </div>
      </div>

      <!-- Safety Limits -->
      <div class="border-t border-slate-200/70 pt-3">
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div>
            <label for="printer-max-copies" class="block text-xs font-medium text-slate-700">
              Max copies per item
            </label>
            <input
              bind:this={maxCopiesInputEl}
              id="printer-max-copies"
              type="number"
              min="1"
              max="999"
              step="1"
              value={maxCopiesText}
              oninput={(e) => onMaxCopiesInput(e.currentTarget.value)}
              aria-invalid={maxCopiesError ? 'true' : undefined}
              aria-describedby={maxCopiesError
                ? 'printer-max-copies-error'
                : 'printer-safety-limits-help'}
              class="mt-1 w-full rounded-lg border bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {maxCopiesError
                ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
                : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
            />
            {#if maxCopiesError}
              <p id="printer-max-copies-error" role="alert" class="mt-1 text-xs text-rose-700">
                {maxCopiesError}
              </p>
            {/if}
          </div>

          <div>
            <label for="printer-max-sheets" class="block text-xs font-medium text-slate-700">
              Max total sheets per batch
            </label>
            <input
              bind:this={maxSheetsInputEl}
              id="printer-max-sheets"
              type="number"
              min="1"
              max="10000"
              step="1"
              value={maxSheetsText}
              oninput={(e) => onMaxSheetsInput(e.currentTarget.value)}
              aria-invalid={maxSheetsError ? 'true' : undefined}
              aria-describedby={maxSheetsError
                ? 'printer-max-sheets-error'
                : 'printer-safety-limits-help'}
              class="mt-1 w-full rounded-lg border bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {maxSheetsError
                ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
                : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
            />
            {#if maxSheetsError}
              <p id="printer-max-sheets-error" role="alert" class="mt-1 text-xs text-rose-700">
                {maxSheetsError}
              </p>
            {/if}
          </div>
        </div>
        <p id="printer-safety-limits-help" class="mt-1.5 text-[11px] text-slate-600">
          Stops a batch before printing if a typo exceeds these limits.
        </p>
      </div>
    </div>
  </details>

  {#if confirmDiscardOpen}
    <InlineConfirmBanner
      bind:this={discardConfirmRef}
      tone="warning"
      ariaLabel="Discard unsaved printer changes"
      testId="printer-discard-confirm"
      cancelLabel="Keep editing"
      confirmLabel="Discard changes"
      onCancel={onCancelDiscard}
      onConfirm={onConfirmDiscard}
    >
      Discard unsaved changes to this printer?
    </InlineConfirmBanner>
  {:else}
    <div class="flex items-center justify-end gap-2 pt-1">
      <button
        type="button"
        disabled={isSaving}
        onclick={onRequestCancel}
        class="lv-press rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        Cancel
      </button>
      <button
        type="submit"
        disabled={isSaving}
        class="lv-press rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        {isSaving ? 'Saving…' : formMode === 'edit' ? 'Save Printer' : 'Add Printer'}
      </button>
    </div>
  {/if}
</form>
