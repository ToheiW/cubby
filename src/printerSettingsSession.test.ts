import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  C458_QUEUE,
  CUSTOM_AUTH_SENTINEL,
  CUSTOM_QUEUE_SENTINEL,
  PrinterSettingsSession,
  formatFriendlyQueueName,
  isValidIppUri,
  slugifyId,
  type PrinterFormFocusTarget,
} from '$lib/store/printerSettingsSession.svelte';
import type { MacOsPresetInfo, PrinterConfig, PrinterStatus } from '$lib/types';
import { MockDesktopShellAdapter } from './test/mockDesktopShell';

const SCHOOL_C458: PrinterConfig = {
  id: 'school-c458',
  name: 'KONICA MINOLTA bizhub C458',
  cupsQueue: C458_QUEUE,
  ippUri: 'http://192.168.48.255:631/ipp',
  macosPresetName: 'School Auth',
  driverDialect: 'konicaMinoltaC458',
  isDefault: true,
  maxCopiesPerItem: 100,
  maxTotalSheetsPerBatch: 500,
};

const HOME_PRINTER: PrinterConfig = {
  id: 'home-laserjet',
  name: 'Home LaserJet',
  cupsQueue: 'Home_LaserJet',
  ippUri: 'ipp://192.168.1.50:631/ipp/print',
  macosPresetName: null,
  driverDialect: 'genericCups',
  isDefault: false,
  maxCopiesPerItem: 50,
  maxTotalSheetsPerBatch: 250,
};

function makeStatus(overrides: Partial<PrinterStatus> = {}): PrinterStatus {
  return {
    printerName: 'Test Printer',
    ippUri: 'http://192.168.1.50:631/ipp',
    reachable: true,
    state: 'idle',
    stateReasons: [],
    alertDescriptions: [],
    acceptingJobs: true,
    queuedJobCount: 0,
    inputTrays: [],
    markers: [],
    blockingErrors: [],
    warnings: [],
    ...overrides,
  };
}

function makePreset(
  name: string,
  status: MacOsPresetInfo['auth']['status'],
  summary: string,
  fixHints: string[] = []
): MacOsPresetInfo {
  return {
    name,
    auth: {
      presetName: name,
      status,
      summary,
      fixHints,
      hasUserAuth: status === 'ready',
      hasAccountTrack: false,
      hasNameServerAuth: false,
      outputMethod: status === 'ready' ? 'AuthPrint' : null,
      hasPrivateUserName: status === 'ready',
      hasUserKey: status === 'ready',
      detectedAuthKeys: status === 'ready' ? ['KMAuthentication'] : [],
    },
  };
}

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe('PrinterSettingsSession helpers', () => {
  it('formats friendly queue names, validates IPP URIs, and slugifies unique IDs', () => {
    expect(formatFriendlyQueueName('KONICA_MINOLTA__bizhub_C458')).toBe(
      'KONICA MINOLTA bizhub C458'
    );

    expect(isValidIppUri('http://192.168.1.10:631/ipp')).toBe(true);
    expect(isValidIppUri('https://printer.local/ipp')).toBe(true);
    expect(isValidIppUri('ipp://printer.local/ipp/print')).toBe(true);
    expect(isValidIppUri('ipps://printer.local:443/ipp')).toBe(true);
    expect(isValidIppUri('')).toBe(false);
    expect(isValidIppUri('ftp://printer.local/ipp')).toBe(false);
    expect(isValidIppUri('not-a-uri')).toBe(false);

    expect(slugifyId('School Copier!', [])).toBe('school-copier');
    expect(slugifyId('School Copier!', ['school-copier'])).toBe('school-copier-2');
    expect(slugifyId('School Copier!', ['school-copier', 'school-copier-2'])).toBe(
      'school-copier-3'
    );
    expect(slugifyId('!!!', [])).toBe('printer');
  });
});

describe('PrinterSettingsSession', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('loads printers, creates, edits, sets default, and deletes with default auto-promotion', async () => {
    vi.useFakeTimers();
    const shell = new MockDesktopShellAdapter({
      cupsQueues: [C458_QUEUE, 'Home_LaserJet'],
      macOsPrintPresets: { [C458_QUEUE]: ['School Auth'] },
    });
    const focusCalls: PrinterFormFocusTarget[] = [];
    const session = new PrinterSettingsSession(shell, {
      focusForm: (target) => {
        focusCalls.push(target);
      },
    });

    await session.loadInitialData();
    expect(session.isLoading).toBe(false);
    expect(session.printers).toEqual([]);
    expect(session.cupsQueues).toEqual([C458_QUEUE, 'Home_LaserJet']);

    // Create first printer -> forced default
    session.openCreateForm();
    expect(session.mustBeDefault).toBe(true);
    session.handleQueueSelectChange('Home_LaserJet');
    expect(session.name).toBe('Home LaserJet');
    expect(await session.saveForm()).toBe(true);
    expect(session.printers).toHaveLength(1);
    expect(session.printers[0].isDefault).toBe(true);
    expect(session.formMode).toBeNull();
    expect(session.statusMessage).toContain('Added');

    // Create second printer with C458 starter and make it default
    session.openCreateForm('c458');
    expect(session.prefilledC458).toBe(true);
    expect(session.advancedOpen).toBe(true);
    expect(session.driverDialect).toBe('konicaMinoltaC458');
    session.handleDefaultChange(true);
    expect(await session.saveForm()).toBe(true);
    expect(session.printers).toHaveLength(2);
    const second = session.printers.find((p) => p.cupsQueue === C458_QUEUE)!;
    expect(second.isDefault).toBe(true);

    // Edit first printer name
    const first = session.printers.find((p) => p.cupsQueue === 'Home_LaserJet')!;
    await session.openEditForm(first);
    session.handleNameInput('Office LaserJet');
    expect(await session.saveForm()).toBe(true);
    expect(session.printers.find((p) => p.id === first.id)?.name).toBe('Office LaserJet');

    // Promote first printer to default
    expect(await session.setDefault(first.id)).toBe(true);
    expect(session.printers.find((p) => p.id === first.id)?.isDefault).toBe(true);
    expect(session.printers.find((p) => p.id === second.id)?.isDefault).toBe(false);

    // Delete current default -> promotes remaining printer
    await session.requestDelete(session.printers.find((p) => p.id === first.id)!);
    expect(session.deletingPrinter?.id).toBe(first.id);
    expect(session.nextDefaultAfterDelete?.id).toBe(second.id);
    expect(await session.confirmDelete()).toBe(true);
    expect(session.printers).toHaveLength(1);
    expect(session.printers[0].id).toBe(second.id);
    expect(session.printers[0].isDefault).toBe(true);
    expect(session.statusMessage).toContain('now your Default printer');

    expect(focusCalls).toContain('scrollAndFirst');
    session.destroy();
  });

  it('guards dirty edits across close, edit-other, delete, and Escape', async () => {
    const shell = new MockDesktopShellAdapter({
      printers: [SCHOOL_C458, HOME_PRINTER],
      cupsQueues: [C458_QUEUE, 'Home_LaserJet'],
    });
    const focusCalls: PrinterFormFocusTarget[] = [];
    const session = new PrinterSettingsSession(shell, {
      focusForm: (target) => {
        focusCalls.push(target);
      },
    });
    await session.loadInitialData();

    // Open edit and dirty the form
    await session.openEditForm(SCHOOL_C458);
    expect(session.isDirty).toBe(false);
    session.handleNameInput('Modified Copier');
    expect(session.isDirty).toBe(true);

    // Escape opens discard prompt; second Escape cancels discard prompt
    expect(session.handleEscape()).toBe(true);
    expect(session.confirmDiscardOpen).toBe(true);
    expect(session.pendingActionAfterDiscard).toEqual({ type: 'close' });
    expect(session.handleEscape()).toBe(true);
    expect(session.confirmDiscardOpen).toBe(false);
    expect(session.formMode).toBe('edit');

    // Clicking Edit on another printer queues the edit transition
    await session.openEditForm(HOME_PRINTER);
    expect(session.confirmDiscardOpen).toBe(true);
    expect(session.pendingActionAfterDiscard).toEqual({ type: 'edit', printer: HOME_PRINTER });
    await session.confirmDiscardFormChanges();
    expect(session.editingId).toBe(HOME_PRINTER.id);
    expect(session.name).toBe(HOME_PRINTER.name);
    expect(session.isDirty).toBe(false);

    // Dirty again -> requestDelete queues delete transition
    session.handleNameInput('Dirty Home Printer');
    await session.requestDelete(SCHOOL_C458);
    expect(session.confirmDiscardOpen).toBe(true);
    expect(session.pendingActionAfterDiscard).toEqual({
      type: 'delete',
      printerId: SCHOOL_C458.id,
    });
    await session.confirmDiscardFormChanges();
    expect(session.formMode).toBeNull();
    expect(session.deletingPrinterId).toBe(SCHOOL_C458.id);

    // Escape cancels delete confirm
    expect(session.handleEscape()).toBe(true);
    expect(session.deletingPrinterId).toBeNull();
    expect(session.handleEscape()).toBe(false);

    expect(focusCalls).toContain('discardCancel');
    expect(focusCalls).toContain('scrollAndDiscardCancel');
    session.destroy();
  });

  it('derives C458 auth diagnostics and guards out-of-order preset discovery', async () => {
    const shell = new MockDesktopShellAdapter({
      cupsQueues: [C458_QUEUE, 'Other_C458'],
    });
    const slowQueue = createDeferred<MacOsPresetInfo[]>();
    const fastQueue = createDeferred<MacOsPresetInfo[]>();
    const spy = vi
      .spyOn(shell, 'listMacOsPrintPresetsWithAuth')
      .mockImplementation((queue) => {
        if (queue === C458_QUEUE) return slowQueue.promise;
        return fastQueue.promise;
      });

    const session = new PrinterSettingsSession(shell);
    await session.loadInitialData();

    session.openCreateForm();
    session.applyC458StarterInsideForm();
    expect(session.prefilledC458).toBe(true);
    expect(session.formAuthDiagnostic?.status).toBe('missingPreset');

    // Switch queue before slow C458 discovery resolves
    session.handleQueueSelectChange('Other_C458');
    fastQueue.resolve([
      makePreset('Ready Preset', 'ready', 'User Auth ready'),
      makePreset('Broken Preset', 'noAuthSettings', 'No auth configured', ['Enable User Auth']),
    ]);
    await Promise.resolve();
    await Promise.resolve();

    // Late resolution for C458_QUEUE must be ignored
    slowQueue.resolve([makePreset('Stale Preset', 'ready', 'Stale')]);
    await Promise.resolve();
    await Promise.resolve();

    expect(session.macOsAuthSetups).toEqual(['Ready Preset', 'Broken Preset']);
    expect(session.formAuthDiagnostic?.status).toBe('missingPreset');
    expect(session.formAuthDiagnostic?.fixHints?.[0]).toContain("'Ready Preset'");

    // Selecting broken preset prepends switch hint to ready preset
    session.handleAuthSelectChange('Broken Preset');
    expect(session.formAuthDiagnostic?.status).toBe('noAuthSettings');
    expect(session.formAuthDiagnostic?.fixHints?.[0]).toContain("'Ready Preset'");

    // Selecting ready preset clears warning
    session.handleAuthSelectChange('Ready Preset');
    expect(session.formAuthDiagnostic?.status).toBe('ready');

    // Manual unknown preset reports presetNotFound
    session.handleAuthSelectChange(CUSTOM_AUTH_SENTINEL);
    session.handleAuthInput('Ghost Preset');
    expect(session.formAuthDiagnostic?.status).toBe('presetNotFound');
    expect(session.formAuthDiagnostic?.fixHints?.[0]).toContain("'Ready Preset'");

    // Custom queue sentinel switches input mode and clears auth setups
    session.handleQueueSelectChange(CUSTOM_QUEUE_SENTINEL);
    expect(session.useCustomQueue).toBe(true);
    expect(session.macOsAuthSetups).toEqual([]);

    expect(spy).toHaveBeenCalledTimes(2);
    session.destroy();
  });

  it('sequences per-card and form IPP tests and validates invalid form URIs', async () => {
    const shell = new MockDesktopShellAdapter({
      printers: [SCHOOL_C458],
      cupsQueues: [C458_QUEUE],
    });
    const focusCalls: PrinterFormFocusTarget[] = [];
    const session = new PrinterSettingsSession(shell, {
      focusForm: (target) => {
        focusCalls.push(target);
      },
    });
    await session.loadInitialData();

    // Card test race: slow first request must not overwrite faster second request
    const cardFirst = createDeferred<PrinterStatus>();
    const cardSecond = createDeferred<PrinterStatus>();
    let cardCall = 0;
    vi.spyOn(shell, 'getPrinterStatus').mockImplementation(() => {
      cardCall += 1;
      if (cardCall === 1) return cardFirst.promise;
      if (cardCall === 2) return cardSecond.promise;
      return Promise.resolve(makeStatus({ printerName: 'Form Result' }));
    });

    const p1 = session.testConnection(SCHOOL_C458);
    expect(session.testingPrinterIds[SCHOOL_C458.id]).toBe(true);
    const p2 = session.testConnection(SCHOOL_C458);

    cardSecond.resolve(makeStatus({ printerName: 'Fresh Result' }));
    await p2;
    expect(session.testStatuses[SCHOOL_C458.id]?.printerName).toBe('Fresh Result');
    expect(session.testingPrinterIds[SCHOOL_C458.id]).toBeUndefined();

    cardFirst.resolve(makeStatus({ printerName: 'Stale Result' }));
    await p1;
    expect(session.testStatuses[SCHOOL_C458.id]?.printerName).toBe('Fresh Result');

    // Dismiss clears cached status and ignores future stale results
    session.clearTestCacheForPrinter(SCHOOL_C458.id);
    expect(session.testStatuses[SCHOOL_C458.id]).toBeUndefined();

    // Form test with invalid URI opens advanced section and focuses ippUri
    session.openCreateForm();
    session.handleIppUriInput('ftp://bad');
    await session.testFormConnection();
    expect(session.ippUriError).toContain('http://');
    expect(session.advancedOpen).toBe(true);
    expect(focusCalls).toContain('ippUri');

    // Form test with valid URI succeeds and is invalidated when URI changes
    session.handleIppUriInput('http://192.168.1.50:631/ipp');
    await session.testFormConnection();
    expect(session.formTestStatus?.printerName).toBe('Form Result');
    expect(session.formTestTimestamp).toBe('Tested just now');

    session.handleIppUriInput('http://192.168.1.51:631/ipp');
    expect(session.formTestStatus).toBeNull();
    session.destroy();
  });

  it('guards late preflight and load results on destroy()', async () => {
    const shell = new MockDesktopShellAdapter({
      printers: [SCHOOL_C458],
      cupsQueues: [C458_QUEUE],
    });
    const listDeferred = createDeferred<PrinterConfig[]>();
    vi.spyOn(shell, 'listPrinters').mockReturnValue(listDeferred.promise);

    const session = new PrinterSettingsSession(shell);
    const loadPromise = session.loadInitialData();
    session.destroy();

    listDeferred.resolve([SCHOOL_C458]);
    await loadPromise;
    expect(session.printers).toEqual([]);
  });
});
