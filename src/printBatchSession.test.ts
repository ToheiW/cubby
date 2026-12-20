import { describe, expect, it, vi } from 'vitest';
import {
  PrintBatchSession,
  computeOverridesPatch,
  estimateRowSheets,
  isProfileEdited,
  isRowDirty,
  isSafetyCapError,
} from '$lib/store/printBatchSession.svelte';
import { createVaultStore } from '$lib/store/vaultStore.svelte';
import type {
  BatchPlan,
  BatchSubmitReport,
  PrinterConfig,
  PrinterPreflightDiagnostics,
  PrinterStatus,
} from '$lib/types';
import { createTestVault } from './test/testVaultHarness';

const SCHOOL_PRINTER: PrinterConfig = {
  id: 'school-c458',
  name: 'KONICA MINOLTA bizhub C458',
  cupsQueue: 'KONICA_MINOLTA_bizhub_C458',
  ippUri: 'http://192.168.48.255:631/ipp',
  macosPresetName: 'School Auth',
  driverDialect: 'konicaMinoltaC458',
  isDefault: true,
  maxCopiesPerItem: 100,
  maxTotalSheetsPerBatch: 500,
};

const SECOND_PRINTER: PrinterConfig = {
  id: 'office-b40',
  name: 'Office Laser',
  cupsQueue: 'Office_Laser',
  ippUri: 'http://192.168.48.200:631/ipp',
  macosPresetName: null,
  driverDialect: 'genericCups',
  isDefault: false,
};

const READY_STATUS: PrinterStatus = {
  printerName: SCHOOL_PRINTER.name,
  ippUri: SCHOOL_PRINTER.ippUri ?? null,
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
};

const BLOCKED_STATUS: PrinterStatus = {
  printerName: SCHOOL_PRINTER.name,
  ippUri: SCHOOL_PRINTER.ippUri ?? null,
  reachable: true,
  state: 'stopped',
  stateReasons: ['paused'],
  alertDescriptions: ['Printer paused'],
  acceptingJobs: false,
  queuedJobCount: 1,
  inputTrays: [],
  markers: [],
  blockingErrors: ['Printer is stopped'],
  warnings: [],
};

function makeAuthDiag(
  status: PrinterPreflightDiagnostics['auth']['status'],
  summary = `Auth status: ${status}`
): PrinterPreflightDiagnostics {
  return {
    auth: {
      status,
      hasUserAuth: status === 'ready',
      hasAccountTrack: false,
      hasNameServerAuth: false,
      hasPrivateUserName: false,
      hasUserKey: false,
      summary,
      fixHints: [],
    },
    cupsQueue: null,
  };
}

function makePlanFromInput(
  printer: PrinterConfig,
  items: Array<{ id: string; label: string; filePath: string; settings: BatchPlan['items'][number]['settings']; estimatedPages?: number }>,
  overrides: Partial<BatchPlan> = {}
): BatchPlan {
  const preparedItems = items.map((item) => {
    const pages = item.estimatedPages ?? 1;
    const sheetsPerCopy =
      item.settings.duplexMode === 'oneSided' ? pages : Math.ceil(pages / 2);
    return {
      id: item.id,
      label: item.label,
      sourcePath: item.filePath,
      printablePath: item.filePath,
      settings: { ...item.settings },
      estimatedPages: pages,
      estimatedSheets: sheetsPerCopy * (item.settings.copies ?? 1),
    };
  });
  return {
    printer: { ...printer },
    items: preparedItems,
    skippedItems: [],
    totalEstimatedSheets: preparedItems.reduce((sum, i) => sum + i.estimatedSheets, 0),
    printerStatus: READY_STATUS,
    preflightBlocked: false,
    ...overrides,
  };
}

async function seedPrintableWeek(
  ctx: Awaited<ReturnType<typeof createTestVault>>,
  assetKeys: string[]
): Promise<string> {
  await ctx.vault.mutate({
    op: 'saveScheduleTemplate',
    input: {
      activeWeekdays: [1, 2, 3, 4, 5],
      rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
    },
  });
  const snap = await ctx.vault.query({
    op: 'getVaultSnapshot',
    input: { navSelection: { kind: 'timetable' } },
  });
  const week = snap.timetable!.week;
  const rowId = week.rows[0].id;
  for (const key of assetKeys) {
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets[key].id,
      },
    });
  }
  return week.weekStartDate;
}

describe('PrintBatchSession (headless, real Rust VaultClient)', () => {
  it('resolves a timetable week batch with already-prepped grouping, skipped items, and non-blocking preflight', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionResolveVault',
      seed: {
        fileAssets: [
          { key: 'needs', filename: 'worksheet.pdf', title: 'Needs Worksheet' },
          { key: 'printed', filename: 'done.pdf', title: 'Already Printed Sheet' },
          { key: 'missing', filename: 'missing.pdf', title: 'Missing Handout', missingOnDisk: true },
        ],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['needs', 'printed', 'missing']);
    await ctx.vault.mutate({
      op: 'setWeekAssetPrepStep',
      input: {
        weekStartDate: weekStart,
        assetId: ctx.assets.printed.id,
        step: 'print',
        completed: true,
      },
    });

    let resolveStatus!: (status: PrinterStatus) => void;
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(
      () =>
        new Promise<PrinterStatus>((resolve) => {
          resolveStatus = resolve;
        })
    );

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });

    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });

    // Load resolves without waiting for IPP status check
    expect(session.isLoading).toBe(false);
    expect(session.isCheckingStatus).toBe(true);
    expect(session.showWeekdayInSlotBadges).toBe(true);
    expect(session.selectedPrinter?.id).toBe(SCHOOL_PRINTER.id);
    expect(session.needsPrintRows.map((r) => r.assetId)).toEqual([ctx.assets.needs.id]);
    expect(session.alreadyPreppedRows.map((r) => r.assetId)).toEqual([ctx.assets.printed.id]);
    expect(session.alreadyPreppedExpanded).toBe(false);
    expect(session.skippedItems.map((s) => s.assetId)).toEqual([ctx.assets.missing.id]);

    resolveStatus(READY_STATUS);
    await vi.waitFor(() => {
      expect(session.isCheckingStatus).toBe(false);
      expect(session.printerStatus?.state).toBe('idle');
    });
  });

  it('deduplicates retry submission and re-prepares only edited remaining rows', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionRetryVault',
      seed: {
        fileAssets: [
          { key: 'a', filename: 'a.pdf', title: 'Alpha' },
          { key: 'b', filename: 'b.pdf', title: 'Bravo' },
          { key: 'c', filename: 'c.pdf', title: 'Charlie' },
        ],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['a', 'b', 'c']);
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(READY_STATUS);

    const submitMock = vi.spyOn(ctx.shell, 'submitPrintBatch');
    submitMock
      .mockResolvedValueOnce({
        printerId: SCHOOL_PRINTER.id,
        printerName: SCHOOL_PRINTER.name,
        haltedOnError: true,
        outcomes: [
          { id: ctx.assets.a.id, label: 'Alpha', status: 'submitted', cupsJobId: 'J-1', error: null },
          { id: ctx.assets.b.id, label: 'Bravo', status: 'failed', cupsJobId: null, error: 'Tray empty' },
          { id: ctx.assets.c.id, label: 'Charlie', status: 'unsent', cupsJobId: null, error: null },
        ],
      } satisfies BatchSubmitReport)
      .mockResolvedValueOnce({
        printerId: SCHOOL_PRINTER.id,
        printerName: SCHOOL_PRINTER.name,
        haltedOnError: false,
        outcomes: [
          { id: ctx.assets.b.id, label: 'Bravo', status: 'submitted', cupsJobId: 'J-2', error: null },
          { id: ctx.assets.c.id, label: 'Charlie', status: 'submitted', cupsJobId: 'J-3', error: null },
        ],
      } satisfies BatchSubmitReport);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });

    await session.submit();
    expect(session.isHaltedBatch).toBe(true);
    expect(session.canRetryRemaining).toBe(true);
    expect(session.isRowSubmitted(ctx.assets.a.id)).toBe(true);
    expect(session.remainingRetryRows.map((r) => r.assetId)).toEqual([
      ctx.assets.b.id,
      ctx.assets.c.id,
    ]);
    expect(ctx.shell.getPreparePrintBatchCalls()).toHaveLength(1);

    // Edit Bravo before retrying -> must trigger re-prepare for B and C only, NOT A
    const bravoRow = session.rows.find((r) => r.assetId === ctx.assets.b.id)!;
    session.updateRowCopies(bravoRow, '3');
    expect(session.remainingEditedSincePlan).toBe(true);

    await session.retryRemaining();

    const prepareCalls = ctx.shell.getPreparePrintBatchCalls();
    expect(prepareCalls).toHaveLength(2);
    expect(prepareCalls[1].items.map((i) => i.id)).toEqual([ctx.assets.b.id, ctx.assets.c.id]);
    expect(prepareCalls[1].items[0].settings.copies).toBe(3);

    // Merged outcomes keep Alpha as submitted alongside Bravo and Charlie
    expect(session.isBatchCompleted).toBe(true);
    expect(session.totalSubmittedCount).toBe(3);
    expect(session.outcomesById[ctx.assets.a.id].cupsJobId).toBe('J-1');
    expect(session.outcomesById[ctx.assets.b.id].cupsJobId).toBe('J-2');
    expect(session.outcomesById[ctx.assets.c.id].cupsJobId).toBe('J-3');
    expect(session.remainingEditedSincePlan).toBe(false);
  });

  it('moves Phase-1 skipped items out of rows, increments notice count, and prunes stale outcomes on retry', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionPhase1SkipVault',
      seed: {
        fileAssets: [
          { key: 'a', filename: 'a.pdf', title: 'Keep Me' },
          { key: 'b', filename: 'b.pdf', title: 'Skip On Prepare' },
        ],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['a', 'b']);
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(READY_STATUS);

    ctx.shell.setPreparePrintBatchHandler((input) =>
      makePlanFromInput(
        input.printer,
        input.items.filter((i) => i.id !== ctx.assets.b.id),
        {
          skippedItems: [
            {
              id: ctx.assets.b.id,
              label: 'Skip On Prepare',
              sourcePath: ctx.assets.b.relativePath ?? 'b.pdf',
              kind: 'conversionFailed',
              reason: 'Office conversion failed',
              fileExists: true,
            },
          ],
        }
      )
    );

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });

    await session.submit();

    expect(session.rows.map((r) => r.assetId)).toEqual([ctx.assets.a.id]);
    expect(session.skippedItems.map((s) => s.assetId)).toEqual([ctx.assets.b.id]);
    expect(session.phase1SkippedNoticeCount).toBe(1);
    expect(session.isBatchCompleted).toBe(true);
    expect(session.totalSubmittedCount).toBe(1);

    session.dismissPhase1SkippedNotice();
    expect(session.phase1SkippedNoticeCount).toBe(0);
  });

  it('handles safety-cap errors, override retry, and reactive safety-cap exceedance banners', async () => {
    expect(isSafetyCapError('Exceeds batch safety limit of 500 sheets')).toBe(true);
    expect(isSafetyCapError('Network timeout')).toBe(false);

    const ctx = await createTestVault({
      vaultName: 'SessionSafetyCapVault',
      seed: {
        fileAssets: [{ key: 'sheet', filename: 'sheet.pdf', title: 'Big Packet' }],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['sheet']);
    ctx.shell.setPrinters([{ ...SCHOOL_PRINTER, maxCopiesPerItem: 5, maxTotalSheetsPerBatch: 50 }]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(READY_STATUS);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });

    session.updateRowCopies(session.rows[0], '10');
    expect(session.activeSafetyCapExceedance).toMatch(/5-copy safety limit/i);

    ctx.shell.setPreparePrintBatchHandler((input) => {
      if (!input.overrideSafetyCaps) {
        throw new Error('Batch exceeds maximum copies safety cap.');
      }
      return makePlanFromInput(input.printer, input.items);
    });

    await session.submit(false);
    expect(session.safetyCapErrorMessage).toMatch(/safety cap/i);
    expect(session.safetyCapErrorForRetry).toBe(false);
    expect(session.executionPhase).toBe('idle');

    session.requestSafetyCapOverride();
    await vi.waitFor(() => {
      expect(session.isBatchCompleted).toBe(true);
    });
    const calls = ctx.shell.getPreparePrintBatchCalls();
    expect(calls[calls.length - 1].overrideSafetyCaps).toBe(true);
  });

  it('gates submission on IPP/missingPreset overrides while keeping hard auth blocks un-overridable', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionPreflightGateVault',
      seed: {
        fileAssets: [{ key: 'a', filename: 'a.pdf', title: 'Sheet A' }],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['a']);
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('missingPreset'));
    ctx.shell.setPrinterStatus(READY_STATUS);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });
    await vi.waitFor(() => expect(session.isCheckingStatus).toBe(false));

    expect(session.hasMissingPresetBlock).toBe(true);
    expect(session.isPreflightBlocked).toBe(true);
    expect(session.canSubmit).toBe(false);

    session.overridePreflight = true;
    expect(session.canSubmit).toBe(true);

    // Hard auth block cannot be overridden
    ctx.shell.setPrinterPreflight(makeAuthDiag('presetNotFound'));
    await session.refreshPrinterStatus(SCHOOL_PRINTER);
    expect(session.hasHardAuthBlock).toBe(true);
    expect(session.canSubmit).toBe(false);

    // Prepare-time IPP block stops submission when overridePreflight is false
    session.overridePreflight = false;
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(BLOCKED_STATUS);
    await session.refreshPrinterStatus(SCHOOL_PRINTER);
    expect(session.hasIppBlock).toBe(true);
    expect(session.canSubmit).toBe(false);

    await session.submit(false);
    expect(session.executionPhase).toBe('idle');
    expect(session.executionError).toMatch(/preflight blocked/i);
    expect(ctx.shell.getSubmitPrintBatchCalls()).toHaveLength(0);

    session.overridePreflight = true;
    await session.submit(false);
    expect(session.isBatchCompleted).toBe(true);
    expect(ctx.shell.getSubmitPrintBatchCalls()).toHaveLength(1);
    expect(ctx.shell.getSubmitPrintBatchCalls()[0].overridePreflight).toBe(true);
  });

  it('syncs Prep Checklist Print completion to the real Rust Vault and surfaces a warning on fault', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionPrepSyncVault',
      seed: {
        fileAssets: [
          { key: 'a', filename: 'a.pdf', title: 'Worksheet A' },
          { key: 'b', filename: 'b.pdf', title: 'Worksheet B' },
        ],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['a', 'b']);
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(READY_STATUS);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });

    await session.submit();
    expect(session.prepSyncWarning).toBeNull();
    expect(session.prepMarkedAssetIds).toEqual([ctx.assets.a.id, ctx.assets.b.id]);
    expect(session.rows.every((r) => r.prepPrintState === 'alreadyPrinted')).toBe(true);

    // Verify persistence in real Rust Vault SQLite
    const snap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const items = snap.timetable!.prepChecklist!.items;
    for (const key of ['a', 'b']) {
      const entry = items.find((i) => i.assetId === ctx.assets[key].id);
      const printStep = entry?.steps.find((s) => s.step === 'print');
      expect(printStep?.isCompleted).toBe(true);
    }

    // Re-test warning when markWeekAssetsPrinted fails
    const ctx2 = await createTestVault({
      vaultName: 'SessionPrepSyncFaultVault',
      seed: {
        fileAssets: [{ key: 'only', filename: 'only.pdf', title: 'Only Sheet' }],
      },
    });
    const weekStart2 = await seedPrintableWeek(ctx2, ['only']);
    ctx2.shell.setPrinters([SCHOOL_PRINTER]);
    ctx2.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx2.shell.setPrinterStatus(READY_STATUS);
    ctx2.vault.setFault('markWeekAssetsPrinted', new Error('Disk locked'));

    const store2 = createVaultStore({ vault: ctx2.vault, shell: ctx2.shell });
    await store2.initialize();
    const session2 = new PrintBatchSession({ vaultStore: store2, desktopShell: ctx2.shell });
    await session2.load({ kind: 'timetableWeek', weekStartDate: weekStart2 });
    await session2.submit();
    expect(session2.isBatchCompleted).toBe(true);
    expect(session2.prepMarkedAssetIds).toEqual([]);
    expect(session2.prepSyncWarning).toMatch(/could not be updated automatically/i);
  });

  it('coalesces pendingPrintersRefresh during load and guards stale statusRefreshSeq responses', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionCoalesceVault',
      seed: {
        fileAssets: [{ key: 'a', filename: 'a.pdf', title: 'Coalesced Sheet' }],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['a']);

    let releaseList!: (printers: PrinterConfig[]) => void;
    let firstList = true;
    const listPrintersSpy = vi.spyOn(ctx.shell, 'listPrinters').mockImplementation(() => {
      if (firstList) {
        firstList = false;
        return new Promise<PrinterConfig[]>((resolve) => {
          releaseList = resolve;
        });
      }
      return Promise.resolve([SECOND_PRINTER]);
    });

    let resolveFirstStatus: ((status: PrinterStatus) => void) | undefined;
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus((printer) => {
      if (printer.id === SCHOOL_PRINTER.id) {
        return new Promise<PrinterStatus>((resolve) => {
          resolveFirstStatus = resolve;
        });
      }
      return { ...READY_STATUS, printerName: printer.name, ippUri: printer.ippUri ?? null };
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });

    const loadPromise = session.load({ kind: 'timetableWeek', weekStartDate: weekStart });
    // Trigger refresh while load() is still in flight -> must coalesce
    await session.refreshPrintersList();
    releaseList([SCHOOL_PRINTER, SECOND_PRINTER]);
    await loadPromise;

    await vi.waitFor(() => {
      expect(session.printers.map((p) => p.id)).toEqual([SECOND_PRINTER.id]);
      expect(session.selectedPrinter?.id).toBe(SECOND_PRINTER.id);
    });

    // Now test stale statusRefreshSeq guard across printer switch
    listPrintersSpy.mockRestore();
    ctx.shell.setPrinters([SCHOOL_PRINTER, SECOND_PRINTER]);
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });
    await vi.waitFor(() => {
      expect(resolveFirstStatus).toBeDefined();
    });
    // First status check for SCHOOL_PRINTER is pending; switch to SECOND_PRINTER
    session.handlePrinterChange(SECOND_PRINTER.id);
    await vi.waitFor(() => {
      expect(session.printerStatus?.printerName).toBe(SECOND_PRINTER.name);
    });
    // Resolve stale SCHOOL_PRINTER check -> must NOT overwrite SECOND_PRINTER status
    resolveFirstStatus!({ ...BLOCKED_STATUS, printerName: SCHOOL_PRINTER.name });
    await Promise.resolve();
    await Promise.resolve();
    expect(session.printerStatus?.printerName).toBe(SECOND_PRINTER.name);
    expect(session.hasIppBlock).toBe(false);
  });

  it('applies print profiles, tracks dirty/reset state, estimates duplex sheets, and requires large-batch confirmation', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionProfileVault',
      seed: {
        fileAssets: [{ key: 'a', filename: 'packet.pdf', title: 'Packet' }],
      },
    });
    const profile = await ctx.vault.mutate({
      op: 'createPrintProfile',
      input: {
        name: 'Duplex Grayscale',
        paperSize: 'a4',
        paperSource: 'auto',
        copies: 2,
        colorMode: 'grayscale',
        duplexMode: 'twoSidedLongEdge',
        scalingMode: 'actualSize',
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['a']);
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(READY_STATUS);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });

    const row = session.rows[0];
    expect(isRowDirty(row)).toBe(false);

    session.applyProfileToRow(row, profile.id);
    expect(row.printProfileId).toBe(profile.id);
    expect(row.settings.colorMode).toBe('grayscale');
    expect(row.settings.duplexMode).toBe('twoSidedLongEdge');
    expect(row.copiesText).toBe('2');
    expect(isRowDirty(row)).toBe(true);
    expect(isProfileEdited(row, session.printProfiles)).toBe(false);

    // Override page range -> profileEdited becomes true and overrides patch records it
    session.updateRowSettings(row, { pageRange: '1-4' });
    expect(isProfileEdited(row, session.printProfiles)).toBe(true);
    expect(computeOverridesPatch(row, profile)).toEqual({ pageRange: '1-4' });
    expect(estimateRowSheets(row)).toBe(4); // 4 pages duplex = 2 sheets/copy * 2 copies

    session.resetRow(row);
    expect(isRowDirty(row)).toBe(false);

    // >= 50 sheets triggers inline large-batch confirmation
    session.updateRowCopies(row, '50');
    expect(session.totalEstimatedSheets).toBeGreaterThanOrEqual(50);
    session.triggerPrintFlow();
    expect(session.pendingConfirm).toBe('largeBatch');
    expect(ctx.shell.getSubmitPrintBatchCalls()).toHaveLength(0);

    session.confirmLargeBatchAndPrint();
    await vi.waitFor(() => {
      expect(session.isBatchCompleted).toBe(true);
    });
    expect(session.pendingConfirm).toBeNull();
    expect(ctx.shell.getSubmitPrintBatchCalls()).toHaveLength(1);
  });

  it('aborts state mutations and skips markWeekAssetsPrinted if vaultGeneration bumps mid-execution', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionVaultGenGuard',
      seed: {
        fileAssets: [
          { key: 'a', filename: 'a.pdf', title: 'Alpha Sheet' },
          { key: 'b', filename: 'b.pdf', title: 'Beta Sheet' },
        ],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['a', 'b']);
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(READY_STATUS);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });

    const markSpy = vi.spyOn(store.timetable, 'markWeekAssetsPrinted');

    // Case 1: Vault generation bumps while preparePrintBatch is in flight
    let resolvePrepare!: (plan: BatchPlan) => void;
    ctx.shell.setPreparePrintBatchHandler(
      () =>
        new Promise<BatchPlan>((resolve) => {
          resolvePrepare = resolve;
        })
    );

    const initialRowIds = session.rows.map((r) => r.assetId);
    const submitPromise1 = session.submit(false);
    await vi.waitFor(() => expect(resolvePrepare).toBeDefined());

    // Bump vaultGeneration via initialize() without calling session.load()
    const reinit1 = store.initialize();
    await vi.waitFor(() => expect(store.vaultGeneration).toBeGreaterThan(1));
    const genAfterSwitch1 = store.vaultGeneration;

    resolvePrepare(
      makePlanFromInput(
        SCHOOL_PRINTER,
        [{ id: ctx.assets.a.id, label: 'Alpha Sheet', filePath: 'a.pdf', settings: session.rows[0].settings }],
        {
          printerStatus: BLOCKED_STATUS,
          skippedItems: [
            {
              id: ctx.assets.b.id,
              label: 'Beta Sheet',
              sourcePath: 'b.pdf',
              kind: 'conversionFailed',
              reason: 'Stale skip',
              fileExists: true,
            },
          ],
        }
      )
    );
    await submitPromise1;
    await reinit1;

    expect(session.lastPlan).toBeNull();
    expect(session.printerStatus).not.toEqual(BLOCKED_STATUS);
    expect(session.rows.map((r) => r.assetId)).toEqual(initialRowIds);
    expect(session.skippedItems).toEqual([]);
    expect(ctx.shell.getSubmitPrintBatchCalls()).toHaveLength(0);
    expect(markSpy).not.toHaveBeenCalled();

    // Case 2: Vault generation bumps while submitPrintBatch is in flight
    ctx.shell.setPreparePrintBatchHandler((input) => makePlanFromInput(input.printer, input.items));
    let resolveSubmit!: (report: BatchSubmitReport) => void;
    const submitSpy = vi.spyOn(ctx.shell, 'submitPrintBatch').mockImplementationOnce(
      () =>
        new Promise<BatchSubmitReport>((resolve) => {
          resolveSubmit = resolve;
        })
    );

    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });
    const submitPromise2 = session.submit(false);
    await vi.waitFor(() => expect(resolveSubmit).toBeDefined());

    const reinit2 = store.initialize();
    await vi.waitFor(() => expect(store.vaultGeneration).toBeGreaterThan(genAfterSwitch1));

    resolveSubmit({
      printerId: SCHOOL_PRINTER.id,
      printerName: SCHOOL_PRINTER.name,
      haltedOnError: false,
      outcomes: [
        { id: ctx.assets.a.id, label: 'Alpha Sheet', status: 'submitted', cupsJobId: 'J-99', error: null },
        { id: ctx.assets.b.id, label: 'Beta Sheet', status: 'submitted', cupsJobId: 'J-100', error: null },
      ],
    });
    await submitPromise2;
    await reinit2;

    expect(submitSpy).toHaveBeenCalledTimes(1);
    expect(session.lastReport).toBeNull();
    expect(session.outcomesById).toEqual({});
    expect(session.prepMarkedAssetIds).toEqual([]);
    expect(markSpy).not.toHaveBeenCalled();
  });

  it('coordinates close confirmation through pendingConfirm union', async () => {
    const ctx = await createTestVault({
      vaultName: 'SessionConfirmUnionVault',
      seed: {
        fileAssets: [
          { key: 'a', filename: 'a.pdf', title: 'Alpha' },
          { key: 'b', filename: 'b.pdf', title: 'Beta' },
        ],
      },
    });
    const weekStart = await seedPrintableWeek(ctx, ['a', 'b']);
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterPreflight(makeAuthDiag('ready'));
    ctx.shell.setPrinterStatus(READY_STATUS);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const session = new PrintBatchSession({ vaultStore: store, desktopShell: ctx.shell });
    await session.load({ kind: 'timetableWeek', weekStartDate: weekStart });

    expect(session.requestClose()).toBe('close');
    expect(session.pendingConfirm).toBeNull();

    // Halted batch requires discard confirmation
    vi.spyOn(ctx.shell, 'submitPrintBatch').mockResolvedValueOnce({
      printerId: SCHOOL_PRINTER.id,
      printerName: SCHOOL_PRINTER.name,
      haltedOnError: true,
      outcomes: [
        { id: ctx.assets.a.id, label: 'Alpha', status: 'submitted', cupsJobId: 'J-1', error: null },
        { id: ctx.assets.b.id, label: 'Beta', status: 'failed', cupsJobId: null, error: 'Jam' },
      ],
    });
    await session.submit(false);

    expect(session.requestClose()).toBe('confirm-discard');
    expect(session.pendingConfirm).toBe('discard');

    session.dismissConfirm();
    expect(session.pendingConfirm).toBeNull();
  });
});
