<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    ChevronRight,
    Info,
    Pencil,
    Plus,
    Printer,
    RefreshCw,
    Star,
    Trash2,
    Wifi,
    X,
    XCircle,
  } from 'lucide-svelte';
  import { onDestroy, tick } from 'svelte';
  import { useDesktopShell } from '$lib/context/appContext';
  import type {
    DriverDialect,
    MacOsPresetInfo,
    PresetAuthInspection,
    PrinterConfig,
    PrinterPreflightDiagnostics,
    PrinterStatus,
  } from '$lib/types';
  import { validateCopies, validateIntegerRange } from '$lib/utils/printValidation';
  import InlineConfirmBanner from './InlineConfirmBanner.svelte';
  import PrinterStatusBanner from './PrinterStatusBanner.svelte';
  import { tryUseSettingsTabGuard } from './SettingsModal.svelte';

  const desktopShell = useDesktopShell();
  const registerTabGuard = tryUseSettingsTabGuard();

  const CUSTOM_QUEUE_SENTINEL = '__custom_queue__';
  const CUSTOM_AUTH_SENTINEL = '__custom_auth__';
  const C458_QUEUE = 'KONICA_MINOLTA_bizhub_C458';

  type FormMode = 'create' | 'edit' | null;

  interface PrinterDraft {
    name: string;
    cupsQueue: string;
    ippUri: string;
    macosPresetName: string;
    driverDialect: DriverDialect;
    isDefault: boolean;
    maxCopiesText: string;
    maxSheetsText: string;
  }

  const EMPTY_DRAFT: PrinterDraft = {
    name: '',
    cupsQueue: '',
    ippUri: '',
    macosPresetName: '',
    driverDialect: 'genericCups',
    isDefault: false,
    maxCopiesText: '100',
    maxSheetsText: '500',
  };

  let printers = $state<PrinterConfig[]>([]);
  let cupsQueues = $state<string[]>([]);
  let macOsAuthSetups = $state<string[]>([]);
  let macOsAuthPresetInfos = $state<MacOsPresetInfo[]>([]);
  let cardPreflights = $state<Record<string, PrinterPreflightDiagnostics>>({});
  let isLoading = $state(true);
  let loadError = $state<string | null>(null);
  let actionError = $state<string | null>(null);

  let isDiscoveringPrinters = $state(false);
  let printerDiscoveryError = $state<string | null>(null);
  let isDiscoveringAuthSetups = $state(false);
  let authDiscoveryError = $state<string | null>(null);

  let formMode = $state<FormMode>(null);
  let editingId = $state<string | null>(null);
  let name = $state('');
  let cupsQueue = $state('');
  let useCustomQueue = $state(false);
  let ippUri = $state('');
  let macosPresetName = $state('');
  let useCustomAuth = $state(false);
  let driverDialect = $state<DriverDialect>('genericCups');
  let isDefault = $state(false);
  let maxCopiesText = $state('100');
  let maxSheetsText = $state('500');
  let baselineDraft = $state<PrinterDraft>({ ...EMPTY_DRAFT });
  let advancedOpen = $state(false);
  let prefilledC458 = $state(false);

  let nameError = $state<string | null>(null);
  let queueError = $state<string | null>(null);
  let ippUriError = $state<string | null>(null);
  let maxCopiesError = $state<string | null>(null);
  let maxSheetsError = $state<string | null>(null);
  let formError = $state<string | null>(null);
  let isSaving = $state(false);

  let confirmDiscardOpen = $state(false);
  let pendingActionAfterDiscard = $state<
    | { type: 'close' }
    | { type: 'delete'; printerId: string }
    | { type: 'edit'; printer: PrinterConfig }
    | null
  >(null);

  let deletingPrinterId = $state<string | null>(null);
  let deleteError = $state<string | null>(null);
  let isDeleting = $state(false);

  let statusMessage = $state<string | null>(null);
  let highlightedPrinterId = $state<string | null>(null);
  let statusTimer: ReturnType<typeof setTimeout> | null = null;
  let highlightTimer: ReturnType<typeof setTimeout> | null = null;

  let testingPrinterIds = $state<Record<string, boolean>>({});
  let testStatuses = $state<Record<string, PrinterStatus>>({});
  let testErrors = $state<Record<string, string>>({});
  let testTimestamps = $state<Record<string, string>>({});
  const cardTestSeq: Record<string, number> = {};

  let isTestingForm = $state(false);
  let formTestStatus = $state<PrinterStatus | null>(null);
  let formTestError = $state<string | null>(null);
  let formTestTimestamp = $state<string | null>(null);
  let formTestSeq = 0;

  let formEl = $state<HTMLFormElement | null>(null);
  let queueSelectEl = $state<HTMLSelectElement | null>(null);
  let queueInputEl = $state<HTMLInputElement | null>(null);
  let nameInputEl = $state<HTMLInputElement | null>(null);
  let ippUriInputEl = $state<HTMLInputElement | null>(null);
  let authInputEl = $state<HTMLInputElement | null>(null);
  let maxCopiesInputEl = $state<HTMLInputElement | null>(null);
  let maxSheetsInputEl = $state<HTMLInputElement | null>(null);
  let discardConfirmRef: InlineConfirmBanner | null = $state(null);
  let deleteConfirmRef: InlineConfirmBanner | null = $state(null);
  let headerAddBtnEl = $state<HTMLButtonElement | null>(null);
  let emptyAddBtnEl = $state<HTMLButtonElement | null>(null);

  let lastFormTriggerEl: HTMLElement | null = null;
  let lastDeleteTriggerEl: HTMLElement | null = null;

  const editingPrinter = $derived(
    editingId ? (printers.find((p) => p.id === editingId) ?? null) : null
  );

  const deletingPrinter = $derived(
    deletingPrinterId ? (printers.find((p) => p.id === deletingPrinterId) ?? null) : null
  );

  const nextDefaultAfterDelete = $derived.by(() => {
    if (!deletingPrinter || !deletingPrinter.isDefault) {
      return null;
    }
    return printers.find((p) => p.id !== deletingPrinter.id) ?? null;
  });

  const hasC458Configured = $derived(printers.some((p) => p.cupsQueue === C458_QUEUE));

  const mustBeDefault = $derived(
    (formMode === 'create' && printers.length === 0) ||
      (formMode === 'edit' && printers.length <= 1)
  );

  const duplicateQueuePrinter = $derived.by(() => {
    const trimmed = cupsQueue.trim();
    if (!trimmed) {
      return null;
    }
    return printers.find((p) => p.id !== editingId && p.cupsQueue === trimmed) ?? null;
  });

  const hasValidFormIppUri = $derived(isValidIppUri(ippUri));

  const formAuthDiagnostic = $derived.by<PresetAuthInspection | null>(() => {
    if (driverDialect !== 'konicaMinoltaC458') {
      return null;
    }
    const trimmedPreset = macosPresetName.trim();
    const readyNames = macOsAuthPresetInfos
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

    const found = macOsAuthPresetInfos.find((p) => p.name === trimmedPreset);
    if (found) {
      const fixHints = [...(found.auth.fixHints ?? [])];
      if (found.auth.status !== 'ready' && readyNames.length > 0) {
        fixHints.unshift(
          `Switch to a working preset in the dropdown above: ${readyNames.map((n) => `'${n}'`).join(', ')}.`
        );
      }
      return { ...found.auth, fixHints };
    }

    if (!isDiscoveringAuthSetups && cupsQueue.trim()) {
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
        summary: `Preset '${trimmedPreset}' was not found for printer queue '${cupsQueue.trim()}'.`,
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

  const isDirty = $derived.by(() => {
    if (formMode === null) {
      return false;
    }
    return (
      name.trim() !== baselineDraft.name.trim() ||
      cupsQueue.trim() !== baselineDraft.cupsQueue.trim() ||
      ippUri.trim() !== baselineDraft.ippUri.trim() ||
      macosPresetName.trim() !== baselineDraft.macosPresetName.trim() ||
      driverDialect !== baselineDraft.driverDialect ||
      isDefault !== baselineDraft.isDefault ||
      maxCopiesText.trim() !== baselineDraft.maxCopiesText.trim() ||
      maxSheetsText.trim() !== baselineDraft.maxSheetsText.trim()
    );
  });

  function formatFriendlyQueueName(queue: string): string {
    return queue.replace(/_/g, ' ').replace(/\s+/g, ' ').trim();
  }

  function isValidIppUri(value: string): boolean {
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

  function bumpCardTestSeq(printerId: string): number {
    const next = (cardTestSeq[printerId] ?? 0) + 1;
    cardTestSeq[printerId] = next;
    return next;
  }

  function clearTestCacheForPrinter(printerId: string) {
    bumpCardTestSeq(printerId);
    if (printerId in testingPrinterIds) {
      const next = { ...testingPrinterIds };
      delete next[printerId];
      testingPrinterIds = next;
    }
    if (printerId in testStatuses) {
      const next = { ...testStatuses };
      delete next[printerId];
      testStatuses = next;
    }
    if (printerId in testErrors) {
      const next = { ...testErrors };
      delete next[printerId];
      testErrors = next;
    }
    if (printerId in testTimestamps) {
      const next = { ...testTimestamps };
      delete next[printerId];
      testTimestamps = next;
    }
  }

  function clearFormTestState() {
    formTestSeq += 1;
    isTestingForm = false;
    formTestStatus = null;
    formTestError = null;
    formTestTimestamp = null;
  }

  function announceStatus(message: string, printerId?: string) {
    statusMessage = message;
    if (statusTimer) {
      clearTimeout(statusTimer);
    }
    statusTimer = setTimeout(() => {
      statusMessage = null;
      statusTimer = null;
    }, 4500);

    if (highlightTimer) {
      clearTimeout(highlightTimer);
      highlightTimer = null;
    }
    if (printerId) {
      highlightedPrinterId = printerId;
      highlightTimer = setTimeout(() => {
        highlightedPrinterId = null;
        highlightTimer = null;
      }, 2400);
    }
  }

  async function discoverMacOsPrinters() {
    isDiscoveringPrinters = true;
    printerDiscoveryError = null;
    try {
      const loadedQueues = await desktopShell.listCupsQueues();
      cupsQueues = loadedQueues;
      if (formMode !== null) {
        if (loadedQueues.length === 0) {
          useCustomQueue = true;
        } else if (cupsQueue.trim() && loadedQueues.includes(cupsQueue.trim())) {
          useCustomQueue = false;
        }
      }
    } catch (err) {
      printerDiscoveryError = err instanceof Error ? err.message : String(err);
    } finally {
      isDiscoveringPrinters = false;
    }
  }

  let cardPreflightSeq = 0;

  async function refreshCardPreflights(list: PrinterConfig[]) {
    const seq = ++cardPreflightSeq;
    if (list.length === 0) {
      cardPreflights = {};
      return;
    }
    const results = await Promise.allSettled(
      list.map(async (printer) => ({
        id: printer.id,
        diag: await desktopShell.inspectPrinterPreflight(printer),
      }))
    );
    if (seq !== cardPreflightSeq) {
      return;
    }
    const next: Record<string, PrinterPreflightDiagnostics> = {};
    for (const res of results) {
      if (res.status === 'fulfilled') {
        next[res.value.id] = res.value.diag;
      }
    }
    cardPreflights = next;
  }

  async function loadInitialData() {
    isLoading = true;
    loadError = null;
    actionError = null;
    isDiscoveringPrinters = true;
    printerDiscoveryError = null;

    const [printersResult, queuesResult] = await Promise.allSettled([
      desktopShell.listPrinters(),
      desktopShell.listCupsQueues(),
    ]);

    if (printersResult.status === 'fulfilled') {
      printers = printersResult.value;
      void refreshCardPreflights(printersResult.value);
    } else {
      loadError =
        printersResult.reason instanceof Error
          ? printersResult.reason.message
          : String(printersResult.reason);
    }

    if (queuesResult.status === 'fulfilled') {
      cupsQueues = queuesResult.value;
    } else {
      cupsQueues = [];
      printerDiscoveryError =
        queuesResult.reason instanceof Error
          ? queuesResult.reason.message
          : String(queuesResult.reason);
    }

    isDiscoveringPrinters = false;
    isLoading = false;
  }

  $effect(() => {
    void loadInitialData();
  });

  $effect(() => {
    if (!registerTabGuard) {
      return;
    }
    return registerTabGuard({
      handleEscape,
      hasUnsavedChanges: () => formMode !== null && isDirty,
      discardUnsavedChanges: forceDiscardForm,
    });
  });

  onDestroy(() => {
    if (statusTimer) {
      clearTimeout(statusTimer);
    }
    if (highlightTimer) {
      clearTimeout(highlightTimer);
    }
  });

  let authRefreshSeq = 0;

  async function refreshAuthSetupsForQueue(queue: string) {
    const seq = ++authRefreshSeq;
    const trimmed = queue.trim();
    authDiscoveryError = null;
    macOsAuthSetups = [];
    macOsAuthPresetInfos = [];
    if (!trimmed) {
      isDiscoveringAuthSetups = false;
      useCustomAuth = false;
      return;
    }
    isDiscoveringAuthSetups = true;
    try {
      const presetInfos = await desktopShell.listMacOsPrintPresetsWithAuth(trimmed);
      const setups = presetInfos.map((info) => info.name);
      if (seq === authRefreshSeq) {
        macOsAuthPresetInfos = presetInfos;
        macOsAuthSetups = setups;
        if (macosPresetName.trim() && !setups.includes(macosPresetName.trim())) {
          useCustomAuth = true;
        } else if (setups.length > 0 && (!macosPresetName.trim() || setups.includes(macosPresetName.trim()))) {
          useCustomAuth = false;
        }
      }
    } catch (err) {
      if (seq === authRefreshSeq) {
        macOsAuthPresetInfos = [];
        macOsAuthSetups = [];
        authDiscoveryError = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (seq === authRefreshSeq) {
        isDiscoveringAuthSetups = false;
      }
    }
  }

  async function handleRefreshDiscovery() {
    await discoverMacOsPrinters();
    if (cupsQueue.trim()) {
      await refreshAuthSetupsForQueue(cupsQueue);
    }
  }

  function captureActiveElement(): HTMLElement | null {
    return document.activeElement instanceof HTMLElement ? document.activeElement : null;
  }

  function clearFieldErrors() {
    nameError = null;
    queueError = null;
    ippUriError = null;
    maxCopiesError = null;
    maxSheetsError = null;
    formError = null;
  }

  function applyDraft(draft: PrinterDraft) {
    name = draft.name;
    cupsQueue = draft.cupsQueue;
    ippUri = draft.ippUri;
    macosPresetName = draft.macosPresetName;
    driverDialect = draft.driverDialect;
    isDefault = draft.isDefault;
    maxCopiesText = draft.maxCopiesText;
    maxSheetsText = draft.maxSheetsText;
    baselineDraft = { ...draft };
    clearFieldErrors();
    clearFormTestState();
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
  }

  async function focusAndScrollForm() {
    await tick();
    formEl?.scrollIntoView?.({ block: 'nearest' });
    if (cupsQueues.length > 0 && !useCustomQueue && queueSelectEl) {
      queueSelectEl.focus();
    } else if (queueInputEl) {
      queueInputEl.focus();
    } else {
      nameInputEl?.focus();
    }
  }

  function openCreateForm(template?: 'c458') {
    lastFormTriggerEl = captureActiveElement();
    deletingPrinterId = null;
    deleteError = null;
    actionError = null;
    formMode = 'create';
    editingId = null;

    if (template === 'c458') {
      const c458Draft: PrinterDraft = {
        name: 'KONICA MINOLTA bizhub C458',
        cupsQueue: C458_QUEUE,
        ippUri: 'http://192.168.48.255:631/ipp',
        macosPresetName: '',
        driverDialect: 'konicaMinoltaC458',
        isDefault: printers.length === 0,
        maxCopiesText: '100',
        maxSheetsText: '500',
      };
      useCustomQueue = cupsQueues.length === 0 || !cupsQueues.includes(C458_QUEUE);
      useCustomAuth = false;
      advancedOpen = true;
      prefilledC458 = true;
      applyDraft(c458Draft);
      void refreshAuthSetupsForQueue(C458_QUEUE);
    } else {
      const nextDraft: PrinterDraft = {
        ...EMPTY_DRAFT,
        isDefault: printers.length === 0,
      };
      useCustomQueue = cupsQueues.length === 0;
      useCustomAuth = false;
      advancedOpen = false;
      prefilledC458 = false;
      applyDraft(nextDraft);
      void refreshAuthSetupsForQueue('');
    }
    void focusAndScrollForm();
  }

  function applyC458StarterInsideForm() {
    name = 'KONICA MINOLTA bizhub C458';
    cupsQueue = C458_QUEUE;
    ippUri = 'http://192.168.48.255:631/ipp';
    driverDialect = 'konicaMinoltaC458';
    maxCopiesText = '100';
    maxSheetsText = '500';
    useCustomQueue = cupsQueues.length === 0 || !cupsQueues.includes(C458_QUEUE);
    advancedOpen = true;
    prefilledC458 = true;
    clearFieldErrors();
    clearFormTestState();
    void refreshAuthSetupsForQueue(C458_QUEUE);
  }

  function applyEditForm(printer: PrinterConfig) {
    deletingPrinterId = null;
    deleteError = null;
    actionError = null;
    clearTestCacheForPrinter(printer.id);
    formMode = 'edit';
    editingId = printer.id;
    prefilledC458 = false;
    useCustomQueue = cupsQueues.length === 0 || !cupsQueues.includes(printer.cupsQueue);
    useCustomAuth = false;
    const preflightAuth = cardPreflights[printer.id]?.auth;
    advancedOpen = Boolean(
      preflightAuth && preflightAuth.status !== 'ready' && preflightAuth.status !== 'notRequired'
    );
    applyDraft({
      name: printer.name,
      cupsQueue: printer.cupsQueue,
      ippUri: printer.ippUri ?? '',
      macosPresetName: printer.macosPresetName ?? '',
      driverDialect: printer.driverDialect ?? 'genericCups',
      isDefault: printers.length <= 1 ? true : (printer.isDefault ?? false),
      maxCopiesText: String(printer.maxCopiesPerItem ?? 100),
      maxSheetsText: String(printer.maxTotalSheetsPerBatch ?? 500),
    });
    void refreshAuthSetupsForQueue(printer.cupsQueue);
    void focusAndScrollForm();
  }

  async function openEditForm(printer: PrinterConfig) {
    lastFormTriggerEl = captureActiveElement();
    if (formMode !== null && isDirty) {
      confirmDiscardOpen = true;
      pendingActionAfterDiscard = { type: 'edit', printer };
      await tick();
      formEl?.scrollIntoView?.({ block: 'nearest' });
      discardConfirmRef?.focusCancel();
      return;
    }
    applyEditForm(printer);
  }

  function forceDiscardForm() {
    formMode = null;
    editingId = null;
    prefilledC458 = false;
    advancedOpen = false;
    useCustomQueue = false;
    useCustomAuth = false;
    clearFieldErrors();
    clearFormTestState();
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
  }

  async function closeForm(restoreFocus = true) {
    forceDiscardForm();
    if (!restoreFocus) {
      return;
    }
    await tick();
    if (lastFormTriggerEl?.isConnected) {
      lastFormTriggerEl.focus();
    } else if (headerAddBtnEl?.isConnected) {
      headerAddBtnEl.focus();
    } else if (emptyAddBtnEl?.isConnected) {
      emptyAddBtnEl.focus();
    }
  }

  async function requestCancelForm() {
    if (isDirty) {
      confirmDiscardOpen = true;
      pendingActionAfterDiscard = { type: 'close' };
      await tick();
      discardConfirmRef?.focusCancel();
      return;
    }
    await closeForm(true);
  }

  async function confirmDiscardFormChanges() {
    const action = pendingActionAfterDiscard;
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
    if (action?.type === 'delete') {
      forceDiscardForm();
      await openDeleteConfirm(action.printerId);
      return;
    }
    if (action?.type === 'edit') {
      const fresh = printers.find((p) => p.id === action.printer.id) ?? action.printer;
      applyEditForm(fresh);
      return;
    }
    await closeForm(true);
  }

  function cancelDiscardPrompt() {
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
    if (cupsQueues.length > 0 && !useCustomQueue && queueSelectEl) {
      queueSelectEl.focus();
    } else if (queueInputEl) {
      queueInputEl.focus();
    } else {
      nameInputEl?.focus();
    }
  }

  async function openDeleteConfirm(printerId: string) {
    deletingPrinterId = printerId;
    deleteError = null;
    await tick();
    deleteConfirmRef?.scrollIntoView();
    deleteConfirmRef?.focusCancel();
  }

  async function requestDelete(printer: PrinterConfig) {
    lastDeleteTriggerEl = captureActiveElement();
    if (formMode !== null) {
      if (isDirty) {
        confirmDiscardOpen = true;
        pendingActionAfterDiscard = { type: 'delete', printerId: printer.id };
        await tick();
        formEl?.scrollIntoView?.({ block: 'nearest' });
        discardConfirmRef?.focusCancel();
        return;
      }
      forceDiscardForm();
    }
    await openDeleteConfirm(printer.id);
  }

  async function cancelDelete(restoreFocus = true) {
    deletingPrinterId = null;
    deleteError = null;
    if (!restoreFocus) {
      return;
    }
    await tick();
    if (lastDeleteTriggerEl?.isConnected) {
      lastDeleteTriggerEl.focus();
    }
  }

  function handleEscape(): boolean {
    if (deletingPrinterId !== null) {
      if (!isDeleting) {
        void cancelDelete(true);
      }
      return true;
    }
    if (formMode !== null) {
      if (isSaving) {
        return true;
      }
      if (confirmDiscardOpen) {
        cancelDiscardPrompt();
        return true;
      }
      void requestCancelForm();
      return true;
    }
    return false;
  }

  function handleQueueSelectChange(value: string) {
    if (queueError) {
      queueError = null;
    }
    if (formError) {
      formError = null;
    }
    if (value === CUSTOM_QUEUE_SENTINEL) {
      useCustomQueue = true;
      cupsQueue = '';
      void refreshAuthSetupsForQueue('');
      void tick().then(() => queueInputEl?.focus());
      return;
    }
    useCustomQueue = false;
    cupsQueue = value;
    if (formMode === 'create' && !name.trim() && value) {
      name = formatFriendlyQueueName(value);
      if (nameError) {
        nameError = null;
      }
    }
    void refreshAuthSetupsForQueue(value);
  }

  function handleAuthSelectChange(value: string) {
    if (value === CUSTOM_AUTH_SENTINEL) {
      useCustomAuth = true;
      macosPresetName = '';
      void tick().then(() => authInputEl?.focus());
      return;
    }
    useCustomAuth = false;
    macosPresetName = value;
  }

  function slugifyId(rawName: string): string {
    const base = rawName
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 32);
    const prefix = base || 'printer';
    const existing = new Set(printers.map((p) => p.id));
    if (!existing.has(prefix)) {
      return prefix;
    }
    let suffix = 2;
    while (existing.has(`${prefix}-${suffix}`)) {
      suffix += 1;
    }
    return `${prefix}-${suffix}`;
  }

  async function validateForm(): Promise<{
    trimmedName: string;
    trimmedQueue: string;
    trimmedIppUri: string | null;
    trimmedAuth: string | null;
    parsedMaxCopies: number;
    parsedMaxSheets: number;
  } | null> {
    const trimmedName = name.trim();
    const trimmedQueue = cupsQueue.trim();
    const trimmedIpp = ippUri.trim();
    const trimmedAuth = macosPresetName.trim();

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
      nextIppError = 'Enter an address starting with http://, https://, ipp://, or ipps://.';
    }

    const copiesValidation = validateCopies(maxCopiesText);
    const nextCopiesError = copiesValidation.error;
    const parsedMaxCopies = copiesValidation.copies;

    const sheetsValidation = validateIntegerRange(maxSheetsText, 1, 10000, 500);
    const nextSheetsError = sheetsValidation.error;
    const parsedMaxSheets = sheetsValidation.value;

    queueError = nextQueueError;
    nameError = nextNameError;
    ippUriError = nextIppError;
    maxCopiesError = nextCopiesError;
    maxSheetsError = nextSheetsError;

    const hasAdvancedError = Boolean(nextIppError || nextCopiesError || nextSheetsError);
    if (hasAdvancedError && !advancedOpen) {
      advancedOpen = true;
      await tick();
    }

    if (nextQueueError) {
      if (cupsQueues.length > 0 && !useCustomQueue && queueSelectEl) {
        queueSelectEl.focus();
      } else {
        queueInputEl?.focus();
      }
      return null;
    }
    if (nextNameError) {
      nameInputEl?.focus();
      return null;
    }
    if (nextIppError) {
      ippUriInputEl?.focus();
      return null;
    }
    if (nextCopiesError) {
      maxCopiesInputEl?.focus();
      return null;
    }
    if (nextSheetsError) {
      maxSheetsInputEl?.focus();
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
  }

  async function handleSaveForm(event: SubmitEvent) {
    event.preventDefault();
    const validated = await validateForm();
    if (!validated) {
      return;
    }

    const effectiveDefault = mustBeDefault ? true : isDefault;
    const targetId = formMode === 'edit' && editingId ? editingId : slugifyId(validated.trimmedName);

    const nextPrinter: PrinterConfig = {
      id: targetId,
      name: validated.trimmedName,
      cupsQueue: validated.trimmedQueue,
      ippUri: validated.trimmedIppUri,
      macosPresetName: validated.trimmedAuth,
      driverDialect,
      isDefault: effectiveDefault,
      maxCopiesPerItem: validated.parsedMaxCopies,
      maxTotalSheetsPerBatch: validated.parsedMaxSheets,
    };

    const nextList =
      formMode === 'edit' && editingId
        ? printers.map((p) => {
            if (p.id === editingId) {
              return nextPrinter;
            }
            return nextPrinter.isDefault ? { ...p, isDefault: false } : p;
          })
        : [
            ...printers.map((p) => (nextPrinter.isDefault ? { ...p, isDefault: false } : p)),
            nextPrinter,
          ];

    formError = null;
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
    isSaving = true;
    const wasEdit = formMode === 'edit';
    try {
      printers = await desktopShell.savePrinters(nextList);
      void refreshCardPreflights(printers);
      clearTestCacheForPrinter(targetId);
      announceStatus(
        wasEdit ? `Saved “${nextPrinter.name}”.` : `Added “${nextPrinter.name}”.`,
        targetId
      );
      await closeForm(true);
    } catch (err) {
      formError = err instanceof Error ? err.message : String(err);
    } finally {
      isSaving = false;
    }
  }

  async function handleSetDefault(printerId: string) {
    const target = printers.find((p) => p.id === printerId);
    const nextList = printers.map((p) => ({ ...p, isDefault: p.id === printerId }));
    isSaving = true;
    actionError = null;
    try {
      printers = await desktopShell.savePrinters(nextList);
      if (target) {
        announceStatus(`“${target.name}” is now your Default printer.`, printerId);
      }
    } catch (err) {
      actionError = err instanceof Error ? err.message : String(err);
    } finally {
      isSaving = false;
    }
  }

  async function handleConfirmDelete() {
    const target = deletingPrinter;
    if (!target) {
      return;
    }
    const remaining = printers.filter((p) => p.id !== target.id);
    const promotedPrinter =
      target.isDefault && remaining.length > 0 ? { ...remaining[0], isDefault: true } : null;
    const nextList = promotedPrinter
      ? [promotedPrinter, ...remaining.slice(1).map((p) => ({ ...p, isDefault: false }))]
      : remaining;

    deleteError = null;
    isDeleting = true;
    try {
      printers = await desktopShell.savePrinters(nextList);
      clearTestCacheForPrinter(target.id);
      if (editingId === target.id) {
        forceDiscardForm();
      }
      deletingPrinterId = null;
      deleteError = null;
      if (promotedPrinter) {
        announceStatus(
          `Deleted “${target.name}”. “${promotedPrinter.name}” is now your Default printer.`,
          promotedPrinter.id
        );
      } else {
        announceStatus(`Deleted “${target.name}”.`);
      }
      await tick();
      if (headerAddBtnEl?.isConnected) {
        headerAddBtnEl.focus();
      } else if (emptyAddBtnEl?.isConnected) {
        emptyAddBtnEl.focus();
      }
    } catch (err) {
      deleteError = err instanceof Error ? err.message : String(err);
    } finally {
      isDeleting = false;
    }
  }

  async function handleTestConnection(printer: PrinterConfig) {
    const seq = bumpCardTestSeq(printer.id);
    testingPrinterIds = { ...testingPrinterIds, [printer.id]: true };
    const nextErrors = { ...testErrors };
    delete nextErrors[printer.id];
    testErrors = nextErrors;
    try {
      const status = await desktopShell.getPrinterStatus(printer);
      if (cardTestSeq[printer.id] !== seq) {
        return;
      }
      testStatuses = { ...testStatuses, [printer.id]: status };
      testTimestamps = { ...testTimestamps, [printer.id]: 'Tested just now' };
    } catch (err) {
      if (cardTestSeq[printer.id] !== seq) {
        return;
      }
      const nextStatuses = { ...testStatuses };
      delete nextStatuses[printer.id];
      testStatuses = nextStatuses;
      testErrors = {
        ...testErrors,
        [printer.id]: err instanceof Error ? err.message : String(err),
      };
      testTimestamps = { ...testTimestamps, [printer.id]: 'Tested just now' };
    } finally {
      if (cardTestSeq[printer.id] === seq) {
        const nextTesting = { ...testingPrinterIds };
        delete nextTesting[printer.id];
        testingPrinterIds = nextTesting;
      }
    }
  }

  async function handleTestFormConnection() {
    const trimmedIpp = ippUri.trim();
    if (!isValidIppUri(trimmedIpp)) {
      ippUriError = 'Enter an address starting with http://, https://, ipp://, or ipps://.';
      advancedOpen = true;
      await tick();
      ippUriInputEl?.focus();
      return;
    }
    const seq = ++formTestSeq;
    isTestingForm = true;
    formTestError = null;
    formTestStatus = null;

    const candidate: PrinterConfig = {
      id: formMode === 'edit' && editingId ? editingId : 'preview-printer',
      name: name.trim() || formatFriendlyQueueName(cupsQueue.trim()) || 'Printer',
      cupsQueue: cupsQueue.trim() || 'preview',
      ippUri: trimmedIpp,
      macosPresetName: macosPresetName.trim() || null,
      driverDialect,
      isDefault,
      maxCopiesPerItem: /^\d+$/.test(maxCopiesText.trim()) ? Number(maxCopiesText.trim()) : 100,
      maxTotalSheetsPerBatch: /^\d+$/.test(maxSheetsText.trim())
        ? Number(maxSheetsText.trim())
        : 500,
    };

    try {
      const status = await desktopShell.getPrinterStatus(candidate);
      if (seq === formTestSeq) {
        formTestStatus = status;
        formTestTimestamp = 'Tested just now';
      }
    } catch (err) {
      if (seq === formTestSeq) {
        formTestError = err instanceof Error ? err.message : String(err);
        formTestTimestamp = 'Tested just now';
      }
    } finally {
      if (seq === formTestSeq) {
        isTestingForm = false;
      }
    }
  }
</script>

<div class="space-y-5" data-testid="printers-settings">
  <div class="flex items-start justify-between gap-4">
    <div class="min-w-0">
      <h3 class="text-sm font-semibold text-slate-900">Local Printers</h3>
      <p class="mt-1 text-xs leading-relaxed text-slate-500">
        Saved on this Mac only (kept out of your portable Vault folder) so your Lessons stay
        device-independent.
      </p>
    </div>
    {#if formMode === null && !isLoading && printers.length > 0}
      <button
        bind:this={headerAddBtnEl}
        type="button"
        onclick={() => openCreateForm()}
        class="lv-press inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>Add Printer</span>
      </button>
    {/if}
  </div>

  {#if statusMessage}
    <div
      role="status"
      aria-live="polite"
      data-testid="printer-status-banner"
      class="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs font-medium text-emerald-900"
    >
      <CheckCircle2 class="h-4 w-4 shrink-0 text-emerald-600" />
      <span>{statusMessage}</span>
    </div>
  {/if}

  {#if actionError}
    <div
      role="alert"
      class="flex items-start justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-900"
    >
      <div class="flex items-start gap-2">
        <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-rose-600" />
        <span>{actionError}</span>
      </div>
      <button
        type="button"
        aria-label="Dismiss error"
        onclick={() => (actionError = null)}
        class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-rose-700 transition hover:bg-rose-100 hover:text-rose-950 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1"
      >
        <X class="h-3.5 w-3.5" />
      </button>
    </div>
  {/if}

  {#if loadError && printers.length > 0}
    <div
      role="alert"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-900"
    >
      <span>Couldn&rsquo;t refresh saved printers: {loadError}</span>
      <button
        type="button"
        onclick={() => void loadInitialData()}
        class="lv-press rounded-lg border border-rose-300 bg-white px-2.5 py-1 text-xs font-medium text-rose-900 transition hover:bg-rose-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1"
      >
        Try Again
      </button>
    </div>
  {/if}

  {#if formMode !== null}
    <form
      bind:this={formEl}
      novalidate
      onsubmit={handleSaveForm}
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
            onclick={applyC458StarterInsideForm}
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
              onclick={() => void handleRefreshDiscovery()}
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
              onchange={(e) => handleQueueSelectChange(e.currentTarget.value)}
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
              bind:value={cupsQueue}
              oninput={() => {
                if (queueError) {
                  queueError = null;
                }
                if (formError) {
                  formError = null;
                }
              }}
              onchange={() => void refreshAuthSetupsForQueue(cupsQueue)}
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
            bind:value={name}
            oninput={() => {
              if (nameError) {
                nameError = null;
              }
              if (formError) {
                formError = null;
              }
            }}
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
                    isDefault = e.currentTarget.checked;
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
              onclick={() => void handleTestFormConnection()}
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
            onDismiss={clearFormTestState}
            class="mt-2.5"
          />
        {/if}
      </div>

      <!-- Tier 2: Progressive disclosure for Advanced & Safety Limits -->
      <details
        bind:open={advancedOpen}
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
              bind:value={ippUri}
              oninput={() => {
                if (ippUriError) {
                  ippUriError = null;
                }
                if (formError) {
                  formError = null;
                }
                if (formTestStatus || formTestError) {
                  clearFormTestState();
                }
              }}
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
                  onchange={(e) => handleAuthSelectChange(e.currentTarget.value)}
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
                  bind:value={macosPresetName}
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
                bind:value={driverDialect}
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
                  oninput={(e) => {
                    maxCopiesText = e.currentTarget.value;
                    if (maxCopiesError) {
                      maxCopiesError = null;
                    }
                    if (formError) {
                      formError = null;
                    }
                  }}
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
                  oninput={(e) => {
                    maxSheetsText = e.currentTarget.value;
                    if (maxSheetsError) {
                      maxSheetsError = null;
                    }
                    if (formError) {
                      formError = null;
                    }
                  }}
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
          onCancel={cancelDiscardPrompt}
          onConfirm={() => void confirmDiscardFormChanges()}
        >
          Discard unsaved changes to this printer?
        </InlineConfirmBanner>
      {:else}
        <div class="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            disabled={isSaving}
            onclick={() => void requestCancelForm()}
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
  {/if}

  {#if isLoading}
    <p role="status" aria-live="polite" class="py-6 text-center text-xs text-slate-500">
      Loading printers…
    </p>
  {:else if loadError && printers.length === 0}
    <div
      role="alert"
      data-testid="printers-load-error"
      class="flex flex-col items-center justify-center rounded-xl border border-rose-200 bg-rose-50/70 px-6 py-8 text-center"
    >
      <XCircle class="h-7 w-7 text-rose-600" />
      <p class="mt-2.5 text-sm font-semibold text-rose-950">
        Couldn&rsquo;t load your saved printers.
      </p>
      <p class="mt-1 max-w-md break-words text-xs text-rose-800">{loadError}</p>
      <button
        type="button"
        onclick={() => void loadInitialData()}
        class="lv-press mt-4 inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <RefreshCw class="h-3.5 w-3.5" />
        <span>Try Again</span>
      </button>
    </div>
  {:else if printers.length === 0 && formMode === null}
    <div
      data-testid="printers-empty-state"
      class="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-200 bg-slate-50/50 px-6 py-8 text-center"
    >
      <Printer class="h-7 w-7 text-slate-400" />
      <p class="mt-2.5 text-sm font-semibold text-slate-800">No printers configured yet</p>
      <p class="mt-1 max-w-md text-xs leading-relaxed text-slate-600">
        Add a printer installed on this Mac to send Lessons and Assets directly from Cubby.
      </p>
      <div class="mt-4 flex flex-wrap items-center justify-center gap-2">
        <button
          bind:this={emptyAddBtnEl}
          type="button"
          onclick={() => openCreateForm()}
          class="lv-press inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
        >
          <Plus class="h-3.5 w-3.5" />
          <span>Add Printer</span>
        </button>
        <button
          type="button"
          onclick={() => openCreateForm('c458')}
          class="lv-press inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
        >
          <Printer class="h-3.5 w-3.5 text-slate-500" />
          <span>Quick-fill Konica Minolta C458</span>
        </button>
      </div>
    </div>
  {:else if printers.length > 0}
    <ul class="space-y-3" data-testid="printers-list">
      {#each printers as printer (printer.id)}
        {@const status = testStatuses[printer.id]}
        {@const testError = testErrors[printer.id]}
        {@const testTimestamp = testTimestamps[printer.id]}
        {@const isTesting = Boolean(testingPrinterIds[printer.id])}
        {@const isEditingCard = formMode === 'edit' && editingId === printer.id}
        {@const isDeletingCard = deletingPrinter?.id === printer.id}
        {@const isHighlightedCard = highlightedPrinterId === printer.id}
        {@const friendlyQueue = formatFriendlyQueueName(printer.cupsQueue)}
        {@const preflight = cardPreflights[printer.id]}
        {@const authProblem =
          preflight &&
          preflight.auth.status !== 'ready' &&
          preflight.auth.status !== 'notRequired'
            ? preflight.auth
            : null}
        {@const queueProblem =
          preflight?.cupsQueue && (preflight.cupsQueue.blockingErrors?.length ?? 0) > 0
            ? preflight.cupsQueue
            : null}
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
                  onclick={() => void handleTestConnection(printer)}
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
                  onclick={() => void handleSetDefault(printer.id)}
                  class="lv-press rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
                >
                  Set Default
                </button>
              {/if}
              <button
                type="button"
                aria-label="Edit {printer.name}"
                title="Edit printer"
                onclick={() => void openEditForm(printer)}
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
                onclick={() => void requestDelete(printer)}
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
                    onclick={() => void openEditForm(printer)}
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
              onDismiss={() => clearTestCacheForPrinter(printer.id)}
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
              onDismissError={() => (deleteError = null)}
              onCancel={() => void cancelDelete(true)}
              onConfirm={() => void handleConfirmDelete()}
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
      {/each}
    </ul>
  {/if}
</div>
