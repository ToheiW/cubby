<script lang="ts">
  import {
    AlertTriangle,
    Check,
    CheckCircle2,
    ExternalLink,
    Loader2,
    Printer,
    RefreshCw,
    RotateCcw,
    Save,
    Settings,
    X,
    XCircle,
  } from 'lucide-svelte';
  import { useDesktopShell, useVaultStore } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import type {
    BatchItemInput,
    BatchItemOutcome,
    BatchPlan,
    BatchSubmitReport,
    PrintBatchSlotContext,
    PrintProfile,
    PrintSettings,
    PrintSettingsPatch,
    PrinterConfig,
    PrinterStatus,
    ResolvePrintBatchInput,
    ResolvedPrintBatchItem,
    ResolvedVaultPrintBatch,
  } from '$lib/types';
  import {
    COLOR_MODE_OPTIONS,
    DUPLEX_MODE_OPTIONS,
    PAPER_SIZE_OPTIONS,
    PAPER_SOURCE_OPTIONS,
    SCALING_MODE_OPTIONS,
  } from '$lib/utils/printSettingsFormat';

  interface Props {
    input: ResolvePrintBatchInput;
    onClose: () => void;
  }

  interface EditableBatchRow {
    assetId: string;
    title: string;
    filename: string | null;
    kind: ResolvedPrintBatchItem['kind'];
    filePath: string;
    estimatedPages: number;
    slotContexts: PrintBatchSlotContext[];
    checked: boolean;
    printProfileId: string | null;
    settings: PrintSettings;
    savedProfileId: string | null;
    savedSettings: PrintSettings;
    isSavingDefault: boolean;
    savedDefaultFeedback: boolean;
  }

  interface SkippedDisplayItem {
    assetId: string;
    title: string;
    reason: string;
    fileExists: boolean;
    slotContexts: PrintBatchSlotContext[];
  }

  let { input, onClose }: Props = $props();

  const vaultStore = useVaultStore();
  const desktopShell = useDesktopShell();
  const shellModals = useShellModals();

  let batch = $state<ResolvedVaultPrintBatch | null>(null);
  let rows = $state<EditableBatchRow[]>([]);
  let skippedItems = $state<SkippedDisplayItem[]>([]);
  let printers = $state<PrinterConfig[]>([]);
  let selectedPrinterId = $state<string>('');
  let printerStatus = $state<PrinterStatus | null>(null);
  let isCheckingStatus = $state(false);
  let statusError = $state<string | null>(null);

  let isLoading = $state(true);
  let loadError = $state<string | null>(null);

  let overridePreflight = $state(false);
  let executionPhase = $state<'idle' | 'preparing' | 'submitting' | 'done'>('idle');
  let executionError = $state<string | null>(null);
  let lastPlan = $state<BatchPlan | null>(null);
  let lastReport = $state<BatchSubmitReport | null>(null);
  let outcomesById = $state<Record<string, BatchItemOutcome>>({});

  const selectedPrinter = $derived(
    printers.find((p) => p.id === selectedPrinterId) ?? printers[0] ?? null
  );

  const isPreflightBlocked = $derived(
    Boolean(printerStatus && printerStatus.blockingErrors.length > 0)
  );

  const checkedRows = $derived(rows.filter((r) => r.checked));

  function estimatePagesForRange(pageRange: string | null | undefined, docPages: number): number {
    const maxPages = Math.max(1, docPages);
    const raw = (pageRange ?? '').trim();
    if (!raw) {
      return maxPages;
    }
    const intervals: Array<[number, number]> = [];
    for (const part of raw.split(',')) {
      const token = part.trim();
      if (!token) {
        return maxPages;
      }
      if (token.includes('-')) {
        const pieces = token.split('-');
        if (pieces.length !== 2) {
          return maxPages;
        }
        const startStr = pieces[0].trim();
        const endStr = pieces[1].trim();
        if (!startStr || !endStr) {
          return maxPages;
        }
        const start = Number(startStr);
        const end = Number(endStr);
        if (!Number.isInteger(start) || !Number.isInteger(end) || start < 1 || end < start) {
          return maxPages;
        }
        const clampedEnd = Math.min(end, maxPages);
        if (start <= clampedEnd) {
          intervals.push([start, clampedEnd]);
        }
      } else {
        const page = Number(token);
        if (!Number.isInteger(page) || page < 1) {
          return maxPages;
        }
        if (page <= maxPages) {
          intervals.push([page, page]);
        }
      }
    }
    if (intervals.length === 0) {
      return 1;
    }
    intervals.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    let total = 0;
    let [curStart, curEnd] = intervals[0];
    for (let i = 1; i < intervals.length; i++) {
      const [start, end] = intervals[i];
      if (start <= curEnd + 1) {
        curEnd = Math.max(curEnd, end);
      } else {
        total += curEnd - curStart + 1;
        curStart = start;
        curEnd = end;
      }
    }
    total += curEnd - curStart + 1;
    return Math.max(1, total);
  }

  function estimateRowSheets(row: EditableBatchRow): number {
    const pages = estimatePagesForRange(row.settings.pageRange, row.estimatedPages);
    const sheetsPerCopy =
      row.settings.duplexMode === 'oneSided' ? pages : Math.ceil(pages / 2);
    const copies = Math.max(1, Math.trunc(Number(row.settings.copies) || 1));
    return sheetsPerCopy * copies;
  }

  const totalEstimatedSheets = $derived(
    checkedRows.reduce((sum, row) => sum + estimateRowSheets(row), 0)
  );

  const remainingOutcomeCount = $derived(
    Object.values(outcomesById).filter(
      (o) => o.status === 'failed' || o.status === 'unsent'
    ).length
  );

  const totalSubmittedCount = $derived(
    Object.values(outcomesById).filter((o) => o.status === 'submitted').length
  );

  const canRetryRemaining = $derived(
    Boolean(
      executionPhase === 'done' &&
        lastPlan &&
        lastReport?.haltedOnError &&
        remainingOutcomeCount > 0
    )
  );

  const canSubmit = $derived(
    !isLoading &&
      executionPhase !== 'preparing' &&
      executionPhase !== 'submitting' &&
      selectedPrinter !== null &&
      checkedRows.length > 0 &&
      (!isPreflightBlocked || overridePreflight)
  );

  function settingsEqual(a: PrintSettings, b: PrintSettings): boolean {
    return (
      a.paperSize === b.paperSize &&
      a.paperSource === b.paperSource &&
      a.copies === b.copies &&
      a.colorMode === b.colorMode &&
      a.duplexMode === b.duplexMode &&
      (a.pageRange ?? '') === (b.pageRange ?? '') &&
      a.scalingMode === b.scalingMode &&
      a.collate === b.collate
    );
  }

  function isRowDirty(row: EditableBatchRow): boolean {
    return (
      row.printProfileId !== row.savedProfileId ||
      !settingsEqual(row.settings, row.savedSettings)
    );
  }

  function computeOverridesPatch(
    row: EditableBatchRow,
    profile: PrintProfile | undefined
  ): PrintSettingsPatch | null {
    const base: PrintSettings = profile
      ? {
          paperSize: profile.paperSize,
          paperSource: profile.paperSource,
          copies: profile.copies,
          colorMode: profile.colorMode,
          duplexMode: profile.duplexMode,
          pageRange: null,
          scalingMode: profile.scalingMode,
          collate: true,
        }
      : {
          paperSize: 'a4',
          paperSource: 'auto',
          copies: 1,
          colorMode: 'grayscale',
          duplexMode: 'oneSided',
          pageRange: null,
          scalingMode: row.kind === 'image' ? 'fitToPage' : 'actualSize',
          collate: true,
        };

    const patch: PrintSettingsPatch = {};
    if (row.settings.paperSize !== base.paperSize) {
      patch.paperSize = row.settings.paperSize;
    }
    if (row.settings.paperSource !== base.paperSource) {
      patch.paperSource = row.settings.paperSource;
    }
    if (row.settings.copies !== base.copies) {
      patch.copies = row.settings.copies;
    }
    if (row.settings.colorMode !== base.colorMode) {
      patch.colorMode = row.settings.colorMode;
    }
    if (row.settings.duplexMode !== base.duplexMode) {
      patch.duplexMode = row.settings.duplexMode;
    }
    const trimmedRange = (row.settings.pageRange ?? '').trim();
    if (trimmedRange) {
      patch.pageRange = trimmedRange;
    }
    if (row.settings.scalingMode !== base.scalingMode) {
      patch.scalingMode = row.settings.scalingMode;
    }
    if (row.settings.collate !== base.collate) {
      patch.collate = row.settings.collate;
    }
    return Object.keys(patch).length > 0 ? patch : null;
  }

  let statusRefreshSeq = 0;

  async function refreshPrinterStatus(printer: PrinterConfig | null) {
    const seq = ++statusRefreshSeq;
    if (!printer) {
      printerStatus = null;
      statusError = null;
      isCheckingStatus = false;
      return;
    }
    if (!printer.ippUri) {
      printerStatus = null;
      statusError = null;
      isCheckingStatus = false;
      return;
    }
    isCheckingStatus = true;
    statusError = null;
    try {
      const nextStatus = await desktopShell.getPrinterStatus(printer);
      if (seq === statusRefreshSeq) {
        printerStatus = nextStatus;
      }
    } catch (err) {
      if (seq === statusRefreshSeq) {
        printerStatus = null;
        statusError = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (seq === statusRefreshSeq) {
        isCheckingStatus = false;
      }
    }
  }

  async function loadModalData() {
    isLoading = true;
    loadError = null;
    executionPhase = 'idle';
    executionError = null;
    lastPlan = null;
    lastReport = null;
    outcomesById = {};
    overridePreflight = false;
    try {
      const [resolved, loadedPrinters] = await Promise.all([
        vaultStore.resolvePrintBatch(input),
        desktopShell.listPrinters(),
      ]);
      batch = resolved;
      rows = resolved.printableItems.map((item) => ({
        assetId: item.assetId,
        title: item.title,
        filename: item.filename ?? null,
        kind: item.kind,
        filePath: item.absolutePath,
        estimatedPages: item.estimatedPages,
        slotContexts: item.slotContexts ?? [],
        checked: true,
        printProfileId: item.printProfileId ?? null,
        settings: { ...item.effectivePrintSettings },
        savedProfileId: item.printProfileId ?? null,
        savedSettings: { ...item.effectivePrintSettings },
        isSavingDefault: false,
        savedDefaultFeedback: false,
      }));
      skippedItems = resolved.skippedItems.map((item) => ({
        assetId: item.assetId,
        title: item.title,
        reason: item.reason,
        fileExists: item.fileExists,
        slotContexts: item.slotContexts ?? [],
      }));
      printers = loadedPrinters;
      const defaultPrinter =
        loadedPrinters.find((p) => p.isDefault) ?? loadedPrinters[0] ?? null;
      selectedPrinterId = defaultPrinter?.id ?? '';
      await refreshPrinterStatus(defaultPrinter);
    } catch (err) {
      loadError = err instanceof Error ? err.message : String(err);
    } finally {
      isLoading = false;
    }
  }

  $effect(() => {
    void input;
    void loadModalData();
  });

  function resetExecutionState() {
    lastPlan = null;
    lastReport = null;
    outcomesById = {};
    executionPhase = 'idle';
    executionError = null;
  }

  function handleRowMutation() {
    if (lastPlan || lastReport || Object.keys(outcomesById).length > 0) {
      resetExecutionState();
    }
  }

  function handlePrinterChange(nextId: string) {
    selectedPrinterId = nextId;
    overridePreflight = false;
    resetExecutionState();
    const nextPrinter = printers.find((p) => p.id === nextId) ?? null;
    void refreshPrinterStatus(nextPrinter);
  }

  function applyProfileToRow(rowIndex: number, profileId: string) {
    const row = rows[rowIndex];
    if (!row) {
      return;
    }
    if (!profileId) {
      row.printProfileId = null;
      row.savedDefaultFeedback = false;
      return;
    }
    const profile = vaultStore.printProfiles.find((p) => p.id === profileId);
    if (!profile) {
      return;
    }
    row.printProfileId = profile.id;
    row.settings = {
      ...row.settings,
      paperSize: profile.paperSize,
      paperSource: profile.paperSource,
      copies: profile.copies,
      colorMode: profile.colorMode,
      duplexMode: profile.duplexMode,
      scalingMode: profile.scalingMode,
    };
    row.savedDefaultFeedback = false;
  }

  async function handleSaveRowAsDefault(rowIndex: number) {
    const row = rows[rowIndex];
    if (!row) {
      return;
    }
    const profile = row.printProfileId
      ? vaultStore.printProfiles.find((p) => p.id === row.printProfileId)
      : undefined;
    const patch = computeOverridesPatch(row, profile);

    row.isSavingDefault = true;
    row.savedDefaultFeedback = false;
    try {
      const updated = await vaultStore.updateAssetPrintSettings({
        assetId: row.assetId,
        printProfileId: row.printProfileId,
        printOverrides: patch,
      });
      if (updated) {
        row.savedProfileId = updated.printProfileId;
        row.savedSettings = { ...updated.effectivePrintSettings };
        row.settings = { ...updated.effectivePrintSettings };
        row.savedDefaultFeedback = true;
      } else {
        executionError =
          vaultStore.errorMessage ?? 'Failed to save default print settings.';
      }
    } finally {
      row.isSavingDefault = false;
    }
  }

  async function handlePrint() {
    if (!selectedPrinter || checkedRows.length === 0) {
      return;
    }
    executionError = null;
    executionPhase = 'preparing';
    outcomesById = {};
    lastReport = null;

    const batchItems: BatchItemInput[] = checkedRows.map((row) => ({
      id: row.assetId,
      label: row.title,
      filePath: row.filePath,
      settings: {
        ...row.settings,
        copies: Math.max(1, Math.min(999, Math.trunc(Number(row.settings.copies) || 1))),
        pageRange: row.settings.pageRange?.trim() ? row.settings.pageRange.trim() : null,
      },
    }));

    try {
      const plan = await desktopShell.preparePrintBatch({
        printer: selectedPrinter,
        items: batchItems,
        overrideSafetyCaps: false,
        skipPreflight: false,
      });
      lastPlan = plan;

      if (plan.printerStatus) {
        printerStatus = plan.printerStatus;
      }

      // Surface any Office conversion failures or missing files discovered during Phase 1
      const planSkipped = plan.skippedItems ?? [];
      if (planSkipped.length > 0) {
        const planSkippedIds = new Set(planSkipped.map((s) => s.id));
        const existingSkippedIds = new Set(skippedItems.map((s) => s.assetId));
        const newlySkipped: SkippedDisplayItem[] = [];
        for (const skipped of planSkipped) {
          if (!existingSkippedIds.has(skipped.id)) {
            const sourceRow = rows.find((r) => r.assetId === skipped.id);
            newlySkipped.push({
              assetId: skipped.id,
              title: skipped.label,
              reason: skipped.reason,
              fileExists: skipped.fileExists,
              slotContexts: sourceRow?.slotContexts ?? [],
            });
          }
        }
        if (newlySkipped.length > 0) {
          skippedItems = [...skippedItems, ...newlySkipped];
        }
        rows = rows.filter((r) => !planSkippedIds.has(r.assetId));
      }

      if (plan.preflightBlocked && !overridePreflight) {
        executionPhase = 'idle';
        executionError =
          'Printer preflight blocked submission. Check printer status or enable "Print anyway".';
        return;
      }

      if (plan.items.length === 0) {
        executionPhase = 'done';
        executionError = 'No printable items remained after preparation.';
        return;
      }

      executionPhase = 'submitting';
      const report = await desktopShell.submitPrintBatch({
        plan,
        overridePreflight,
      });
      lastReport = report;
      const nextOutcomes: Record<string, BatchItemOutcome> = {};
      for (const outcome of report.outcomes) {
        nextOutcomes[outcome.id] = outcome;
      }
      outcomesById = nextOutcomes;
      executionPhase = 'done';
    } catch (err) {
      executionError = err instanceof Error ? err.message : String(err);
      executionPhase = 'idle';
    }
  }

  async function handleRetryRemaining() {
    if (!lastPlan || !lastReport) {
      return;
    }
    const remainingIds = new Set(
      Object.values(outcomesById)
        .filter((o) => o.status === 'failed' || o.status === 'unsent')
        .map((o) => o.id)
    );
    const remainingItems = lastPlan.items.filter((item) => remainingIds.has(item.id));
    if (remainingItems.length === 0) {
      return;
    }

    const retryPlan: BatchPlan = {
      ...lastPlan,
      items: remainingItems,
      skippedItems: [],
      totalEstimatedSheets: remainingItems.reduce((sum, item) => sum + item.estimatedSheets, 0),
    };

    executionError = null;
    executionPhase = 'submitting';
    try {
      const report = await desktopShell.submitPrintBatch({
        plan: retryPlan,
        overridePreflight,
      });
      lastPlan = retryPlan;
      lastReport = report;
      const merged: Record<string, BatchItemOutcome> = { ...outcomesById };
      for (const outcome of report.outcomes) {
        merged[outcome.id] = outcome;
      }
      outcomesById = merged;
      executionPhase = 'done';
    } catch (err) {
      executionError = err instanceof Error ? err.message : String(err);
      executionPhase = 'done';
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.stopPropagation();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/50 p-4 backdrop-blur-[1px]"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      onClose();
    }
  }}
>
  <div
    role="dialog"
    aria-modal="true"
    aria-labelledby="print-batch-modal-title"
    data-testid="print-batch-modal"
    class="flex max-h-[90vh] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <header class="flex items-start justify-between gap-4 border-b border-slate-200 px-5 py-4">
      <div class="min-w-0">
        <div class="flex items-center gap-2">
          <Printer class="h-4 w-4 text-slate-700" />
          <h2 id="print-batch-modal-title" class="truncate text-base font-semibold text-slate-900">
            Print Batch{batch ? ` — ${batch.title}` : ''}
          </h2>
        </div>
        {#if batch?.weekStartDate}
          <p class="mt-0.5 text-xs text-slate-500">Week of {batch.weekStartDate}</p>
        {/if}
      </div>
      <button
        type="button"
        aria-label="Close Print Batch"
        onclick={onClose}
        class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <!-- Body -->
    <div class="flex-1 space-y-4 overflow-y-auto px-5 py-4">
      {#if isLoading}
        <div class="flex items-center justify-center gap-2 py-12 text-sm text-slate-500">
          <Loader2 class="h-4 w-4 animate-spin" />
          <span>Resolving Assets and printer status…</span>
        </div>
      {:else if loadError}
        <div
          role="alert"
          class="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-xs text-rose-800"
        >
          {loadError}
        </div>
      {:else}
        <!-- Target Printer & Live IPP Preflight Banner -->
        <section
          aria-label="Target Printer and Preflight Status"
          class="space-y-3 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5"
        >
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="flex flex-wrap items-center gap-2">
              <label for="print-batch-printer-select" class="text-xs font-semibold text-slate-700">
                Printer
              </label>
              {#if printers.length > 0}
                <select
                  id="print-batch-printer-select"
                  value={selectedPrinter?.id ?? ''}
                  onchange={(e) => handlePrinterChange(e.currentTarget.value)}
                  class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-900 focus:border-slate-400 focus:outline-none"
                >
                  {#each printers as printer (printer.id)}
                    <option value={printer.id}>
                      {printer.name}{printer.isDefault ? ' (Default)' : ''}
                    </option>
                  {/each}
                </select>
                {#if selectedPrinter?.ippUri}
                  <button
                    type="button"
                    disabled={isCheckingStatus}
                    onclick={() => void refreshPrinterStatus(selectedPrinter)}
                    class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
                  >
                    <RefreshCw class="h-3.5 w-3.5 {isCheckingStatus ? 'animate-spin' : ''}" />
                    <span>Refresh</span>
                  </button>
                {/if}
              {:else}
                <span class="text-xs text-amber-800">No printers configured yet.</span>
              {/if}
            </div>

            <button
              type="button"
              onclick={() => {
                onClose();
                shellModals.openSettings('printers');
              }}
              class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
            >
              <Settings class="h-3.5 w-3.5" />
              <span>Printer Settings</span>
            </button>
          </div>

          {#if statusError}
            <div
              role="alert"
              data-testid="ipp-status-banner"
              class="flex items-center gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
            >
              <XCircle class="h-4 w-4 shrink-0 text-rose-600" />
              <span>Failed to check IPP status: {statusError}</span>
            </div>
          {:else if printerStatus}
            <div
              data-testid="ipp-status-banner"
              data-status-level={isPreflightBlocked
                ? 'blocked'
                : printerStatus.warnings.length > 0
                  ? 'warning'
                  : 'ready'}
              class="space-y-2 rounded-lg border px-3 py-2.5 text-xs {isPreflightBlocked
                ? 'border-rose-200 bg-rose-50 text-rose-900'
                : printerStatus.warnings.length > 0
                  ? 'border-amber-200 bg-amber-50 text-amber-900'
                  : 'border-emerald-200 bg-emerald-50 text-emerald-900'}"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2 font-semibold">
                  {#if isPreflightBlocked}
                    <XCircle class="h-4 w-4 shrink-0 text-rose-600" />
                    <span>
                      Printer Unavailable ({printerStatus.state}) —
                      {printerStatus.blockingErrors.join('; ')}
                    </span>
                  {:else if printerStatus.warnings.length > 0}
                    <AlertTriangle class="h-4 w-4 shrink-0 text-amber-600" />
                    <span>
                      Ready with Warnings ({printerStatus.state}) · {printerStatus.queuedJobCount}
                      queued
                    </span>
                  {:else}
                    <CheckCircle2 class="h-4 w-4 shrink-0 text-emerald-600" />
                    <span>
                      Printer Ready ({printerStatus.state}) · {printerStatus.queuedJobCount} queued
                    </span>
                  {/if}
                </div>
              </div>

              {#if printerStatus.warnings.length > 0}
                <ul class="list-disc space-y-0.5 pl-6 text-xs">
                  {#each printerStatus.warnings as warning}
                    <li>{warning}</li>
                  {/each}
                </ul>
              {/if}

              {#if printerStatus.inputTrays.length > 0}
                <div class="flex flex-wrap items-center gap-1.5 pt-0.5" data-testid="ipp-input-trays">
                  <span class="text-[11px] font-semibold uppercase tracking-wide opacity-75">Trays:</span>
                  {#each printerStatus.inputTrays as tray}
                    <span class="inline-flex items-center gap-1 rounded bg-white/75 px-2 py-0.5 text-[11px] font-medium ring-1 ring-current/15">
                      <span>{tray.name}:</span>
                      <span class="tabular-nums">
                        {#if tray.level != null && tray.level >= 0 && tray.maxCapacity != null && tray.maxCapacity > 0}
                          {tray.level}/{tray.maxCapacity}
                        {:else if tray.level === 0}
                          Empty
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

              {#if printerStatus.markers.length > 0}
                <div class="flex flex-wrap items-center gap-2 pt-0.5" data-testid="ipp-markers">
                  <span class="text-[11px] font-semibold uppercase tracking-wide opacity-75">Toner:</span>
                  {#each printerStatus.markers as marker}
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
                    <div class="inline-flex items-center gap-1.5 rounded bg-white/75 px-2 py-0.5 text-[11px] ring-1 ring-current/15">
                      <span class="font-medium">{marker.name}</span>
                      {#if pct != null}
                        <div class="h-1.5 w-12 overflow-hidden rounded-full bg-slate-200">
                          <div
                            class="h-full rounded-full {pct <= 15 ? 'bg-rose-500' : pct <= 30 ? 'bg-amber-500' : 'bg-emerald-500'}"
                            style="width: {pct}%"
                          ></div>
                        </div>
                        <span class="tabular-nums font-medium">{pct}%</span>
                      {:else}
                        <span class="opacity-70">N/A</span>
                      {/if}
                    </div>
                  {/each}
                </div>
              {/if}

              {#if isPreflightBlocked}
                <label class="mt-1 inline-flex items-center gap-2 text-xs font-medium text-rose-900">
                  <input
                    type="checkbox"
                    bind:checked={overridePreflight}
                    class="h-3.5 w-3.5 rounded border-rose-300 text-rose-700 focus:ring-rose-500"
                  />
                  <span>Print anyway (override preflight block)</span>
                </label>
              {/if}
            </div>
          {/if}
        </section>

        {#if executionError}
          <div
            role="alert"
            class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-800"
          >
            {executionError}
          </div>
        {/if}

        {#if batch?.isDayOff}
          <div class="rounded-xl border border-amber-200 bg-amber-50 px-4 py-6 text-center text-xs text-amber-900">
            This day is marked as a Day Off{batch.dayOffReason ? ` (${batch.dayOffReason})` : ''}.
            No scheduled Assets to print.
          </div>
        {:else if rows.length === 0 && skippedItems.length === 0}
          <div class="rounded-xl border border-dashed border-slate-200 px-4 py-8 text-center text-xs text-slate-500">
            No Assets found to print for this selection.
          </div>
        {/if}

        <!-- Printable Assets Table -->
        {#if rows.length > 0}
          <section aria-label="Printable Assets" class="space-y-2">
            <div class="flex items-center justify-between">
              <h3 class="text-xs font-semibold uppercase tracking-wide text-slate-600">
                Printable Assets ({checkedRows.length}/{rows.length} selected)
              </h3>
              <span class="text-xs font-medium text-slate-600" data-testid="total-estimated-sheets">
                Estimated total: {totalEstimatedSheets} {totalEstimatedSheets === 1 ? 'sheet' : 'sheets'}
              </span>
            </div>

            <div class="space-y-2.5">
              {#each rows as row, rowIndex (row.assetId)}
                {@const outcome = outcomesById[row.assetId]}
                {@const dirty = isRowDirty(row)}
                <div
                  data-testid="print-batch-row"
                  data-asset-id={row.assetId}
                  onchange={handleRowMutation}
                  oninput={handleRowMutation}
                  class="rounded-xl border border-slate-200 bg-white p-3 transition {!row.checked
                    ? 'opacity-60'
                    : ''}"
                >
                  <div class="flex flex-wrap items-start justify-between gap-2">
                    <div class="flex min-w-0 items-start gap-2.5">
                      <input
                        type="checkbox"
                        aria-label="Include {row.title}"
                        bind:checked={row.checked}
                        disabled={executionPhase === 'preparing' || executionPhase === 'submitting'}
                        class="mt-0.5 h-4 w-4 rounded border-slate-300 text-slate-900 focus:ring-slate-500"
                      />
                      <div class="min-w-0">
                        <div class="flex flex-wrap items-center gap-1.5">
                          <span class="truncate text-sm font-semibold text-slate-900">
                            {row.title}
                          </span>
                          <span
                            class="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold uppercase text-slate-600"
                          >
                            {row.kind}
                          </span>
                          <span class="text-[11px] text-slate-500">
                            ~{estimateRowSheets(row)} {estimateRowSheets(row) === 1 ? 'sheet' : 'sheets'}
                          </span>
                        </div>
                        {#if row.slotContexts.length > 0}
                          <div class="mt-1 flex flex-wrap items-center gap-1" data-testid="slot-badges">
                            {#each row.slotContexts as ctx}
                              <span
                                class="inline-flex items-center gap-1 rounded-full bg-indigo-50 px-2 py-0.5 text-[11px] font-medium text-indigo-800 ring-1 ring-indigo-200/70"
                              >
                                <span>{ctx.slotLabel ?? ctx.timeLabel}</span>
                                {#if ctx.slotLabel && ctx.timeLabel}
                                  <span class="text-indigo-500">· {ctx.timeLabel}</span>
                                {/if}
                              </span>
                            {/each}
                          </div>
                        {/if}
                      </div>
                    </div>

                    <div class="flex shrink-0 items-center gap-2">
                      {#if outcome}
                        <span
                          data-testid="row-outcome"
                          data-status={outcome.status}
                          class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold {outcome.status ===
                          'submitted'
                            ? 'bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200'
                            : outcome.status === 'failed'
                              ? 'bg-rose-50 text-rose-700 ring-1 ring-rose-200'
                              : 'bg-slate-100 text-slate-600 ring-1 ring-slate-200'}"
                        >
                          {#if outcome.status === 'submitted'}
                            <CheckCircle2 class="h-3 w-3" />
                            <span>Submitted{outcome.cupsJobId ? ` (${outcome.cupsJobId})` : ''}</span>
                          {:else if outcome.status === 'failed'}
                            <XCircle class="h-3 w-3" />
                            <span>Failed{outcome.error ? `: ${outcome.error}` : ''}</span>
                          {:else}
                            <span>Unsent</span>
                          {/if}
                        </span>
                      {/if}

                      {#if dirty}
                        <button
                          type="button"
                          disabled={row.isSavingDefault}
                          onclick={() => void handleSaveRowAsDefault(rowIndex)}
                          class="inline-flex items-center gap-1 rounded-lg border border-emerald-300 bg-emerald-50 px-2 py-1 text-[11px] font-semibold text-emerald-800 transition hover:bg-emerald-100 disabled:opacity-60"
                        >
                          <Save class="h-3 w-3" />
                          <span>{row.isSavingDefault ? 'Saving…' : 'Save as default'}</span>
                        </button>
                      {:else if row.savedDefaultFeedback}
                        <span class="inline-flex items-center gap-1 text-[11px] font-medium text-emerald-700">
                          <Check class="h-3 w-3" />
                          <span>Saved as default</span>
                        </span>
                      {/if}
                    </div>
                  </div>

                  <!-- Per-row controls -->
                  <div class="mt-2.5 grid grid-cols-2 gap-2 sm:grid-cols-4 lg:grid-cols-8">
                    <label class="block space-y-0.5">
                      <span class="text-[10px] font-medium uppercase tracking-wide text-slate-500">
                        Profile
                      </span>
                      <select
                        aria-label="Print Profile for {row.title}"
                        value={row.printProfileId ?? ''}
                        onchange={(e) => applyProfileToRow(rowIndex, e.currentTarget.value)}
                        class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
                      >
                        <option value="">Custom</option>
                        {#each vaultStore.printProfiles as profile (profile.id)}
                          <option value={profile.id}>{profile.name}</option>
                        {/each}
                      </select>
                    </label>

                    <label class="block space-y-0.5">
                      <span class="text-[10px] font-medium uppercase tracking-wide text-slate-500">
                        Paper
                      </span>
                      <select
                        aria-label="Paper Size for {row.title}"
                        bind:value={row.settings.paperSize}
                        class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
                      >
                        {#each PAPER_SIZE_OPTIONS as opt (opt.value)}
                          <option value={opt.value}>{opt.label}</option>
                        {/each}
                      </select>
                    </label>

                    <label class="block space-y-0.5">
                      <span class="text-[10px] font-medium uppercase tracking-wide text-slate-500">
                        Tray
                      </span>
                      <select
                        aria-label="Tray for {row.title}"
                        bind:value={row.settings.paperSource}
                        class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
                      >
                        {#each PAPER_SOURCE_OPTIONS as opt (opt.value)}
                          <option value={opt.value}>{opt.label}</option>
                        {/each}
                      </select>
                    </label>

                    <label class="block space-y-0.5">
                      <span class="text-[10px] font-medium uppercase tracking-wide text-slate-500">
                        Copies
                      </span>
                      <input
                        type="number"
                        aria-label="Copies for {row.title}"
                        min="1"
                        max="999"
                        bind:value={row.settings.copies}
                        class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
                      />
                    </label>

                    <label class="block space-y-0.5">
                      <span class="text-[10px] font-medium uppercase tracking-wide text-slate-500">
                        Color
                      </span>
                      <select
                        aria-label="Color Mode for {row.title}"
                        bind:value={row.settings.colorMode}
                        class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
                      >
                        {#each COLOR_MODE_OPTIONS as opt (opt.value)}
                          <option value={opt.value}>{opt.label}</option>
                        {/each}
                      </select>
                    </label>

                    <label class="block space-y-0.5">
                      <span class="text-[10px] font-medium uppercase tracking-wide text-slate-500">
                        Duplex
                      </span>
                      <select
                        aria-label="Duplex Mode for {row.title}"
                        bind:value={row.settings.duplexMode}
                        class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
                      >
                        {#each DUPLEX_MODE_OPTIONS as opt (opt.value)}
                          <option value={opt.value}>{opt.label}</option>
                        {/each}
                      </select>
                    </label>

                    <label class="block space-y-0.5">
                      <span class="text-[10px] font-medium uppercase tracking-wide text-slate-500">
                        Pages
                      </span>
                      <input
                        type="text"
                        aria-label="Page Range for {row.title}"
                        placeholder="All"
                        value={row.settings.pageRange ?? ''}
                        oninput={(e) => {
                          row.settings.pageRange = e.currentTarget.value || null;
                        }}
                        class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
                      />
                    </label>

                    <label class="block space-y-0.5">
                      <span class="text-[10px] font-medium uppercase tracking-wide text-slate-500">
                        Scaling
                      </span>
                      <select
                        aria-label="Scaling for {row.title}"
                        bind:value={row.settings.scalingMode}
                        class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
                      >
                        {#each SCALING_MODE_OPTIONS as opt (opt.value)}
                          <option value={opt.value}>{opt.label}</option>
                        {/each}
                      </select>
                    </label>
                  </div>
                </div>
              {/each}
            </div>
          </section>
        {/if}

        <!-- Skipped / Print manually section -->
        {#if skippedItems.length > 0}
          <section
            aria-label="Skipped / Print manually"
            data-testid="skipped-items-section"
            class="space-y-2 rounded-xl border border-amber-200/80 bg-amber-50/40 p-3.5"
          >
            <h3 class="text-xs font-semibold uppercase tracking-wide text-amber-900">
              Skipped / Print manually ({skippedItems.length})
            </h3>
            <ul class="space-y-2">
              {#each skippedItems as skipped (skipped.assetId)}
                <li
                  data-testid="skipped-item-row"
                  data-asset-id={skipped.assetId}
                  class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-200/70 bg-white px-3 py-2 text-xs"
                >
                  <div class="min-w-0">
                    <div class="font-semibold text-slate-900">{skipped.title}</div>
                    <div class="text-slate-600">{skipped.reason}</div>
                  </div>
                  {#if skipped.fileExists}
                    <button
                      type="button"
                      onclick={() => void desktopShell.openAssetInDefaultApp(skipped.assetId)}
                      class="inline-flex shrink-0 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50"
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
      <div class="text-xs text-slate-600">
        {#if executionPhase === 'preparing'}
          <span class="inline-flex items-center gap-1.5 font-medium text-slate-800">
            <Loader2 class="h-3.5 w-3.5 animate-spin" />
            <span>Preparing Assets &amp; converting Office documents…</span>
          </span>
        {:else if executionPhase === 'submitting'}
          <span class="inline-flex items-center gap-1.5 font-medium text-slate-800">
            <Loader2 class="h-3.5 w-3.5 animate-spin" />
            <span>Submitting print jobs to CUPS…</span>
          </span>
        {:else if lastReport}
          {#if lastReport.haltedOnError}
            <span class="font-medium text-rose-700">
              Halted on error — {remainingOutcomeCount} remaining
            </span>
          {:else}
            <span class="font-medium text-emerald-700">
              Submitted {totalSubmittedCount} {totalSubmittedCount === 1 ? 'job' : 'jobs'} to {lastReport.printerName}
            </span>
          {/if}
        {:else}
          <span>
            {checkedRows.length} {checkedRows.length === 1 ? 'Asset' : 'Assets'} · ~{totalEstimatedSheets}
            {totalEstimatedSheets === 1 ? 'sheet' : 'sheets'}
          </span>
        {/if}
      </div>

      <div class="flex items-center gap-2">
        <button
          type="button"
          onclick={onClose}
          class="rounded-lg border border-slate-200 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
        >
          Close
        </button>

        {#if canRetryRemaining}
          <button
            type="button"
            onclick={() => void handleRetryRemaining()}
            class="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-amber-700"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            <span>Retry remaining</span>
          </button>
        {:else}
          <button
            type="button"
            disabled={!canSubmit}
            onclick={() => void handlePrint()}
            class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-4 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-40"
          >
            <Printer class="h-3.5 w-3.5" />
            <span>
              {executionPhase === 'preparing'
                ? 'Preparing…'
                : executionPhase === 'submitting'
                  ? 'Printing…'
                  : `Print (${checkedRows.length})`}
            </span>
          </button>
        {/if}
      </div>
    </footer>
  </div>
</div>
