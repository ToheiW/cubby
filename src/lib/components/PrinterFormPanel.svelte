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
  import type { DriverDialect } from '$lib/types';
  import {
    CUSTOM_AUTH_SENTINEL,
    CUSTOM_QUEUE_SENTINEL,
    formatFriendlyQueueName,
    type PrinterFormFocusTarget,
  } from '$lib/store/printerSettingsHelpers';
  import type { PrinterSettingsSession } from '$lib/store/printerSettingsSession.svelte';
  import InlineConfirmBanner from './InlineConfirmBanner.svelte';
  import PrinterStatusBanner from './PrinterStatusBanner.svelte';

  let { session }: { session: PrinterSettingsSession } = $props();

  let formEl = $state<HTMLFormElement | null>(null);
  let queueSelectEl = $state<HTMLSelectElement | null>(null);
  let queueInputEl = $state<HTMLInputElement | null>(null);
  let nameInputEl = $state<HTMLInputElement | null>(null);
  let ippUriInputEl = $state<HTMLInputElement | null>(null);
  let authInputEl = $state<HTMLInputElement | null>(null);
  let maxCopiesInputEl = $state<HTMLInputElement | null>(null);
  let maxSheetsInputEl = $state<HTMLInputElement | null>(null);
  let discardConfirmRef: InlineConfirmBanner | null = $state(null);

  function focusFirstControl() {
    if (session.cupsQueues.length > 0 && !session.useCustomQueue && queueSelectEl) {
      queueSelectEl.focus();
    } else if (queueInputEl) {
      queueInputEl.focus();
    } else {
      nameInputEl?.focus();
    }
  }

  export function focus(target: PrinterFormFocusTarget) {
    switch (target) {
      case 'scrollAndFirst':
        formEl?.scrollIntoView?.({ block: 'nearest' });
        focusFirstControl();
        break;
      case 'first':
        focusFirstControl();
        break;
      case 'scrollAndDiscardCancel':
        formEl?.scrollIntoView?.({ block: 'nearest' });
        discardConfirmRef?.focusCancel();
        break;
      case 'discardCancel':
        discardConfirmRef?.focusCancel();
        break;
      case 'queue':
        queueInputEl?.focus();
        break;
      case 'name':
        nameInputEl?.focus();
        break;
      case 'ippUri':
        ippUriInputEl?.focus();
        break;
      case 'auth':
        authInputEl?.focus();
        break;
      case 'maxCopies':
        maxCopiesInputEl?.focus();
        break;
      case 'maxSheets':
        maxSheetsInputEl?.focus();
        break;
    }
  }
</script>

<form
  bind:this={formEl}
  novalidate
  onsubmit={(e) => void session.saveForm(e)}
  data-testid="printer-form"
  class="space-y-4 rounded-xl border border-slate-200 bg-slate-50/70 p-4"
>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <h4 class="break-words text-sm font-semibold text-slate-900">
      {#if session.formMode === 'edit' && session.editingPrinter}
        Edit &ldquo;{session.editingPrinter.name}&rdquo;
      {:else}
        Add Printer
      {/if}
    </h4>
    {#if session.formMode === 'create' && !session.hasC458Configured && !session.prefilledC458}
      <button
        type="button"
        onclick={session.applyC458StarterInsideForm}
        class="lv-press inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <Printer class="h-3.5 w-3.5 text-slate-500" />
        <span>Quick-fill Konica Minolta C458</span>
      </button>
    {/if}
  </div>

  {#if session.prefilledC458}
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

  {#if session.formError}
    <div
      role="alert"
      class="flex items-start gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-900"
    >
      <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600" />
      <span>{session.formError}</span>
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
          disabled={session.isDiscoveringPrinters}
          onclick={() => void session.handleRefreshDiscovery()}
          title="Re-scan printers installed on this Mac"
          class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-slate-600 transition hover:bg-slate-200/70 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
        >
          <RefreshCw class="h-3 w-3 {session.isDiscoveringPrinters ? 'animate-spin' : ''}" />
          <span>{session.isDiscoveringPrinters ? 'Checking…' : 'Refresh'}</span>
        </button>
      </div>

      {#if session.cupsQueues.length > 0}
        <select
          bind:this={queueSelectEl}
          id="printer-macos-queue"
          value={session.useCustomQueue ? CUSTOM_QUEUE_SENTINEL : session.cupsQueue}
          onchange={(e) => session.handleQueueSelectChange(e.currentTarget.value)}
          aria-invalid={session.queueError && !session.useCustomQueue ? 'true' : undefined}
          aria-describedby={session.queueError
            ? 'printer-macos-queue-error'
            : 'printer-macos-queue-status'}
          class="mt-1 w-full rounded-lg border bg-white px-2.5 py-2 text-xs text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {session.queueError &&
          !session.useCustomQueue
            ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
            : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
        >
          <option value="">Choose a printer on this Mac…</option>
          {#each session.cupsQueues as queue (queue)}
            <option value={queue}>{formatFriendlyQueueName(queue)}</option>
          {/each}
          <option value={CUSTOM_QUEUE_SENTINEL}>Enter queue manually…</option>
        </select>
      {/if}

      {#if session.useCustomQueue || session.cupsQueues.length === 0}
        <input
          bind:this={queueInputEl}
          id={session.cupsQueues.length === 0 ? 'printer-macos-queue' : 'printer-macos-queue-custom'}
          type="text"
          aria-label={session.cupsQueues.length === 0 ? undefined : 'Custom macOS printer queue name'}
          value={session.cupsQueue}
          oninput={(e) => session.handleQueueInput(e.currentTarget.value)}
          onchange={() => void session.refreshAuthSetupsForQueue(session.cupsQueue)}
          placeholder="e.g. School_Copier"
          aria-invalid={session.queueError ? 'true' : undefined}
          aria-describedby={session.queueError
            ? 'printer-macos-queue-error'
            : 'printer-macos-queue-status'}
          class="{session.cupsQueues.length > 0
            ? 'mt-2'
            : 'mt-1'} w-full rounded-lg border bg-white px-2.5 py-2 font-mono text-xs text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {session.queueError
            ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
            : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
        />
      {/if}

      <div
        id="printer-macos-queue-status"
        class="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-slate-600"
      >
        {#if session.isDiscoveringPrinters}
          <span>Checking macOS settings…</span>
        {:else if session.printerDiscoveryError}
          <span class="text-amber-800">
            Couldn&rsquo;t scan macOS printers — you can enter a queue name manually.
          </span>
        {:else if session.cupsQueues.length > 0}
          <span class="tabular-nums">
            {session.cupsQueues.length}
            {session.cupsQueues.length === 1 ? 'printer' : 'printers'} found on this Mac
          </span>
        {:else}
          <span>No printers found on this Mac — enter a queue name manually.</span>
        {/if}

        {#if session.cupsQueue.trim() && !session.useCustomQueue}
          <span class="break-all">
            · Queue ID: <code class="font-mono text-slate-700">{session.cupsQueue.trim()}</code>
          </span>
        {/if}
      </div>

      {#if session.duplicateQueuePrinter}
        <p
          role="status"
          data-testid="duplicate-queue-warning"
          class="mt-1 flex items-center gap-1.5 text-xs text-amber-800"
        >
          <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-700" />
          <span>
            This macOS printer is already configured as &ldquo;{session.duplicateQueuePrinter.name}&rdquo;.
          </span>
        </p>
      {/if}

      {#if session.queueError}
        <p id="printer-macos-queue-error" role="alert" class="mt-1 text-xs text-rose-700">
          {session.queueError}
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
        value={session.name}
        oninput={(e) => session.handleNameInput(e.currentTarget.value)}
        aria-invalid={session.nameError ? 'true' : undefined}
        aria-describedby={session.nameError ? 'printer-name-error' : undefined}
        placeholder="e.g. School Copier"
        class="mt-1 w-full rounded-lg border bg-white px-3 py-2 text-sm text-slate-900 shadow-2xs transition focus-visible:outline-none focus-visible:ring-2 {session.nameError
          ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
          : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
      />
      {#if session.nameError}
        <p id="printer-name-error" role="alert" class="mt-1 text-xs text-rose-700">
          {session.nameError}
        </p>
      {/if}
    </div>

    <!-- Set as default printer + inline Test Connection -->
    <div class="flex flex-wrap items-center justify-between gap-3 pt-0.5">
      <div>
        <label
          for="printer-default"
          class="inline-flex items-center gap-2 text-xs font-medium text-slate-700 {session.mustBeDefault
            ? 'cursor-not-allowed'
            : 'cursor-pointer'}"
        >
          <input
            id="printer-default"
            type="checkbox"
            checked={session.mustBeDefault ? true : session.isDefault}
            disabled={session.mustBeDefault}
            onchange={(e) => session.handleDefaultChange(e.currentTarget.checked)}
            class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
          />
          <span>Set as default printer</span>
        </label>
        {#if session.mustBeDefault}
          <p class="mt-0.5 pl-5.5 text-[11px] text-slate-600">
            Your only printer stays set as the default.
          </p>
        {/if}
      </div>

      {#if session.ippUri.trim().length > 0 || session.advancedOpen}
        <button
          type="button"
          data-testid="form-test-connection-btn"
          disabled={!session.hasValidFormIppUri || session.isTestingForm}
          onclick={() => void session.testFormConnection()}
          class="lv-press inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {#if session.isTestingForm}
            <RefreshCw class="h-3.5 w-3.5 animate-spin" />
            <span>Testing…</span>
          {:else}
            <Wifi class="h-3.5 w-3.5" />
            <span>Test Connection</span>
          {/if}
        </button>
      {/if}
    </div>

    {#if session.formTestStatus || session.formTestError}
      <PrinterStatusBanner
        status={session.formTestStatus}
        error={session.formTestError}
        errorHint="Check that your Mac is on the same Wi-Fi as the printer and verify the status address."
        timestamp={session.formTestTimestamp}
        testId="form-printer-test-status"
        traysTestId="printer-test-trays"
        markersTestId="printer-test-markers"
        onDismiss={session.clearFormTestState}
        class="mt-2.5"
      />
    {/if}
  </div>

  <!-- Tier 2: Progressive disclosure for Advanced & Safety Limits -->
  <details
    open={session.advancedOpen}
    ontoggle={(e) => session.handleAdvancedOpenChange(e.currentTarget.open)}
    data-testid="printer-advanced-details"
    class="border-t border-slate-200/80 pt-3"
  >
    <summary
      class="flex cursor-pointer list-none items-center justify-between gap-2 rounded-lg py-1 text-xs font-semibold text-slate-700 select-none hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 [&::-webkit-details-marker]:hidden"
    >
      <span class="inline-flex items-center gap-1.5">
        <ChevronRight
          class="h-3.5 w-3.5 text-slate-500 transition-transform duration-150 {session.advancedOpen
            ? 'rotate-90'
            : ''}"
        />
        <span>Advanced &amp; Safety Limits</span>
      </span>
      <span class="text-[11px] font-normal text-slate-600 tabular-nums">
        {session.ippUri.trim() ? 'Live status on' : 'Optional status'} · {session.maxCopiesText ||
          '—'} copies / {session.maxSheetsText || '—'} sheets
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
          value={session.ippUri}
          oninput={(e) => session.handleIppUriInput(e.currentTarget.value)}
          aria-invalid={session.ippUriError ? 'true' : undefined}
          aria-describedby={session.ippUriError ? 'printer-ipp-uri-error' : 'printer-ipp-uri-help'}
          placeholder="e.g. http://192.168.1.50:631/ipp"
          class="mt-1 w-full rounded-lg border bg-white px-2.5 py-1.5 font-mono text-xs text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {session.ippUriError
            ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
            : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
        />
        <p id="printer-ipp-uri-help" class="mt-1 text-[11px] text-slate-600">
          Optional printer network address used to check live ink and paper trays before
          printing.
        </p>
        {#if session.ippUriError}
          <p id="printer-ipp-uri-error" role="alert" class="mt-1 text-xs text-rose-700">
            {session.ippUriError}
          </p>
        {/if}
      </div>

      <div class="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
        <!-- macOS Driver Auth Setup (optional) -->
        <div>
          <label for="printer-macos-auth" class="block text-xs font-medium text-slate-700">
            macOS Driver Auth Setup (optional)
          </label>

          {#if session.macOsAuthSetups.length > 0}
            <select
              id="printer-macos-auth"
              value={session.useCustomAuth ? CUSTOM_AUTH_SENTINEL : session.macosPresetName}
              onchange={(e) => session.handleAuthSelectChange(e.currentTarget.value)}
              aria-describedby="printer-macos-auth-help"
              class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
            >
              <option value="">None</option>
              {#each session.macOsAuthSetups as setup (setup)}
                {@const info = session.macOsAuthPresetInfos.find((p) => p.name === setup)}
                <option value={setup}>
                  {#if session.driverDialect === 'konicaMinoltaC458' && info}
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

          {#if session.useCustomAuth || session.macOsAuthSetups.length === 0}
            <input
              bind:this={authInputEl}
              id={session.macOsAuthSetups.length === 0
                ? 'printer-macos-auth'
                : 'printer-macos-auth-custom'}
              type="text"
              aria-label={session.macOsAuthSetups.length === 0
                ? undefined
                : 'Custom macOS Driver Auth Setup name'}
              value={session.macosPresetName}
              oninput={(e) => session.handleAuthInput(e.currentTarget.value)}
              placeholder="None (optional)"
              aria-describedby="printer-macos-auth-help"
              class="{session.macOsAuthSetups.length > 0
                ? 'mt-2'
                : 'mt-1'} w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
            />
          {/if}

          <p id="printer-macos-auth-help" class="mt-1 text-[11px] text-slate-600">
            {#if session.isDiscoveringAuthSetups}
              Checking macOS settings…
            {:else if session.authDiscoveryError}
              Couldn&rsquo;t read saved macOS setups — enter one manually if needed.
            {:else}
              Optional saved macOS dialog setting used only for printer login/department
              codes—separate from Cubby Print Profiles.
            {/if}
          </p>

          {#if session.formAuthDiagnostic}
            {@const diagnostic = session.formAuthDiagnostic}
            {@const isReady = diagnostic.status === 'ready'}
            {@const isHard =
              diagnostic.status === 'presetNotFound' ||
              diagnostic.status === 'noAuthSettings' ||
              diagnostic.status === 'authDisabled' ||
              diagnostic.status === 'incompleteCredentials'}
            <div
              role={isReady ? 'status' : 'alert'}
              data-testid="form-auth-diagnostic"
              data-auth-status={diagnostic.status}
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
                <span>{diagnostic.summary}</span>
              </div>
              {#if (diagnostic.fixHints?.length ?? 0) > 0}
                <ul class="mt-1.5 list-disc space-y-0.5 pl-5 text-[11px] opacity-90">
                  {#each diagnostic.fixHints ?? [] as hint}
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
            value={session.driverDialect}
            onchange={(e) => session.handleDriverDialectChange(e.currentTarget.value as DriverDialect)}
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
              value={session.maxCopiesText}
              oninput={(e) => session.handleMaxCopiesInput(e.currentTarget.value)}
              aria-invalid={session.maxCopiesError ? 'true' : undefined}
              aria-describedby={session.maxCopiesError
                ? 'printer-max-copies-error'
                : 'printer-safety-limits-help'}
              class="mt-1 w-full rounded-lg border bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {session.maxCopiesError
                ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
                : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
            />
            {#if session.maxCopiesError}
              <p id="printer-max-copies-error" role="alert" class="mt-1 text-xs text-rose-700">
                {session.maxCopiesError}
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
              value={session.maxSheetsText}
              oninput={(e) => session.handleMaxSheetsInput(e.currentTarget.value)}
              aria-invalid={session.maxSheetsError ? 'true' : undefined}
              aria-describedby={session.maxSheetsError
                ? 'printer-max-sheets-error'
                : 'printer-safety-limits-help'}
              class="mt-1 w-full rounded-lg border bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {session.maxSheetsError
                ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
                : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
            />
            {#if session.maxSheetsError}
              <p id="printer-max-sheets-error" role="alert" class="mt-1 text-xs text-rose-700">
                {session.maxSheetsError}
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

  {#if session.confirmDiscardOpen}
    <InlineConfirmBanner
      bind:this={discardConfirmRef}
      tone="warning"
      ariaLabel="Discard unsaved printer changes"
      testId="printer-discard-confirm"
      cancelLabel="Keep editing"
      confirmLabel="Discard changes"
      onCancel={session.cancelDiscardPrompt}
      onConfirm={() => void session.confirmDiscardFormChanges()}
    >
      Discard unsaved changes to this printer?
    </InlineConfirmBanner>
  {:else}
    <div class="flex items-center justify-end gap-2 pt-1">
      <button
        type="button"
        disabled={session.isSaving}
        onclick={() => void session.requestCancelForm()}
        class="lv-press rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        Cancel
      </button>
      <button
        type="submit"
        disabled={session.isSaving}
        class="lv-press rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        {session.isSaving ? 'Saving…' : session.formMode === 'edit' ? 'Save Printer' : 'Add Printer'}
      </button>
    </div>
  {/if}
</form>
