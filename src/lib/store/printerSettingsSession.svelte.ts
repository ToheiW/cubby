import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type {
  DriverDialect,
  MacOsPresetInfo,
  PresetAuthInspection,
  PrinterConfig,
  PrinterPreflightDiagnostics,
  PrinterStatus,
} from '$lib/types';
import { validateCopies, validateIntegerRange } from '$lib/utils/printValidation';

export const CUSTOM_QUEUE_SENTINEL = '__custom_queue__';
export const CUSTOM_AUTH_SENTINEL = '__custom_auth__';
export const C458_QUEUE = 'KONICA_MINOLTA_bizhub_C458';

export type FormMode = 'create' | 'edit' | null;

export interface PrinterDraft {
  name: string;
  cupsQueue: string;
  ippUri: string;
  macosPresetName: string;
  driverDialect: DriverDialect;
  isDefault: boolean;
  maxCopiesText: string;
  maxSheetsText: string;
}

export const EMPTY_DRAFT: PrinterDraft = {
  name: '',
  cupsQueue: '',
  ippUri: '',
  macosPresetName: '',
  driverDialect: 'genericCups',
  isDefault: false,
  maxCopiesText: '100',
  maxSheetsText: '500',
};

export type PendingDiscardAction =
  | { type: 'close' }
  | { type: 'delete'; printerId: string }
  | { type: 'edit'; printer: PrinterConfig }
  | null;

export type PrinterFormFocusTarget =
  | 'first'
  | 'scrollAndFirst'
  | 'scrollAndDiscardCancel'
  | 'discardCancel'
  | 'queue'
  | 'name'
  | 'ippUri'
  | 'auth'
  | 'maxCopies'
  | 'maxSheets';

export interface PrinterSettingsFocusHooks {
  captureFormTrigger?: () => void;
  captureDeleteTrigger?: () => void;
  focusForm?: (target: PrinterFormFocusTarget) => void | Promise<void>;
  focusDeleteConfirm?: (printerId: string) => void | Promise<void>;
  restoreFormTrigger?: () => void | Promise<void>;
  restoreDeleteTrigger?: () => void | Promise<void>;
  focusAddButton?: () => void | Promise<void>;
}

export interface ValidatedPrinterForm {
  trimmedName: string;
  trimmedQueue: string;
  trimmedIppUri: string | null;
  trimmedAuth: string | null;
  parsedMaxCopies: number;
  parsedMaxSheets: number;
}

const C458_STARTER_IPP_URI = 'http://192.168.48.255:631/ipp';
const C458_STARTER_NAME = 'KONICA MINOLTA bizhub C458';
const INVALID_IPP_URI_MESSAGE =
  'Enter an address starting with http://, https://, ipp://, or ipps://.';

export function formatFriendlyQueueName(queue: string): string {
  return queue.replace(/_/g, ' ').replace(/\s+/g, ' ').trim();
}

export function isValidIppUri(value: string): boolean {
  const trimmed = value.trim();
  if (!trimmed || !/^(https?|ipps?):\/\/\S+$/i.test(trimmed)) {
    return false;
  }
  try {
    const parsed = new URL(trimmed);
    return (
      (parsed.protocol === 'http:' ||
        parsed.protocol === 'https:' ||
        parsed.protocol === 'ipp:' ||
        parsed.protocol === 'ipps:') &&
      Boolean(parsed.hostname)
    );
  } catch {
    return false;
  }
}

export function slugifyId(rawName: string, existingIds: Iterable<string>): string {
  const base = rawName
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 32);
  const prefix = base || 'printer';
  const existing = new Set(existingIds);
  if (!existing.has(prefix)) {
    return prefix;
  }
  let suffix = 2;
  while (existing.has(`${prefix}-${suffix}`)) {
    suffix += 1;
  }
  return `${prefix}-${suffix}`;
}

export class PrinterSettingsSession {
  printers = $state<PrinterConfig[]>([]);
  cupsQueues = $state<string[]>([]);
  macOsAuthSetups = $state<string[]>([]);
  macOsAuthPresetInfos = $state<MacOsPresetInfo[]>([]);
  cardPreflights = $state<Record<string, PrinterPreflightDiagnostics>>({});
  isLoading = $state(true);
  loadError = $state<string | null>(null);
  actionError = $state<string | null>(null);

  isDiscoveringPrinters = $state(false);
  printerDiscoveryError = $state<string | null>(null);
  isDiscoveringAuthSetups = $state(false);
  authDiscoveryError = $state<string | null>(null);

  formMode = $state<FormMode>(null);
  editingId = $state<string | null>(null);
  name = $state('');
  cupsQueue = $state('');
  useCustomQueue = $state(false);
  ippUri = $state('');
  macosPresetName = $state('');
  useCustomAuth = $state(false);
  driverDialect = $state<DriverDialect>('genericCups');
  isDefault = $state(false);
  maxCopiesText = $state('100');
  maxSheetsText = $state('500');
  baselineDraft = $state<PrinterDraft>({ ...EMPTY_DRAFT });
  advancedOpen = $state(false);
  prefilledC458 = $state(false);

  nameError = $state<string | null>(null);
  queueError = $state<string | null>(null);
  ippUriError = $state<string | null>(null);
  maxCopiesError = $state<string | null>(null);
  maxSheetsError = $state<string | null>(null);
  formError = $state<string | null>(null);
  isSaving = $state(false);

  confirmDiscardOpen = $state(false);
  pendingActionAfterDiscard = $state<PendingDiscardAction>(null);

  deletingPrinterId = $state<string | null>(null);
  deleteError = $state<string | null>(null);
  isDeleting = $state(false);

  statusMessage = $state<string | null>(null);
  highlightedPrinterId = $state<string | null>(null);

  testingPrinterIds = $state<Record<string, boolean>>({});
  testStatuses = $state<Record<string, PrinterStatus>>({});
  testErrors = $state<Record<string, string>>({});
  testTimestamps = $state<Record<string, string>>({});

  isTestingForm = $state(false);
  formTestStatus = $state<PrinterStatus | null>(null);
  formTestError = $state<string | null>(null);
  formTestTimestamp = $state<string | null>(null);

  private statusTimer: ReturnType<typeof setTimeout> | null = null;
  private highlightTimer: ReturnType<typeof setTimeout> | null = null;
  private loadSeq = 0;
  private discoverySeq = 0;
  private cardPreflightSeq = 0;
  private authRefreshSeq = 0;
  private cardTestSeq: Record<string, number> = {};
  private formTestSeq = 0;

  editingPrinter = $derived(
    this.editingId ? (this.printers.find((p) => p.id === this.editingId) ?? null) : null
  );

  deletingPrinter = $derived(
    this.deletingPrinterId
      ? (this.printers.find((p) => p.id === this.deletingPrinterId) ?? null)
      : null
  );

  nextDefaultAfterDelete = $derived.by(() => {
    if (!this.deletingPrinter || !this.deletingPrinter.isDefault) {
      return null;
    }
    return this.printers.find((p) => p.id !== this.deletingPrinter!.id) ?? null;
  });

  hasC458Configured = $derived(this.printers.some((p) => p.cupsQueue === C458_QUEUE));

  mustBeDefault = $derived(
    (this.formMode === 'create' && this.printers.length === 0) ||
      (this.formMode === 'edit' && this.printers.length <= 1)
  );

  duplicateQueuePrinter = $derived.by(() => {
    const trimmed = this.cupsQueue.trim();
    if (!trimmed) {
      return null;
    }
    return this.printers.find((p) => p.id !== this.editingId && p.cupsQueue === trimmed) ?? null;
  });

  hasValidFormIppUri = $derived(isValidIppUri(this.ippUri));

  formAuthDiagnostic = $derived.by<PresetAuthInspection | null>(() => {
    if (this.driverDialect !== 'konicaMinoltaC458') {
      return null;
    }
    const trimmedPreset = this.macosPresetName.trim();
    const readyNames = this.macOsAuthPresetInfos
      .filter((p) => p.auth.status === 'ready')
      .map((p) => p.name);

    if (!trimmedPreset) {
      const hints: string[] = [];
      if (readyNames.length > 0) {
        hints.push(
          `Choose a working preset from the dropdown above (ready on this Mac: ${readyNames.map((n) => `'${n}'`).join(', ')}).`
        );
      } else {
        hints.push(
          'Open any PDF in Preview → File → Print → select this Konica Minolta printer → Printer Options → turn ON User Authentication (and ID&Print if used) → Presets → Save Current Settings as Preset, then click Refresh.'
        );
      }
      return {
        presetName: null,
        status: 'missingPreset',
        summary:
          'No macOS Driver Auth Setup selected — school copiers requiring User Authentication or ID&Print silently discard unauthenticated jobs.',
        fixHints: hints,
        hasUserAuth: false,
        hasAccountTrack: false,
        hasNameServerAuth: false,
        outputMethod: null,
        hasPrivateUserName: false,
        hasUserKey: false,
        detectedAuthKeys: [],
      };
    }

    const found = this.macOsAuthPresetInfos.find((p) => p.name === trimmedPreset);
    if (found) {
      const fixHints = [...(found.auth.fixHints ?? [])];
      if (found.auth.status !== 'ready' && readyNames.length > 0) {
        fixHints.unshift(
          `Switch to a working preset in the dropdown above: ${readyNames.map((n) => `'${n}'`).join(', ')}.`
        );
      }
      return { ...found.auth, fixHints };
    }

    if (!this.isDiscoveringAuthSetups && this.cupsQueue.trim()) {
      const hints: string[] = [];
      if (readyNames.length > 0) {
        hints.push(
          `Switch to an existing ready preset: ${readyNames.map((n) => `'${n}'`).join(', ')}.`
        );
      } else {
        hints.push(
          'Click Refresh above or verify the saved preset name in the macOS Print dialog.'
        );
      }
      return {
        presetName: trimmedPreset,
        status: 'presetNotFound',
        summary: `Preset '${trimmedPreset}' was not found for printer queue '${this.cupsQueue.trim()}'.`,
        fixHints: hints,
        hasUserAuth: false,
        hasAccountTrack: false,
        hasNameServerAuth: false,
        outputMethod: null,
        hasPrivateUserName: false,
        hasUserKey: false,
        detectedAuthKeys: [],
      };
    }

    return null;
  });

  isDirty = $derived.by(() => {
    if (this.formMode === null) {
      return false;
    }
    return (
      this.name.trim() !== this.baselineDraft.name.trim() ||
      this.cupsQueue.trim() !== this.baselineDraft.cupsQueue.trim() ||
      this.ippUri.trim() !== this.baselineDraft.ippUri.trim() ||
      this.macosPresetName.trim() !== this.baselineDraft.macosPresetName.trim() ||
      this.driverDialect !== this.baselineDraft.driverDialect ||
      this.isDefault !== this.baselineDraft.isDefault ||
      this.maxCopiesText.trim() !== this.baselineDraft.maxCopiesText.trim() ||
      this.maxSheetsText.trim() !== this.baselineDraft.maxSheetsText.trim()
    );
  });

  constructor(
    private readonly desktopShell: DesktopShellAdapter,
    private readonly hooks: PrinterSettingsFocusHooks = {}
  ) {}

  destroy = (): void => {
    if (this.statusTimer) {
      clearTimeout(this.statusTimer);
      this.statusTimer = null;
    }
    if (this.highlightTimer) {
      clearTimeout(this.highlightTimer);
      this.highlightTimer = null;
    }
    this.loadSeq += 1;
    this.discoverySeq += 1;
    this.cardPreflightSeq += 1;
    this.authRefreshSeq += 1;
    this.formTestSeq += 1;
    for (const printerId of Object.keys(this.cardTestSeq)) {
      this.cardTestSeq[printerId] = (this.cardTestSeq[printerId] ?? 0) + 1;
    }
  };

  private bumpCardTestSeq(printerId: string): number {
    const next = (this.cardTestSeq[printerId] ?? 0) + 1;
    this.cardTestSeq[printerId] = next;
    return next;
  }

  clearTestCacheForPrinter = (printerId: string): void => {
    this.bumpCardTestSeq(printerId);
    if (printerId in this.testingPrinterIds) {
      const next = { ...this.testingPrinterIds };
      delete next[printerId];
      this.testingPrinterIds = next;
    }
    if (printerId in this.testStatuses) {
      const next = { ...this.testStatuses };
      delete next[printerId];
      this.testStatuses = next;
    }
    if (printerId in this.testErrors) {
      const next = { ...this.testErrors };
      delete next[printerId];
      this.testErrors = next;
    }
    if (printerId in this.testTimestamps) {
      const next = { ...this.testTimestamps };
      delete next[printerId];
      this.testTimestamps = next;
    }
  };

  clearFormTestState = (): void => {
    this.formTestSeq += 1;
    this.isTestingForm = false;
    this.formTestStatus = null;
    this.formTestError = null;
    this.formTestTimestamp = null;
  };

  dismissActionError = (): void => {
    this.actionError = null;
  };

  dismissDeleteError = (): void => {
    this.deleteError = null;
  };

  private announceStatus(message: string, printerId?: string): void {
    this.statusMessage = message;
    if (this.statusTimer) {
      clearTimeout(this.statusTimer);
    }
    this.statusTimer = setTimeout(() => {
      this.statusMessage = null;
      this.statusTimer = null;
    }, 4500);

    if (this.highlightTimer) {
      clearTimeout(this.highlightTimer);
      this.highlightTimer = null;
    }
    if (printerId) {
      this.highlightedPrinterId = printerId;
      this.highlightTimer = setTimeout(() => {
        this.highlightedPrinterId = null;
        this.highlightTimer = null;
      }, 2400);
    }
  }

  private clearFieldErrors(): void {
    this.nameError = null;
    this.queueError = null;
    this.ippUriError = null;
    this.maxCopiesError = null;
    this.maxSheetsError = null;
    this.formError = null;
  }

  private applyDraft(draft: PrinterDraft): void {
    this.name = draft.name;
    this.cupsQueue = draft.cupsQueue;
    this.ippUri = draft.ippUri;
    this.macosPresetName = draft.macosPresetName;
    this.driverDialect = draft.driverDialect;
    this.isDefault = draft.isDefault;
    this.maxCopiesText = draft.maxCopiesText;
    this.maxSheetsText = draft.maxSheetsText;
    this.baselineDraft = { ...draft };
    this.clearFieldErrors();
    this.clearFormTestState();
    this.confirmDiscardOpen = false;
    this.pendingActionAfterDiscard = null;
  }

  discoverMacOsPrinters = async (): Promise<void> => {
    const seq = ++this.discoverySeq;
    this.isDiscoveringPrinters = true;
    this.printerDiscoveryError = null;
    try {
      const loadedQueues = await this.desktopShell.listCupsQueues();
      if (seq !== this.discoverySeq) {
        return;
      }
      this.cupsQueues = loadedQueues;
      if (this.formMode !== null) {
        if (loadedQueues.length === 0) {
          this.useCustomQueue = true;
        } else if (this.cupsQueue.trim() && loadedQueues.includes(this.cupsQueue.trim())) {
          this.useCustomQueue = false;
        }
      }
    } catch (err) {
      if (seq === this.discoverySeq) {
        this.printerDiscoveryError = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (seq === this.discoverySeq) {
        this.isDiscoveringPrinters = false;
      }
    }
  };

  refreshCardPreflights = async (list: PrinterConfig[]): Promise<void> => {
    const seq = ++this.cardPreflightSeq;
    if (list.length === 0) {
      this.cardPreflights = {};
      return;
    }
    const results = await Promise.allSettled(
      list.map(async (printer) => ({
        id: printer.id,
        diag: await this.desktopShell.inspectPrinterPreflight(printer),
      }))
    );
    if (seq !== this.cardPreflightSeq) {
      return;
    }
    const next: Record<string, PrinterPreflightDiagnostics> = {};
    for (const res of results) {
      if (res.status === 'fulfilled') {
        next[res.value.id] = res.value.diag;
      }
    }
    this.cardPreflights = next;
  };

  loadInitialData = async (): Promise<void> => {
    const seq = ++this.loadSeq;
    const discSeq = ++this.discoverySeq;
    this.isLoading = true;
    this.loadError = null;
    this.actionError = null;
    this.isDiscoveringPrinters = true;
    this.printerDiscoveryError = null;

    const [printersResult, queuesResult] = await Promise.allSettled([
      this.desktopShell.listPrinters(),
      this.desktopShell.listCupsQueues(),
    ]);

    if (seq !== this.loadSeq) {
      return;
    }

    if (printersResult.status === 'fulfilled') {
      this.printers = printersResult.value;
      void this.refreshCardPreflights(printersResult.value);
    } else {
      this.loadError =
        printersResult.reason instanceof Error
          ? printersResult.reason.message
          : String(printersResult.reason);
    }

    if (discSeq === this.discoverySeq) {
      if (queuesResult.status === 'fulfilled') {
        this.cupsQueues = queuesResult.value;
      } else {
        this.cupsQueues = [];
        this.printerDiscoveryError =
          queuesResult.reason instanceof Error
            ? queuesResult.reason.message
            : String(queuesResult.reason);
      }
      this.isDiscoveringPrinters = false;
    }

    this.isLoading = false;
  };

  refreshAuthSetupsForQueue = async (queue: string): Promise<void> => {
    const seq = ++this.authRefreshSeq;
    const trimmed = queue.trim();
    this.authDiscoveryError = null;
    this.macOsAuthSetups = [];
    this.macOsAuthPresetInfos = [];
    if (!trimmed) {
      this.isDiscoveringAuthSetups = false;
      this.useCustomAuth = false;
      return;
    }
    this.isDiscoveringAuthSetups = true;
    try {
      const presetInfos = await this.desktopShell.listMacOsPrintPresetsWithAuth(trimmed);
      const setups = presetInfos.map((info) => info.name);
      if (seq === this.authRefreshSeq) {
        this.macOsAuthPresetInfos = presetInfos;
        this.macOsAuthSetups = setups;
        if (this.macosPresetName.trim() && !setups.includes(this.macosPresetName.trim())) {
          this.useCustomAuth = true;
        } else if (
          setups.length > 0 &&
          (!this.macosPresetName.trim() || setups.includes(this.macosPresetName.trim()))
        ) {
          this.useCustomAuth = false;
        }
      }
    } catch (err) {
      if (seq === this.authRefreshSeq) {
        this.macOsAuthPresetInfos = [];
        this.macOsAuthSetups = [];
        this.authDiscoveryError = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (seq === this.authRefreshSeq) {
        this.isDiscoveringAuthSetups = false;
      }
    }
  };

  handleRefreshDiscovery = async (): Promise<void> => {
    await this.discoverMacOsPrinters();
    if (this.cupsQueue.trim()) {
      await this.refreshAuthSetupsForQueue(this.cupsQueue);
    }
  };

  openCreateForm = (template?: 'c458'): void => {
    this.hooks.captureFormTrigger?.();
    this.deletingPrinterId = null;
    this.deleteError = null;
    this.actionError = null;
    this.formMode = 'create';
    this.editingId = null;

    if (template === 'c458') {
      const c458Draft: PrinterDraft = {
        name: C458_STARTER_NAME,
        cupsQueue: C458_QUEUE,
        ippUri: C458_STARTER_IPP_URI,
        macosPresetName: '',
        driverDialect: 'konicaMinoltaC458',
        isDefault: this.printers.length === 0,
        maxCopiesText: '100',
        maxSheetsText: '500',
      };
      this.useCustomQueue = this.cupsQueues.length === 0 || !this.cupsQueues.includes(C458_QUEUE);
      this.useCustomAuth = false;
      this.advancedOpen = true;
      this.prefilledC458 = true;
      this.applyDraft(c458Draft);
      void this.refreshAuthSetupsForQueue(C458_QUEUE);
    } else {
      const nextDraft: PrinterDraft = {
        ...EMPTY_DRAFT,
        isDefault: this.printers.length === 0,
      };
      this.useCustomQueue = this.cupsQueues.length === 0;
      this.useCustomAuth = false;
      this.advancedOpen = false;
      this.prefilledC458 = false;
      this.applyDraft(nextDraft);
      void this.refreshAuthSetupsForQueue('');
    }
    void this.hooks.focusForm?.('scrollAndFirst');
  };

  applyC458StarterInsideForm = (): void => {
    this.name = C458_STARTER_NAME;
    this.cupsQueue = C458_QUEUE;
    this.ippUri = C458_STARTER_IPP_URI;
    this.driverDialect = 'konicaMinoltaC458';
    this.maxCopiesText = '100';
    this.maxSheetsText = '500';
    this.useCustomQueue = this.cupsQueues.length === 0 || !this.cupsQueues.includes(C458_QUEUE);
    this.advancedOpen = true;
    this.prefilledC458 = true;
    this.clearFieldErrors();
    this.clearFormTestState();
    void this.refreshAuthSetupsForQueue(C458_QUEUE);
  };

  private applyEditForm(printer: PrinterConfig): void {
    this.deletingPrinterId = null;
    this.deleteError = null;
    this.actionError = null;
    this.clearTestCacheForPrinter(printer.id);
    this.formMode = 'edit';
    this.editingId = printer.id;
    this.prefilledC458 = false;
    this.useCustomQueue =
      this.cupsQueues.length === 0 || !this.cupsQueues.includes(printer.cupsQueue);
    this.useCustomAuth = false;
    const preflightAuth = this.cardPreflights[printer.id]?.auth;
    this.advancedOpen = Boolean(
      preflightAuth && preflightAuth.status !== 'ready' && preflightAuth.status !== 'notRequired'
    );
    this.applyDraft({
      name: printer.name,
      cupsQueue: printer.cupsQueue,
      ippUri: printer.ippUri ?? '',
      macosPresetName: printer.macosPresetName ?? '',
      driverDialect: printer.driverDialect ?? 'genericCups',
      isDefault: this.printers.length <= 1 ? true : (printer.isDefault ?? false),
      maxCopiesText: String(printer.maxCopiesPerItem ?? 100),
      maxSheetsText: String(printer.maxTotalSheetsPerBatch ?? 500),
    });
    void this.refreshAuthSetupsForQueue(printer.cupsQueue);
    void this.hooks.focusForm?.('scrollAndFirst');
  }

  openEditForm = async (printer: PrinterConfig): Promise<void> => {
    this.hooks.captureFormTrigger?.();
    if (this.formMode !== null && this.isDirty) {
      this.confirmDiscardOpen = true;
      this.pendingActionAfterDiscard = { type: 'edit', printer };
      await this.hooks.focusForm?.('scrollAndDiscardCancel');
      return;
    }
    this.applyEditForm(printer);
  };

  forceDiscardForm = (): void => {
    this.formMode = null;
    this.editingId = null;
    this.prefilledC458 = false;
    this.advancedOpen = false;
    this.useCustomQueue = false;
    this.useCustomAuth = false;
    this.clearFieldErrors();
    this.clearFormTestState();
    this.confirmDiscardOpen = false;
    this.pendingActionAfterDiscard = null;
  };

  closeForm = async (restoreFocus = true): Promise<void> => {
    this.forceDiscardForm();
    if (!restoreFocus) {
      return;
    }
    await this.hooks.restoreFormTrigger?.();
  };

  requestCancelForm = async (): Promise<void> => {
    if (this.isDirty) {
      this.confirmDiscardOpen = true;
      this.pendingActionAfterDiscard = { type: 'close' };
      await this.hooks.focusForm?.('discardCancel');
      return;
    }
    await this.closeForm(true);
  };

  confirmDiscardFormChanges = async (): Promise<void> => {
    const action = this.pendingActionAfterDiscard;
    this.confirmDiscardOpen = false;
    this.pendingActionAfterDiscard = null;
    if (action?.type === 'delete') {
      this.forceDiscardForm();
      await this.openDeleteConfirm(action.printerId);
      return;
    }
    if (action?.type === 'edit') {
      const fresh = this.printers.find((p) => p.id === action.printer.id) ?? action.printer;
      this.applyEditForm(fresh);
      return;
    }
    await this.closeForm(true);
  };

  cancelDiscardPrompt = (): void => {
    this.confirmDiscardOpen = false;
    this.pendingActionAfterDiscard = null;
    void this.hooks.focusForm?.('first');
  };

  private async openDeleteConfirm(printerId: string): Promise<void> {
    this.deletingPrinterId = printerId;
    this.deleteError = null;
    await this.hooks.focusDeleteConfirm?.(printerId);
  }

  requestDelete = async (printer: PrinterConfig): Promise<void> => {
    this.hooks.captureDeleteTrigger?.();
    if (this.formMode !== null) {
      if (this.isDirty) {
        this.confirmDiscardOpen = true;
        this.pendingActionAfterDiscard = { type: 'delete', printerId: printer.id };
        await this.hooks.focusForm?.('scrollAndDiscardCancel');
        return;
      }
      this.forceDiscardForm();
    }
    await this.openDeleteConfirm(printer.id);
  };

  cancelDelete = async (restoreFocus = true): Promise<void> => {
    this.deletingPrinterId = null;
    this.deleteError = null;
    if (!restoreFocus) {
      return;
    }
    await this.hooks.restoreDeleteTrigger?.();
  };

  hasUnsavedChanges = (): boolean => this.formMode !== null && this.isDirty;

  handleEscape = (): boolean => {
    if (this.deletingPrinterId !== null) {
      if (!this.isDeleting) {
        void this.cancelDelete(true);
      }
      return true;
    }
    if (this.formMode !== null) {
      if (this.isSaving) {
        return true;
      }
      if (this.confirmDiscardOpen) {
        this.cancelDiscardPrompt();
        return true;
      }
      void this.requestCancelForm();
      return true;
    }
    return false;
  };

  handleQueueSelectChange = (value: string): void => {
    if (this.queueError) {
      this.queueError = null;
    }
    if (this.formError) {
      this.formError = null;
    }
    if (value === CUSTOM_QUEUE_SENTINEL) {
      this.useCustomQueue = true;
      this.cupsQueue = '';
      void this.refreshAuthSetupsForQueue('');
      void this.hooks.focusForm?.('queue');
      return;
    }
    this.useCustomQueue = false;
    this.cupsQueue = value;
    if (this.formMode === 'create' && !this.name.trim() && value) {
      this.name = formatFriendlyQueueName(value);
      if (this.nameError) {
        this.nameError = null;
      }
    }
    void this.refreshAuthSetupsForQueue(value);
  };

  handleQueueInput = (value: string): void => {
    this.cupsQueue = value;
    if (this.queueError) {
      this.queueError = null;
    }
    if (this.formError) {
      this.formError = null;
    }
  };

  handleNameInput = (value: string): void => {
    this.name = value;
    if (this.nameError) {
      this.nameError = null;
    }
    if (this.formError) {
      this.formError = null;
    }
  };

  handleDefaultChange = (checked: boolean): void => {
    if (!this.mustBeDefault) {
      this.isDefault = checked;
    }
  };

  handleAdvancedOpenChange = (open: boolean): void => {
    if (this.advancedOpen !== open) {
      this.advancedOpen = open;
    }
  };

  handleIppUriInput = (value: string): void => {
    this.ippUri = value;
    if (this.ippUriError) {
      this.ippUriError = null;
    }
    if (this.formError) {
      this.formError = null;
    }
    if (this.formTestStatus || this.formTestError) {
      this.clearFormTestState();
    }
  };

  handleAuthSelectChange = (value: string): void => {
    if (value === CUSTOM_AUTH_SENTINEL) {
      this.useCustomAuth = true;
      this.macosPresetName = '';
      void this.hooks.focusForm?.('auth');
      return;
    }
    this.useCustomAuth = false;
    this.macosPresetName = value;
  };

  handleAuthInput = (value: string): void => {
    this.macosPresetName = value;
  };

  handleDriverDialectChange = (dialect: DriverDialect): void => {
    this.driverDialect = dialect;
  };

  handleMaxCopiesInput = (value: string): void => {
    this.maxCopiesText = value;
    if (this.maxCopiesError) {
      this.maxCopiesError = null;
    }
    if (this.formError) {
      this.formError = null;
    }
  };

  handleMaxSheetsInput = (value: string): void => {
    this.maxSheetsText = value;
    if (this.maxSheetsError) {
      this.maxSheetsError = null;
    }
    if (this.formError) {
      this.formError = null;
    }
  };

  validateForm = async (): Promise<ValidatedPrinterForm | null> => {
    const trimmedName = this.name.trim();
    const trimmedQueue = this.cupsQueue.trim();
    const trimmedIpp = this.ippUri.trim();
    const trimmedAuth = this.macosPresetName.trim();

    let nextQueueError: string | null = null;
    if (!trimmedQueue) {
      nextQueueError = 'Choose a macOS printer or enter a queue name.';
    }

    let nextNameError: string | null = null;
    if (!trimmedName) {
      nextNameError = 'Enter a printer name.';
    }

    let nextIppError: string | null = null;
    if (trimmedIpp && !isValidIppUri(trimmedIpp)) {
      nextIppError = INVALID_IPP_URI_MESSAGE;
    }

    const copiesValidation = validateCopies(this.maxCopiesText);
    const nextCopiesError = copiesValidation.error;
    const parsedMaxCopies = copiesValidation.copies;

    const sheetsValidation = validateIntegerRange(this.maxSheetsText, 1, 10000, 500);
    const nextSheetsError = sheetsValidation.error;
    const parsedMaxSheets = sheetsValidation.value;

    this.queueError = nextQueueError;
    this.nameError = nextNameError;
    this.ippUriError = nextIppError;
    this.maxCopiesError = nextCopiesError;
    this.maxSheetsError = nextSheetsError;

    const hasAdvancedError = Boolean(nextIppError || nextCopiesError || nextSheetsError);
    if (hasAdvancedError && !this.advancedOpen) {
      this.advancedOpen = true;
    }

    if (nextQueueError) {
      await this.hooks.focusForm?.('first');
      return null;
    }
    if (nextNameError) {
      await this.hooks.focusForm?.('name');
      return null;
    }
    if (nextIppError) {
      await this.hooks.focusForm?.('ippUri');
      return null;
    }
    if (nextCopiesError) {
      await this.hooks.focusForm?.('maxCopies');
      return null;
    }
    if (nextSheetsError) {
      await this.hooks.focusForm?.('maxSheets');
      return null;
    }

    return {
      trimmedName,
      trimmedQueue,
      trimmedIppUri: trimmedIpp || null,
      trimmedAuth: trimmedAuth || null,
      parsedMaxCopies,
      parsedMaxSheets,
    };
  };

  saveForm = async (event?: SubmitEvent): Promise<boolean> => {
    event?.preventDefault();
    const validated = await this.validateForm();
    if (!validated) {
      return false;
    }

    const effectiveDefault = this.mustBeDefault ? true : this.isDefault;
    const targetId =
      this.formMode === 'edit' && this.editingId
        ? this.editingId
        : slugifyId(
            validated.trimmedName,
            this.printers.map((p) => p.id)
          );

    const nextPrinter: PrinterConfig = {
      id: targetId,
      name: validated.trimmedName,
      cupsQueue: validated.trimmedQueue,
      ippUri: validated.trimmedIppUri,
      macosPresetName: validated.trimmedAuth,
      driverDialect: this.driverDialect,
      isDefault: effectiveDefault,
      maxCopiesPerItem: validated.parsedMaxCopies,
      maxTotalSheetsPerBatch: validated.parsedMaxSheets,
    };

    const nextList =
      this.formMode === 'edit' && this.editingId
        ? this.printers.map((p) => {
            if (p.id === this.editingId) {
              return nextPrinter;
            }
            return nextPrinter.isDefault ? { ...p, isDefault: false } : p;
          })
        : [
            ...this.printers.map((p) => (nextPrinter.isDefault ? { ...p, isDefault: false } : p)),
            nextPrinter,
          ];

    this.formError = null;
    this.confirmDiscardOpen = false;
    this.pendingActionAfterDiscard = null;
    this.isSaving = true;
    const wasEdit = this.formMode === 'edit';
    try {
      this.printers = await this.desktopShell.savePrinters(nextList);
      void this.refreshCardPreflights(this.printers);
      this.clearTestCacheForPrinter(targetId);
      this.announceStatus(
        wasEdit ? `Saved “${nextPrinter.name}”.` : `Added “${nextPrinter.name}”.`,
        targetId
      );
      await this.closeForm(true);
      return true;
    } catch (err) {
      this.formError = err instanceof Error ? err.message : String(err);
      return false;
    } finally {
      this.isSaving = false;
    }
  };

  setDefault = async (printerId: string): Promise<boolean> => {
    const target = this.printers.find((p) => p.id === printerId);
    const nextList = this.printers.map((p) => ({ ...p, isDefault: p.id === printerId }));
    this.isSaving = true;
    this.actionError = null;
    try {
      this.printers = await this.desktopShell.savePrinters(nextList);
      if (target) {
        this.announceStatus(`“${target.name}” is now your Default printer.`, printerId);
      }
      return true;
    } catch (err) {
      this.actionError = err instanceof Error ? err.message : String(err);
      return false;
    } finally {
      this.isSaving = false;
    }
  };

  confirmDelete = async (): Promise<boolean> => {
    const target = this.deletingPrinter;
    if (!target) {
      return false;
    }
    const remaining = this.printers.filter((p) => p.id !== target.id);
    const promotedPrinter =
      target.isDefault && remaining.length > 0 ? { ...remaining[0], isDefault: true } : null;
    const nextList = promotedPrinter
      ? [promotedPrinter, ...remaining.slice(1).map((p) => ({ ...p, isDefault: false }))]
      : remaining;

    this.deleteError = null;
    this.isDeleting = true;
    try {
      this.printers = await this.desktopShell.savePrinters(nextList);
      this.clearTestCacheForPrinter(target.id);
      if (this.editingId === target.id) {
        this.forceDiscardForm();
      }
      this.deletingPrinterId = null;
      this.deleteError = null;
      if (promotedPrinter) {
        this.announceStatus(
          `Deleted “${target.name}”. “${promotedPrinter.name}” is now your Default printer.`,
          promotedPrinter.id
        );
      } else {
        this.announceStatus(`Deleted “${target.name}”.`);
      }
      await this.hooks.focusAddButton?.();
      return true;
    } catch (err) {
      this.deleteError = err instanceof Error ? err.message : String(err);
      return false;
    } finally {
      this.isDeleting = false;
    }
  };

  testConnection = async (printer: PrinterConfig): Promise<void> => {
    const seq = this.bumpCardTestSeq(printer.id);
    this.testingPrinterIds = { ...this.testingPrinterIds, [printer.id]: true };
    const nextErrors = { ...this.testErrors };
    delete nextErrors[printer.id];
    this.testErrors = nextErrors;
    try {
      const status = await this.desktopShell.getPrinterStatus(printer);
      if (this.cardTestSeq[printer.id] !== seq) {
        return;
      }
      this.testStatuses = { ...this.testStatuses, [printer.id]: status };
      this.testTimestamps = { ...this.testTimestamps, [printer.id]: 'Tested just now' };
    } catch (err) {
      if (this.cardTestSeq[printer.id] !== seq) {
        return;
      }
      const nextStatuses = { ...this.testStatuses };
      delete nextStatuses[printer.id];
      this.testStatuses = nextStatuses;
      this.testErrors = {
        ...this.testErrors,
        [printer.id]: err instanceof Error ? err.message : String(err),
      };
      this.testTimestamps = { ...this.testTimestamps, [printer.id]: 'Tested just now' };
    } finally {
      if (this.cardTestSeq[printer.id] === seq) {
        const nextTesting = { ...this.testingPrinterIds };
        delete nextTesting[printer.id];
        this.testingPrinterIds = nextTesting;
      }
    }
  };

  testFormConnection = async (): Promise<void> => {
    const trimmedIpp = this.ippUri.trim();
    if (!isValidIppUri(trimmedIpp)) {
      this.ippUriError = INVALID_IPP_URI_MESSAGE;
      this.advancedOpen = true;
      await this.hooks.focusForm?.('ippUri');
      return;
    }
    const seq = ++this.formTestSeq;
    this.isTestingForm = true;
    this.formTestError = null;
    this.formTestStatus = null;

    const candidate: PrinterConfig = {
      id: this.formMode === 'edit' && this.editingId ? this.editingId : 'preview-printer',
      name: this.name.trim() || formatFriendlyQueueName(this.cupsQueue.trim()) || 'Printer',
      cupsQueue: this.cupsQueue.trim() || 'preview',
      ippUri: trimmedIpp,
      macosPresetName: this.macosPresetName.trim() || null,
      driverDialect: this.driverDialect,
      isDefault: this.isDefault,
      maxCopiesPerItem: /^\d+$/.test(this.maxCopiesText.trim())
        ? Number(this.maxCopiesText.trim())
        : 100,
      maxTotalSheetsPerBatch: /^\d+$/.test(this.maxSheetsText.trim())
        ? Number(this.maxSheetsText.trim())
        : 500,
    };

    try {
      const status = await this.desktopShell.getPrinterStatus(candidate);
      if (seq === this.formTestSeq) {
        this.formTestStatus = status;
        this.formTestTimestamp = 'Tested just now';
      }
    } catch (err) {
      if (seq === this.formTestSeq) {
        this.formTestError = err instanceof Error ? err.message : String(err);
        this.formTestTimestamp = 'Tested just now';
      }
    } finally {
      if (seq === this.formTestSeq) {
        this.isTestingForm = false;
      }
    }
  };
}
