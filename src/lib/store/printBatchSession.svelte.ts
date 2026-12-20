import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultStore } from '$lib/store/vaultStore.svelte';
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
import {
  validateCopies,
  validatePageRange,
  type CopiesValidationResult,
  type PageRangeValidationResult,
} from '$lib/utils/printValidation';

export interface EditableBatchRow {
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

export interface SkippedDisplayItem {
  assetId: string;
  title: string;
  reason: string;
  fileExists: boolean;
  slotContexts: PrintBatchSlotContext[];
}

export type PrintExecutionPhase = 'idle' | 'preparing' | 'submitting' | 'done';

export const FOCUS_RING =
  'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/40 focus-visible:ring-offset-1';

export const LARGE_BATCH_SHEET_THRESHOLD = 50;

export const WEEKDAY_SHORT_LABELS: Record<number, string> = {
  1: 'Mon',
  2: 'Tue',
  3: 'Wed',
  4: 'Thu',
  5: 'Fri',
  6: 'Sat',
  7: 'Sun',
};

export function isAlreadyPreppedState(state: PrepPrintState): boolean {
  return (
    state === 'alreadyPrinted' || state === 'alreadyMade' || state === 'noPrintNeeded'
  );
}

export function getKnownMaxPages(row: EditableBatchRow): number | null {
  if (row.kind === 'office') {
    return null;
  }
  if (row.kind === 'pdf' && row.estimatedPages <= 1) {
    return null;
  }
  return Math.max(1, row.estimatedPages);
}

export function hasUnknownPageCount(row: EditableBatchRow): boolean {
  return row.kind === 'office';
}

export function getRowValidation(row: EditableBatchRow): {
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

export function estimateRowSheets(row: EditableBatchRow): number {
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

export function settingsEqual(a: PrintSettings, b: PrintSettings): boolean {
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

export function isRowDirty(row: EditableBatchRow): boolean {
  return (
    row.printProfileId !== row.savedProfileId ||
    row.copiesText.trim() !== String(row.savedSettings.copies) ||
    !settingsEqual(row.settings, row.savedSettings)
  );
}

export function isProfileEdited(
  row: EditableBatchRow,
  printProfiles: PrintProfile[]
): boolean {
  if (!row.printProfileId) {
    return false;
  }
  const profile = printProfiles.find((p) => p.id === row.printProfileId);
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

export function defaultScalingForKind(kind: EditableBatchRow['kind']): ScalingMode {
  return kind === 'image' ? 'fitToPage' : 'actualSize';
}

export function computeOverridesPatch(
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

export function buildBatchItemInputs(targetRows: EditableBatchRow[]): BatchItemInput[] {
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

export function isSafetyCapError(message: string): boolean {
  return /safety cap|safety limit|max(?:imum)?\s+(?:copies|sheets)|exceeds.*(?:limit|cap|maximum)/i.test(
    message
  );
}

export function getPrepPrintStateBadge(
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

export interface PrintBatchSessionDeps {
  vaultStore: VaultStore;
  desktopShell: DesktopShellAdapter;
}

const PREFLIGHT_BLOCKED_ERROR =
  'Printer preflight blocked printing. Review the alerts above or enable the override checkbox to print anyway.';

export class PrintBatchSession {
  private readonly vaultStore: VaultStore;
  private readonly desktopShell: DesktopShellAdapter;

  input = $state<ResolvePrintBatchInput | null>(null);
  batch = $state<ResolvedVaultPrintBatch | null>(null);
  rows = $state<EditableBatchRow[]>([]);
  skippedItems = $state<SkippedDisplayItem[]>([]);
  printers = $state<PrinterConfig[]>([]);
  selectedPrinterId = $state<string>('');
  printerStatus = $state<PrinterStatus | null>(null);
  printerPreflight = $state<PrinterPreflightDiagnostics | null>(null);
  isCheckingStatus = $state(false);
  statusError = $state<string | null>(null);

  isLoading = $state(true);
  loadError = $state<string | null>(null);

  overridePreflight = $state(false);
  executionPhase = $state<PrintExecutionPhase>('idle');
  executionError = $state<string | null>(null);
  lastPlan = $state<BatchPlan | null>(null);
  lastReport = $state<BatchSubmitReport | null>(null);
  outcomesById = $state<Record<string, BatchItemOutcome>>({});
  prepMarkedAssetIds = $state<string[]>([]);
  prepSyncWarning = $state<string | null>(null);
  remainingEditedSincePlan = $state(false);

  expandedRowIds = $state<Record<string, boolean>>({});
  alreadyPreppedExpanded = $state(false);
  phase1SkippedNoticeCount = $state(0);
  pendingDiscardConfirm = $state(false);
  pendingLargeBatchConfirm = $state(false);
  confirmedLargeBatchSheets = $state<number | null>(null);
  safetyCapErrorMessage = $state<string | null>(null);
  safetyCapErrorForRetry = $state(false);

  private statusRefreshSeq = 0;
  private loadSeq = 0;
  private printersRefreshSeq = 0;
  private pendingPrintersRefresh = false;

  get printProfiles(): PrintProfile[] {
    return this.vaultStore.printProfiles;
  }
  showWeekdayInSlotBadges = $derived(this.input?.kind === 'timetableWeek');
  isBusy = $derived(this.executionPhase === 'preparing' || this.executionPhase === 'submitting');

  selectedPrinter = $derived(
    this.printers.find((p) => p.id === this.selectedPrinterId) ?? this.printers[0] ?? null
  );

  authDiagnostic = $derived(this.printerPreflight?.auth ?? null);

  hasHardAuthBlock = $derived(
    Boolean(
      this.authDiagnostic &&
        (this.authDiagnostic.status === 'presetNotFound' ||
          this.authDiagnostic.status === 'noAuthSettings' ||
          this.authDiagnostic.status === 'authDisabled' ||
          this.authDiagnostic.status === 'incompleteCredentials')
    )
  );

  hasMissingPresetBlock = $derived(
    Boolean(this.authDiagnostic && this.authDiagnostic.status === 'missingPreset')
  );

  cupsQueueDiagnostic = $derived(this.printerPreflight?.cupsQueue ?? null);
  hasCupsQueueBlock = $derived(
    Boolean(this.cupsQueueDiagnostic && (this.cupsQueueDiagnostic.blockingErrors?.length ?? 0) > 0)
  );

  hasIppBlock = $derived(
    Boolean(this.printerStatus && this.printerStatus.blockingErrors.length > 0)
  );

  isPreflightBlocked = $derived(
    this.hasIppBlock || this.hasMissingPresetBlock || this.hasCupsQueueBlock
  );

  showPrinterSection = $derived(Boolean(!this.batch?.isDayOff && this.rows.length > 0));
  checkedRows = $derived(this.rows.filter((r) => r.checked));
  isHaltedBatch = $derived(Boolean(this.lastReport?.haltedOnError));

  isBatchCompleted = $derived(
    Boolean(this.executionPhase === 'done' && this.lastReport && !this.lastReport.haltedOnError)
  );

  needsPrintRows = $derived(this.rows.filter((r) => !r.inAlreadyPreppedGroup));
  alreadyPreppedRows = $derived(this.rows.filter((r) => r.inAlreadyPreppedGroup));
  hasAlreadyPreppedRows = $derived(this.alreadyPreppedRows.length > 0);
  checkedAlreadyPreppedCount = $derived(
    this.alreadyPreppedRows.filter((r) => r.checked).length
  );
  showAllPreppedNotice = $derived(
    this.rows.length > 0 &&
      this.checkedRows.length === 0 &&
      this.needsPrintRows.length === 0 &&
      !this.isBatchCompleted
  );

  selectableRows = $derived(
    this.isHaltedBatch ? this.rows.filter((r) => !this.isRowSubmitted(r.assetId)) : this.rows
  );
  selectableNeedsPrintRows = $derived(
    this.selectableRows.filter((r) => !r.inAlreadyPreppedGroup)
  );

  allRowsSelected = $derived(
    this.selectableRows.length > 0 && this.selectableRows.every((r) => r.checked)
  );
  someRowsSelected = $derived(this.selectableRows.some((r) => r.checked));

  grayscaleScopeRows = $derived(this.checkedRows.length > 0 ? this.checkedRows : this.rows);
  editableGrayscaleScopeRows = $derived(
    this.isHaltedBatch
      ? this.grayscaleScopeRows.filter((r) => !this.isRowSubmitted(r.assetId))
      : this.grayscaleScopeRows
  );

  allRowsGrayscale = $derived(
    this.editableGrayscaleScopeRows.length > 0 &&
      this.editableGrayscaleScopeRows.every((r) => r.settings.colorMode === 'grayscale')
  );
  someRowsGrayscale = $derived(
    this.editableGrayscaleScopeRows.some((r) => r.settings.colorMode === 'grayscale')
  );

  totalEstimatedSheets = $derived(
    this.checkedRows.reduce((sum, row) => sum + estimateRowSheets(row), 0)
  );

  checkedGrayscaleCount = $derived(
    this.checkedRows.filter((r) => r.settings.colorMode === 'grayscale').length
  );
  checkedColorCount = $derived(this.checkedRows.length - this.checkedGrayscaleCount);

  bypassTrayCount = $derived(
    this.checkedRows.filter((r) => r.settings.paperSource === 'bypassTray').length
  );
  a3PaperCount = $derived(
    this.checkedRows.filter((r) => r.settings.paperSize === 'a3').length
  );

  hasCheckedValidationErrors = $derived(
    this.checkedRows.some((row) => getRowValidation(row).hasError)
  );

  remainingOutcomeCount = $derived(
    Object.values(this.outcomesById).filter(
      (o) => o.status === 'failed' || o.status === 'unsent'
    ).length
  );

  remainingRetryRows = $derived(
    this.isHaltedBatch
      ? this.rows.filter((r) => {
          const st = this.outcomesById[r.assetId]?.status;
          return r.checked && (st === 'failed' || st === 'unsent');
        })
      : []
  );

  remainingRetrySheets = $derived(
    this.remainingRetryRows.reduce((sum, row) => sum + estimateRowSheets(row), 0)
  );

  hasRemainingValidationErrors = $derived(
    this.remainingRetryRows.some((row) => getRowValidation(row).hasError)
  );

  totalSubmittedCount = $derived(
    Object.values(this.outcomesById).filter((o) => o.status === 'submitted').length
  );

  canRetryRemaining = $derived(
    Boolean(
      this.executionPhase === 'done' &&
        this.lastPlan &&
        this.lastReport?.haltedOnError &&
        this.remainingOutcomeCount > 0
    )
  );

  canSubmit = $derived(
    !this.isLoading &&
      !this.isBusy &&
      !this.isBatchCompleted &&
      this.selectedPrinter !== null &&
      this.checkedRows.length > 0 &&
      !this.hasCheckedValidationErrors &&
      !this.hasHardAuthBlock &&
      (!this.isPreflightBlocked || this.overridePreflight)
  );

  canExecuteRetry = $derived(
    !this.isLoading &&
      !this.isBusy &&
      this.selectedPrinter !== null &&
      this.remainingRetryRows.length > 0 &&
      !this.hasRemainingValidationErrors &&
      !this.hasHardAuthBlock &&
      (!this.isPreflightBlocked || this.overridePreflight)
  );

  activeSafetyCapExceedance = $derived.by(() => {
    if (!this.selectedPrinter) {
      return null;
    }
    const targetRows = this.canRetryRemaining ? this.remainingRetryRows : this.checkedRows;
    const targetSheets = this.canRetryRemaining
      ? this.remainingRetrySheets
      : this.totalEstimatedSheets;
    const maxCopies = this.selectedPrinter.maxCopiesPerItem;
    const maxSheets = this.selectedPrinter.maxTotalSheetsPerBatch;
    if (typeof maxSheets === 'number' && maxSheets > 0 && targetSheets > maxSheets) {
      return `Exceeds ${this.selectedPrinter.name}'s ${maxSheets}-sheet batch safety limit (~${targetSheets} sheets).`;
    }
    if (typeof maxCopies === 'number' && maxCopies > 0) {
      const maxCopiesRow = targetRows.find((r) => {
        const c = validateCopies(r.copiesText);
        return c.valid && c.copies > maxCopies;
      });
      if (maxCopiesRow) {
        return `"${maxCopiesRow.title}" exceeds ${this.selectedPrinter.name}'s ${maxCopies}-copy safety limit.`;
      }
    }
    return null;
  });

  constructor(deps: PrintBatchSessionDeps) {
    this.vaultStore = deps.vaultStore;
    this.desktopShell = deps.desktopShell;
  }

  isRowSubmitted(assetId: string): boolean {
    return this.isHaltedBatch && this.outcomesById[assetId]?.status === 'submitted';
  }

  isRowOptionsExpanded(row: EditableBatchRow): boolean {
    return (
      Boolean(this.expandedRowIds[row.assetId]) ||
      !validatePageRange(
        row.settings.pageRange,
        getKnownMaxPages(row),
        Math.max(1, row.estimatedPages)
      ).valid
    );
  }

  toggleRowOptions(assetId: string): void {
    this.expandedRowIds = {
      ...this.expandedRowIds,
      [assetId]: !this.expandedRowIds[assetId],
    };
  }

  toggleAlreadyPreppedExpanded(): void {
    this.alreadyPreppedExpanded = !this.alreadyPreppedExpanded;
  }

  dismissPhase1SkippedNotice(): void {
    this.phase1SkippedNoticeCount = 0;
  }

  setAllRowsSelected(selected: boolean): void {
    if (this.isBusy) {
      return;
    }
    for (const row of this.selectableRows) {
      row.checked = selected;
    }
    this.handleRowMutation();
  }

  selectNeededRows(): void {
    if (this.isBusy) {
      return;
    }
    for (const row of this.selectableRows) {
      row.checked = !row.inAlreadyPreppedGroup;
    }
    this.handleRowMutation();
  }

  selectAllIncludingPrepped(): void {
    if (this.isBusy) {
      return;
    }
    for (const row of this.selectableRows) {
      row.checked = true;
    }
    if (this.alreadyPreppedRows.length > 0) {
      this.alreadyPreppedExpanded = true;
    }
    this.handleRowMutation();
  }

  deselectAllRows(): void {
    if (this.isBusy) {
      return;
    }
    for (const row of this.selectableRows) {
      row.checked = false;
    }
    this.handleRowMutation();
  }

  setAllRowsGrayscale(grayscale: boolean): void {
    if (this.isBusy) {
      return;
    }
    const nextMode = grayscale ? 'grayscale' : 'color';
    for (const row of this.editableGrayscaleScopeRows) {
      row.settings.colorMode = nextMode;
      row.savedDefaultFeedback = false;
    }
    this.handleRowMutation();
  }

  async refreshPrinterStatus(printer: PrinterConfig | null): Promise<void> {
    const seq = ++this.statusRefreshSeq;
    if (!printer) {
      this.printerStatus = null;
      this.printerPreflight = null;
      this.statusError = null;
      this.isCheckingStatus = false;
      return;
    }

    const preflightPromise = this.desktopShell
      .inspectPrinterPreflight(printer)
      .then((diag) => {
        if (seq === this.statusRefreshSeq) {
          this.printerPreflight = diag;
        }
      })
      .catch(() => {
        if (seq === this.statusRefreshSeq) {
          this.printerPreflight = null;
        }
      });

    if (!printer.ippUri) {
      this.printerStatus = null;
      this.statusError = null;
      this.isCheckingStatus = false;
      await preflightPromise;
      return;
    }
    this.isCheckingStatus = true;
    this.statusError = null;
    try {
      const nextStatus = await this.desktopShell.getPrinterStatus(printer);
      if (seq === this.statusRefreshSeq) {
        this.printerStatus = nextStatus;
      }
    } catch (err) {
      if (seq === this.statusRefreshSeq) {
        this.printerStatus = null;
        this.statusError = err instanceof Error ? err.message : String(err);
      }
    } finally {
      await preflightPromise;
      if (seq === this.statusRefreshSeq) {
        this.isCheckingStatus = false;
      }
    }
  }

  reconcileRowsPrintProfiles(): void {
    const validProfileIds = new Set(this.vaultStore.printProfiles.map((p) => p.id));
    for (const row of this.rows) {
      if (row.printProfileId && !validProfileIds.has(row.printProfileId)) {
        row.printProfileId = null;
      }
      if (row.savedProfileId && !validProfileIds.has(row.savedProfileId)) {
        row.savedProfileId = null;
      }
    }
  }

  handlePrintersRefreshed(): void {
    this.reconcileRowsPrintProfiles();
    void this.refreshPrintersList();
  }

  async refreshPrintersList(): Promise<void> {
    if (this.isLoading) {
      this.pendingPrintersRefresh = true;
      return;
    }
    const seq = ++this.printersRefreshSeq;
    const activeLoadSeq = this.loadSeq;
    try {
      const loadedPrinters = await this.desktopShell.listPrinters();
      if (seq !== this.printersRefreshSeq || activeLoadSeq !== this.loadSeq || this.isLoading) {
        return;
      }
      this.printers = loadedPrinters;
      const existing = loadedPrinters.find((p) => p.id === this.selectedPrinterId);
      const nextPrinter =
        existing ??
        loadedPrinters.find((p) => p.isDefault) ??
        loadedPrinters[0] ??
        null;
      const printerChanged = (nextPrinter?.id ?? '') !== this.selectedPrinterId;
      this.selectedPrinterId = nextPrinter?.id ?? '';
      if (printerChanged) {
        this.overridePreflight = false;
        this.resetExecutionState();
      }
      if (nextPrinter && !this.batch?.isDayOff && this.rows.length > 0) {
        void this.refreshPrinterStatus(nextPrinter);
      } else if (!nextPrinter) {
        this.statusRefreshSeq += 1;
        this.printerStatus = null;
        this.printerPreflight = null;
        this.statusError = null;
      }
    } catch {
      // Keep current printer list if refresh fails
    }
  }

  async load(nextInput?: ResolvePrintBatchInput): Promise<void> {
    const targetInput = nextInput ?? this.input;
    if (!targetInput) {
      return;
    }
    this.input = targetInput;

    const seq = ++this.loadSeq;
    this.statusRefreshSeq += 1;
    this.printersRefreshSeq += 1;
    this.pendingPrintersRefresh = false;
    this.isLoading = true;
    this.loadError = null;
    this.resetExecutionState();
    this.overridePreflight = false;
    this.printerStatus = null;
    this.printerPreflight = null;
    this.statusError = null;
    this.isCheckingStatus = false;

    let defaultPrinter: PrinterConfig | null = null;
    let shouldCheckStatus = false;

    try {
      const [resolved, loadedPrinters] = await Promise.all([
        this.vaultStore.resolvePrintBatch(targetInput),
        this.desktopShell.listPrinters(),
      ]);
      if (seq !== this.loadSeq) {
        return;
      }
      this.batch = resolved;
      this.rows = resolved.printableItems.map((item) => ({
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
      const loadedNeedsPrintCount = this.rows.filter((r) => !r.inAlreadyPreppedGroup).length;
      this.alreadyPreppedExpanded = loadedNeedsPrintCount === 0;
      this.expandedRowIds =
        resolved.printableItems.length === 1
          ? { [resolved.printableItems[0].assetId]: true }
          : {};
      this.skippedItems = resolved.skippedItems.map((item) => ({
        assetId: item.assetId,
        title: item.title,
        reason: item.reason,
        fileExists: item.fileExists,
        slotContexts: item.slotContexts ?? [],
      }));
      this.printers = loadedPrinters;
      defaultPrinter =
        loadedPrinters.find((p) => p.isDefault) ?? loadedPrinters[0] ?? null;
      this.selectedPrinterId = defaultPrinter?.id ?? '';
      shouldCheckStatus = Boolean(
        defaultPrinter && !resolved.isDayOff && resolved.printableItems.length > 0
      );
    } catch (err) {
      if (seq !== this.loadSeq) {
        return;
      }
      this.loadError = err instanceof Error ? err.message : String(err);
    } finally {
      if (seq === this.loadSeq) {
        this.isLoading = false;
      }
    }

    if (seq !== this.loadSeq) {
      return;
    }

    if (this.pendingPrintersRefresh) {
      this.pendingPrintersRefresh = false;
      this.handlePrintersRefreshed();
      return;
    }

    // Kick off IPP status check non-blockingly so modal opens immediately
    if (shouldCheckStatus && defaultPrinter) {
      void this.refreshPrinterStatus(defaultPrinter);
    }
  }

  resetExecutionState(): void {
    this.lastPlan = null;
    this.lastReport = null;
    this.outcomesById = {};
    this.prepMarkedAssetIds = [];
    this.prepSyncWarning = null;
    this.remainingEditedSincePlan = false;
    this.executionPhase = 'idle';
    this.executionError = null;
    this.phase1SkippedNoticeCount = 0;
    this.pendingDiscardConfirm = false;
    this.pendingLargeBatchConfirm = false;
    this.confirmedLargeBatchSheets = null;
    this.safetyCapErrorMessage = null;
    this.safetyCapErrorForRetry = false;
  }

  handleRowMutation(row?: EditableBatchRow): void {
    if (row) {
      row.savedDefaultFeedback = false;
    }
    this.pendingLargeBatchConfirm = false;
    this.confirmedLargeBatchSheets = null;
    this.safetyCapErrorMessage = null;
    this.safetyCapErrorForRetry = false;

    // Preserve halted-batch retry state when editing failed/unsent rows
    if (this.lastReport?.haltedOnError) {
      this.remainingEditedSincePlan = true;
      return;
    }

    if (this.lastPlan || this.lastReport || Object.keys(this.outcomesById).length > 0) {
      this.resetExecutionState();
    }
  }

  handlePrinterChange(nextId: string): void {
    if (this.isBusy) {
      return;
    }
    this.selectedPrinterId = nextId;
    this.overridePreflight = false;
    this.resetExecutionState();
    const nextPrinter = this.printers.find((p) => p.id === nextId) ?? null;
    void this.refreshPrinterStatus(nextPrinter);
  }

  updateRowCopies(row: EditableBatchRow, nextText: string): void {
    row.copiesText = nextText;
    const parsed = validateCopies(nextText);
    if (parsed.valid) {
      row.settings.copies = parsed.copies;
    }
    this.handleRowMutation(row);
  }

  applyProfileToRow(row: EditableBatchRow, profileId: string): void {
    if (this.isBusy || this.isRowSubmitted(row.assetId)) {
      return;
    }
    if (!profileId) {
      row.printProfileId = null;
      this.handleRowMutation(row);
      return;
    }
    const profile = this.vaultStore.printProfiles.find((p) => p.id === profileId);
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
    this.handleRowMutation(row);
  }

  resetRow(row: EditableBatchRow): void {
    if (this.isBusy || this.isRowSubmitted(row.assetId)) {
      return;
    }
    row.printProfileId = row.savedProfileId;
    row.settings = { ...row.savedSettings };
    row.copiesText = String(row.savedSettings.copies);
    this.handleRowMutation(row);
  }

  async saveRowAsDefault(row: EditableBatchRow): Promise<void> {
    if (this.isBusy || this.isRowSubmitted(row.assetId) || getRowValidation(row).hasError) {
      return;
    }
    const activeLoadSeq = this.loadSeq;
    const profile = row.printProfileId
      ? this.vaultStore.printProfiles.find((p) => p.id === row.printProfileId)
      : undefined;
    const patch = computeOverridesPatch(row, profile);

    row.isSavingDefault = true;
    row.savedDefaultFeedback = false;
    try {
      const updated = await this.vaultStore.updateAssetPrintSettings({
        assetId: row.assetId,
        printProfileId: row.printProfileId,
        printOverrides: patch,
      });
      if (activeLoadSeq !== this.loadSeq) {
        return;
      }
      if (updated) {
        row.savedProfileId = updated.printProfileId;
        row.savedSettings = { ...updated.effectivePrintSettings };
        row.settings = { ...updated.effectivePrintSettings };
        row.copiesText = String(updated.effectivePrintSettings.copies);
        row.savedDefaultFeedback = true;
      } else {
        this.executionError =
          this.vaultStore.errorMessage ?? 'Failed to save default print settings.';
      }
    } finally {
      row.isSavingDefault = false;
    }
  }

  toggleRowChecked(row: EditableBatchRow, checked: boolean): void {
    row.checked = checked;
    if (row.checked && row.inAlreadyPreppedGroup) {
      this.alreadyPreppedExpanded = true;
    }
    this.handleRowMutation(row);
  }

  updateRowSettings(row: EditableBatchRow, patch: Partial<PrintSettings>): void {
    Object.assign(row.settings, patch);
    this.handleRowMutation(row);
  }

  triggerPrintFlow(): void {
    if (!this.canSubmit || !this.selectedPrinter) {
      return;
    }
    // Two-step inline confirmation for large batches (>= 50 sheets)
    if (
      this.totalEstimatedSheets >= LARGE_BATCH_SHEET_THRESHOLD &&
      this.confirmedLargeBatchSheets !== this.totalEstimatedSheets
    ) {
      this.pendingLargeBatchConfirm = true;
      return;
    }
    this.pendingLargeBatchConfirm = false;
    void this.submit(false);
  }

  confirmLargeBatchAndPrint(): void {
    this.confirmedLargeBatchSheets = this.totalEstimatedSheets;
    this.pendingLargeBatchConfirm = false;
    void this.submit(false);
  }

  cancelLargeBatchConfirm(): void {
    this.pendingLargeBatchConfirm = false;
  }

  cancelDiscardConfirm(): void {
    this.pendingDiscardConfirm = false;
  }

  requestSafetyCapOverride(): void {
    if (this.safetyCapErrorForRetry || this.canRetryRemaining) {
      void this.retryRemaining(true);
    } else {
      void this.submit(true);
    }
  }

  submit(overrideSafetyCaps = false): Promise<void> {
    return this.runExecution('initial', overrideSafetyCaps);
  }

  retryRemaining(overrideSafetyCaps = false): Promise<void> {
    return this.runExecution('retry', overrideSafetyCaps);
  }

  openSkippedAsset(assetId: string): Promise<void> {
    return this.desktopShell.openAssetInDefaultApp(assetId);
  }

  private applyPhase1SkippedItems(plan: BatchPlan): void {
    const planSkipped = plan.skippedItems ?? [];
    if (planSkipped.length === 0) {
      return;
    }
    const planSkippedIds = new Set(planSkipped.map((s) => s.id));
    const existingSkippedIds = new Set(this.skippedItems.map((s) => s.assetId));
    const newlySkipped: SkippedDisplayItem[] = [];
    for (const skipped of planSkipped) {
      if (!existingSkippedIds.has(skipped.id)) {
        const sourceRow = this.rows.find((r) => r.assetId === skipped.id);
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
      this.skippedItems = [...this.skippedItems, ...newlySkipped];
      this.phase1SkippedNoticeCount += newlySkipped.length;
    }
    this.rows = this.rows.filter((r) => !planSkippedIds.has(r.assetId));
    if (Object.keys(this.outcomesById).length > 0) {
      const nextOutcomes: Record<string, BatchItemOutcome> = {};
      for (const [id, outcome] of Object.entries(this.outcomesById)) {
        if (!planSkippedIds.has(id)) {
          nextOutcomes[id] = outcome;
        }
      }
      this.outcomesById = nextOutcomes;
    }
  }

  private applyPlanPreflight(plan: BatchPlan): void {
    if (plan.printerStatus) {
      this.printerStatus = plan.printerStatus;
    }
    if (plan.authInspection) {
      this.printerPreflight = {
        auth: plan.authInspection,
        cupsQueue: plan.cupsQueueState ?? null,
      };
    }
  }

  private async markSubmittedAssetsPrinted(report: BatchSubmitReport): Promise<void> {
    const targetWeekStart = this.batch?.weekStartDate;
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
      const row = this.rows.find((r) => r.assetId === id);
      return row?.prepPrintState === 'needsPrint';
    });
    if (eligibleIds.length === 0) {
      return;
    }
    const updatedChecklist = await this.vaultStore.timetable.markWeekAssetsPrinted(
      eligibleIds,
      targetWeekStart
    );
    if (updatedChecklist) {
      this.prepSyncWarning = null;
      this.prepMarkedAssetIds = Array.from(new Set([...this.prepMarkedAssetIds, ...eligibleIds]));
      const markedSet = new Set(eligibleIds);
      this.rows = this.rows.map((row) =>
        markedSet.has(row.assetId) && row.prepPrintState === 'needsPrint'
          ? { ...row, prepPrintState: 'alreadyPrinted' }
          : row
      );
    } else {
      this.prepSyncWarning =
        'Print jobs were sent, but the Prep Checklist could not be updated automatically. You can check Print off manually.';
    }
  }

  private async prepareExecutionPlan(options: {
    printer: PrinterConfig;
    rows: EditableBatchRow[];
    overrideSafetyCaps: boolean;
    isRetry: boolean;
  }): Promise<BatchPlan | null> {
    this.executionPhase = 'preparing';
    const plan = await this.desktopShell.preparePrintBatch({
      printer: options.printer,
      items: buildBatchItemInputs(options.rows),
      overrideSafetyCaps: options.overrideSafetyCaps,
      skipPreflight: false,
    });
    if (!options.isRetry) {
      this.lastPlan = plan;
    }
    this.applyPlanPreflight(plan);
    this.applyPhase1SkippedItems(plan);

    if (plan.preflightBlocked && !this.overridePreflight) {
      this.executionPhase = options.isRetry ? 'done' : 'idle';
      this.executionError = PREFLIGHT_BLOCKED_ERROR;
      return null;
    }
    if (plan.items.length === 0) {
      this.executionPhase = 'done';
      this.executionError = options.isRetry
        ? 'No remaining printable Assets could be prepared.'
        : 'No printable Assets remained after preparation.';
      return null;
    }
    return plan;
  }

  private async runExecution(
    mode: 'initial' | 'retry',
    overrideSafetyCaps: boolean
  ): Promise<void> {
    const isRetry = mode === 'retry';
    const printer = this.selectedPrinter;
    if (!printer) {
      return;
    }
    if (isRetry) {
      if (
        !this.lastPlan ||
        !this.lastReport ||
        this.remainingRetryRows.length === 0 ||
        this.hasRemainingValidationErrors
      ) {
        return;
      }
    } else if (this.checkedRows.length === 0 || this.hasCheckedValidationErrors) {
      return;
    }

    const activeLoadSeq = this.loadSeq;
    this.pendingDiscardConfirm = false;
    this.safetyCapErrorMessage = null;
    this.safetyCapErrorForRetry = false;
    this.executionError = null;
    if (!isRetry) {
      this.pendingLargeBatchConfirm = false;
      this.outcomesById = {};
      this.lastReport = null;
      this.remainingEditedSincePlan = false;
      this.phase1SkippedNoticeCount = 0;
    }

    try {
      let plan: BatchPlan | null;
      if (!isRetry || this.remainingEditedSincePlan || overrideSafetyCaps) {
        const targetRows = isRetry ? this.remainingRetryRows : this.checkedRows;
        plan = await this.prepareExecutionPlan({
          printer,
          rows: targetRows,
          overrideSafetyCaps,
          isRetry,
        });
        if (!plan || activeLoadSeq !== this.loadSeq) {
          return;
        }
      } else {
        const remainingIds = new Set(this.remainingRetryRows.map((r) => r.assetId));
        const remainingItems = this.lastPlan!.items.filter((item) => remainingIds.has(item.id));
        if (remainingItems.length === 0) {
          return;
        }
        plan = {
          ...this.lastPlan!,
          items: remainingItems,
          skippedItems: [],
          totalEstimatedSheets: remainingItems.reduce(
            (sum, item) => sum + item.estimatedSheets,
            0
          ),
        };
      }

      this.executionPhase = 'submitting';
      const report = await this.desktopShell.submitPrintBatch({
        plan,
        overridePreflight: this.overridePreflight,
      });
      if (activeLoadSeq !== this.loadSeq) {
        return;
      }
      this.lastPlan = plan;
      this.lastReport = report;
      this.remainingEditedSincePlan = false;

      const nextOutcomes: Record<string, BatchItemOutcome> = isRetry
        ? { ...this.outcomesById }
        : {};
      for (const outcome of report.outcomes) {
        nextOutcomes[outcome.id] = outcome;
      }
      this.outcomesById = nextOutcomes;

      await this.markSubmittedAssetsPrinted(report);
      if (activeLoadSeq === this.loadSeq) {
        this.executionPhase = 'done';
      }
    } catch (err) {
      if (activeLoadSeq !== this.loadSeq) {
        return;
      }
      const message = err instanceof Error ? err.message : String(err);
      if (!overrideSafetyCaps && isSafetyCapError(message)) {
        this.safetyCapErrorMessage = message;
        this.safetyCapErrorForRetry = isRetry;
      } else {
        this.executionError = message;
      }
      this.executionPhase = isRetry ? 'done' : 'idle';
    }
  }
}
