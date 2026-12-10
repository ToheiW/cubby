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
    PackageCheck,
    Printer,
    RefreshCw,
    RotateCcw,
    Save,
    Settings,
    SlidersHorizontal,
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
    PrepPrintState,
    PrintBatchSlotContext,
    PrintProfile,
    PrintSettings,
    PrintSettingsPatch,
    PrinterConfig,
    PrinterPreflightDiagnostics,
    PrinterStatus,
    ResolvePrintBatchInput,
    ResolvedPrintBatchItem,
    ResolvedVaultPrintBatch,
    ScalingMode,
  } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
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
    validateCopies,
    validatePageRange,
    type CopiesValidationResult,
    type PageRangeValidationResult,
  } from '$lib/utils/printValidation';
  import { formatWeekDateRange } from '$lib/utils/timetableDate';
  import PrinterStatusBanner from './PrinterStatusBanner.svelte';

  interface Props {
    input: ResolvePrintBatchInput;
    isBackgrounded?: boolean;
    printersRefreshToken?: number;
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
    prepPrintState: PrepPrintState;
    inAlreadyPreppedGroup: boolean;
    checked: boolean;
    printProfileId: string | null;
    settings: PrintSettings;
    copiesText: string;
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

  const FOCUS_RING =
    'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/40 focus-visible:ring-offset-1';
  const LARGE_BATCH_SHEET_THRESHOLD = 50;

  let {
    input,
    isBackgrounded = false,
    printersRefreshToken = 0,
    onClose,
  }: Props = $props();

  const vaultStore = useVaultStore();
  const desktopShell = useDesktopShell();
  const shellModals = useShellModals();

  let batch = $state<ResolvedVaultPrintBatch | null>(null);
  let rows = $state<EditableBatchRow[]>([]);
  let skippedItems = $state<SkippedDisplayItem[]>([]);
  let printers = $state<PrinterConfig[]>([]);
  let selectedPrinterId = $state<string>('');
  let printerStatus = $state<PrinterStatus | null>(null);
  let printerPreflight = $state<PrinterPreflightDiagnostics | null>(null);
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
  let prepMarkedAssetIds = $state<string[]>([]);
  let prepSyncWarning = $state<string | null>(null);
  let remainingEditedSincePlan = $state(false);

  let expandedRowIds = $state<Record<string, boolean>>({});
  let alreadyPreppedExpanded = $state(false);
  let phase1SkippedNoticeCount = $state(0);
  let pendingDiscardConfirm = $state(false);
  let pendingLargeBatchConfirm = $state(false);
  let confirmedLargeBatchSheets = $state<number | null>(null);
  let safetyCapErrorMessage = $state<string | null>(null);
  let safetyCapErrorForRetry = $state(false);

  const isBusy = $derived(executionPhase === 'preparing' || executionPhase === 'submitting');

  const selectedPrinter = $derived(
    printers.find((p) => p.id === selectedPrinterId) ?? printers[0] ?? null
  );

  const authDiagnostic = $derived(printerPreflight?.auth ?? null);

  const hasHardAuthBlock = $derived(
    Boolean(
      authDiagnostic &&
        (authDiagnostic.status === 'presetNotFound' ||
          authDiagnostic.status === 'noAuthSettings' ||
          authDiagnostic.status === 'authDisabled' ||
          authDiagnostic.status === 'incompleteCredentials')
    )
  );

  const hasMissingPresetBlock = $derived(
    Boolean(authDiagnostic && authDiagnostic.status === 'missingPreset')
  );

  const cupsQueueDiagnostic = $derived(printerPreflight?.cupsQueue ?? null);
  const hasCupsQueueBlock = $derived(
    Boolean(cupsQueueDiagnostic && (cupsQueueDiagnostic.blockingErrors?.length ?? 0) > 0)
  );

  const hasIppBlock = $derived(
    Boolean(printerStatus && printerStatus.blockingErrors.length > 0)
  );

  const isPreflightBlocked = $derived(
    hasIppBlock || hasMissingPresetBlock || hasCupsQueueBlock
  );

  const showPrinterSection = $derived(Boolean(!batch?.isDayOff && rows.length > 0));

  const checkedRows = $derived(rows.filter((r) => r.checked));

  const isHaltedBatch = $derived(Boolean(lastReport?.haltedOnError));

  const isBatchCompleted = $derived(
    Boolean(executionPhase === 'done' && lastReport && !lastReport.haltedOnError)
  );

  function isAlreadyPreppedState(state: PrepPrintState): boolean {
    return (
      state === 'alreadyPrinted' || state === 'alreadyMade' || state === 'noPrintNeeded'
    );
  }

  const needsPrintRows = $derived(rows.filter((r) => !r.inAlreadyPreppedGroup));
  const alreadyPreppedRows = $derived(rows.filter((r) => r.inAlreadyPreppedGroup));
  const hasAlreadyPreppedRows = $derived(alreadyPreppedRows.length > 0);
  const checkedAlreadyPreppedCount = $derived(
    alreadyPreppedRows.filter((r) => r.checked).length
  );
  const showAllPreppedNotice = $derived(
    rows.length > 0 &&
      checkedRows.length === 0 &&
      needsPrintRows.length === 0 &&
      !isBatchCompleted
  );

  function isRowSubmitted(assetId: string): boolean {
    return isHaltedBatch && outcomesById[assetId]?.status === 'submitted';
  }

  const selectableRows = $derived(
    isHaltedBatch ? rows.filter((r) => !isRowSubmitted(r.assetId)) : rows
  );
  const selectableNeedsPrintRows = $derived(
    selectableRows.filter((r) => !r.inAlreadyPreppedGroup)
  );

  const allRowsSelected = $derived(
    selectableRows.length > 0 && selectableRows.every((r) => r.checked)
  );
  const someRowsSelected = $derived(selectableRows.some((r) => r.checked));

  const grayscaleScopeRows = $derived(checkedRows.length > 0 ? checkedRows : rows);
  const editableGrayscaleScopeRows = $derived(
    isHaltedBatch
      ? grayscaleScopeRows.filter((r) => !isRowSubmitted(r.assetId))
      : grayscaleScopeRows
  );

  const allRowsGrayscale = $derived(
    editableGrayscaleScopeRows.length > 0 &&
      editableGrayscaleScopeRows.every((r) => r.settings.colorMode === 'grayscale')
  );
  const someRowsGrayscale = $derived(
    editableGrayscaleScopeRows.some((r) => r.settings.colorMode === 'grayscale')
  );

  function getKnownMaxPages(row: EditableBatchRow): number | null {
    if (row.kind === 'office') {
      return null;
    }
    if (row.kind === 'pdf' && row.estimatedPages <= 1) {
      return null;
    }
    return Math.max(1, row.estimatedPages);
  }

  function hasUnknownPageCount(row: EditableBatchRow): boolean {
    return row.kind === 'office';
  }

  function getRowValidation(row: EditableBatchRow): {
    page: PageRangeValidationResult;
    copies: CopiesValidationResult;
    hasError: boolean;
  } {
    const page = validatePageRange(
      row.settings.pageRange,
      getKnownMaxPages(row),
      Math.max(1, row.estimatedPages)
    );
    const copies = validateCopies(row.copiesText);
    return {
      page,
      copies,
      hasError: !page.valid || !copies.valid,
    };
  }

  function estimateRowSheets(row: EditableBatchRow): number {
    const pageCheck = validatePageRange(
      row.settings.pageRange,
      getKnownMaxPages(row),
      Math.max(1, row.estimatedPages)
    );
    const pages = pageCheck.pages;
    const sheetsPerCopy =
      row.settings.duplexMode === 'oneSided' ? pages : Math.ceil(pages / 2);
    const copiesCheck = validateCopies(row.copiesText);
    const copies = copiesCheck.valid
      ? copiesCheck.copies
      : Math.max(1, Math.trunc(Number(row.settings.copies) || 1));
    return sheetsPerCopy * copies;
  }

  const totalEstimatedSheets = $derived(
    checkedRows.reduce((sum, row) => sum + estimateRowSheets(row), 0)
  );

  const checkedGrayscaleCount = $derived(
    checkedRows.filter((r) => r.settings.colorMode === 'grayscale').length
  );
  const checkedColorCount = $derived(checkedRows.length - checkedGrayscaleCount);

  const bypassTrayCount = $derived(
    checkedRows.filter((r) => r.settings.paperSource === 'bypassTray').length
  );
  const a3PaperCount = $derived(
    checkedRows.filter((r) => r.settings.paperSize === 'a3').length
  );

  const hasCheckedValidationErrors = $derived(
    checkedRows.some((row) => getRowValidation(row).hasError)
  );

  const remainingOutcomeCount = $derived(
    Object.values(outcomesById).filter(
      (o) => o.status === 'failed' || o.status === 'unsent'
    ).length
  );

  const remainingRetryRows = $derived(
    isHaltedBatch
      ? rows.filter((r) => {
          const st = outcomesById[r.assetId]?.status;
          return r.checked && (st === 'failed' || st === 'unsent');
        })
      : []
  );

  const remainingRetrySheets = $derived(
    remainingRetryRows.reduce((sum, row) => sum + estimateRowSheets(row), 0)
  );

  const hasRemainingValidationErrors = $derived(
    remainingRetryRows.some((row) => getRowValidation(row).hasError)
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
      !isBusy &&
      !isBatchCompleted &&
      selectedPrinter !== null &&
      checkedRows.length > 0 &&
      !hasCheckedValidationErrors &&
      !hasHardAuthBlock &&
      (!isPreflightBlocked || overridePreflight)
  );

  const canExecuteRetry = $derived(
    !isLoading &&
      !isBusy &&
      selectedPrinter !== null &&
      remainingRetryRows.length > 0 &&
      !hasRemainingValidationErrors &&
      !hasHardAuthBlock &&
      (!isPreflightBlocked || overridePreflight)
  );

  const activeSafetyCapExceedance = $derived.by(() => {
    if (!selectedPrinter) {
      return null;
    }
    const targetRows = canRetryRemaining ? remainingRetryRows : checkedRows;
    const targetSheets = canRetryRemaining ? remainingRetrySheets : totalEstimatedSheets;
    const maxCopies = selectedPrinter.maxCopiesPerItem;
    const maxSheets = selectedPrinter.maxTotalSheetsPerBatch;
    if (typeof maxSheets === 'number' && maxSheets > 0 && targetSheets > maxSheets) {
      return `Exceeds ${selectedPrinter.name}'s ${maxSheets}-sheet batch safety limit (~${targetSheets} sheets).`;
    }
    if (typeof maxCopies === 'number' && maxCopies > 0) {
      const maxCopiesRow = targetRows.find((r) => {
        const c = validateCopies(r.copiesText);
        return c.valid && c.copies > maxCopies;
      });
      if (maxCopiesRow) {
        return `"${maxCopiesRow.title}" exceeds ${selectedPrinter.name}'s ${maxCopies}-copy safety limit.`;
      }
    }
    return null;
  });

  function settingsEqual(a: PrintSettings, b: PrintSettings): boolean {
    return (
      a.paperSize === b.paperSize &&
      a.paperSource === b.paperSource &&
      a.copies === b.copies &&
      a.colorMode === b.colorMode &&
      a.duplexMode === b.duplexMode &&
      (a.pageRange ?? '').trim() === (b.pageRange ?? '').trim() &&
      a.scalingMode === b.scalingMode &&
      a.collate === b.collate
    );
  }

  function isRowDirty(row: EditableBatchRow): boolean {
    return (
      row.printProfileId !== row.savedProfileId ||
      row.copiesText.trim() !== String(row.savedSettings.copies) ||
      !settingsEqual(row.settings, row.savedSettings)
    );
  }

  function isProfileEdited(row: EditableBatchRow): boolean {
    if (!row.printProfileId) {
      return false;
    }
    const profile = vaultStore.printProfiles.find((p) => p.id === row.printProfileId);
    if (!profile) {
      return false;
    }
    return (
      row.settings.paperSize !== profile.paperSize ||
      row.settings.paperSource !== profile.paperSource ||
      row.settings.copies !== profile.copies ||
      row.copiesText.trim() !== String(profile.copies) ||
      row.settings.colorMode !== profile.colorMode ||
      row.settings.duplexMode !== profile.duplexMode ||
      row.settings.scalingMode !== profile.scalingMode ||
      (row.settings.pageRange ?? '').trim().length > 0
    );
  }

  function isRowOptionsExpanded(row: EditableBatchRow): boolean {
    return (
      Boolean(expandedRowIds[row.assetId]) ||
      !validatePageRange(
        row.settings.pageRange,
        getKnownMaxPages(row),
        Math.max(1, row.estimatedPages)
      ).valid
    );
  }

  function toggleRowOptions(assetId: string) {
    expandedRowIds = {
      ...expandedRowIds,
      [assetId]: !expandedRowIds[assetId],
    };
  }

  function defaultScalingForKind(kind: EditableBatchRow['kind']): ScalingMode {
    return kind === 'image' ? 'fitToPage' : 'actualSize';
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
          colorMode: 'color',
          duplexMode: 'oneSided',
          pageRange: null,
          scalingMode: defaultScalingForKind(row.kind),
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

  function setAllRowsSelected(selected: boolean) {
    if (isBusy) {
      return;
    }
    for (const row of selectableRows) {
      row.checked = selected;
    }
    handleRowMutation();
  }

  function selectNeededRows() {
    if (isBusy) {
      return;
    }
    for (const row of selectableRows) {
      row.checked = !row.inAlreadyPreppedGroup;
    }
    handleRowMutation();
  }

  function selectAllIncludingPrepped() {
    if (isBusy) {
      return;
    }
    for (const row of selectableRows) {
      row.checked = true;
    }
    if (alreadyPreppedRows.length > 0) {
      alreadyPreppedExpanded = true;
    }
    handleRowMutation();
  }

  function deselectAllRows() {
    if (isBusy) {
      return;
    }
    for (const row of selectableRows) {
      row.checked = false;
    }
    handleRowMutation();
  }

  function setAllRowsGrayscale(grayscale: boolean) {
    if (isBusy) {
      return;
    }
    const nextMode = grayscale ? 'grayscale' : 'color';
    for (const row of editableGrayscaleScopeRows) {
      row.settings.colorMode = nextMode;
      row.savedDefaultFeedback = false;
    }
    handleRowMutation();
  }

  let statusRefreshSeq = 0;
  let loadSeq = 0;
  let printersRefreshSeq = 0;
  let pendingPrintersRefresh = false;

  async function refreshPrinterStatus(printer: PrinterConfig | null) {
    const seq = ++statusRefreshSeq;
    if (!printer) {
      printerStatus = null;
      printerPreflight = null;
      statusError = null;
      isCheckingStatus = false;
      return;
    }

    const preflightPromise = desktopShell
      .inspectPrinterPreflight(printer)
      .then((diag) => {
        if (seq === statusRefreshSeq) {
          printerPreflight = diag;
        }
      })
      .catch(() => {
        if (seq === statusRefreshSeq) {
          printerPreflight = null;
        }
      });

    if (!printer.ippUri) {
      printerStatus = null;
      statusError = null;
      isCheckingStatus = false;
      await preflightPromise;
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
      await preflightPromise;
      if (seq === statusRefreshSeq) {
        isCheckingStatus = false;
      }
    }
  }

  function reconcileRowsPrintProfiles() {
    const validProfileIds = new Set(vaultStore.printProfiles.map((p) => p.id));
    for (const row of rows) {
      if (row.printProfileId && !validProfileIds.has(row.printProfileId)) {
        row.printProfileId = null;
      }
      if (row.savedProfileId && !validProfileIds.has(row.savedProfileId)) {
        row.savedProfileId = null;
      }
    }
  }

  async function refreshPrintersList() {
    if (isLoading) {
      pendingPrintersRefresh = true;
      return;
    }
    const seq = ++printersRefreshSeq;
    const activeLoadSeq = loadSeq;
    try {
      const loadedPrinters = await desktopShell.listPrinters();
      if (seq !== printersRefreshSeq || activeLoadSeq !== loadSeq || isLoading) {
        return;
      }
      printers = loadedPrinters;
      const existing = loadedPrinters.find((p) => p.id === selectedPrinterId);
      const nextPrinter =
        existing ??
        loadedPrinters.find((p) => p.isDefault) ??
        loadedPrinters[0] ??
        null;
      const printerChanged = (nextPrinter?.id ?? '') !== selectedPrinterId;
      selectedPrinterId = nextPrinter?.id ?? '';
      if (printerChanged) {
        overridePreflight = false;
        resetExecutionState();
      }
      if (nextPrinter && !batch?.isDayOff && rows.length > 0) {
        void refreshPrinterStatus(nextPrinter);
      } else if (!nextPrinter) {
        printerStatus = null;
        printerPreflight = null;
        statusError = null;
      }
    } catch {
      // Keep current printer list if refresh fails
    }
  }

  async function loadModalData() {
    const seq = ++loadSeq;
    printersRefreshSeq += 1;
    pendingPrintersRefresh = false;
    isLoading = true;
    loadError = null;
    executionPhase = 'idle';
    executionError = null;
    lastPlan = null;
    lastReport = null;
    outcomesById = {};
    prepMarkedAssetIds = [];
    prepSyncWarning = null;
    remainingEditedSincePlan = false;
    overridePreflight = false;
    phase1SkippedNoticeCount = 0;
    pendingDiscardConfirm = false;
    pendingLargeBatchConfirm = false;
    confirmedLargeBatchSheets = null;
    safetyCapErrorMessage = null;
    safetyCapErrorForRetry = false;
    printerStatus = null;
    printerPreflight = null;
    statusError = null;

    let defaultPrinter: PrinterConfig | null = null;
    let shouldCheckStatus = false;

    try {
      const [resolved, loadedPrinters] = await Promise.all([
        vaultStore.resolvePrintBatch(input),
        desktopShell.listPrinters(),
      ]);
      if (seq !== loadSeq) {
        return;
      }
      batch = resolved;
      rows = resolved.printableItems.map((item) => ({
        assetId: item.assetId,
        title: item.title,
        filename: item.filename ?? null,
        kind: item.kind,
        filePath: item.absolutePath,
        estimatedPages: item.estimatedPages,
        slotContexts: item.slotContexts ?? [],
        prepPrintState: item.prepPrintState,
        inAlreadyPreppedGroup: isAlreadyPreppedState(item.prepPrintState),
        checked: item.defaultChecked,
        printProfileId: item.printProfileId ?? null,
        settings: { ...item.effectivePrintSettings },
        copiesText: String(item.effectivePrintSettings.copies),
        savedProfileId: item.printProfileId ?? null,
        savedSettings: { ...item.effectivePrintSettings },
        isSavingDefault: false,
        savedDefaultFeedback: false,
      }));
      const loadedNeedsPrintCount = rows.filter((r) => !r.inAlreadyPreppedGroup).length;
      alreadyPreppedExpanded = loadedNeedsPrintCount === 0;
      expandedRowIds =
        resolved.printableItems.length === 1
          ? { [resolved.printableItems[0].assetId]: true }
          : {};
      skippedItems = resolved.skippedItems.map((item) => ({
        assetId: item.assetId,
        title: item.title,
        reason: item.reason,
        fileExists: item.fileExists,
        slotContexts: item.slotContexts ?? [],
      }));
      printers = loadedPrinters;
      defaultPrinter =
        loadedPrinters.find((p) => p.isDefault) ?? loadedPrinters[0] ?? null;
      selectedPrinterId = defaultPrinter?.id ?? '';
      shouldCheckStatus = Boolean(
        defaultPrinter && !resolved.isDayOff && resolved.printableItems.length > 0
      );
    } catch (err) {
      if (seq !== loadSeq) {
        return;
      }
      loadError = err instanceof Error ? err.message : String(err);
    } finally {
      if (seq === loadSeq) {
        isLoading = false;
      }
    }

    if (seq !== loadSeq) {
      return;
    }

    if (pendingPrintersRefresh) {
      pendingPrintersRefresh = false;
      reconcileRowsPrintProfiles();
      void refreshPrintersList();
      return;
    }

    // F7: Kick off IPP status check non-blockingly so modal opens immediately
    if (shouldCheckStatus && defaultPrinter) {
      void refreshPrinterStatus(defaultPrinter);
    }
  }

  $effect(() => {
    void input;
    void loadModalData();
  });

  let lastPrintersRefreshToken = untrack(() => printersRefreshToken);
  $effect(() => {
    const token = printersRefreshToken;
    if (token > lastPrintersRefreshToken) {
      lastPrintersRefreshToken = token;
      reconcileRowsPrintProfiles();
      void refreshPrintersList();
    }
  });

  function resetExecutionState() {
    lastPlan = null;
    lastReport = null;
    outcomesById = {};
    prepMarkedAssetIds = [];
    prepSyncWarning = null;
    remainingEditedSincePlan = false;
    executionPhase = 'idle';
    executionError = null;
    phase1SkippedNoticeCount = 0;
    pendingDiscardConfirm = false;
    pendingLargeBatchConfirm = false;
    confirmedLargeBatchSheets = null;
    safetyCapErrorMessage = null;
    safetyCapErrorForRetry = false;
  }

  function handleRowMutation(row?: EditableBatchRow) {
    if (row) {
      row.savedDefaultFeedback = false;
    }
    pendingLargeBatchConfirm = false;
    confirmedLargeBatchSheets = null;
    safetyCapErrorMessage = null;
    safetyCapErrorForRetry = false;

    // F3: Preserve halted-batch retry state when editing failed/unsent rows
    if (lastReport?.haltedOnError) {
      remainingEditedSincePlan = true;
      return;
    }

    if (lastPlan || lastReport || Object.keys(outcomesById).length > 0) {
      resetExecutionState();
    }
  }

  function handlePrinterChange(nextId: string) {
    if (isBusy) {
      return;
    }
    selectedPrinterId = nextId;
    overridePreflight = false;
    resetExecutionState();
    const nextPrinter = printers.find((p) => p.id === nextId) ?? null;
    void refreshPrinterStatus(nextPrinter);
  }

  function handleCopiesInput(row: EditableBatchRow, nextText: string) {
    row.copiesText = nextText;
    const parsed = validateCopies(nextText);
    if (parsed.valid) {
      row.settings.copies = parsed.copies;
    }
    handleRowMutation(row);
  }

  function applyProfileToRow(row: EditableBatchRow, profileId: string) {
    if (isBusy || isRowSubmitted(row.assetId)) {
      return;
    }
    if (!profileId) {
      row.printProfileId = null;
      handleRowMutation(row);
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
    row.copiesText = String(profile.copies);
    handleRowMutation(row);
  }

  function handleResetRow(row: EditableBatchRow) {
    if (isBusy || isRowSubmitted(row.assetId)) {
      return;
    }
    row.printProfileId = row.savedProfileId;
    row.settings = { ...row.savedSettings };
    row.copiesText = String(row.savedSettings.copies);
    handleRowMutation(row);
  }

  async function handleSaveRowAsDefault(row: EditableBatchRow) {
    if (isBusy || isRowSubmitted(row.assetId) || getRowValidation(row).hasError) {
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
        row.copiesText = String(updated.effectivePrintSettings.copies);
        row.savedDefaultFeedback = true;
      } else {
        executionError =
          vaultStore.errorMessage ?? 'Failed to save default print settings.';
      }
    } finally {
      row.isSavingDefault = false;
    }
  }

  function buildBatchItemInputs(targetRows: EditableBatchRow[]): BatchItemInput[] {
    return targetRows.map((row) => {
      const parsedCopies = validateCopies(row.copiesText);
      const copies = parsedCopies.valid
        ? parsedCopies.copies
        : Math.max(1, Math.min(999, Math.trunc(Number(row.settings.copies) || 1)));
      return {
        id: row.assetId,
        label: row.title,
        filePath: row.filePath,
        settings: {
          ...row.settings,
          copies,
          pageRange: row.settings.pageRange?.trim() ? row.settings.pageRange.trim() : null,
        },
      };
    });
  }

  function applyPhase1SkippedItems(plan: BatchPlan) {
    const planSkipped = plan.skippedItems ?? [];
    if (planSkipped.length === 0) {
      return;
    }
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
      phase1SkippedNoticeCount += newlySkipped.length;
    }
    rows = rows.filter((r) => !planSkippedIds.has(r.assetId));
    if (Object.keys(outcomesById).length > 0) {
      const nextOutcomes: Record<string, BatchItemOutcome> = {};
      for (const [id, outcome] of Object.entries(outcomesById)) {
        if (!planSkippedIds.has(id)) {
          nextOutcomes[id] = outcome;
        }
      }
      outcomesById = nextOutcomes;
    }
  }

  function isSafetyCapError(message: string): boolean {
    return /safety cap|safety limit|max(?:imum)?\s+(?:copies|sheets)|exceeds.*(?:limit|cap|maximum)/i.test(
      message
    );
  }

  function triggerPrintFlow() {
    if (!canSubmit || !selectedPrinter) {
      return;
    }
    // F5: Two-step inline confirmation for large batches (>= 50 sheets)
    if (
      totalEstimatedSheets >= LARGE_BATCH_SHEET_THRESHOLD &&
      confirmedLargeBatchSheets !== totalEstimatedSheets
    ) {
      pendingLargeBatchConfirm = true;
      return;
    }
    pendingLargeBatchConfirm = false;
    void handlePrint(false);
  }

  const WEEKDAY_SHORT_LABELS: Record<number, string> = {
    1: 'Mon',
    2: 'Tue',
    3: 'Wed',
    4: 'Thu',
    5: 'Fri',
    6: 'Sat',
    7: 'Sun',
  };

  function getPrepPrintStateBadge(
    state: PrepPrintState
  ): { label: string; classes: string; icon: 'printed' | 'alreadyMade' | null; title: string } | null {
    switch (state) {
      case 'alreadyPrinted':
        return {
          label: 'Already printed',
          classes: 'bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200/80',
          icon: 'printed',
          title: 'Printed for this Timetable Week',
        };
      case 'alreadyMade':
        return {
          label: 'Already Made',
          classes: 'bg-sky-50 text-sky-800 ring-1 ring-sky-200/80',
          icon: 'alreadyMade',
          title: 'Physical copy kept ready in the classroom (Vault-wide)',
        };
      case 'noPrintNeeded':
        return {
          label: 'No print needed',
          classes: 'bg-slate-100 text-slate-600 ring-1 ring-slate-200/80',
          icon: null,
          title: 'Marked as no print needed',
        };
      case 'needsPrint':
      default:
        return null;
    }
  }

  async function markSubmittedAssetsPrinted(report: BatchSubmitReport) {
    const targetWeekStart = batch?.weekStartDate;
    if (!targetWeekStart) {
      return;
    }
    const submittedIds = Array.from(
      new Set(
        report.outcomes
          .filter((outcome) => outcome.status === 'submitted')
          .map((outcome) => outcome.id)
      )
    );
    const eligibleIds = submittedIds.filter((id) => {
      const row = rows.find((r) => r.assetId === id);
      return row?.prepPrintState === 'needsPrint';
    });
    if (eligibleIds.length === 0) {
      return;
    }
    const updatedChecklist = await vaultStore.timetable.markWeekAssetsPrinted(
      eligibleIds,
      targetWeekStart
    );
    if (updatedChecklist) {
      prepSyncWarning = null;
      prepMarkedAssetIds = Array.from(new Set([...prepMarkedAssetIds, ...eligibleIds]));
      const markedSet = new Set(eligibleIds);
      rows = rows.map((row) =>
        markedSet.has(row.assetId) && row.prepPrintState === 'needsPrint'
          ? { ...row, prepPrintState: 'alreadyPrinted' }
          : row
      );
    } else {
      prepSyncWarning =
        'Print jobs were sent, but the Prep Checklist could not be updated automatically. You can check Print off manually.';
    }
  }

  async function handlePrint(overrideSafetyCaps = false) {
    if (!selectedPrinter || checkedRows.length === 0 || hasCheckedValidationErrors) {
      return;
    }
    pendingLargeBatchConfirm = false;
    pendingDiscardConfirm = false;
    safetyCapErrorMessage = null;
    safetyCapErrorForRetry = false;
    executionError = null;
    executionPhase = 'preparing';
    outcomesById = {};
    lastReport = null;
    remainingEditedSincePlan = false;
    phase1SkippedNoticeCount = 0;

    const batchItems = buildBatchItemInputs(checkedRows);

    try {
      const plan = await desktopShell.preparePrintBatch({
        printer: selectedPrinter,
        items: batchItems,
        overrideSafetyCaps,
        skipPreflight: false,
      });
      lastPlan = plan;

      if (plan.printerStatus) {
        printerStatus = plan.printerStatus;
      }
      if (plan.authInspection) {
        printerPreflight = {
          auth: plan.authInspection,
          cupsQueue: plan.cupsQueueState ?? null,
        };
      }

      applyPhase1SkippedItems(plan);

      if (plan.preflightBlocked && !overridePreflight) {
        executionPhase = 'idle';
        executionError =
          'Printer preflight blocked printing. Review the alerts above or enable the override checkbox to print anyway.';
        return;
      }

      if (plan.items.length === 0) {
        executionPhase = 'done';
        executionError = 'No printable Assets remained after preparation.';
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
      await markSubmittedAssetsPrinted(report);
      executionPhase = 'done';
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      if (!overrideSafetyCaps && isSafetyCapError(message)) {
        safetyCapErrorMessage = message;
        safetyCapErrorForRetry = false;
      } else {
        executionError = message;
      }
      executionPhase = 'idle';
    }
  }

  async function handleRetryRemaining(overrideSafetyCaps = false) {
    if (!selectedPrinter || !lastPlan || !lastReport || remainingRetryRows.length === 0) {
      return;
    }
    if (hasRemainingValidationErrors) {
      return;
    }
    pendingDiscardConfirm = false;
    safetyCapErrorMessage = null;
    safetyCapErrorForRetry = false;
    executionError = null;

    const remainingIds = new Set(remainingRetryRows.map((r) => r.assetId));

    try {
      let retryPlan: BatchPlan;

      if (remainingEditedSincePlan || overrideSafetyCaps) {
        // F3: Rebuild BatchItemInput[] from current edited settings of remaining rows
        executionPhase = 'preparing';
        const batchItems = buildBatchItemInputs(remainingRetryRows);
        const prepared = await desktopShell.preparePrintBatch({
          printer: selectedPrinter,
          items: batchItems,
          overrideSafetyCaps,
          skipPreflight: false,
        });

        if (prepared.printerStatus) {
          printerStatus = prepared.printerStatus;
        }
        if (prepared.authInspection) {
          printerPreflight = {
            auth: prepared.authInspection,
            cupsQueue: prepared.cupsQueueState ?? null,
          };
        }

        applyPhase1SkippedItems(prepared);

        if (prepared.preflightBlocked && !overridePreflight) {
          executionPhase = 'done';
          executionError =
            'Printer preflight blocked printing. Review the alerts above or enable the override checkbox to print anyway.';
          return;
        }

        if (prepared.items.length === 0) {
          executionPhase = 'done';
          executionError = 'No remaining printable Assets could be prepared.';
          return;
        }

        retryPlan = prepared;
      } else {
        const remainingItems = lastPlan.items.filter((item) => remainingIds.has(item.id));
        if (remainingItems.length === 0) {
          return;
        }
        retryPlan = {
          ...lastPlan,
          items: remainingItems,
          skippedItems: [],
          totalEstimatedSheets: remainingItems.reduce(
            (sum, item) => sum + item.estimatedSheets,
            0
          ),
        };
      }

      executionPhase = 'submitting';
      const report = await desktopShell.submitPrintBatch({
        plan: retryPlan,
        overridePreflight,
      });
      lastPlan = retryPlan;
      lastReport = report;
      remainingEditedSincePlan = false;
      const merged: Record<string, BatchItemOutcome> = { ...outcomesById };
      for (const outcome of report.outcomes) {
        merged[outcome.id] = outcome;
      }
      outcomesById = merged;
      await markSubmittedAssetsPrinted(report);
      executionPhase = 'done';
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      if (!overrideSafetyCaps && isSafetyCapError(message)) {
        safetyCapErrorMessage = message;
        safetyCapErrorForRetry = true;
      } else {
        executionError = message;
      }
      executionPhase = 'done';
    }
  }

  function scrollToSkippedSection() {
    const el = document.getElementById('skipped-items-section');
    el?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  }

  function requestClose() {
    if (isBusy) {
      return;
    }
    if (canRetryRemaining) {
      pendingDiscardConfirm = true;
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
      if (isBusy) {
        return;
      }
      if (pendingDiscardConfirm) {
        pendingDiscardConfirm = false;
        return;
      }
      if (pendingLargeBatchConfirm) {
        pendingLargeBatchConfirm = false;
        return;
      }
      requestClose();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      if (isBusy || isBatchCompleted) {
        return;
      }
      if (canRetryRemaining && canExecuteRetry) {
        event.preventDefault();
        void handleRetryRemaining(false);
      } else if (!canRetryRemaining && canSubmit) {
        event.preventDefault();
        triggerPrintFlow();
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
          {#if input.kind === 'timetableWeek' && WEEKDAY_SHORT_LABELS[ctx.weekday]}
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
            title={batch ? `Print Batch — ${batch.title}` : 'Print Batch'}
            class="truncate text-base font-semibold text-slate-900"
          >
            Print Batch{batch ? ` — ${batch.title}` : ''}
          </h2>
        </div>
        {#if batch?.weekStartDate}
          <p data-testid="print-batch-week-range" class="mt-0.5 text-xs text-slate-600">
            Week of {formatWeekDateRange(batch.weekStartDate)}
          </p>
        {/if}
      </div>
      <button
        type="button"
        aria-label="Close Print Batch"
        disabled={isBusy}
        onclick={requestClose}
        class="lv-press shrink-0 rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40 {FOCUS_RING}"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <!-- Body -->
    <div class="flex-1 space-y-4 overflow-y-auto px-5 py-4">
      {#if isLoading}
        <div
          role="status"
          aria-live="polite"
          aria-atomic="true"
          class="flex items-center justify-center gap-2 py-12 text-sm text-slate-600"
        >
          <Loader2 class="h-4 w-4 animate-spin" />
          <span>Loading Assets and printers…</span>
        </div>
      {:else if loadError}
        <div
          role="alert"
          class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-xs text-rose-800"
        >
          <span class="min-w-0 flex-1 break-words">{loadError}</span>
          <button
            type="button"
            onclick={() => void loadModalData()}
            class="lv-press inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-rose-300 bg-white px-2.5 py-1 text-xs font-semibold text-rose-800 hover:bg-rose-100 {FOCUS_RING}"
          >
            <RefreshCw class="h-3.5 w-3.5" />
            <span>Retry</span>
          </button>
        </div>
      {:else}
        <!-- F9: Persistent Phase-1 Asset skip alert banner -->
        {#if phase1SkippedNoticeCount > 0}
          <div
            role="alert"
            data-testid="phase1-skipped-alert"
            class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-900"
          >
            <div class="flex min-w-0 items-center gap-2 font-medium">
              <AlertTriangle class="h-4 w-4 shrink-0 text-amber-700" />
              <span>
                {phase1SkippedNoticeCount}
                {phase1SkippedNoticeCount === 1 ? 'Asset' : 'Assets'} couldn't be prepared and moved to Skipped / Print manually.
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
                onclick={() => (phase1SkippedNoticeCount = 0)}
                class="rounded-md p-1 text-amber-800 hover:bg-amber-100 {FOCUS_RING}"
              >
                <X class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        {/if}

        <!-- Target Printer & Live Status Banner (F16: hidden on Day Off or empty) -->
        {#if showPrinterSection}
          <section
            aria-label="Target Printer and Status"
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
                    disabled={isBusy}
                    onchange={(e) => handlePrinterChange(e.currentTarget.value)}
                    class="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-900 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {FOCUS_RING}"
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
                      disabled={isCheckingStatus || isBusy}
                      onclick={() => void refreshPrinterStatus(selectedPrinter)}
                      class="lv-press inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
                    >
                      <RefreshCw class="h-3.5 w-3.5 {isCheckingStatus ? 'animate-spin' : ''}" />
                      <span>{isCheckingStatus ? 'Checking…' : 'Refresh'}</span>
                    </button>
                  {/if}
                  {#if isCheckingStatus && !printerStatus && !statusError}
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
                disabled={isBusy}
                onclick={() => shellModals.openSettings('printers')}
                class="lv-press inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
              >
                <Settings class="h-3.5 w-3.5" />
                <span>Printer Settings</span>
              </button>
            </div>

            {#if hasHardAuthBlock || hasMissingPresetBlock || hasCupsQueueBlock}
              {@const isDangerAlert = hasHardAuthBlock || hasCupsQueueBlock}
              <div
                role="alert"
                data-testid="auth-preflight-alert"
                data-auth-status={authDiagnostic?.status ?? 'none'}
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
                      {#if hasHardAuthBlock || hasMissingPresetBlock}
                        <p class="font-semibold">
                          {#if hasHardAuthBlock}
                            Printer authentication preset will cause jobs to fail
                          {:else}
                            No school copier authentication preset selected
                          {/if}
                        </p>
                        <p class="leading-relaxed">{authDiagnostic?.summary}</p>
                        {#if (authDiagnostic?.fixHints?.length ?? 0) > 0}
                          <ul class="list-disc space-y-0.5 pl-5 text-[11px] opacity-90">
                            {#each authDiagnostic?.fixHints ?? [] as hint}
                              <li>{hint}</li>
                            {/each}
                          </ul>
                        {/if}
                      {/if}

                      {#if hasCupsQueueBlock && cupsQueueDiagnostic}
                        <p class="font-semibold">Local macOS print queue needs attention</p>
                        <ul class="list-disc space-y-0.5 pl-5">
                          {#each cupsQueueDiagnostic.blockingErrors ?? [] as err}
                            <li>{err}</li>
                          {/each}
                        </ul>
                        {#if (cupsQueueDiagnostic.fixHints?.length ?? 0) > 0}
                          <ul class="list-disc space-y-0.5 pl-5 text-[11px] opacity-90">
                            {#each cupsQueueDiagnostic.fixHints ?? [] as hint}
                              <li>{hint}</li>
                            {/each}
                          </ul>
                        {/if}
                      {/if}
                    </div>
                  </div>

                  <button
                    type="button"
                    disabled={isBusy}
                    onclick={() => shellModals.openSettings('printers')}
                    class="lv-press inline-flex shrink-0 items-center gap-1.5 rounded-md border bg-white px-2.5 py-1 text-[11px] font-semibold transition disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING} {isDangerAlert
                      ? 'border-rose-300 text-rose-900 hover:bg-rose-100'
                      : 'border-amber-300 text-amber-950 hover:bg-amber-100'}"
                  >
                    <Settings class="h-3 w-3" />
                    <span>Open Printer Settings</span>
                  </button>
                </div>

                {#if !hasHardAuthBlock && !hasIppBlock && (hasMissingPresetBlock || hasCupsQueueBlock)}
                  <label
                    class="inline-flex cursor-pointer items-center gap-2 text-xs font-medium {isDangerAlert
                      ? 'text-rose-900'
                      : 'text-amber-950'}"
                  >
                    <input
                      type="checkbox"
                      disabled={isBusy}
                      bind:checked={overridePreflight}
                      class="h-3.5 w-3.5 rounded border-amber-400 text-amber-800 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
                    />
                    <span>
                      {hasCupsQueueBlock
                        ? 'Print anyway (ignore local queue alert)'
                        : 'Print anyway without an auth preset'}
                    </span>
                  </label>
                {/if}
              </div>
            {/if}

            {#if statusError || printerStatus}
              <PrinterStatusBanner
                status={printerStatus}
                error={statusError}
                errorTitle={`Couldn't check ${selectedPrinter?.name ?? 'printer'}`}
                onRetry={() => void refreshPrinterStatus(selectedPrinter)}
                retryDisabled={isCheckingStatus || isBusy}
                showPreflightOverride={true}
                bind:overridePreflight
                overrideDisabled={isBusy}
                showSectionLabels={true}
                testId="ipp-status-banner"
                errorTestId="ipp-status-banner"
                traysTestId="ipp-input-trays"
                markersTestId="ipp-markers"
              />
            {/if}
          </section>
        {/if}

        <!-- F17: Safety-cap warning / override confirmation -->
        {#if !isBatchCompleted && (safetyCapErrorMessage || activeSafetyCapExceedance)}
          {@const capSheets = canRetryRemaining ? remainingRetrySheets : totalEstimatedSheets}
          <div
            role="alert"
            data-testid="safety-cap-banner"
            class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-300 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-900"
          >
            <div class="flex min-w-0 items-start gap-2">
              <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-700" />
              <span class="min-w-0 break-words font-medium">
                {safetyCapErrorMessage ?? activeSafetyCapExceedance}
              </span>
            </div>
            <button
              type="button"
              disabled={isBusy || (canRetryRemaining ? !canExecuteRetry : !canSubmit)}
              onclick={() => {
                if (safetyCapErrorForRetry || canRetryRemaining) {
                  void handleRetryRemaining(true);
                } else {
                  void handlePrint(true);
                }
              }}
              class="lv-press shrink-0 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-amber-700 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
            >
              {#if safetyCapErrorMessage}
                Print anyway (exceeds limit)
              {:else}
                Print all {capSheets} {capSheets === 1 ? 'sheet' : 'sheets'} anyway
              {/if}
            </button>
          </div>
        {/if}

        {#if prepSyncWarning}
          <div
            role="status"
            data-testid="print-prep-sync-warning"
            class="flex items-start gap-2 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-900"
          >
            <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-700" aria-hidden="true" />
            <span>{prepSyncWarning}</span>
          </div>
        {/if}

        {#if executionError}
          <div
            role="alert"
            class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-800 break-words"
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
          <div class="rounded-xl border border-dashed border-slate-200 px-4 py-8 text-center text-xs text-slate-600">
            No Assets found to print for this selection.
          </div>
        {/if}

        <!-- Printable Assets List -->
        {#if rows.length > 0}
          {#snippet batchRow(row: EditableBatchRow)}
            {@const outcome = outcomesById[row.assetId]}
            {@const rowSubmitted = isRowSubmitted(row.assetId)}
            {@const rowControlsDisabled = isBusy || rowSubmitted}
            {@const dirty = isRowDirty(row)}
            {@const profileEdited = isProfileEdited(row)}
            {@const validation = getRowValidation(row)}
            {@const rowExpanded = isRowOptionsExpanded(row)}
            {@const rowSheets = estimateRowSheets(row)}
            {@const trimmedRange = (row.settings.pageRange ?? '').trim()}
            {@const nonDefaultScaling = row.settings.scalingMode !== defaultScalingForKind(row.kind)}
            {@const hasSecondaryException =
              row.settings.paperSize !== 'a4' ||
              row.settings.paperSource !== 'auto' ||
              row.settings.duplexMode !== 'oneSided' ||
              trimmedRange.length > 0 ||
              nonDefaultScaling}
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
                    bind:checked={row.checked}
                    disabled={rowControlsDisabled}
                    onchange={() => {
                      if (row.checked && row.inAlreadyPreppedGroup) {
                        alreadyPreppedExpanded = true;
                      }
                      handleRowMutation(row);
                    }}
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
                          {#if getPrepPrintStateBadge(row.prepPrintState)}
                            {@const prepBadge = getPrepPrintStateBadge(row.prepPrintState)!}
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
                        {@render slotBadges(row.slotContexts, 'slot-badges')}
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
                          onclick={() => handleResetRow(row)}
                          class="lv-press inline-flex h-7 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 text-[11px] font-medium text-slate-600 hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
                        >
                          <RotateCcw class="h-3 w-3" />
                          <span>Reset</span>
                        </button>
                        <button
                          type="button"
                          title="Save these settings as this Asset's default in your Vault"
                          disabled={row.isSavingDefault || rowControlsDisabled || validation.hasError}
                          onclick={() => void handleSaveRowAsDefault(row)}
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
                          onchange={(e) => applyProfileToRow(row, e.currentTarget.value)}
                          class="h-7 w-full rounded-md border border-slate-200 bg-white px-2 text-xs text-slate-800 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-500 {FOCUS_RING}"
                        >
                          <option value="">Custom</option>
                          {#each vaultStore.printProfiles as profile (profile.id)}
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
                          oninput={(e) => handleCopiesInput(row, e.currentTarget.value)}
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
                            onchange={(e) => {
                              row.settings.colorMode = e.currentTarget.checked
                                ? 'grayscale'
                                : 'color';
                              handleRowMutation(row);
                            }}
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
                          onclick={() => toggleRowOptions(row.assetId)}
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
                          onclick={() => toggleRowOptions(row.assetId)}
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
                            bind:value={row.settings.paperSize}
                            onchange={() => handleRowMutation(row)}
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
                            bind:value={row.settings.paperSource}
                            onchange={() => handleRowMutation(row)}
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
                            bind:value={row.settings.duplexMode}
                            onchange={() => handleRowMutation(row)}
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
                            oninput={(e) => {
                              row.settings.pageRange = e.currentTarget.value || null;
                              handleRowMutation(row);
                            }}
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
                            bind:value={row.settings.scalingMode}
                            onchange={() => handleRowMutation(row)}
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
          {/snippet}

          <section aria-label="Printable Assets" class="space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2.5">
                {#if !hasAlreadyPreppedRows}
                  <label class="inline-flex cursor-pointer items-center gap-1.5 text-xs font-medium text-slate-700">
                    <input
                      type="checkbox"
                      aria-label="Select all Assets"
                      checked={allRowsSelected}
                      indeterminate={someRowsSelected && !allRowsSelected}
                      disabled={isBusy || selectableRows.length === 0}
                      onchange={(e) => setAllRowsSelected(e.currentTarget.checked)}
                      class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
                    />
                    <span>Select all</span>
                  </label>
                {/if}
                <h3 class="text-xs font-semibold uppercase tracking-wide text-slate-600 tabular-nums">
                  Printable Assets ({checkedRows.length}/{rows.length})
                </h3>
                {#if hasAlreadyPreppedRows}
                  <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Batch selection">
                    {#if needsPrintRows.length > 0}
                      <button
                        type="button"
                        data-testid="print-batch-select-needed-btn"
                        disabled={isBusy || selectableNeedsPrintRows.length === 0}
                        onclick={selectNeededRows}
                        class="lv-press inline-flex min-h-6 items-center rounded-md border border-slate-200 bg-white px-2 py-0.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-45 {FOCUS_RING}"
                      >
                        Select needed
                      </button>
                    {/if}
                    <button
                      type="button"
                      data-testid="print-batch-select-all-prepped-btn"
                      disabled={isBusy || selectableRows.length === 0}
                      onclick={selectAllIncludingPrepped}
                      class="lv-press inline-flex min-h-6 items-center rounded-md px-2 py-0.5 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-45 {FOCUS_RING}"
                    >
                      Select all (incl. prepped)
                    </button>
                    <button
                      type="button"
                      data-testid="print-batch-deselect-all-btn"
                      disabled={isBusy || !someRowsSelected}
                      onclick={deselectAllRows}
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
                  checked={allRowsGrayscale}
                  indeterminate={someRowsGrayscale && !allRowsGrayscale}
                  disabled={isBusy || editableGrayscaleScopeRows.length === 0}
                  onchange={(e) => setAllRowsGrayscale(e.currentTarget.checked)}
                  class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 disabled:cursor-not-allowed disabled:opacity-50 {FOCUS_RING}"
                />
                <span>Grayscale{checkedRows.length > 0 && checkedRows.length < rows.length ? ' (selected)' : ''}</span>
              </label>
            </div>

            {#if showAllPreppedNotice}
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

            {#if !hasAlreadyPreppedRows}
              <div class="space-y-2.5">
                {#each rows as row (row.assetId)}
                  {@render batchRow(row)}
                {/each}
              </div>
            {:else}
              {#if needsPrintRows.length > 0}
                <div data-testid="print-batch-needs-print-section" class="space-y-2">
                  <h4 class="text-xs font-semibold text-slate-700 tabular-nums">
                    Needs printing ({needsPrintRows.length})
                  </h4>
                  <div class="space-y-2.5">
                    {#each needsPrintRows as row (row.assetId)}
                      {@render batchRow(row)}
                    {/each}
                  </div>
                </div>
              {/if}

              <div
                data-testid="print-batch-already-prepped-section"
                data-expanded={alreadyPreppedExpanded ? 'true' : 'false'}
                class="rounded-xl border border-slate-200/80 bg-slate-50/50"
              >
                <button
                  type="button"
                  data-testid="print-batch-already-prepped-toggle"
                  aria-expanded={alreadyPreppedExpanded}
                  aria-controls="print-batch-already-prepped-list"
                  onclick={() => (alreadyPreppedExpanded = !alreadyPreppedExpanded)}
                  class="flex w-full items-center justify-between gap-2 rounded-xl px-3.5 py-2.5 text-left text-xs font-semibold text-slate-700 transition hover:bg-slate-100/70 {FOCUS_RING}"
                >
                  <span class="flex min-w-0 flex-wrap items-center gap-2">
                    <span class="tabular-nums">
                      Already prepped / No print needed ({alreadyPreppedRows.length})
                    </span>
                    {#if checkedAlreadyPreppedCount > 0}
                      <span
                        class="rounded-full bg-slate-200/80 px-2 py-0.5 text-[11px] font-medium text-slate-700 tabular-nums"
                      >
                        {checkedAlreadyPreppedCount} selected
                      </span>
                    {/if}
                  </span>
                  <span class="inline-flex shrink-0 items-center gap-1 text-[11px] font-medium text-slate-600">
                    <span>{alreadyPreppedExpanded ? 'Hide' : 'Show'}</span>
                    {#if alreadyPreppedExpanded}
                      <ChevronUp class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                    {:else}
                      <ChevronDown class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                    {/if}
                  </span>
                </button>

                {#if alreadyPreppedExpanded}
                  <div
                    id="print-batch-already-prepped-list"
                    class="space-y-2.5 border-t border-slate-200/70 p-3"
                  >
                    {#each alreadyPreppedRows as row (row.assetId)}
                      {@render batchRow(row)}
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          </section>
        {/if}

        <!-- Skipped / Print manually section -->
        {#if skippedItems.length > 0}
          <section
            id="skipped-items-section"
            aria-label="Skipped / Print manually"
            data-testid="skipped-items-section"
            class="space-y-2 rounded-xl border border-amber-200/80 bg-amber-50/40 p-3.5"
          >
            <h3 class="text-xs font-semibold uppercase tracking-wide text-amber-900 tabular-nums">
              Skipped / Print manually ({skippedItems.length})
            </h3>
            <ul class="space-y-2">
              {#each skippedItems as skipped (skipped.assetId)}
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
                      onclick={() => void desktopShell.openAssetInDefaultApp(skipped.assetId)}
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
        {#if executionPhase === 'preparing'}
          <span class="inline-flex items-center gap-1.5 font-medium text-slate-800">
            <Loader2 class="h-3.5 w-3.5 animate-spin" />
            <span>Preparing Assets &amp; converting Office documents…</span>
          </span>
        {:else if executionPhase === 'submitting'}
          <span class="inline-flex items-center gap-1.5 font-medium text-slate-800">
            <Loader2 class="h-3.5 w-3.5 animate-spin" />
            <span>Sending to {selectedPrinter?.name ?? 'printer'}…</span>
          </span>
        {:else if lastReport}
          {#if lastReport.haltedOnError}
            <span class="inline-flex flex-wrap items-center gap-2">
              <span class="font-medium text-rose-700 tabular-nums">
                Halted on error — {remainingOutcomeCount} remaining
              </span>
              {#if prepMarkedAssetIds.length > 0}
                <span
                  data-testid="print-prep-marked-note"
                  class="rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 ring-1 ring-emerald-200/80"
                >
                  Marked Print done for {prepMarkedAssetIds.length}
                </span>
              {/if}
            </span>
          {:else}
            <span class="inline-flex flex-wrap items-center gap-1.5 font-medium text-emerald-700 tabular-nums">
              <CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
              <span>
                Sent {totalSubmittedCount} {totalSubmittedCount === 1 ? 'job' : 'jobs'} to {lastReport.printerName}
              </span>
              {#if prepMarkedAssetIds.length > 0}
                <span
                  data-testid="print-prep-marked-note"
                  class="rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 ring-1 ring-emerald-200/80"
                >
                  Marked Print done
                </span>
              {/if}
            </span>
          {/if}
        {:else if showPrinterSection}
          <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
            {#if selectedPrinter}
              <span class="font-medium text-slate-800">→ {selectedPrinter.name}</span>
              <span class="text-slate-500">·</span>
            {/if}
            <span class="tabular-nums" data-testid="total-estimated-sheets">
              ~{totalEstimatedSheets} {totalEstimatedSheets === 1 ? 'sheet' : 'sheets'}
            </span>
            {#if checkedRows.length > 0}
              <span class="text-slate-600 tabular-nums">
                ({#if checkedGrayscaleCount > 0 && checkedColorCount > 0}
                  {checkedGrayscaleCount} Grayscale, {checkedColorCount} Color
                {:else if checkedGrayscaleCount > 0}
                  {checkedGrayscaleCount} Grayscale
                {:else}
                  {checkedColorCount} Color
                {/if})
              </span>
            {/if}
            {#if bypassTrayCount > 0}
              <span
                data-testid="bypass-tray-reminder"
                class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-semibold text-amber-900 tabular-nums"
              >
                <AlertTriangle class="h-3 w-3 shrink-0 text-amber-700" />
                <span>Load Bypass Tray for {bypassTrayCount} {bypassTrayCount === 1 ? 'Asset' : 'Assets'}</span>
              </span>
            {/if}
            {#if a3PaperCount > 0}
              <span
                data-testid="a3-paper-reminder"
                class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-semibold text-amber-900 tabular-nums"
              >
                <AlertTriangle class="h-3 w-3 shrink-0 text-amber-700" />
                <span>A3 paper needed ({a3PaperCount})</span>
              </span>
            {/if}
          </div>
        {:else}
          <span class="tabular-nums">
            {checkedRows.length} {checkedRows.length === 1 ? 'Asset' : 'Assets'}
          </span>
        {/if}
      </div>

      <div class="flex flex-wrap items-center gap-2">
        {#if pendingDiscardConfirm && canRetryRemaining}
          <div
            data-testid="discard-remaining-confirm"
            class="flex items-center gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1 text-xs text-amber-900"
          >
            <span class="font-medium">Discard remaining unsent jobs?</span>
            <button
              type="button"
              onclick={() => (pendingDiscardConfirm = false)}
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
        {:else if pendingLargeBatchConfirm && !canRetryRemaining && !isBatchCompleted}
          <div
            data-testid="large-batch-confirm"
            class="flex items-center gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1 text-xs text-amber-900"
          >
            <span class="font-medium tabular-nums">
              Send ~{totalEstimatedSheets} sheets?
            </span>
            <button
              type="button"
              onclick={() => (pendingLargeBatchConfirm = false)}
              class="lv-press rounded-md border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 {FOCUS_RING}"
            >
              Cancel
            </button>
            <button
              type="button"
              onclick={() => {
                confirmedLargeBatchSheets = totalEstimatedSheets;
                pendingLargeBatchConfirm = false;
                void handlePrint(false);
              }}
              class="lv-press rounded-md bg-amber-600 px-3 py-1 text-xs font-semibold text-white hover:bg-amber-700 tabular-nums {FOCUS_RING}"
            >
              Confirm {totalEstimatedSheets} sheets
            </button>
          </div>
        {:else if isBatchCompleted}
          <!-- F1: Eliminate double-print trap on completion -->
          <button
            type="button"
            onclick={resetExecutionState}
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
            disabled={isBusy}
            onclick={requestClose}
            class="lv-press rounded-lg border border-slate-200 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-40 {FOCUS_RING}"
          >
            Close
          </button>

          {#if canRetryRemaining}
            <button
              type="button"
              disabled={!canExecuteRetry}
              onclick={() => void handleRetryRemaining(false)}
              class="lv-press inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-amber-700 disabled:cursor-not-allowed disabled:opacity-40 tabular-nums {FOCUS_RING}"
            >
              <RotateCcw class="h-3.5 w-3.5" />
              <span>Retry remaining ({remainingRetryRows.length})</span>
            </button>
          {:else}
            <button
              type="button"
              disabled={!canSubmit}
              onclick={triggerPrintFlow}
              class="lv-press inline-flex items-center gap-1.5 rounded-lg px-4 py-1.5 text-xs font-semibold text-white shadow-xs disabled:cursor-not-allowed disabled:opacity-40 tabular-nums {isPreflightBlocked &&
              overridePreflight
                ? 'bg-amber-600 hover:bg-amber-700'
                : 'bg-slate-900 hover:bg-slate-800'} {FOCUS_RING}"
            >
              <Printer class="h-3.5 w-3.5" />
              <span>
                {executionPhase === 'preparing'
                  ? 'Preparing…'
                  : executionPhase === 'submitting'
                    ? 'Printing…'
                    : isPreflightBlocked && overridePreflight
                      ? `Print anyway (${checkedRows.length})`
                      : `Print (${checkedRows.length})`}
              </span>
            </button>
          {/if}
        {/if}
      </div>
    </footer>
  </div>
</div>
