<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    Plus,
    Printer,
    RefreshCw,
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
  import PrinterCard from './PrinterCard.svelte';
  import PrinterFormPanel from './PrinterFormPanel.svelte';
  import {
    C458_QUEUE,
    CUSTOM_AUTH_SENTINEL,
    CUSTOM_QUEUE_SENTINEL,
    EMPTY_DRAFT,
    formatFriendlyQueueName,
    isValidIppUri,
    slugifyId,
    type FormMode,
    type PrinterDraft,
  } from './printerSettingsHelpers';
  import { tryUseSettingsTabGuard } from './SettingsModal.svelte';

  const desktopShell = useDesktopShell();
  const registerTabGuard = tryUseSettingsTabGuard();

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

  let formPanelRef: PrinterFormPanel | null = $state(null);
  const cardRefs = $state<Record<string, PrinterCard | null>>({});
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
    formPanelRef?.scrollIntoView();
    formPanelRef?.focusFirstControl();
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
      formPanelRef?.scrollIntoView();
      formPanelRef?.focusDiscardCancel();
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
      formPanelRef?.focusDiscardCancel();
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
    formPanelRef?.focusFirstControl();
  }

  async function openDeleteConfirm(printerId: string) {
    deletingPrinterId = printerId;
    deleteError = null;
    await tick();
    cardRefs[printerId]?.scrollDeleteConfirmIntoView();
    cardRefs[printerId]?.focusDeleteConfirmCancel();
  }

  async function requestDelete(printer: PrinterConfig) {
    lastDeleteTriggerEl = captureActiveElement();
    if (formMode !== null) {
      if (isDirty) {
        confirmDiscardOpen = true;
        pendingActionAfterDiscard = { type: 'delete', printerId: printer.id };
        await tick();
        formPanelRef?.scrollIntoView();
        formPanelRef?.focusDiscardCancel();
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
      void tick().then(() => formPanelRef?.focusQueueInput());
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

  function handleQueueInput(value: string) {
    cupsQueue = value;
    if (queueError) {
      queueError = null;
    }
    if (formError) {
      formError = null;
    }
  }

  function handleNameInput(value: string) {
    name = value;
    if (nameError) {
      nameError = null;
    }
    if (formError) {
      formError = null;
    }
  }

  function handleIppUriInput(value: string) {
    ippUri = value;
    if (ippUriError) {
      ippUriError = null;
    }
    if (formError) {
      formError = null;
    }
    if (formTestStatus || formTestError) {
      clearFormTestState();
    }
  }

  function handleAuthSelectChange(value: string) {
    if (value === CUSTOM_AUTH_SENTINEL) {
      useCustomAuth = true;
      macosPresetName = '';
      void tick().then(() => formPanelRef?.focusAuthInput());
      return;
    }
    useCustomAuth = false;
    macosPresetName = value;
  }

  function handleMaxCopiesInput(value: string) {
    maxCopiesText = value;
    if (maxCopiesError) {
      maxCopiesError = null;
    }
    if (formError) {
      formError = null;
    }
  }

  function handleMaxSheetsInput(value: string) {
    maxSheetsText = value;
    if (maxSheetsError) {
      maxSheetsError = null;
    }
    if (formError) {
      formError = null;
    }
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
      formPanelRef?.focusFirstControl();
      return null;
    }
    if (nextNameError) {
      formPanelRef?.focusNameInput();
      return null;
    }
    if (nextIppError) {
      formPanelRef?.focusIppUriInput();
      return null;
    }
    if (nextCopiesError) {
      formPanelRef?.focusMaxCopiesInput();
      return null;
    }
    if (nextSheetsError) {
      formPanelRef?.focusMaxSheetsInput();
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
    const targetId =
      formMode === 'edit' && editingId
        ? editingId
        : slugifyId(
            validated.trimmedName,
            printers.map((p) => p.id)
          );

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
      formPanelRef?.focusIppUriInput();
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
    <PrinterFormPanel
      bind:this={formPanelRef}
      {formMode}
      {editingPrinter}
      {hasC458Configured}
      {prefilledC458}
      {cupsQueues}
      {isDiscoveringPrinters}
      {printerDiscoveryError}
      {macOsAuthSetups}
      {macOsAuthPresetInfos}
      {isDiscoveringAuthSetups}
      {authDiscoveryError}
      {name}
      {cupsQueue}
      {useCustomQueue}
      {ippUri}
      {macosPresetName}
      {useCustomAuth}
      {driverDialect}
      {isDefault}
      {mustBeDefault}
      {maxCopiesText}
      {maxSheetsText}
      {advancedOpen}
      {duplicateQueuePrinter}
      {hasValidFormIppUri}
      {formAuthDiagnostic}
      {nameError}
      {queueError}
      {ippUriError}
      {maxCopiesError}
      {maxSheetsError}
      {formError}
      {isSaving}
      {isTestingForm}
      {formTestStatus}
      {formTestError}
      {formTestTimestamp}
      {confirmDiscardOpen}
      onSubmit={handleSaveForm}
      onApplyC458Starter={applyC458StarterInsideForm}
      onRefreshDiscovery={() => void handleRefreshDiscovery()}
      onQueueSelectChange={handleQueueSelectChange}
      onQueueInput={handleQueueInput}
      onQueueChange={() => void refreshAuthSetupsForQueue(cupsQueue)}
      onNameInput={handleNameInput}
      onDefaultChange={(checked) => {
        isDefault = checked;
      }}
      onTestConnection={() => void handleTestFormConnection()}
      onDismissFormTest={clearFormTestState}
      onAdvancedOpenChange={(open) => {
        if (advancedOpen !== open) {
          advancedOpen = open;
        }
      }}
      onIppUriInput={handleIppUriInput}
      onAuthSelectChange={handleAuthSelectChange}
      onAuthInput={(value) => {
        macosPresetName = value;
      }}
      onDriverDialectChange={(dialect) => {
        driverDialect = dialect;
      }}
      onMaxCopiesInput={handleMaxCopiesInput}
      onMaxSheetsInput={handleMaxSheetsInput}
      onCancelDiscard={cancelDiscardPrompt}
      onConfirmDiscard={() => void confirmDiscardFormChanges()}
      onRequestCancel={() => void requestCancelForm()}
    />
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
        <PrinterCard
          bind:this={cardRefs[printer.id]}
          {printer}
          status={testStatuses[printer.id]}
          testError={testErrors[printer.id]}
          testTimestamp={testTimestamps[printer.id]}
          isTesting={Boolean(testingPrinterIds[printer.id])}
          isEditingCard={formMode === 'edit' && editingId === printer.id}
          isDeletingCard={deletingPrinter?.id === printer.id}
          {deletingPrinter}
          {nextDefaultAfterDelete}
          isHighlightedCard={highlightedPrinterId === printer.id}
          {isSaving}
          {isDeleting}
          {deleteError}
          preflight={cardPreflights[printer.id]}
          onTestConnection={(p) => void handleTestConnection(p)}
          onSetDefault={(id) => void handleSetDefault(id)}
          onEdit={(p) => void openEditForm(p)}
          onRequestDelete={(p) => void requestDelete(p)}
          onDismissTestStatus={clearTestCacheForPrinter}
          onDismissDeleteError={() => (deleteError = null)}
          onCancelDelete={() => void cancelDelete(true)}
          onConfirmDelete={() => void handleConfirmDelete()}
        />
      {/each}
    </ul>
  {/if}
</div>
