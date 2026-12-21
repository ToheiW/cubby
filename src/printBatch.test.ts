import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { PrinterConfig, PrinterStatus } from '$lib/types';
import { formatWeekDateRange } from '$lib/utils/timetableDate';
import App from './App.svelte';
import { createTestVault, openLibraryAll, openTimetableWeek } from './test/testVaultHarness';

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
  it('manages local Printers in Settings including add, edit, default, delete confirmation with auto-promote, and live IPP test', async () => {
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

    // Quick-fill Konica Minolta C458 from empty state
    await user.click(
      within(printersPanel).getByRole('button', { name: /quick-fill konica minolta c458/i })
    );
    const form = await within(printersPanel).findByTestId('printer-form');
    expect(within(form).getByTestId('c458-prefill-notice')).toBeInTheDocument();

    // Discovered macOS Driver Auth Setup appears as a visible <select>
    const authSelect = await waitFor(() => {
      const el = within(form).getByLabelText(/macos driver auth setup/i);
      expect(el.tagName).toBe('SELECT');
      return el as HTMLSelectElement;
    });
    await user.selectOptions(authSelect, 'School Auth');
    await user.click(within(form).getByRole('button', { name: /^add printer$/i }));

    await waitFor(() => {
      expect(within(printersPanel).getByText('KONICA MINOLTA bizhub C458')).toBeInTheDocument();
    });
    expect(within(printersPanel).getByText('School Auth')).toBeInTheDocument();
    expect(
      within(printersPanel).getByText(/safety limits: up to 100 copies · 500 sheets\/batch/i)
    ).toBeInTheDocument();

    // Test live IPP connection on saved card (plain-language state, unitized tray, timestamp, dismiss)
    await user.click(within(printersPanel).getByRole('button', { name: /test connection/i }));
    const testStatus = await within(printersPanel).findByTestId('printer-test-status');
    expect(testStatus).toHaveTextContent(/ready with warnings · ready/i);
    expect(testStatus).toHaveTextContent(/Low Paper Tray1/i);
    expect(testStatus).toHaveTextContent(/50\/500 sheets/i);
    expect(testStatus).toHaveTextContent(/tested just now/i);

    // Dismiss test status
    await user.click(within(testStatus).getByRole('button', { name: /dismiss connection test/i }));
    expect(within(printersPanel).queryByTestId('printer-test-status')).not.toBeInTheDocument();

    // Add a second home printer via visible macOS Printer picker and set it as default
    await user.click(within(printersPanel).getByRole('button', { name: /^add printer$/i }));
    const form2 = await within(printersPanel).findByTestId('printer-form');
    await user.selectOptions(within(form2).getByLabelText(/^macos printer$/i), 'Home_LaserJet');
    const nameInput = within(form2).getByLabelText(/^printer name$/i);
    await user.clear(nameInput);
    await user.type(nameInput, 'Home LaserJet');
    await user.click(within(form2).getByRole('button', { name: /^add printer$/i }));

    await waitFor(() => {
      expect(within(printersPanel).getByText('Home LaserJet')).toBeInTheDocument();
    });

    const homeCard = within(printersPanel)
      .getAllByTestId('printer-card')
      .find((el) => el.textContent?.includes('Home LaserJet'))!;
    expect(homeCard).toHaveTextContent(/add a network status address to check live ink & paper/i);

    await user.click(within(homeCard).getByRole('button', { name: /set default/i }));
    await waitFor(() => {
      expect(within(homeCard).getByText('Default')).toBeInTheDocument();
    });

    // Delete Home LaserJet (current Default) -> inline confirmation notes auto-promotion
    await user.click(within(homeCard).getByRole('button', { name: /delete home laserjet/i }));
    const deleteConfirm = await within(homeCard).findByTestId('delete-printer-confirm');
    expect(deleteConfirm).toHaveAttribute('role', 'alertdialog');
    expect(deleteConfirm).toHaveTextContent(/automatically make/i);
    expect(deleteConfirm).toHaveTextContent(/KONICA MINOLTA bizhub C458/i);

    await user.click(within(deleteConfirm).getByRole('button', { name: /^delete printer$/i }));
    await waitFor(() => {
      expect(within(printersPanel).queryByText('Home LaserJet')).not.toBeInTheDocument();
    });

    // Remaining printer was automatically promoted back to Default
    const c458Card = within(printersPanel)
      .getAllByTestId('printer-card')
      .find((el) => el.textContent?.includes('KONICA MINOLTA bizhub C458'))!;
    expect(within(c458Card).getByText('Default')).toBeInTheDocument();
    expect(within(printersPanel).getByTestId('printer-status-banner')).toHaveTextContent(
      /is now your default printer/i
    );
  });

  it('shows a mutually exclusive Printers load-error state with Try Again recovery', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'PrintersLoadErrorVault' });
    const listSpy = vi
      .spyOn(ctx.shell, 'listPrinters')
      .mockRejectedValueOnce(new Error('Could not read printers.json'));

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    await user.click(within(settingsModal).getByRole('tab', { name: /^printers$/i }));

    const printersPanel = await within(settingsModal).findByTestId('printers-settings');
    const errorCard = await within(printersPanel).findByTestId('printers-load-error');
    expect(errorCard).toHaveTextContent(/couldn.?t load your saved printers/i);
    expect(errorCard).toHaveTextContent(/Could not read printers\.json/);
    expect(within(printersPanel).queryByText(/no printers configured yet/i)).not.toBeInTheDocument();

    await user.click(within(errorCard).getByRole('button', { name: /try again/i }));
    await waitFor(() => {
      expect(within(printersPanel).queryByTestId('printers-load-error')).not.toBeInTheDocument();
      expect(within(printersPanel).getByText(/no printers configured yet/i)).toBeInTheDocument();
    });
    expect(listSpy).toHaveBeenCalledTimes(2);
  });

  it('validates IPP URI schemes and supports inline Test Connection inside the Printer form', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'PrintersFormValidationVault' });
    ctx.shell.setCupsQueues(['Office_Copier']);
    ctx.shell.setPrinterStatus({
      ...BLOCKED_STATUS,
      inputTrays: [{ name: 'Tray 1', level: 0, maxCapacity: 500, status: 0 }],
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    await user.click(within(settingsModal).getByRole('tab', { name: /^printers$/i }));

    const printersPanel = await within(settingsModal).findByTestId('printers-settings');
    await user.click(within(printersPanel).getByRole('button', { name: /^add printer$/i }));

    const form = await within(printersPanel).findByTestId('printer-form');
    await user.selectOptions(within(form).getByLabelText(/^macos printer$/i), 'Office_Copier');

    // Expand Advanced & Safety Limits and enter an invalid URI
    await user.click(within(form).getByText(/advanced & safety limits/i));
    const ippInput = within(form).getByLabelText(/network status address/i);
    await user.type(ippInput, 'ftp://192.168.1.50');

    const inlineTestBtn = within(form).getByTestId('form-test-connection-btn');
    expect(inlineTestBtn).toBeDisabled();

    await user.click(within(form).getByRole('button', { name: /^add printer$/i }));
    expect(ippInput).toHaveAttribute('aria-invalid', 'true');
    expect(within(form).getByText(/starting with http:\/\/, https:\/\/, ipp:\/\/, or ipps:\/\//i)).toBeInTheDocument();

    // Fix URI -> inline Test Connection enables and displays plain-language state + Empty tray
    await user.clear(ippInput);
    await user.type(ippInput, 'ipp://192.168.1.50:631/ipp');
    expect(inlineTestBtn).toBeEnabled();

    await user.click(inlineTestBtn);
    const formStatus = await within(form).findByTestId('form-printer-test-status');
    expect(formStatus).toHaveTextContent(/unavailable · paused \/ needs attention/i);
    expect(formStatus).toHaveTextContent(/printer is stopped/i);
    expect(within(formStatus).getByTestId('printer-test-trays')).toHaveTextContent(/Tray 1:.*Empty/i);
  });

  it('guards dirty Printer edits on Escape and SettingsModal tab switching', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'PrintersGuardVault' });
    ctx.shell.setCupsQueues(['Office_Copier']);

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    await user.click(within(settingsModal).getByRole('tab', { name: /^printers$/i }));

    const printersPanel = await within(settingsModal).findByTestId('printers-settings');
    await user.click(within(printersPanel).getByRole('button', { name: /^add printer$/i }));

    const form = await within(printersPanel).findByTestId('printer-form');
    await user.type(within(form).getByLabelText(/^printer name$/i), 'Hallway Copier');

    // Escape prompts inline discard instead of closing SettingsModal
    await user.keyboard('{Escape}');
    const discardConfirm = await within(form).findByTestId('printer-discard-confirm');
    expect(discardConfirm).toHaveAttribute('role', 'alertdialog');
    expect(screen.getByTestId('settings-modal')).toBeInTheDocument();

    await user.click(within(discardConfirm).getByRole('button', { name: /keep editing/i }));
    expect(within(form).queryByTestId('printer-discard-confirm')).not.toBeInTheDocument();
    expect((within(form).getByLabelText(/^printer name$/i) as HTMLInputElement).value).toBe(
      'Hallway Copier'
    );

    // Switching tabs triggers SettingsModal's unsaved guard
    await user.click(within(settingsModal).getByRole('tab', { name: /^print profiles$/i }));
    const modalGuard = await within(settingsModal).findByTestId('settings-unsaved-guard');
    expect(modalGuard).toHaveTextContent(/discard and switch to print profiles/i);

    await user.click(within(modalGuard).getByRole('button', { name: /discard & switch/i }));
    await waitFor(() => {
      expect(within(settingsModal).getByTestId('print-profiles-settings')).toBeInTheDocument();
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

    // Navigate to Timetable Week View
    await openTimetableWeek();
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

    // Batch and per-row Grayscale checkboxes default to unchecked (Color)
    const batchGrayscale = within(modal).getByLabelText(
      /set all assets to grayscale/i
    ) as HTMLInputElement;
    const rowGrayscale = within(printableRows[0]).getByLabelText(
      /grayscale for phonics sheet/i
    ) as HTMLInputElement;
    expect(batchGrayscale.checked).toBe(false);
    expect(rowGrayscale.checked).toBe(false);

    // Quick-apply Class Worksheet profile (which is grayscale) + override tray to Bypass Tray + Save as default
    const profileSelect = within(printableRows[0]).getByLabelText(/print profile for phonics sheet/i);
    const worksheetOpt = within(profileSelect).getByRole('option', {
      name: 'Class Worksheet',
    }) as HTMLOptionElement;
    await user.selectOptions(profileSelect, worksheetOpt.value);
    expect(rowGrayscale.checked).toBe(true);
    expect(batchGrayscale.checked).toBe(true);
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
    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Winter Craft'));
    await user.click(await screen.findByTestId('print-lesson-btn'));

    const modal = await screen.findByTestId('print-batch-modal');
    const banner = await within(modal).findByTestId('ipp-status-banner');
    expect(banner).toHaveAttribute('data-status-level', 'blocked');

    // Print button is disabled while blocked
    const printBtn = within(modal).getByRole('button', { name: /print \(3\)/i });
    expect(printBtn).toBeDisabled();

    // Toggling batch-level Grayscale checkbox updates all 3 rows and toggles back to Color
    const batchGrayscale = within(modal).getByLabelText(
      /set all assets to grayscale/i
    ) as HTMLInputElement;
    expect(batchGrayscale.checked).toBe(false);
    await user.click(batchGrayscale);
    expect(batchGrayscale.checked).toBe(true);
    for (const row of within(modal).getAllByTestId('print-batch-row')) {
      expect(
        (within(row).getByLabelText(/grayscale for/i) as HTMLInputElement).checked
      ).toBe(true);
    }
    await user.click(batchGrayscale);
    expect(batchGrayscale.checked).toBe(false);

    // Check override preflight -> Print escalates to amber "Print anyway (3)" and becomes enabled
    await user.click(within(modal).getByLabelText(/print anyway/i));
    expect(printBtn).toBeEnabled();
    expect(printBtn).toHaveTextContent(/print anyway \(3\)/i);

    // Submit -> halts on item 2 with Retry remaining (2)
    await user.click(printBtn);
    const retryBtn = await within(modal).findByRole('button', { name: /retry remaining \(2\)/i });
    expect(within(modal).getByText(/C458-101/)).toBeInTheDocument();
    expect(within(modal).getByTestId('row-error-callout')).toHaveTextContent(
      /CUPS connection dropped/
    );
    expect(within(modal).getByText('Unsent')).toBeInTheDocument();

    // Click Retry remaining -> submits ONLY items 2 & 3
    await user.click(retryBtn);
    await waitFor(() => {
      expect(within(modal).getByText(/C458-201/)).toBeInTheDocument();
      expect(within(modal).getByText(/C458-202/)).toBeInTheDocument();
    });
    // Footer counts all 3 sent jobs across initial + retry passes and shows Done + Print again (F1)
    expect(within(modal).getByText(/Sent 3 jobs/i)).toBeInTheDocument();
    expect(within(modal).getByRole('button', { name: /^print again$/i })).toBeInTheDocument();
    const doneBtn = within(modal).getByRole('button', { name: /^done$/i });

    const submitCalls = ctx.shell.getSubmitPrintBatchCalls();
    expect(submitCalls).toHaveLength(2);
    expect(submitCalls[1].plan.items.map((i) => i.id)).toEqual([
      ctx.assets.pdf2.id,
      ctx.assets.pdf3.id,
    ]);

    // Close modal via primary Done button
    await user.click(doneBtn);
    await waitFor(() => {
      expect(screen.queryByTestId('print-batch-modal')).not.toBeInTheDocument();
    });

    // 2. Test Asset Group Inspector & Asset Inspector Print entry points
    await user.click(await screen.findByRole('button', { name: /back to/i }));
    await openLibraryAll();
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

    await openLibraryAll();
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

    // Click Print -> pdf2 is skipped in Phase 1 and removed from printable rows (S6/F4/F9)
    await user.click(within(modal).getByRole('button', { name: /print \(3\)/i }));
    await within(modal).findByRole('button', { name: /retry remaining \(2\)/i });

    expect(within(modal).getByTestId('phase1-skipped-alert')).toHaveTextContent(
      /1 Asset couldn't be prepared/i
    );
    expect(within(modal).getAllByTestId('print-batch-row')).toHaveLength(2);
    const skippedSection = within(modal).getByTestId('skipped-items-section');
    expect(skippedSection).toHaveTextContent('LibreOffice conversion failed');

    // F3: Switching printer clears stale Retry remaining and restores Print (2) for the new printer
    const printerSelect = within(modal).getByRole('combobox', { name: /^printer$/i });
    await user.selectOptions(printerSelect, 'backup-laser');
    expect(within(modal).queryByRole('button', { name: /retry remaining/i })).not.toBeInTheDocument();
    expect(within(modal).getByRole('button', { name: /print \(2\)/i })).toBeEnabled();
  });

  it('enforces Print Batch guardrails: Options disclosure, inline validation, Select All, halted-row edits, large-batch confirm, and Printer Settings stacking', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintBatchGuardrailsVault',
      seed: {
        lessons: [{ key: 'art', title: 'Art Activity' }],
        fileAssets: [
          { key: 'a1', filename: 'sheet-a.pdf', title: 'Sheet A', lessonKeys: ['art'] },
          { key: 'a2', filename: 'sheet-b.pdf', title: 'Sheet B', lessonKeys: ['art'] },
        ],
      },
    });
    ctx.shell.setPrinters([SCHOOL_PRINTER]);
    ctx.shell.setPrinterStatus({
      ...WARNING_STATUS,
      warnings: [],
      alertDescriptions: [],
      stateReasons: [],
    });

    let submitAttempt = 0;
    let lastPreparedCopiesForA2 = 0;
    ctx.shell.setPreparePrintBatchHandler((input) => {
      const a2Item = input.items.find((i) => i.id === ctx.assets.a2.id);
      if (a2Item) {
        lastPreparedCopiesForA2 = a2Item.settings.copies ?? 1;
      }
      return {
        printer: { ...input.printer },
        items: input.items.map((item) => ({
          id: item.id,
          label: item.label,
          sourcePath: item.filePath,
          printablePath: item.filePath,
          settings: { ...item.settings },
          estimatedPages: 1,
          estimatedSheets: item.settings.copies ?? 1,
        })),
        skippedItems: [],
        totalEstimatedSheets: input.items.reduce(
          (sum, item) => sum + (item.settings.copies ?? 1),
          0
        ),
        printerStatus: null,
        preflightBlocked: false,
      };
    });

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
              cupsJobId: 'C458-301',
              error: null,
            },
            {
              id: input.plan.items[1].id,
              label: input.plan.items[1].label,
              status: 'failed',
              cupsJobId: null,
              error: 'Paper jam in Tray 1',
            },
          ],
        };
      }
      return {
        printerId: input.plan.printer.id,
        printerName: input.plan.printer.name,
        haltedOnError: false,
        outcomes: input.plan.items.map((item) => ({
          id: item.id,
          label: item.label,
          status: 'submitted' as const,
          cupsJobId: 'C458-302',
          error: null,
        })),
      };
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Art Activity'));
    await user.click(await screen.findByTestId('print-lesson-btn'));

    const modal = await screen.findByTestId('print-batch-modal');
    const batchRows = await within(modal).findAllByTestId('print-batch-row');
    expect(batchRows).toHaveLength(2);

    // F4: Multi-row batch starts with secondary Options collapsed & scannable summary pill visible
    expect(within(batchRows[0]).queryByTestId('row-options-panel')).not.toBeInTheDocument();
    expect(within(batchRows[0]).getByTestId('row-settings-summary')).toHaveTextContent(
      /A4.*Auto.*(?:1-sided|One-sided).*All/
    );

    // Expand Options on row 0 and test F6 inline page range validation
    await user.click(within(batchRows[0]).getByRole('button', { name: /show options for sheet a/i }));
    const pageInput = within(batchRows[0]).getByLabelText(/page range for sheet a/i);
    await user.type(pageInput, '1 to 3');
    expect(pageInput).toHaveAttribute('aria-invalid', 'true');
    expect(within(batchRows[0]).getByText(/use page numbers or ranges/i)).toBeInTheDocument();
    expect(within(modal).getByRole('button', { name: /print \(2\)/i })).toBeDisabled();

    // Clear invalid range -> Print re-enables
    await user.clear(pageInput);
    expect(pageInput).not.toHaveAttribute('aria-invalid', 'true');
    expect(within(modal).getByRole('button', { name: /print \(2\)/i })).toBeEnabled();

    // F11: Select All unchecks all rows and rechecks them; scoped Grayscale affects only checked rows
    const selectAll = within(modal).getByLabelText(/select all assets/i) as HTMLInputElement;
    expect(selectAll.checked).toBe(true);
    await user.click(selectAll);
    expect(selectAll.checked).toBe(false);
    expect(within(modal).getByRole('button', { name: /print \(0\)/i })).toBeDisabled();
    await user.click(selectAll);
    expect(selectAll.checked).toBe(true);

    // Uncheck row 1, toggle master Grayscale -> only row 0 switches to Grayscale
    await user.click(within(batchRows[1]).getByLabelText(/include sheet b/i));
    const masterGray = within(modal).getByLabelText(/set all assets to grayscale/i);
    await user.click(masterGray);
    expect(
      (within(batchRows[0]).getByLabelText(/grayscale for sheet a/i) as HTMLInputElement).checked
    ).toBe(true);
    await user.click(within(batchRows[1]).getByLabelText(/include sheet b/i));
    expect(
      (within(batchRows[1]).getByLabelText(/grayscale for sheet b/i) as HTMLInputElement).checked
    ).toBe(false);

    // F13: Opening Printer Settings keeps PrintBatchModal open behind it and preserves edits
    await user.click(within(modal).getByRole('button', { name: /printer settings/i }));
    const settingsModal = await screen.findByTestId('settings-modal');
    expect(screen.getByTestId('print-batch-modal')).toBeInTheDocument();
    await user.click(within(settingsModal).getByRole('button', { name: /close settings/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('settings-modal')).not.toBeInTheDocument();
    });
    expect(
      (within(batchRows[0]).getByLabelText(/grayscale for sheet a/i) as HTMLInputElement).checked
    ).toBe(true);

    // F5: Large batch (>= 50 sheets) triggers inline two-step confirmation
    const copiesA1 = within(batchRows[0]).getByLabelText(/copies for sheet a/i);
    await user.clear(copiesA1);
    await user.type(copiesA1, '55');
    await user.click(within(modal).getByRole('button', { name: /print \(2\)/i }));
    const largeConfirm = within(modal).getByTestId('large-batch-confirm');
    expect(largeConfirm).toHaveTextContent(/56 sheets/i);
    await user.click(within(largeConfirm).getByRole('button', { name: /^cancel$/i }));

    // Reset row 0 back to saved default (F12)
    await user.click(within(batchRows[0]).getByRole('button', { name: /reset settings for sheet a/i }));
    expect((copiesA1 as HTMLInputElement).value).toBe('1');

    // Submit -> halts with row 0 Sent (locked) and row 1 Failed (editable)
    await user.click(within(modal).getByRole('button', { name: /print \(2\)/i }));
    await within(modal).findByRole('button', { name: /retry remaining \(1\)/i });

    // F2: Trying to close while halted asks for discard confirmation
    await user.click(within(modal).getByRole('button', { name: /^close$/i }));
    const discardPrompt = within(modal).getByTestId('discard-remaining-confirm');
    expect(discardPrompt).toHaveTextContent(/discard remaining unsent jobs/i);
    await user.click(within(discardPrompt).getByRole('button', { name: /keep open/i }));

    // F3: Row 0 is locked read-only; editing Row 1 preserves Retry remaining (1) and re-prepares with new copies
    expect(within(batchRows[0]).getByLabelText(/copies for sheet a/i)).toBeDisabled();
    const copiesA2 = within(batchRows[1]).getByLabelText(/copies for sheet b/i);
    expect(copiesA2).toBeEnabled();
    await user.clear(copiesA2);
    await user.type(copiesA2, '4');

    const retryRemainingBtn = within(modal).getByRole('button', { name: /retry remaining \(1\)/i });
    await user.click(retryRemainingBtn);

    await waitFor(() => {
      expect(within(modal).getByRole('button', { name: /^done$/i })).toBeInTheDocument();
    });
    expect(lastPreparedCopiesForA2).toBe(4);

    // F1: Clicking "Print again" resets to review mode
    await user.click(within(modal).getByRole('button', { name: /^print again$/i }));
    expect(within(modal).getByRole('button', { name: /print \(2\)/i })).toBeEnabled();
  });

  it('allows valid page ranges on Office docs, renders empty tray as Empty, handles Phase-1 safety cap completion, halted master Grayscale, and Escape from AssetGroupInspectorDrawer', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintBatchCodeReviewFixesVault',
      seed: {
        lessons: [{ key: 'reading', title: 'Reading Pack' }],
        fileAssets: [
          {
            key: 'doc',
            filename: 'reading-guide.docx',
            title: 'Reading Guide',
            lessonKeys: ['reading'],
          },
          {
            key: 'sheet',
            filename: 'reading-sheet.pdf',
            title: 'Reading Sheet',
            lessonKeys: ['reading'],
          },
        ],
      },
    });

    await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Reading Group',
        assetIds: [ctx.assets.doc.id, ctx.assets.sheet.id],
      },
    });

    const tightCapPrinter: PrinterConfig = {
      ...SCHOOL_PRINTER,
      maxCopiesPerItem: 100,
      maxTotalSheetsPerBatch: 10,
    };
    ctx.shell.setPrinters([tightCapPrinter]);
    ctx.shell.setPrinterStatus({
      ...WARNING_STATUS,
      warnings: [],
      alertDescriptions: [],
      stateReasons: [],
      inputTrays: [{ name: 'Tray 1', level: 0, maxCapacity: 500, status: 0 }],
    });

    let prepareCalls = 0;
    ctx.shell.setPreparePrintBatchHandler((input) => {
      prepareCalls += 1;
      if (prepareCalls === 1 && !input.overrideSafetyCaps) {
        throw new Error('Batch exceeds safety limit of 10 sheets (converted to 18 sheets).');
      }
      return {
        printer: { ...input.printer },
        items: input.items.map((item) => ({
          id: item.id,
          label: item.label,
          sourcePath: item.filePath,
          printablePath: item.filePath,
          settings: { ...item.settings },
          estimatedPages: 1,
          estimatedSheets: item.settings.copies ?? 1,
        })),
        skippedItems: [],
        totalEstimatedSheets: input.items.reduce(
          (sum, item) => sum + (item.settings.copies ?? 1),
          0
        ),
        printerStatus: null,
        preflightBlocked: false,
      };
    });

    let submitCalls = 0;
    ctx.shell.setSubmitPrintBatchHandler((input) => {
      submitCalls += 1;
      if (submitCalls === 1) {
        return {
          printerId: input.plan.printer.id,
          printerName: input.plan.printer.name,
          haltedOnError: true,
          outcomes: [
            {
              id: input.plan.items[0].id,
              label: input.plan.items[0].label,
              status: 'submitted',
              cupsJobId: 'C458-401',
              error: null,
            },
            {
              id: input.plan.items[1].id,
              label: input.plan.items[1].label,
              status: 'failed',
              cupsJobId: null,
              error: 'Temporary stall',
            },
          ],
        };
      }
      return {
        printerId: input.plan.printer.id,
        printerName: input.plan.printer.name,
        haltedOnError: false,
        outcomes: input.plan.items.map((item) => ({
          id: item.id,
          label: item.label,
          status: 'submitted' as const,
          cupsJobId: 'C458-402',
          error: null,
        })),
      };
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // Open Asset Group Inspector -> Print -> Escape closes PrintBatchModal without closing drawer (R11)
    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Reading Group'));
    expect(await screen.findByTestId('asset-group-inspector-drawer')).toBeInTheDocument();

    await user.click(await screen.findByTestId('print-group-btn'));
    const modal = await screen.findByTestId('print-batch-modal');

    // S4: Empty tray with maxCapacity > 0 renders "Empty" rather than "0/500"
    const trays = await within(modal).findByTestId('ipp-input-trays');
    expect(trays).toHaveTextContent(/Tray 1:.*Empty/i);
    expect(trays).not.toHaveTextContent('0/500');

    // R1: Office doc shows "? pages · Estimated on print" and accepts valid range "1-3"
    const batchRows = await within(modal).findAllByTestId('print-batch-row');
    const docRow = batchRows.find((r) => r.textContent?.includes('Reading Guide'))!;
    expect(within(docRow).getByTestId('row-page-estimate')).toHaveTextContent(
      /\? pages · Estimated on print/i
    );

    await user.click(within(docRow).getByRole('button', { name: /show options for reading guide/i }));
    const docPages = within(docRow).getByLabelText(/page range for reading guide/i);
    await user.type(docPages, '1-3');
    expect(docPages).not.toHaveAttribute('aria-invalid', 'true');
    expect(within(modal).getByRole('button', { name: /print \(2\)/i })).toBeEnabled();

    // Still rejects reversed ranges on Office docs
    await user.clear(docPages);
    await user.type(docPages, '3-1');
    expect(docPages).toHaveAttribute('aria-invalid', 'true');
    await user.clear(docPages);
    await user.type(docPages, '1-3');

    // S11 + R2: Backend Phase-1 safety cap error uses "Print anyway (exceeds limit)"
    await user.click(within(modal).getByRole('button', { name: /print \(2\)/i }));
    const safetyBanner = await within(modal).findByTestId('safety-cap-banner');
    const overrideBtn = within(safetyBanner).getByRole('button', {
      name: /print anyway \(exceeds limit\)/i,
    });
    expect(overrideBtn).toBeEnabled();

    // Override -> halts after item 0 submitted (Color) and item 1 failed (Color)
    await user.click(overrideBtn);
    await within(modal).findByRole('button', { name: /retry remaining \(1\)/i });

    // S3: Master Grayscale toggles remaining editable row cleanly (not stuck indeterminate)
    const masterGray = within(modal).getByLabelText(
      /set all assets to grayscale/i
    ) as HTMLInputElement;
    expect(masterGray.checked).toBe(false);
    expect(masterGray.indeterminate).toBe(false);
    await user.click(masterGray);
    expect(masterGray.checked).toBe(true);
    expect(masterGray.indeterminate).toBe(false);
    await user.click(masterGray);
    expect(masterGray.checked).toBe(false);
    expect(masterGray.indeterminate).toBe(false);

    // Increase copies on remaining row above safety cap (12 > 10), then complete via safety cap override
    const sheetRow = within(modal)
      .getAllByTestId('print-batch-row')
      .find((r) => r.textContent?.includes('Reading Sheet'))!;
    const sheetCopies = within(sheetRow).getByLabelText(/copies for reading sheet/i);
    await user.clear(sheetCopies);
    await user.type(sheetCopies, '12');

    const retrySafetyBanner = await within(modal).findByTestId('safety-cap-banner');
    await user.click(within(retrySafetyBanner).getByRole('button', { name: /print all/i }));

    // Batch completes -> safety-cap-banner MUST disappear on completion (R2)
    await waitFor(() => {
      expect(within(modal).getByRole('button', { name: /^done$/i })).toBeInTheDocument();
    });
    expect(within(modal).queryByTestId('safety-cap-banner')).not.toBeInTheDocument();

    // R11: Escape closes PrintBatchModal while keeping AssetGroupInspectorDrawer open underneath
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('print-batch-modal')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('asset-group-inspector-drawer')).toBeInTheDocument();
  });

  it('guards dirty Printer edits when clicking Edit on another printer', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'PrintersDirtyEditGuardVault' });
    ctx.shell.setCupsQueues(['KONICA_MINOLTA_bizhub_C458', 'Home_LaserJet']);
    ctx.shell.setPrinters([
      SCHOOL_PRINTER,
      {
        id: 'home-laser',
        name: 'Home LaserJet',
        cupsQueue: 'Home_LaserJet',
        ippUri: null,
        macosPresetName: null,
        driverDialect: 'genericCups',
        isDefault: false,
        maxCopiesPerItem: 50,
        maxTotalSheetsPerBatch: 200,
      },
    ]);

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    await user.click(within(settingsModal).getByRole('tab', { name: /^printers$/i }));

    const printersPanel = await within(settingsModal).findByTestId('printers-settings');
    await user.click(
      await within(printersPanel).findByRole('button', { name: /edit konica minolta bizhub c458/i })
    );
    const form = await within(printersPanel).findByTestId('printer-form');
    const nameInput = within(form).getByLabelText(/^printer name$/i) as HTMLInputElement;
    await user.type(nameInput, ' Modified');

    // Clicking Edit on Home LaserJet prompts inline discard instead of silently wiping edits
    await user.click(within(printersPanel).getByRole('button', { name: /edit home laserjet/i }));
    const discardConfirm = await within(form).findByTestId('printer-discard-confirm');
    expect(nameInput.value).toBe('KONICA MINOLTA bizhub C458 Modified');

    // Confirming discard switches the form to editing Home LaserJet
    await user.click(within(discardConfirm).getByRole('button', { name: /discard changes/i }));
    await waitFor(() => {
      expect((within(form).getByLabelText(/^printer name$/i) as HTMLInputElement).value).toBe(
        'Home LaserJet'
      );
    });
  });

  it('surfaces preset auth diagnostics and fix hints in Printer Settings and blocks broken/missing C458 presets in Print Batch Modal', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'AuthDiagnosticsVault',
      seed: {
        lessons: [{ key: 'l1', title: 'Phonics Day' }],
        fileAssets: [
          {
            key: 'a1',
            filename: 'worksheet.pdf',
            title: 'Phonics Worksheet',
            content: '%PDF-1.4\n/Type /Page\n%%EOF\n',
            lessonKey: 'l1',
          },
        ],
      },
    });

    ctx.shell.setCupsQueues(['KONICA_MINOLTA_bizhub_C458']);
    ctx.shell.setMacOsPrintPresetsWithAuth('KONICA_MINOLTA_bizhub_C458', [
      {
        name: 'School Computer',
        auth: {
          presetName: 'School Computer',
          status: 'ready',
          summary: 'User Auth & ID&Print ready',
          fixHints: [],
          hasUserAuth: true,
          hasAccountTrack: false,
          hasNameServerAuth: false,
          outputMethod: 'AuthPrint',
          hasPrivateUserName: true,
          hasUserKey: true,
          detectedAuthKeys: ['KMAuthentication', 'UserType', 'UserName', 'UserKey', 'OutputMethod'],
        },
      },
      {
        name: 'School Computer One Sided',
        auth: {
          presetName: 'School Computer One Sided',
          status: 'noAuthSettings',
          summary:
            "Preset 'School Computer One Sided' has no Konica Minolta authentication or ID&Print settings.",
          fixHints: [
            'Choose a macOS preset in Printer Settings that has User Authentication / ID&Print enabled.',
          ],
          hasUserAuth: false,
          hasAccountTrack: false,
          hasNameServerAuth: false,
          outputMethod: null,
          hasPrivateUserName: false,
          hasUserKey: false,
          detectedAuthKeys: [],
        },
      },
    ]);

    const brokenPrinter: PrinterConfig = {
      ...SCHOOL_PRINTER,
      id: 'c458-broken',
      name: 'School Copier (Broken Preset)',
      macosPresetName: 'School Computer One Sided',
      isDefault: true,
    };
    const missingPresetPrinter: PrinterConfig = {
      ...SCHOOL_PRINTER,
      id: 'c458-no-preset',
      name: 'School Copier (No Preset)',
      macosPresetName: null,
      isDefault: false,
    };
    ctx.shell.setPrinters([brokenPrinter, missingPresetPrinter]);

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // 1. Open Print Batch Modal from Lesson Detail -> broken preset hard-blocks printing with fix hints
    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    const lessonCard = await screen.findByText('Phonics Day');
    await user.click(lessonCard);
    await user.click(await screen.findByTestId('print-lesson-btn'));

    const modal = await screen.findByTestId('print-batch-modal');
    const brokenAlert = await within(modal).findByTestId('auth-preflight-alert');
    expect(brokenAlert).toHaveAttribute('data-auth-status', 'noAuthSettings');
    expect(brokenAlert).toHaveTextContent(/School Computer One Sided/i);
    expect(brokenAlert).toHaveTextContent(/User Authentication \/ ID&Print enabled/i);
    // Hard auth block disables Print button and does NOT show an override checkbox
    expect(within(modal).getByRole('button', { name: /print \(1\)/i })).toBeDisabled();
    expect(
      within(brokenAlert).queryByRole('checkbox', { name: /print anyway/i })
    ).not.toBeInTheDocument();

    // 2. Switch to C458 with NO preset -> warning alert with fix hints + override checkbox
    await user.selectOptions(
      within(modal).getByLabelText(/^printer$/i),
      'c458-no-preset'
    );
    await waitFor(() => {
      const alert = within(modal).getByTestId('auth-preflight-alert');
      expect(alert).toHaveAttribute('data-auth-status', 'missingPreset');
    });
    const missingAlert = within(modal).getByTestId('auth-preflight-alert');
    expect(within(modal).getByRole('button', { name: /print \(1\)/i })).toBeDisabled();
    const overrideChk = within(missingAlert).getByRole('checkbox', {
      name: /print anyway without an auth preset/i,
    });
    await user.click(overrideChk);
    expect(within(modal).getByRole('button', { name: /print anyway \(1\)/i })).toBeEnabled();

    // 3. Click "Open Printer Settings" from the alert card -> inspect dropdown labels & inline diagnostic
    await user.click(within(missingAlert).getByRole('button', { name: /open printer settings/i }));
    const settingsModal = await screen.findByTestId('settings-modal');
    const printersPanel = await within(settingsModal).findByTestId('printers-settings');

    // Saved broken printer card surfaces preflight alert + Fix Auth Setup button
    const brokenCard = within(printersPanel)
      .getAllByTestId('printer-card')
      .find((el) => el.textContent?.includes('School Copier (Broken Preset)'))!;
    const cardAlert = await within(brokenCard).findByTestId('printer-card-preflight-alert');
    expect(cardAlert).toHaveTextContent(/no Konica Minolta authentication/i);

    await user.click(within(cardAlert).getByRole('button', { name: /fix auth setup/i }));
    const form = await within(printersPanel).findByTestId('printer-form');

    // Dropdown shows auth readiness inline and form-auth-diagnostic reflects selected preset
    const authSelect = (await within(form).findByLabelText(
      /macos driver auth setup/i
    )) as HTMLSelectElement;
    expect(authSelect.textContent).toContain('School Computer — User Auth & ID&Print ready');
    expect(authSelect.textContent).toContain(
      'School Computer One Sided — Missing auth (will fail)'
    );

    const brokenFormDiag = await within(form).findByTestId('form-auth-diagnostic');
    expect(brokenFormDiag).toHaveAttribute('data-auth-status', 'noAuthSettings');
    expect(brokenFormDiag).toHaveTextContent(/Switch to a working preset/i);

    // Selecting valid "School Computer" switches diagnostic to ready
    await user.selectOptions(authSelect, 'School Computer');
    await waitFor(() => {
      const readyDiag = within(form).getByTestId('form-auth-diagnostic');
      expect(readyDiag).toHaveAttribute('data-auth-status', 'ready');
      expect(readyDiag).toHaveTextContent(/User Auth & ID&Print ready/i);
    });
  });

  it('pre-filters Print Batch rows using Prep Checklist state, allows manual reprint, and auto-marks only submitted items Printed', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintBatchPrepSyncVault',
      seed: {
        fileAssets: [
          { key: 'needs', filename: 'needs-print.pdf', title: 'Needs Print Sheet' },
          { key: 'printed', filename: 'already-printed.pdf', title: 'Already Printed Sheet' },
          { key: 'made', filename: 'already-made.pdf', title: 'Already Made Cards' },
          { key: 'slides', filename: 'screen-slides.pdf', title: 'Screen Slides' },
        ],
      },
    });
    const simplePrinter: PrinterConfig = {
      ...SCHOOL_PRINTER,
      id: 'simple-printer',
      name: 'Hallway Printer',
      driverDialect: 'genericCups',
      macosPresetName: null,
      ippUri: null,
    };
    ctx.shell.setPrinters([simplePrinter]);

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.made.id, alreadyMade: true },
    });
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.slides.id, prepNoPrepNeeded: true },
    });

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

    for (const assetId of [
      ctx.assets.needs.id,
      ctx.assets.printed.id,
      ctx.assets.made.id,
      ctx.assets.slides.id,
    ]) {
      await ctx.vault.mutate({
        op: 'addTimetableSlotItem',
        input: {
          weekStartDate: week.weekStartDate,
          weekRowId: rowId,
          weekday: 1,
          itemKind: 'asset',
          itemId: assetId,
        },
      });
    }

    // Mark Already Printed Sheet as printed for this week
    await ctx.vault.mutate({
      op: 'setWeekAssetPrepStep',
      input: {
        weekStartDate: week.weekStartDate,
        assetId: ctx.assets.printed.id,
        step: 'print',
        completed: true,
      },
    });

    // Simulate partial submission: first item succeeds, second item fails
    vi.spyOn(ctx.shell, 'submitPrintBatch').mockResolvedValueOnce({
      printerId: simplePrinter.id,
      printerName: simplePrinter.name,
      haltedOnError: true,
      outcomes: [
        {
          id: ctx.assets.needs.id,
          label: 'Needs Print Sheet',
          status: 'submitted',
          cupsJobId: 'job-101',
          error: null,
        },
        {
          id: ctx.assets.slides.id,
          label: 'Screen Slides',
          status: 'failed',
          cupsJobId: null,
          error: 'Paper jam',
        },
      ],
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await openTimetableWeek();
    const monHeader = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-day-header')
        .find((h) => h.getAttribute('data-weekday') === '1');
      expect(el).toBeDefined();
      return el!;
    });

    await user.click(within(monHeader).getByTestId('print-day-btn'));
    const modal = await screen.findByTestId('print-batch-modal');

    // F11: Partitioned view — Needs printing (1) visible, Already prepped / No print needed (3) collapsed by default
    const needsSection = await within(modal).findByTestId('print-batch-needs-print-section');
    expect(needsSection).toHaveTextContent('Needs printing (1)');
    expect(within(needsSection).getAllByTestId('print-batch-row')).toHaveLength(1);

    const alreadyPreppedSection = within(modal).getByTestId('print-batch-already-prepped-section');
    expect(alreadyPreppedSection).toHaveAttribute('data-expanded', 'false');
    const alreadyPreppedToggle = within(alreadyPreppedSection).getByTestId(
      'print-batch-already-prepped-toggle'
    );
    expect(alreadyPreppedToggle).toHaveTextContent('Already prepped / No print needed (3)');
    expect(alreadyPreppedToggle).toHaveTextContent('Show');
    expect(within(modal).queryByTestId('print-batch-all-prepped-notice')).not.toBeInTheDocument();

    // F11: Deselect all -> Print (0); Select needed checks ONLY Needs Print Sheet (never prepped rows)
    await user.click(within(modal).getByTestId('print-batch-deselect-all-btn'));
    expect(within(modal).getByRole('button', { name: /print \(0\)/i })).toBeDisabled();
    expect(within(modal).queryByTestId('print-batch-all-prepped-notice')).not.toBeInTheDocument();

    await user.click(within(modal).getByTestId('print-batch-select-needed-btn'));
    expect(within(modal).getByRole('button', { name: /print \(1\)/i })).toBeEnabled();
    expect(alreadyPreppedSection).toHaveAttribute('data-expanded', 'false');

    // F11: Select all (incl. prepped) checks all 4 and expands the prepped section; Select needed returns to 1
    await user.click(within(modal).getByTestId('print-batch-select-all-prepped-btn'));
    expect(within(modal).getByRole('button', { name: /print \(4\)/i })).toBeEnabled();
    expect(alreadyPreppedSection).toHaveAttribute('data-expanded', 'true');
    expect(within(modal).getAllByTestId('print-batch-row')).toHaveLength(4);

    await user.click(within(modal).getByTestId('print-batch-select-needed-btn'));
    expect(within(modal).getByRole('button', { name: /print \(1\)/i })).toBeEnabled();

    const rowById = (assetId: string) =>
      within(modal)
        .getAllByTestId('print-batch-row')
        .find((r) => r.getAttribute('data-asset-id') === assetId)!;

    // Default checked state and prep status badges
    expect(
      within(rowById(ctx.assets.needs.id)).getByRole('checkbox', { name: /include needs print sheet/i })
    ).toBeChecked();
    expect(within(rowById(ctx.assets.needs.id)).queryByTestId('row-prep-status-badge')).not.toBeInTheDocument();

    expect(
      within(rowById(ctx.assets.printed.id)).getByRole('checkbox', {
        name: /include already printed sheet/i,
      })
    ).not.toBeChecked();
    const printedBadge = within(rowById(ctx.assets.printed.id)).getByTestId('row-prep-status-badge');
    expect(printedBadge).toHaveTextContent('Already printed');
    expect(printedBadge.className).toContain('bg-emerald-50');
    expect(printedBadge.querySelector('svg')).not.toBeNull();

    expect(
      within(rowById(ctx.assets.made.id)).getByRole('checkbox', { name: /include already made cards/i })
    ).not.toBeChecked();
    const madeBadge = within(rowById(ctx.assets.made.id)).getByTestId('row-prep-status-badge');
    expect(madeBadge).toHaveTextContent('Already Made');
    expect(madeBadge.className).toContain('bg-sky-50');
    expect(madeBadge.className).not.toContain('bg-emerald-50');
    expect(madeBadge.querySelector('svg')).not.toBeNull();

    expect(
      within(rowById(ctx.assets.slides.id)).getByRole('checkbox', { name: /include screen slides/i })
    ).not.toBeChecked();
    expect(within(rowById(ctx.assets.slides.id)).getByTestId('row-prep-status-badge')).toHaveTextContent(
      'No print needed'
    );

    // Manually re-check Screen Slides to intentionally print it along with Needs Print Sheet
    await user.click(
      within(rowById(ctx.assets.slides.id)).getByRole('checkbox', { name: /include screen slides/i })
    );

    // Submit batch -> item 1 succeeds, item 2 fails
    await user.click(within(modal).getByRole('button', { name: /print \(2\)/i }));

    await waitFor(() => {
      expect(within(modal).getByTestId('print-prep-marked-note')).toHaveTextContent(
        /marked print done for 1/i
      );
    });

    // Verify in real Rust Vault: Needs Print Sheet is now printed, alreadyMade was NOT flipped
    const updatedChecklist = await ctx.vault.query({
      op: 'getTimetableWeekPrepChecklist',
      weekStartDate: week.weekStartDate,
    });
    const needsItem = updatedChecklist.items.find((i) => i.assetId === ctx.assets.needs.id)!;
    expect(needsItem.isReady).toBe(true);
    expect(needsItem.alreadyMade).toBe(false);
    expect(needsItem.steps.find((s) => s.step === 'print')?.isCompleted).toBe(true);
  });

  it('passes active weekStartDate when opening Print Batch for a Lesson from Timetable, skips false badge on Already Made reprint, and auto-marks Print on Retry remaining', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintBatchTimetableLessonRetryVault',
      seed: {
        lessons: [{ key: 'math', title: 'Counting Lesson' }],
        fileAssets: [
          { key: 'ws1', filename: 'count-1.pdf', title: 'Count Sheet 1', lessonKeys: ['math'] },
          { key: 'ws2', filename: 'count-2.pdf', title: 'Count Sheet 2', lessonKeys: ['math'] },
          { key: 'cards', filename: 'number-cards.pdf', title: 'Number Cards', lessonKeys: ['math'] },
        ],
      },
    });
    const simplePrinter: PrinterConfig = {
      ...SCHOOL_PRINTER,
      id: 'simple-printer-2',
      name: 'Hallway Printer',
      driverDialect: 'genericCups',
      macosPresetName: null,
      ippUri: null,
    };
    ctx.shell.setPrinters([simplePrinter]);

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.cards.id, alreadyMade: true },
    });

    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Math', slots: [] }],
      },
    });

    const snap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = snap.timetable!.week;
    const rowId = week.rows[0].id;

    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.math.id,
      },
    });

    // First submit halts on ws2 (ws1 succeeds, ws2 fails); Retry remaining succeeds for ws2
    vi.spyOn(ctx.shell, 'submitPrintBatch')
      .mockResolvedValueOnce({
        printerId: simplePrinter.id,
        printerName: simplePrinter.name,
        haltedOnError: true,
        outcomes: [
          { id: ctx.assets.ws1.id, label: 'Count Sheet 1', status: 'submitted', cupsJobId: 'j1', error: null },
          { id: ctx.assets.ws2.id, label: 'Count Sheet 2', status: 'failed', cupsJobId: null, error: 'Out of paper' },
        ],
      })
      .mockResolvedValueOnce({
        printerId: simplePrinter.id,
        printerName: simplePrinter.name,
        haltedOnError: false,
        outcomes: [
          { id: ctx.assets.ws2.id, label: 'Count Sheet 2', status: 'submitted', cupsJobId: 'j2', error: null },
        ],
      });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // Open Lesson directly from Timetable -> weekStartDate context must be forwarded to PrintBatchModal
    await openTimetableWeek();
    const mathChip = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-item-chip')
        .find((c) => c.textContent?.includes('Counting Lesson'));
      expect(el).toBeDefined();
      return el!;
    });
    await user.click(within(mathChip).getByRole('button', { name: /^counting lesson/i }));
    await user.click(await screen.findByTestId('print-lesson-btn'));

    const modal = await screen.findByTestId('print-batch-modal');
    await waitFor(() => {
      expect(within(modal).getAllByTestId('print-batch-row')).toHaveLength(2);
    });
    const preppedSection = within(modal).getByTestId('print-batch-already-prepped-section');
    expect(preppedSection).toHaveAttribute('data-expanded', 'false');
    expect(preppedSection).toHaveTextContent('Already prepped / No print needed (1)');
    await user.click(within(preppedSection).getByTestId('print-batch-already-prepped-toggle'));
    expect(within(modal).getAllByTestId('print-batch-row')).toHaveLength(3);
    expect(within(modal).getByTestId('print-batch-week-range')).toHaveTextContent(
      `Week of ${formatWeekDateRange(week.weekStartDate)}`
    );
    expect(modal).not.toHaveTextContent(week.weekStartDate);

    // Number Cards (Already Made) starts unchecked; Count Sheet 1 & 2 start checked
    await user.click(within(modal).getByRole('button', { name: /print \(2\)/i }));
    await waitFor(() => {
      expect(within(modal).getByTestId('print-prep-marked-note')).toHaveTextContent(
        /marked print done for 1/i
      );
    });

    // Retry remaining -> marks Count Sheet 2 Print done as well!
    await user.click(within(modal).getByRole('button', { name: /retry remaining \(1\)/i }));
    await waitFor(() => {
      expect(within(modal).getByTestId('print-prep-marked-note')).toHaveTextContent(
        /marked print done/i
      );
    });

    const checklist = await ctx.vault.query({
      op: 'getTimetableWeekPrepChecklist',
      weekStartDate: week.weekStartDate,
    });
    expect(checklist.isWeekReady).toBe(true);
    expect(checklist.remainingPrintCount).toBe(0);
  });

  it('auto-expands Already prepped section and shows Ready-day reprint notice when 0 items need printing (F11)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintBatchReadyDayF11Vault',
      seed: {
        fileAssets: [
          { key: 'printed', filename: 'printed.pdf', title: 'Printed Worksheet' },
          { key: 'made', filename: 'made.pdf', title: 'Classroom Cards' },
        ],
      },
    });
    ctx.shell.setPrinters([
      {
        ...SCHOOL_PRINTER,
        id: 'ready-day-printer',
        name: 'Hallway Printer',
        driverDialect: 'genericCups',
        macosPresetName: null,
        ippUri: null,
      },
    ]);

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.made.id, alreadyMade: true },
    });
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

    for (const assetId of [ctx.assets.printed.id, ctx.assets.made.id]) {
      await ctx.vault.mutate({
        op: 'addTimetableSlotItem',
        input: {
          weekStartDate: week.weekStartDate,
          weekRowId: rowId,
          weekday: 1,
          itemKind: 'asset',
          itemId: assetId,
        },
      });
    }
    await ctx.vault.mutate({
      op: 'setWeekAssetPrepStep',
      input: {
        weekStartDate: week.weekStartDate,
        assetId: ctx.assets.printed.id,
        step: 'print',
        completed: true,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await openTimetableWeek();
    const monHeader = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-day-header')
        .find((h) => h.getAttribute('data-weekday') === '1');
      expect(el).toBeDefined();
      return el!;
    });

    // F23 quiet reprint icon button opens Print Batch for Ready Monday
    const reprintBtn = within(monHeader).getByTestId('print-day-btn');
    expect(reprintBtn).toHaveAttribute('data-print-state', 'reprint');
    expect(reprintBtn).toHaveAttribute('aria-label', 'Reprint Monday');
    await user.click(reprintBtn);

    const modal = await screen.findByTestId('print-batch-modal');
    const allPreppedNotice = await within(modal).findByTestId('print-batch-all-prepped-notice');
    expect(allPreppedNotice).toHaveTextContent(
      'Everything here is already printed, Already Made, or marked No print needed. Check any Asset below to reprint it.'
    );
    expect(within(modal).queryByTestId('print-batch-needs-print-section')).not.toBeInTheDocument();
    expect(within(modal).queryByTestId('print-batch-select-needed-btn')).not.toBeInTheDocument();

    // Auto-expanded when 0 needed so reprinting is immediately accessible
    const preppedSection = within(modal).getByTestId('print-batch-already-prepped-section');
    expect(preppedSection).toHaveAttribute('data-expanded', 'true');
    expect(within(preppedSection).getAllByTestId('print-batch-row')).toHaveLength(2);
    expect(within(modal).getByRole('button', { name: /print \(0\)/i })).toBeDisabled();

    // Checking a row to reprint hides the all-prepped notice and enables Print (1)
    const printedCheckbox = within(preppedSection).getByRole('checkbox', {
      name: /include printed worksheet/i,
    });
    await user.click(printedCheckbox);
    expect(within(modal).queryByTestId('print-batch-all-prepped-notice')).not.toBeInTheDocument();
    expect(within(modal).getByRole('button', { name: /print \(1\)/i })).toBeEnabled();

    // Unchecking returns to the calm all-prepped notice
    await user.click(printedCheckbox);
    expect(within(modal).getByTestId('print-batch-all-prepped-notice')).toBeInTheDocument();
    expect(within(modal).getByRole('button', { name: /print \(0\)/i })).toBeDisabled();
  });
});
