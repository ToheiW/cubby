import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import type { PrinterConfig, PrinterStatus } from '$lib/types';
import App from './App.svelte';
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

const WARNING_STATUS: PrinterStatus = {
  printerName: SCHOOL_PRINTER.name,
  ippUri: SCHOOL_PRINTER.ippUri ?? null,
  reachable: true,
  state: 'idle',
  stateReasons: ['media-low-warning'],
  alertDescriptions: ['Low Paper Tray1'],
  acceptingJobs: true,
  queuedJobCount: 0,
  inputTrays: [{ name: 'Tray 1', level: 50, maxCapacity: 500, status: 0 }],
  markers: [{ name: 'Black Toner', markerType: 'toner', color: '#000000', level: 80, lowLevel: 10, highLevel: 100 }],
  blockingErrors: [],
  warnings: ['Low Paper Tray1'],
};

const BLOCKED_STATUS: PrinterStatus = {
  printerName: SCHOOL_PRINTER.name,
  ippUri: SCHOOL_PRINTER.ippUri ?? null,
  reachable: true,
  state: 'stopped',
  stateReasons: ['paused'],
  alertDescriptions: ['Printer paused'],
  acceptingJobs: false,
  queuedJobCount: 2,
  inputTrays: [],
  markers: [],
  blockingErrors: ['Printer is stopped', 'Printer is not accepting jobs'],
  warnings: [],
};

describe('Cubby Batch Printing & Printer Settings', () => {
  it('manages local Printers in Settings including add, edit, default, delete, and live IPP test', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'PrintersSettingsVault' });
    ctx.shell.setCupsQueues(['KONICA_MINOLTA_bizhub_C458', 'Home_LaserJet']);
    ctx.shell.setMacOsPrintPresets('KONICA_MINOLTA_bizhub_C458', ['School Auth', 'A3 Color']);
    ctx.shell.setPrinterStatus(WARNING_STATUS);

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // Open Settings -> Printers tab
    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    await user.click(within(settingsModal).getByRole('tab', { name: /^printers$/i }));

    const printersPanel = await within(settingsModal).findByTestId('printers-settings');
    expect(within(printersPanel).getByText(/no printers configured yet/i)).toBeInTheDocument();

    // Quick-add School C458
    await user.click(within(printersPanel).getByRole('button', { name: /add school c458/i }));
    const form = await within(printersPanel).findByTestId('printer-form');
    await user.type(within(form).getByLabelText(/saved macos print preset/i), 'School Auth');
    await user.click(within(form).getByRole('button', { name: /^add printer$/i }));

    await waitFor(() => {
      expect(within(printersPanel).getByText('KONICA MINOLTA bizhub C458')).toBeInTheDocument();
    });
    expect(within(printersPanel).getByText('School Auth')).toBeInTheDocument();

    // Test live IPP connection
    await user.click(within(printersPanel).getByRole('button', { name: /test connection/i }));
    const testStatus = await within(printersPanel).findByTestId('printer-test-status');
    expect(testStatus).toHaveTextContent(/Low Paper Tray1/i);

    // Add a second home printer and set it as default
    await user.click(within(printersPanel).getByRole('button', { name: /^add printer$/i }));
    const form2 = await within(printersPanel).findByTestId('printer-form');
    await user.type(within(form2).getByLabelText(/display name/i), 'Home LaserJet');
    const queueInput = within(form2).getByLabelText(/cups queue/i);
    await user.clear(queueInput);
    await user.type(queueInput, 'Home_LaserJet');
    await user.click(within(form2).getByRole('button', { name: /^add printer$/i }));

    await waitFor(() => {
      expect(within(printersPanel).getByText('Home LaserJet')).toBeInTheDocument();
    });

    const homeCard = within(printersPanel)
      .getAllByTestId('printer-card')
      .find((el) => el.textContent?.includes('Home LaserJet'))!;
    await user.click(within(homeCard).getByRole('button', { name: /set default/i }));

    await waitFor(() => {
      expect(within(homeCard).getByText('Default')).toBeInTheDocument();
    });

    // Delete Home LaserJet
    await user.click(within(homeCard).getByRole('button', { name: /delete home laserjet/i }));
    await waitFor(() => {
      expect(within(printersPanel).queryByText('Home LaserJet')).not.toBeInTheDocument();
    });
  });

  it('opens Print Batch from Timetable Print Day with deduplicated Slot badges, Save as default, and skipped Open in Default App', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'TimetablePrintDayVault',
      seed: {
        lessons: [{ key: 'phonics', title: 'Phonics Lesson' }],
        fileAssets: [
          { key: 'sheet', filename: 'phonics-sheet.pdf', title: 'Phonics Sheet', lessonKeys: ['phonics'] },
          { key: 'audio', filename: 'phonics-song.mp3', title: 'Phonics Song', lessonKeys: ['phonics'] },
          { key: 'trayPdf', filename: 'unscheduled.pdf', title: 'Unscheduled Sheet' },
        ],
        textAssets: [
          { key: 'lyrics', title: 'Song Lyrics', notesMarkdown: 'Sing along', lessonKey: 'phonics' },
        ],
      },
    });
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterStatus(WARNING_STATUS);

    // Create a Print Profile and schedule the Lesson + duplicate Asset on Monday of the current week
    await ctx.vault.mutate({
      op: 'createPrintProfile',
      input: {
        name: 'Class Worksheet',
        paperSize: 'a4',
        paperSource: 'auto',
        copies: 20,
        colorMode: 'grayscale',
        duplexMode: 'twoSidedLongEdge',
        scalingMode: 'actualSize',
      },
    });

    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [
          { startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning Circle', slots: [] },
          { startTime: '10:30', endTime: '11:30', defaultLabel: 'Literacy', slots: [] },
        ],
      },
    });

    const snapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = snapshot.timetable!.week;
    const row1 = week.rows[0];
    const row2 = week.rows[1];

    // Schedule Phonics Lesson in Monday Row 1, duplicate Phonics Sheet directly in Monday Row 2
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: row1.id,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.phonics.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: row2.id,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheet.id,
      },
    });
    // Add Unscheduled Tray PDF (must be excluded from Print Day)
    await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: week.weekStartDate,
        itemKind: 'asset',
        itemId: ctx.assets.trayPdf.id,
      },
    });
    // Mark Tuesday as Day Off (must NOT show Print Day button)
    await ctx.vault.mutate({
      op: 'setTimetableDayOff',
      input: {
        weekStartDate: week.weekStartDate,
        weekday: 2,
        isDayOff: true,
        reason: 'Holiday',
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // Navigate to Timetable
    await user.click(await screen.findByRole('button', { name: /timetable/i }));
    const dayHeaders = await screen.findAllByTestId('timetable-day-header');
    const mondayHeader = dayHeaders.find((h) => h.getAttribute('data-weekday') === '1')!;
    const tuesdayHeader = dayHeaders.find((h) => h.getAttribute('data-weekday') === '2')!;

    expect(within(tuesdayHeader).queryByTestId('print-day-btn')).not.toBeInTheDocument();
    await user.click(within(mondayHeader).getByTestId('print-day-btn'));

    const modal = await screen.findByTestId('print-batch-modal');

    // Warning banner is shown and does NOT block printing
    const statusBanner = await within(modal).findByTestId('ipp-status-banner');
    expect(statusBanner).toHaveAttribute('data-status-level', 'warning');
    expect(statusBanner).toHaveTextContent(/Low Paper Tray1/i);

    // Only 1 deduplicated printable row (Phonics Sheet), NOT Unscheduled Sheet
    const printableRows = within(modal).getAllByTestId('print-batch-row');
    expect(printableRows).toHaveLength(1);
    expect(printableRows[0]).toHaveTextContent('Phonics Sheet');
    expect(modal).not.toHaveTextContent('Unscheduled Sheet');

    // Slot badges include both Morning Circle and Literacy
    const badges = within(printableRows[0]).getByTestId('slot-badges');
    expect(badges).toHaveTextContent('Morning Circle');
    expect(badges).toHaveTextContent('Literacy');

    // Skipped section shows Phonics Song (with Open in Default App) and Song Lyrics (no open button)
    const skippedSection = within(modal).getByTestId('skipped-items-section');
    const skippedRows = within(skippedSection).getAllByTestId('skipped-item-row');
    expect(skippedRows).toHaveLength(2);
    const audioSkipped = skippedRows.find((r) => r.textContent?.includes('Phonics Song'))!;
    await user.click(within(audioSkipped).getByRole('button', { name: /open in default app/i }));
    expect(ctx.shell.getOpenedAssetIds()).toContain(ctx.assets.audio.id);

    // Quick-apply Class Worksheet profile + override tray to Bypass Tray + Save as default
    const profileSelect = within(printableRows[0]).getByLabelText(/print profile for phonics sheet/i);
    const worksheetOpt = within(profileSelect).getByRole('option', {
      name: 'Class Worksheet',
    }) as HTMLOptionElement;
    await user.selectOptions(profileSelect, worksheetOpt.value);
    await user.selectOptions(
      within(printableRows[0]).getByLabelText(/tray for phonics sheet/i),
      'bypassTray'
    );

    const saveDefaultBtn = within(printableRows[0]).getByRole('button', {
      name: /save as default/i,
    });
    await user.click(saveDefaultBtn);
    await waitFor(() => {
      expect(within(printableRows[0]).getByText(/saved as default/i)).toBeInTheDocument();
    });

    // Confirm persisted in real Rust Vault
    const refreshed = await ctx.vault.query({ op: 'getVaultSnapshot', input: {} });
    const persistedSheet = refreshed.assets.find((a) => a.id === ctx.assets.sheet.id)!;
    expect(persistedSheet.effectivePrintSettings.copies).toBe(20);
    expect(persistedSheet.effectivePrintSettings.paperSource).toBe('bypassTray');
  });

  it('handles IPP preflight blocking with override, mid-batch halt, Retry remaining, and Lesson/Group/Asset Print entry points', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintBatchRetryVault',
      seed: {
        lessons: [{ key: 'craft', title: 'Winter Craft' }],
        fileAssets: [
          { key: 'pdf1', filename: 'step1.pdf', title: 'Step 1 Template', lessonKeys: ['craft'] },
          { key: 'pdf2', filename: 'step2.pdf', title: 'Step 2 Cutout', lessonKeys: ['craft'] },
          { key: 'pdf3', filename: 'step3.pdf', title: 'Step 3 Poster', lessonKeys: ['craft'] },
        ],
      },
    });
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterStatus(BLOCKED_STATUS);

    let submitAttempt = 0;
    ctx.shell.setSubmitPrintBatchHandler((input) => {
      submitAttempt += 1;
      if (submitAttempt === 1) {
        return {
          printerId: input.plan.printer.id,
          printerName: input.plan.printer.name,
          haltedOnError: true,
          outcomes: [
            {
              id: input.plan.items[0].id,
              label: input.plan.items[0].label,
              status: 'submitted',
              cupsJobId: 'C458-101',
              error: null,
            },
            {
              id: input.plan.items[1].id,
              label: input.plan.items[1].label,
              status: 'failed',
              cupsJobId: null,
              error: 'CUPS connection dropped',
            },
            {
              id: input.plan.items[2].id,
              label: input.plan.items[2].label,
              status: 'unsent',
              cupsJobId: null,
              error: null,
            },
          ],
        };
      }
      return {
        printerId: input.plan.printer.id,
        printerName: input.plan.printer.name,
        haltedOnError: false,
        outcomes: input.plan.items.map((item, idx) => ({
          id: item.id,
          label: item.label,
          status: 'submitted' as const,
          cupsJobId: `C458-20${idx + 1}`,
          error: null,
        })),
      };
    });

    // Also create an Asset Group for testing the Asset Group Inspector Print button
    await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Craft Pack',
        assetIds: [ctx.assets.pdf1.id, ctx.assets.pdf2.id],
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // 1. Open Lesson detail and click Print
    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Winter Craft'));
    await user.click(await screen.findByTestId('print-lesson-btn'));

    const modal = await screen.findByTestId('print-batch-modal');
    const banner = await within(modal).findByTestId('ipp-status-banner');
    expect(banner).toHaveAttribute('data-status-level', 'blocked');

    // Print button is disabled while blocked
    const printBtn = within(modal).getByRole('button', { name: /print \(3\)/i });
    expect(printBtn).toBeDisabled();

    // Check override preflight -> Print becomes enabled
    await user.click(within(modal).getByLabelText(/print anyway/i));
    expect(printBtn).toBeEnabled();

    // Submit -> halts on item 2 with Retry remaining
    await user.click(printBtn);
    const retryBtn = await within(modal).findByRole('button', { name: /retry remaining/i });
    expect(within(modal).getByText(/C458-101/)).toBeInTheDocument();
    expect(within(modal).getByText(/CUPS connection dropped/)).toBeInTheDocument();
    expect(within(modal).getByText('Unsent')).toBeInTheDocument();

    // Click Retry remaining -> submits ONLY items 2 & 3
    await user.click(retryBtn);
    await waitFor(() => {
      expect(within(modal).getByText(/C458-201/)).toBeInTheDocument();
      expect(within(modal).getByText(/C458-202/)).toBeInTheDocument();
    });
    // F8: Footer counts all 3 submitted jobs across initial + retry passes
    expect(within(modal).getByText(/Submitted 3 jobs/i)).toBeInTheDocument();

    const submitCalls = ctx.shell.getSubmitPrintBatchCalls();
    expect(submitCalls).toHaveLength(2);
    expect(submitCalls[1].plan.items.map((i) => i.id)).toEqual([
      ctx.assets.pdf2.id,
      ctx.assets.pdf3.id,
    ]);

    // Close modal
    await user.click(within(modal).getByRole('button', { name: /close print batch/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('print-batch-modal')).not.toBeInTheDocument();
    });

    // 2. Test Asset Group Inspector & Asset Inspector Print entry points
    await user.click(await screen.findByRole('button', { name: /back to/i }));
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));

    // Open Asset Group Inspector -> Print
    await user.click(await screen.findByText('Craft Pack'));
    await user.click(await screen.findByTestId('print-group-btn'));
    const groupModal = await screen.findByTestId('print-batch-modal');
    expect(await within(groupModal).findAllByTestId('print-batch-row')).toHaveLength(2);
    await user.click(within(groupModal).getByRole('button', { name: /close print batch/i }));

    // Close group inspector, open single Asset Inspector -> Print
    await user.click(screen.getByRole('button', { name: /close asset group inspector/i }));
    await user.click(await screen.findByText('Step 3 Poster'));
    await user.click(await screen.findByTestId('print-asset-btn'));
    const assetModal = await screen.findByTestId('print-batch-modal');
    expect(await within(assetModal).findAllByTestId('print-batch-row')).toHaveLength(1);
    expect(assetModal).toHaveTextContent('Step 3 Poster');
  });

  it('renders IPP trays/markers, removes Phase-1 skipped rows, and resets Retry remaining on printer switch', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintBatchRegressionVault',
      seed: {
        lessons: [{ key: 'craft', title: 'Winter Craft' }],
        fileAssets: [
          { key: 'pdf1', filename: 'step1.pdf', title: 'Step 1 Template', lessonKeys: ['craft'] },
          { key: 'pdf2', filename: 'step2.pdf', title: 'Step 2 Cutout', lessonKeys: ['craft'] },
          { key: 'pdf3', filename: 'step3.pdf', title: 'Step 3 Poster', lessonKeys: ['craft'] },
        ],
      },
    });

    ctx.shell.setPrinters([
      {
        id: 'c458',
        name: 'School C458',
        cupsQueue: 'KONICA_MINOLTA_bizhub_C458',
        ippUri: 'http://192.168.48.255:631/ipp',
        macosPresetName: 'School Auth',
        driverDialect: 'konicaMinoltaC458',
        isDefault: true,
        maxCopiesPerItem: 100,
        maxTotalSheetsPerBatch: 500,
      },
      {
        id: 'backup-laser',
        name: 'Backup Laser',
        cupsQueue: 'Office_Laser',
        ippUri: null,
        macosPresetName: null,
        driverDialect: 'genericCups',
        isDefault: false,
        maxCopiesPerItem: 50,
        maxTotalSheetsPerBatch: 200,
      },
    ]);

    ctx.shell.setPrinterStatus({
      printerName: 'School C458',
      ippUri: 'http://192.168.48.255:631/ipp',
      reachable: true,
      state: 'idle',
      stateReasons: [],
      alertDescriptions: [],
      acceptingJobs: true,
      queuedJobCount: 1,
      inputTrays: [
        {
          name: 'Tray 1 (A4)',
          maxCapacity: 500,
          level: 320,
          status: 0,
        },
      ],
      markers: [
        {
          name: 'Cyan Toner',
          markerType: 'toner',
          color: '#00FFFF',
          level: 75,
          lowLevel: 10,
          highLevel: 100,
        },
      ],
      blockingErrors: [],
      warnings: [],
    });

    // Phase 1 skips pdf2 (conversion failure) and leaves pdf1 + pdf3 printable
    ctx.shell.setPreparePrintBatchHandler((input) => ({
      printer: { ...input.printer },
      items: input.items
        .filter((item) => item.id !== ctx.assets.pdf2.id)
        .map((item) => ({
          id: item.id,
          label: item.label,
          sourcePath: item.filePath,
          printablePath: item.filePath,
          settings: { ...item.settings },
          estimatedPages: 1,
          estimatedSheets: item.settings.copies ?? 1,
        })),
      skippedItems: input.items
        .filter((item) => item.id === ctx.assets.pdf2.id)
        .map((item) => ({
          id: item.id,
          label: item.label,
          sourcePath: item.filePath,
          kind: 'conversionFailed' as const,
          reason: 'LibreOffice conversion failed',
          fileExists: true,
        })),
      totalEstimatedSheets: 2,
      printerStatus: null,
      preflightBlocked: false,
    }));

    // Halt on first item so Retry remaining appears
    ctx.shell.setSubmitPrintBatchHandler((input) => ({
      printerId: input.plan.printer.id,
      printerName: input.plan.printer.name,
      haltedOnError: true,
      outcomes: [
        {
          id: input.plan.items[0].id,
          label: input.plan.items[0].label,
          status: 'failed',
          cupsJobId: null,
          error: 'Printer offline',
        },
        ...input.plan.items.slice(1).map((item) => ({
          id: item.id,
          label: item.label,
          status: 'unsent' as const,
          cupsJobId: null,
          error: null,
        })),
      ],
    }));

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Winter Craft'));
    await user.click(await screen.findByTestId('print-lesson-btn'));

    const modal = await screen.findByTestId('print-batch-modal');
    // F1: Live IPP trays and toner markers are visible inside the status banner
    const trays = await within(modal).findByTestId('ipp-input-trays');
    expect(trays).toHaveTextContent('Tray 1 (A4)');
    expect(trays).toHaveTextContent('320/500');
    const markers = await within(modal).findByTestId('ipp-markers');
    expect(markers).toHaveTextContent('Cyan Toner');
    expect(markers).toHaveTextContent('75%');

    // Click Print -> pdf2 is skipped in Phase 1 and removed from printable rows (S6/F4)
    await user.click(within(modal).getByRole('button', { name: /print \(3\)/i }));
    await within(modal).findByRole('button', { name: /retry remaining/i });

    expect(within(modal).getAllByTestId('print-batch-row')).toHaveLength(2);
    const skippedSection = within(modal).getByTestId('skipped-items-section');
    expect(skippedSection).toHaveTextContent('LibreOffice conversion failed');

    // F3: Switching printer clears stale Retry remaining and restores Print (2) for the new printer
    const printerSelect = within(modal).getByRole('combobox', { name: /^printer$/i });
    await user.selectOptions(printerSelect, 'backup-laser');
    expect(within(modal).queryByRole('button', { name: /retry remaining/i })).not.toBeInTheDocument();
    expect(within(modal).getByRole('button', { name: /print \(2\)/i })).toBeEnabled();
  });
});
