import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { PrinterConfig } from '$lib/types';
import { formatWeekDateRange } from '$lib/utils/timetableDate';
import App from './App.svelte';
import { createTestVault } from './test/testVaultHarness';

const TEST_PRINTER: PrinterConfig = {
  id: 'home-laser',
  name: 'Home LaserJet',
  cupsQueue: 'Home_LaserJet',
  ippUri: null,
  macosPresetName: null,
  driverDialect: 'genericCups',
  isDefault: true,
  maxCopiesPerItem: 100,
  maxTotalSheetsPerBatch: 500,
};

describe('Weekly Prep Checklist & Asset Prep Configuration', () => {
  it('configures reusable Prep Steps, custom steps, No prep needed, and Already Made in AssetInspectorDrawer', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'AssetPrepInspectorVault',
      seed: {
        fileAssets: [
          { key: 'cards', filename: 'weather-cards.pdf', title: 'Weather Flashcards' },
          { key: 'song', filename: 'weather-song.mp3', title: 'Weather Song' },
        ],
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // Switch to Assets tab and open Weather Flashcards in AssetInspectorDrawer
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Weather Flashcards'));

    const drawer = await screen.findByTestId('asset-inspector-drawer');
    const prepSection = await within(drawer).findByTestId('asset-prep-settings-section');

    // Printable PDF defaults to Print active, Laminate & Cut inactive
    const printBtn = within(prepSection).getByTestId('prep-step-toggle-print');
    const laminateBtn = within(prepSection).getByTestId('prep-step-toggle-laminate');
    const cutBtn = within(prepSection).getByTestId('prep-step-toggle-cut');
    expect(printBtn).toHaveAttribute('aria-pressed', 'true');
    expect(laminateBtn).toHaveAttribute('aria-pressed', 'false');
    expect(cutBtn).toHaveAttribute('aria-pressed', 'false');

    // Toggle Laminate and Cut on
    await user.click(laminateBtn);
    await waitFor(() => expect(laminateBtn).toHaveAttribute('aria-pressed', 'true'));
    await user.click(cutBtn);
    await waitFor(() => expect(cutBtn).toHaveAttribute('aria-pressed', 'true'));

    // Add a custom Prep Step
    const customInput = within(prepSection).getByTestId('prep-custom-step-input');
    await user.type(customInput, 'Hole punch');
    await user.click(within(prepSection).getByTestId('prep-custom-step-add-btn'));

    await waitFor(() => {
      expect(within(prepSection).getByTestId('prep-custom-steps-list')).toHaveTextContent(
        'Hole punch'
      );
    });

    // Remove the custom Prep Step
    await user.click(within(prepSection).getByRole('button', { name: /remove hole punch prep step/i }));
    await waitFor(() => {
      expect(within(prepSection).queryByTestId('prep-custom-steps-list')).not.toBeInTheDocument();
    });

    // Toggle No prep needed on -> disables built-in step buttons and shows status pill
    const noPrepToggle = within(prepSection).getByTestId('prep-no-prep-needed-toggle');
    await user.click(noPrepToggle);
    await waitFor(() => {
      expect(noPrepToggle).toBeChecked();
      expect(printBtn).toBeDisabled();
      expect(within(prepSection).getByTestId('prep-status-pill')).toHaveTextContent(
        /no prep needed/i
      );
    });

    // F10: Toggling Already Made while No prep needed is checked makes them mutually exclusive
    const alreadyMadeToggle = within(prepSection).getByTestId('prep-already-made-toggle');
    await user.click(alreadyMadeToggle);
    await waitFor(() => {
      expect(alreadyMadeToggle).toBeChecked();
      expect(noPrepToggle).not.toBeChecked();
      expect(printBtn).toBeEnabled();
      expect(within(prepSection).getByTestId('prep-status-pill')).toHaveTextContent(/already made/i);
      expect(
        within(prepSection).getByTestId('prep-already-made-defaults-note')
      ).toHaveTextContent(/saved defaults — currently satisfied by already made/i);
    });

    // F10: Reset to default (Print) button appears for non-default steps and resets back to ['print']
    const resetBtn = within(prepSection).getByTestId('prep-reset-default-btn');
    expect(resetBtn).toHaveTextContent(/reset to default \(print\)/i);
    await user.click(resetBtn);
    await waitFor(() => {
      expect(printBtn).toHaveAttribute('aria-pressed', 'true');
      expect(laminateBtn).toHaveAttribute('aria-pressed', 'false');
      expect(cutBtn).toHaveAttribute('aria-pressed', 'false');
      expect(within(prepSection).queryByTestId('prep-reset-default-btn')).not.toBeInTheDocument();
    });

    // Re-enable Laminate and Cut to verify persisted custom defaults alongside Already Made
    await user.click(laminateBtn);
    await waitFor(() => expect(laminateBtn).toHaveAttribute('aria-pressed', 'true'));
    await user.click(cutBtn);
    await waitFor(() => expect(cutBtn).toHaveAttribute('aria-pressed', 'true'));

    // F10: Toggling No prep needed while Already Made is checked clears Already Made, then switch back
    await user.click(noPrepToggle);
    await waitFor(() => {
      expect(noPrepToggle).toBeChecked();
      expect(alreadyMadeToggle).not.toBeChecked();
    });
    await user.click(alreadyMadeToggle);
    await waitFor(() => {
      expect(alreadyMadeToggle).toBeChecked();
      expect(noPrepToggle).not.toBeChecked();
    });

    // Verify persisted state in real Rust Vault
    const snap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetId: ctx.assets.cards.id },
    });
    expect(snap.inspectedAsset?.prepSteps).toEqual(['print', 'laminate', 'cut']);
    expect(snap.inspectedAsset?.alreadyMade).toBe(true);
    expect(snap.inspectedAsset?.prepNoPrepNeeded).toBe(false);

    // Close drawer and open non-printable audio Asset -> Prep Steps section must NOT render
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));
    await user.click(await screen.findByText('Weather Song'));
    const audioDrawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(audioDrawer).queryByTestId('asset-prep-settings-section')).not.toBeInTheDocument();
  });

  it('shows day-header readiness pills, chip tooltips, Day Off exclusion, and interactive Prep Checklist drawer', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'TimetablePrepDrawerVault',
      seed: {
        fileAssets: [
          { key: 'sheet', filename: 'phonics-sheet.pdf', title: 'Phonics Sheet' },
          { key: 'cards', filename: 'flashcards.pdf', title: 'Weather Flashcards' },
          { key: 'holiday', filename: 'holiday-craft.pdf', title: 'Holiday Craft' },
          { key: 'mats', filename: 'reusable-mats.pdf', title: 'Reusable Mats' },
          { key: 'tray', filename: 'backup-sheet.pdf', title: 'Backup Sheet' },
        ],
      },
    });
    ctx.shell.setPrinters([TEST_PRINTER]);

    // Configure Prep Steps & Already Made via real Rust Vault
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.cards.id, prepSteps: ['print', 'laminate', 'cut'] },
    });
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.mats.id, alreadyMade: true },
    });

    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
      },
    });

    const initialSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = initialSnap.timetable!.week;
    const rowId = week.rows[0].id;

    // Monday: Phonics Sheet (Print) + Weather Flashcards (Print, Laminate, Cut)
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.cards.id,
      },
    });
    // Tuesday (Day Off): Holiday Craft (excluded from counts & no pill)
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 2,
        itemKind: 'asset',
        itemId: ctx.assets.holiday.id,
      },
    });
    await ctx.vault.mutate({
      op: 'setTimetableDayOff',
      input: {
        weekStartDate: week.weekStartDate,
        weekday: 2,
        isDayOff: true,
        reason: 'School Holiday',
      },
    });
    // Wednesday: Reusable Mats (Already Made -> Ready)
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 3,
        itemKind: 'asset',
        itemId: ctx.assets.mats.id,
      },
    });
    // Unscheduled Tray: Backup Sheet (Print)
    await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: week.weekStartDate,
        itemKind: 'asset',
        itemId: ctx.assets.tray.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // Navigate to Timetable
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // Verify day-header readiness pills
    const monHeader = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-day-header')
        .find((h) => h.getAttribute('data-weekday') === '1');
      expect(el).toBeDefined();
      return el!;
    });
    const monPill = within(monHeader).getByTestId('day-prep-pill');
    expect(monPill).toHaveAttribute('data-prep-ready', 'false');
    expect(monPill).toHaveTextContent(/2 to print/i);

    const tueHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((h) => h.getAttribute('data-weekday') === '2')!;
    expect(within(tueHeader).queryByTestId('day-prep-pill')).not.toBeInTheDocument();

    const wedHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((h) => h.getAttribute('data-weekday') === '3')!;
    const wedPill = within(wedHeader).getByTestId('day-prep-pill');
    expect(wedPill).toHaveAttribute('data-prep-ready', 'true');
    expect(wedPill).toHaveTextContent(/ready/i);

    // F19: Verify accessible portaled item chip tooltips (no native hover-only title trap)
    const cardsChip = screen
      .getAllByTestId('timetable-item-chip')
      .find((chip) => chip.textContent?.includes('Weather Flashcards'))!;
    const cardsIndicator = within(cardsChip).getByTestId('chip-prep-indicator');
    expect(cardsIndicator).not.toHaveAttribute('title');
    expect(cardsIndicator).toHaveAttribute(
      'aria-label',
      'Prep status for Weather Flashcards: Needs: Print, Laminate, Cut'
    );
    cardsIndicator.focus();
    const cardsTooltip = await screen.findByTestId('chip-prep-tooltip');
    expect(cardsTooltip).toHaveAttribute('role', 'tooltip');
    expect(cardsIndicator).toHaveAttribute('aria-describedby', cardsTooltip.id);
    expect(cardsTooltip).toHaveTextContent('Print');
    expect(cardsTooltip).toHaveTextContent('Laminate');
    expect(cardsTooltip).toHaveTextContent('Cut');
    cardsIndicator.blur();
    await waitFor(() => {
      expect(screen.queryByTestId('chip-prep-tooltip')).not.toBeInTheDocument();
    });

    const matsChip = screen
      .getAllByTestId('timetable-item-chip')
      .find((chip) => chip.textContent?.includes('Reusable Mats'))!;
    const matsIndicator = within(matsChip).getByTestId('chip-prep-indicator');
    expect(matsIndicator).toHaveAttribute('data-prep-ready', 'true');
    expect(matsIndicator).not.toHaveAttribute('title');
    matsIndicator.focus();
    const matsTooltip = await screen.findByTestId('chip-prep-tooltip');
    expect(matsTooltip).toHaveTextContent('Already Made');
    matsIndicator.blur();
    await waitFor(() => {
      expect(screen.queryByTestId('chip-prep-tooltip')).not.toBeInTheDocument();
    });

    // F12 & F18: Top-bar Prep Checklist toggle button exposes unambiguous Prep Steps count and (P) shortcut tooltip
    const prepToggleBtn = screen.getByTestId('timetable-prep-drawer-toggle');
    expect(prepToggleBtn).toHaveAttribute('aria-label', 'Prep Checklist — 5 Prep Steps remaining');
    expect(prepToggleBtn).toHaveAttribute('title', 'Prep Checklist — 5 Prep Steps remaining (P)');

    // Click Monday's pill -> opens Prep Checklist drawer filtered to Monday
    await user.click(monPill);
    const prepDrawer = await screen.findByTestId('timetable-prep-drawer');
    const monScopeBtn = within(prepDrawer).getByTestId('prep-scope-day-1');
    expect(monScopeBtn).toHaveAttribute('aria-pressed', 'true');
    expect(monScopeBtn).toHaveAttribute('aria-label', 'Monday — 4 Prep Steps remaining');
    expect(within(prepDrawer).getByTestId('prep-scope-day-3')).toHaveAttribute(
      'aria-label',
      'Wednesday — Ready'
    );
    expect(within(prepDrawer).getByTestId('prep-scope-unscheduled')).toHaveAttribute(
      'aria-label',
      'Unscheduled Tray — 1 Prep Step remaining'
    );

    // F3: Single-day filter scopes header CTA to "Print Mon (2)" and hides duplicate section-header button
    const printMonBtns = within(prepDrawer).getAllByTestId('prep-drawer-print-day-btn');
    expect(printMonBtns).toHaveLength(1);
    expect(printMonBtns[0]).toHaveAttribute('data-print-scope', 'day');
    expect(printMonBtns[0]).toHaveTextContent('Print Mon (2)');
    expect(within(prepDrawer).queryByTestId('prep-drawer-print-week-btn')).not.toBeInTheDocument();

    // Clicking "Print Mon (2)" opens PrintBatchModal scoped to Monday only (excludes Unscheduled Backup Sheet)
    await user.click(printMonBtns[0]);
    const monPrintModal = await screen.findByTestId('print-batch-modal');
    await waitFor(() => {
      expect(within(monPrintModal).getAllByTestId('print-batch-row')).toHaveLength(2);
    });
    expect(monPrintModal).not.toHaveTextContent('Backup Sheet');
    await user.click(within(monPrintModal).getByRole('button', { name: /close print batch/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('print-batch-modal')).not.toBeInTheDocument();
    });

    // F3 & F18: Under All days, header CTA shows "Print week (3)", day section keeps "Print (2)", and Unscheduled section shows "Print (1)"
    await user.click(within(prepDrawer).getByTestId('prep-scope-all'));
    const printWeekAllBtn = within(prepDrawer).getByTestId('prep-drawer-print-week-btn');
    expect(printWeekAllBtn).toHaveAttribute('data-print-scope', 'week');
    expect(printWeekAllBtn).toHaveTextContent('Print week (3)');
    expect(within(prepDrawer).getByTestId('prep-drawer-print-day-btn')).toHaveTextContent(
      'Print (2)'
    );
    expect(within(prepDrawer).getByTestId('prep-drawer-print-unscheduled-btn')).toHaveTextContent(
      'Print (1)'
    );

    // F3, F12 & F18: Under Unscheduled scope, primary header CTA is "Print Unscheduled (1)" and section uses prep-step counts
    await user.click(within(prepDrawer).getByTestId('prep-scope-unscheduled'));
    const printUnscheduledBtns = within(prepDrawer).getAllByTestId(
      'prep-drawer-print-unscheduled-btn'
    );
    expect(printUnscheduledBtns).toHaveLength(1);
    expect(printUnscheduledBtns[0]).toHaveAttribute('data-print-scope', 'unscheduled');
    expect(printUnscheduledBtns[0]).toHaveTextContent('Print Unscheduled (1)');
    expect(printUnscheduledBtns[0].className).toContain('bg-slate-900');
    expect(within(prepDrawer).queryByTestId('prep-drawer-print-week-btn')).not.toBeInTheDocument();
    expect(within(prepDrawer).getByTestId('prep-unscheduled-status-pill')).toHaveTextContent(
      '1 to print'
    );

    // Return to Monday for checklist mutations
    await user.click(within(prepDrawer).getByTestId('prep-scope-day-1'));

    // F2: Check off Print on Phonics Sheet -> stays visible in muted "Done just now" grace state + Undo toast
    const sheetRow = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id)!;
    const sheetPrintCheckbox = within(sheetRow).getByTestId('prep-step-checkbox');
    await user.click(sheetPrintCheckbox);

    await waitFor(() => {
      const updatedSheetRow = within(prepDrawer)
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id);
      expect(updatedSheetRow).toBeDefined();
      expect(updatedSheetRow).toHaveAttribute('data-recently-done', 'true');
      expect(
        within(updatedSheetRow!).getByTestId('prep-row-done-just-now-pill')
      ).toHaveTextContent(/done just now/i);
    });
    const prepUndoToast = await screen.findByTestId('timetable-undo-toast');
    expect(prepUndoToast).toHaveTextContent("Prepped 'Phonics Sheet'");

    // Undo final-step completion -> unchecks Print and restores active state
    await user.click(within(prepUndoToast).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      const restoredSheetRow = within(prepDrawer)
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id)!;
      expect(restoredSheetRow).toHaveAttribute('data-recently-done', 'false');
      expect(within(restoredSheetRow).getByTestId('prep-step-checkbox')).not.toBeChecked();
    });

    // Check off Print again and dismiss grace state with quiet "Clear done" button
    const sheetRowAgain = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id)!;
    await user.click(within(sheetRowAgain).getByTestId('prep-step-checkbox'));
    const clearDoneBtn = await within(prepDrawer).findByTestId('prep-clear-done-btn');
    await user.click(clearDoneBtn);
    await waitFor(() => {
      const remainingIds = within(prepDrawer)
        .getAllByTestId('prep-asset-row')
        .map((r) => r.getAttribute('data-asset-id'));
      expect(remainingIds).not.toContain(ctx.assets.sheet.id);
    });

    // F14: Add a one-off per-week Prep Step to Weather Flashcards -> clear "+ This week" button, form hint, and "This week" badge
    const cardsRow = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id)!;
    const addWeekStepBtn = within(cardsRow).getByTestId('prep-add-week-step-btn');
    expect(addWeekStepBtn).toHaveTextContent('This week');
    expect(addWeekStepBtn).toHaveAttribute('title', 'Add a one-off Prep Step for this week only');
    await user.click(addWeekStepBtn);
    const weekStepForm = within(cardsRow).getByTestId('prep-week-step-form');
    expect(within(weekStepForm).getByTestId('prep-week-step-hint')).toHaveTextContent(
      'Applies to this week only — edit defaults in Asset Inspector.'
    );
    await user.type(within(weekStepForm).getByTestId('prep-week-step-input'), 'Put in zip bag');
    await user.click(within(weekStepForm).getByTestId('prep-week-step-submit-btn'));

    await waitFor(() => {
      expect(cardsRow).toHaveTextContent('Put in zip bag');
      const weekOnlyBadge = within(cardsRow).getByTestId('prep-step-week-only-badge');
      expect(weekOnlyBadge).toHaveTextContent('This week');
      expect(weekOnlyBadge).toHaveAttribute('title', 'Added for this Timetable Week only');
    });

    // F2: Toggle Already Made on Weather Flashcards -> shows Vault-wide Undo toast, keeps row in grace state, Monday turns Ready!
    const cardsAlreadyMadeBtn = within(cardsRow).getByTestId('prep-row-already-made-btn');
    expect(cardsAlreadyMadeBtn.getAttribute('title')).toMatch(/vault-wide/i);
    await user.click(cardsAlreadyMadeBtn);
    await waitFor(() => {
      expect(within(monHeader).getByTestId('day-prep-pill')).toHaveAttribute(
        'data-prep-ready',
        'true'
      );
      const updatedCardsRow = within(prepDrawer)
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id);
      expect(updatedCardsRow).toBeDefined();
      expect(updatedCardsRow).toHaveAttribute('data-recently-done', 'true');
    });
    const alreadyMadeToast = await screen.findByTestId('timetable-undo-toast');
    expect(alreadyMadeToast).toHaveTextContent(
      "Marked 'Weather Flashcards' as Already Made across all weeks"
    );

    // Switch to All days -> clears grace state & Backup Sheet in Unscheduled Tray still needs Print
    await user.click(within(prepDrawer).getByTestId('prep-scope-all'));
    const unscheduledSection = await within(prepDrawer).findByTestId('prep-unscheduled-section');
    expect(unscheduledSection).toHaveTextContent('Backup Sheet');
    expect(within(unscheduledSection).getByTestId('prep-unscheduled-status-pill')).toHaveTextContent(
      '1 to print'
    );
    expect(within(prepDrawer).queryByTestId('prep-clear-done-btn')).not.toBeInTheDocument();

    // Click Print week (1) -> opens PrintBatchModal with Backup Sheet checked
    const finalPrintWeekBtn = within(prepDrawer).getByTestId('prep-drawer-print-week-btn');
    expect(finalPrintWeekBtn).toHaveTextContent('Print week (1)');
    await user.click(finalPrintWeekBtn);
    const printModal = await screen.findByTestId('print-batch-modal');
    await waitFor(() => {
      const rows = within(printModal).getAllByTestId('print-batch-row');
      expect(rows.length).toBeGreaterThanOrEqual(1);
    });
    const backupRow = within(printModal)
      .getAllByTestId('print-batch-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.tray.id)!;
    expect(within(backupRow).getByRole('checkbox', { name: /include backup sheet/i })).toBeChecked();
  });

  it('inspects Lesson-linked grouped Assets from Prep Drawer, skips/restores default Prep Steps, shows multi-Asset Lesson tooltip, and preserves progress when moving from Unscheduled Tray to a Slot', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepDrawerRegressionVault',
      seed: {
        lessons: [{ key: 'craftLesson', title: 'Butterfly Craft Lesson' }],
        fileAssets: [
          { key: 'wingTemplate', filename: 'wings.pdf', title: 'Wing Template' },
          { key: 'bodyTemplate', filename: 'body.pdf', title: 'Body Template' },
          { key: 'traySheet', filename: 'tray-sheet.pdf', title: 'Tray Worksheet' },
        ],
      },
    });

    // Put Wing Template & Body Template into an Asset Group linked to Butterfly Craft Lesson
    const group = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: { title: 'Butterfly Templates', assetIds: [ctx.assets.wingTemplate.id, ctx.assets.bodyTemplate.id] },
    });
    await ctx.vault.mutate({
      op: 'linkAssetGroupsToLesson',
      lessonId: ctx.lessons.craftLesson.id,
      groupIds: [group.id],
    });
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.wingTemplate.id, prepSteps: ['print', 'cut'] },
    });

    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Art', slots: [] }],
      },
    });

    const snap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = snap.timetable!.week;
    const rowId = week.rows[0].id;

    // Schedule Butterfly Craft Lesson on Monday
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.craftLesson.id,
      },
    });
    // Put Tray Worksheet in Unscheduled Tray and mark Print done
    const weekWithTray = await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: week.weekStartDate,
        itemKind: 'asset',
        itemId: ctx.assets.traySheet.id,
      },
    });
    const trayPlacementId = weekWithTray.unscheduledItems[0].id;
    await ctx.vault.mutate({
      op: 'setWeekAssetPrepStep',
      input: {
        weekStartDate: week.weekStartDate,
        assetId: ctx.assets.traySheet.id,
        step: 'print',
        completed: true,
      },
    });

    // Move Tray Worksheet from Unscheduled Tray into Tuesday Slot -> progress must be preserved!
    await ctx.vault.mutate({
      op: 'moveTimetableItem',
      input: {
        placementId: trayPlacementId,
        destination: { kind: 'slot', weekRowId: rowId, weekday: 2 },
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // 1. F19: Multi-Asset Lesson chip accessible tooltip lists both grouped Assets & remaining steps
    const lessonChip = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-item-chip')
        .find((chip) => chip.textContent?.includes('Butterfly Craft Lesson'));
      expect(el).toBeDefined();
      return el!;
    });
    const lessonIndicator = within(lessonChip).getByTestId('chip-prep-indicator');
    expect(lessonIndicator).not.toHaveAttribute('title');
    lessonIndicator.focus();
    const lessonTooltip = await screen.findByTestId('chip-prep-tooltip');
    expect(lessonTooltip).toHaveAttribute('role', 'tooltip');
    expect(lessonIndicator).toHaveAttribute('aria-describedby', lessonTooltip.id);
    expect(lessonTooltip).toHaveTextContent('Wing Template');
    expect(lessonTooltip).toHaveTextContent('Print');
    expect(lessonTooltip).toHaveTextContent('Cut');
    expect(lessonTooltip).toHaveTextContent('Body Template');
    lessonIndicator.blur();
    await waitFor(() => {
      expect(screen.queryByTestId('chip-prep-tooltip')).not.toBeInTheDocument();
    });

    // 2. Tuesday (Tray Worksheet moved from Unscheduled Tray) is already Ready!
    const tueHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((h) => h.getAttribute('data-weekday') === '2')!;
    expect(within(tueHeader).getByTestId('day-prep-pill')).toHaveAttribute('data-prep-ready', 'true');

    // 3. Open Prep Checklist drawer by clicking Lesson chip indicator -> opens Monday
    await user.click(lessonIndicator);
    const prepDrawer = await screen.findByTestId('timetable-prep-drawer');

    // 4. Empty-day copy when clicking Thursday (0 printable Assets scheduled)
    await user.click(within(prepDrawer).getByTestId('prep-scope-day-4'));
    expect(await within(prepDrawer).findByTestId('prep-drawer-empty-day')).toHaveTextContent(
      /no printable assets scheduled for thursday/i
    );

    // Return to Monday
    await user.click(within(prepDrawer).getByTestId('prep-scope-day-1'));

    // 5. F1: No always-visible × skip button at rest; Customize reveals 24×24 skip & restore controls with Undo toast
    const wingRow = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.wingTemplate.id)!;
    expect(within(wingRow).queryByTestId('prep-skip-step-btn')).not.toBeInTheDocument();

    await user.click(within(wingRow).getByTestId('prep-customize-steps-btn'));
    const skipCutBtn = within(wingRow).getByRole('button', {
      name: /skip cut prep step for wing template this week/i,
    });
    expect(skipCutBtn.className).toMatch(/\bh-6\b/);
    expect(skipCutBtn.className).toMatch(/\bw-6\b/);
    await user.click(skipCutBtn);

    const skipToast = await screen.findByTestId('timetable-undo-toast');
    expect(skipToast).toHaveTextContent('Skipped Cut for Wing Template this week');

    const restoreBtn = await within(wingRow).findByTestId('prep-restore-default-step-btn');
    expect(restoreBtn).toHaveTextContent(/restore cut/i);
    await user.click(restoreBtn);
    await waitFor(() => {
      expect(within(wingRow).queryByTestId('prep-restore-default-step-btn')).not.toBeInTheDocument();
      expect(
        within(wingRow).getByRole('checkbox', { name: /cut for wing template/i })
      ).toBeInTheDocument();
    });

    // 5b. F1: Skipping ALL steps on a single-step default worksheet shows neutral "Skipped for week" pill (not Done just now) + Undo restores it
    const bodyRow = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.bodyTemplate.id)!;
    await user.click(within(bodyRow).getByTestId('prep-customize-steps-btn'));
    await user.click(
      within(bodyRow).getByRole('button', {
        name: /skip print prep step for body template this week/i,
      })
    );
    await waitFor(() => {
      const updatedBodyRow = within(prepDrawer)
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === ctx.assets.bodyTemplate.id)!;
      expect(updatedBodyRow).toHaveAttribute('data-skipped-for-week', 'true');
      expect(within(updatedBodyRow).getByTestId('prep-row-skipped-pill')).toHaveTextContent(
        /skipped for week/i
      );
      expect(within(updatedBodyRow).queryByTestId('prep-row-done-just-now-pill')).not.toBeInTheDocument();
    });
    const bodySkipToast = await waitFor(() => {
      const toast = screen.getByTestId('timetable-undo-toast');
      expect(toast).toHaveTextContent('Skipped Print for Body Template this week');
      return toast;
    });
    await user.click(within(bodySkipToast).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      const restoredBodyRow = within(prepDrawer)
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === ctx.assets.bodyTemplate.id)!;
      expect(restoredBodyRow).toHaveAttribute('data-skipped-for-week', 'false');
      expect(
        within(restoredBodyRow).getByRole('checkbox', { name: /print for body template/i })
      ).toBeInTheDocument();
    });

    // 6. Clicking grouped Lesson-linked Asset title opens AssetInspectorDrawer (regression for F1/S2)
    await user.click(within(wingRow).getByRole('button', { name: /^wing template$/i }));
    const inspectorDrawer = await screen.findByTestId('asset-inspector-drawer');
    expect(inspectorDrawer).toHaveAttribute('aria-label', 'Wing Template');
  });

  it('surfaces inline drawer errors, duplicate step validation, verbatim backend errors, and Inspector save error retry + conflicting flag recovery (F9 & F10)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepHardeningErrorsVault',
      seed: {
        fileAssets: [{ key: 'sheet', filename: 'phonics.pdf', title: 'Phonics Sheet' }],
      },
    });

    // Seed legacy/MCP conflicting both-true flags on Phonics Sheet
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: {
        assetId: ctx.assets.sheet.id,
        alreadyMade: true,
        prepNoPrepNeeded: true,
      },
    });

    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
      },
    });
    const initialSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = initialSnap.timetable!.week;
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: week.rows[0].id,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheet.id,
      },
    });

    // Fault-injection wrapper over real Rust Vault to test F9 error surfacing & retry
    let failNextPrepConfigError: string | null = null;
    let failNextWeekStepsError: string | null = null;
    let failNextToggleStepError: string | null = null;
    const baseMutate = ctx.vault.mutate.bind(ctx.vault);
    ctx.vault.mutate = (async (mutation) => {
      if (mutation.op === 'updateAssetPrepConfig' && failNextPrepConfigError) {
        const msg = failNextPrepConfigError;
        failNextPrepConfigError = null;
        throw new Error(msg);
      }
      if (mutation.op === 'updateWeekAssetPrepSteps' && failNextWeekStepsError) {
        const msg = failNextWeekStepsError;
        failNextWeekStepsError = null;
        throw new Error(msg);
      }
      if (mutation.op === 'toggleWeekAssetPrepStep' && failNextToggleStepError) {
        const msg = failNextToggleStepError;
        failNextToggleStepError = null;
        throw new Error(msg);
      }
      return baseMutate(mutation);
    }) as typeof ctx.vault.mutate;

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // 1. F10 legacy both-true state + F9 inline save error + Retry in AssetPrepSettingsSection
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Phonics Sheet'));
    const inspectorDrawer = await screen.findByTestId('asset-inspector-drawer');
    const prepSection = await within(inspectorDrawer).findByTestId('asset-prep-settings-section');

    expect(within(prepSection).getByTestId('prep-status-pill')).toHaveTextContent(
      /already made · no prep needed/i
    );
    expect(within(prepSection).getByTestId('prep-conflicting-flags-note')).toHaveTextContent(
      /both already made and no prep needed are active/i
    );

    // Uncheck No prep needed -> clears conflict and leaves Already Made active
    await user.click(within(prepSection).getByTestId('prep-no-prep-needed-toggle'));
    await waitFor(() => {
      expect(
        within(prepSection).queryByTestId('prep-conflicting-flags-note')
      ).not.toBeInTheDocument();
      expect(within(prepSection).getByTestId('prep-already-made-toggle')).toBeChecked();
    });

    // Clear Already Made so asset has active steps in Timetable
    await user.click(within(prepSection).getByTestId('prep-already-made-toggle'));
    await waitFor(() => {
      expect(within(prepSection).getByTestId('prep-already-made-toggle')).not.toBeChecked();
    });

    // Trigger backend save failure on Laminate toggle -> shows inline alert with Retry
    failNextPrepConfigError = 'Disk permission denied';
    await user.click(within(prepSection).getByTestId('prep-step-toggle-laminate'));
    const inspectorError = await within(prepSection).findByTestId('prep-settings-save-error');
    expect(inspectorError).toHaveTextContent('Disk permission denied');

    // Click Retry -> succeeds and displays Saved status
    await user.click(within(inspectorError).getByTestId('prep-settings-save-retry-btn'));
    await waitFor(() => {
      expect(
        within(prepSection).queryByTestId('prep-settings-save-error')
      ).not.toBeInTheDocument();
      expect(within(prepSection).getByTestId('prep-step-toggle-laminate')).toHaveAttribute(
        'aria-pressed',
        'true'
      );
      expect(within(prepSection).getByTestId('prep-settings-save-status')).toHaveTextContent(
        /saved/i
      );
    });

    // Close Inspector and open Timetable Prep Drawer
    await user.click(within(inspectorDrawer).getByRole('button', { name: /close asset inspector/i }));
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));
    const monHeader = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-day-header')
        .find((h) => h.getAttribute('data-weekday') === '1');
      expect(el).toBeDefined();
      return el!;
    });
    await user.click(within(monHeader).getByTestId('day-prep-pill'));
    const prepDrawer = await screen.findByTestId('timetable-prep-drawer');
    const sheetRow = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id)!;

    // 2. F9 case-insensitive duplicate step validation in + Step form
    await user.click(within(sheetRow).getByTestId('prep-add-week-step-btn'));
    const stepInput = within(sheetRow).getByTestId('prep-week-step-input');
    await user.type(stepInput, 'PRINT');
    await user.click(within(sheetRow).getByTestId('prep-week-step-submit-btn'));
    expect(await within(sheetRow).findByTestId('prep-week-step-error')).toHaveTextContent(
      /"PRINT" is already in this week's Prep Steps\./i
    );

    // 3. F9 verbatim backend error on + Step failure (no generic fallback, no duplicate alert)
    await user.clear(stepInput);
    await user.type(stepInput, 'Staple');
    failNextWeekStepsError = 'Vault database is read-only';
    await user.click(within(sheetRow).getByTestId('prep-week-step-submit-btn'));
    expect(await within(sheetRow).findByTestId('prep-week-step-error')).toHaveTextContent(
      'Vault database is read-only'
    );
    expect(within(prepDrawer).queryByTestId('prep-drawer-error-alert')).not.toBeInTheDocument();

    // Cancel + Step form, then trigger a step toggle failure -> displays inline drawer error alert
    await user.click(within(sheetRow).getByRole('button', { name: /cancel adding prep step/i }));
    failNextToggleStepError = 'Could not write weekly prep record';
    const printCheckbox = within(sheetRow).getByRole('checkbox', {
      name: /print for phonics sheet/i,
    });
    await user.click(printCheckbox);
    const drawerError = await within(prepDrawer).findByTestId('prep-drawer-error-alert');
    expect(drawerError).toHaveTextContent('Could not write weekly prep record');

    // Dismiss inline drawer error alert
    await user.click(within(drawerError).getByRole('button', { name: /^dismiss$/i }));
    await waitFor(() => {
      expect(within(prepDrawer).queryByTestId('prep-drawer-error-alert')).not.toBeInTheDocument();
    });
  });

  it('supports P shortcut, By day/By step station grouping, bulk Mark all done with partial Undo, and Unscheduled Tray printing (F18)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepAcceleratorsF18Vault',
      seed: {
        lessons: [{ key: 'weatherCircle', title: 'Weather Circle' }],
        fileAssets: [
          {
            key: 'cards',
            filename: 'weather-cards.pdf',
            title: 'Weather Flashcards',
            lessonKey: 'weatherCircle',
          },
          { key: 'sheet', filename: 'phonics-sheet.pdf', title: 'Phonics Sheet' },
          { key: 'trayBackup', filename: 'tray-backup.pdf', title: 'Tray Backup Sheet' },
          { key: 'readyMats', filename: 'ready-mats.pdf', title: 'Ready Mats' },
        ],
      },
    });
    ctx.shell.setPrinters([TEST_PRINTER]);

    // Configure Weather Flashcards with built-in + custom steps (out of alphabetical order to test sorting)
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: {
        assetId: ctx.assets.cards.id,
        prepSteps: ['print', 'laminate', 'cut', 'Zip bag', 'Hole punch'],
      },
    });
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.readyMats.id, alreadyMade: true },
    });

    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
      },
    });

    const initialSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = initialSnap.timetable!.week;
    const rowId = week.rows[0].id;

    // Schedule Weather Circle (Weather Flashcards) on both Mon & Wed -> tests deduplication & "Used Mon, Wed · via Weather Circle"
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.weatherCircle.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 3,
        itemKind: 'lesson',
        itemId: ctx.lessons.weatherCircle.id,
      },
    });
    // Monday: Phonics Sheet (single Print step -> must NOT show Mark all done) + Ready Mats (Already Made)
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.readyMats.id,
      },
    });
    // Unscheduled Tray: Tray Backup Sheet (Print)
    await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: week.weekStartDate,
        itemKind: 'asset',
        itemId: ctx.assets.trayBackup.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // 1. Keyboard shortcut `P` ignores typing inside week note input, and toggles Prep Checklist outside inputs
    const weekNoteInput = await screen.findByLabelText(/week title or note/i);
    await user.click(weekNoteInput);
    await user.keyboard('p');
    expect(screen.queryByTestId('timetable-prep-drawer')).not.toBeInTheDocument();
    weekNoteInput.blur();

    const prepToggleBtn = screen.getByTestId('timetable-prep-drawer-toggle');
    expect(prepToggleBtn.getAttribute('title')).toMatch(/\(P\)$/);

    await user.keyboard('p');
    expect(await screen.findByTestId('timetable-prep-drawer')).toBeInTheDocument();
    expect(prepToggleBtn).toHaveAttribute('aria-expanded', 'true');

    await user.keyboard('P');
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-prep-drawer')).not.toBeInTheDocument();
    });

    // Reopen via `p`
    await user.keyboard('p');
    const drawer = await screen.findByTestId('timetable-prep-drawer');

    // 2. Station-based `By day` / `By step` toggle (defaults to `By day`)
    const byDayBtn = within(drawer).getByTestId('prep-group-by-day');
    const byStepBtn = within(drawer).getByTestId('prep-group-by-step');
    expect(byDayBtn).toHaveAttribute('aria-pressed', 'true');
    expect(byStepBtn).toHaveAttribute('aria-pressed', 'false');

    await user.click(byStepBtn);
    expect(byStepBtn).toHaveAttribute('aria-pressed', 'true');

    // Groups ordered: Print, Laminate, Cut, then custom steps alphabetically (Hole punch, Zip bag)
    const stepSections = within(drawer).getAllByTestId('prep-step-section');
    expect(stepSections.map((s) => s.getAttribute('data-step-key'))).toEqual([
      'print',
      'laminate',
      'cut',
      'hole punch',
      'zip bag',
    ]);

    // Print group shows remaining count (3: Weather Flashcards, Phonics Sheet, Tray Backup Sheet) and deduplicates Weather Flashcards once
    const printSection = stepSections[0];
    expect(within(printSection).getByTestId('prep-step-section-count')).toHaveTextContent(
      '3 remaining'
    );
    const printRows = within(printSection).getAllByTestId('prep-asset-row');
    expect(printRows).toHaveLength(3);
    const printCardsRow = printRows.find((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id)!;
    expect(printCardsRow).toHaveTextContent('Used Mon, Wed · via Weather Circle');
    const printTrayRow = printRows.find(
      (r) => r.getAttribute('data-asset-id') === ctx.assets.trayBackup.id
    )!;
    expect(printTrayRow).toHaveTextContent('Unscheduled Tray');

    // Single-step Phonics Sheet does NOT show Mark all done; multi-step Weather Flashcards DOES
    const printSheetRow = printRows.find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id)!;
    expect(within(printSheetRow).queryByTestId('prep-mark-all-done-btn')).not.toBeInTheDocument();
    expect(within(printCardsRow).getByTestId('prep-mark-all-done-btn')).toBeInTheDocument();

    // Check off Print on Weather Flashcards inside `By step` -> stays visible in "Done just now" grace state in Print group
    await user.click(
      within(printCardsRow).getByRole('checkbox', { name: /print for weather flashcards/i })
    );
    await waitFor(() => {
      expect(within(printSection).getByTestId('prep-step-section-count')).toHaveTextContent(
        '2 remaining'
      );
      const updatedPrintCards = within(printSection)
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id)!;
      expect(updatedPrintCards).toHaveAttribute('data-recently-done', 'true');
      expect(within(updatedPrintCards).getByTestId('prep-row-done-just-now-pill')).toHaveTextContent(
        /done just now/i
      );
    });

    // Clear done removes Weather Flashcards from Print group while keeping it in Laminate/Cut/etc.
    await user.click(within(drawer).getByTestId('prep-clear-done-btn'));
    await waitFor(() => {
      const remainingPrintIds = within(printSection)
        .getAllByTestId('prep-asset-row')
        .map((r) => r.getAttribute('data-asset-id'));
      expect(remainingPrintIds).not.toContain(ctx.assets.cards.id);
    });

    // Respects day scope in `By step` mode (Wednesday only has Weather Flashcards, whose Print is already done)
    await user.click(within(drawer).getByTestId('prep-scope-day-3'));
    await waitFor(() => {
      const wedStepKeys = within(drawer)
        .getAllByTestId('prep-step-section')
        .map((s) => s.getAttribute('data-step-key'));
      expect(wedStepKeys).toEqual(['laminate', 'cut', 'hole punch', 'zip bag']);
    });

    // 3. Bulk `Mark all done` on Weather Flashcards (4 remaining steps; Print was already done!)
    const wedLaminateSection = within(drawer)
      .getAllByTestId('prep-step-section')
      .find((s) => s.getAttribute('data-step-key') === 'laminate')!;
    const wedCardsRow = within(wedLaminateSection).getByTestId('prep-asset-row');
    await user.click(within(wedCardsRow).getByTestId('prep-mark-all-done-btn'));

    // Stays in "Done just now" grace state under Still to do and fires Undo toast
    await waitFor(() => {
      const updatedRow = within(wedLaminateSection).getByTestId('prep-asset-row');
      expect(updatedRow).toHaveAttribute('data-ready', 'true');
      expect(updatedRow).toHaveAttribute('data-recently-done', 'true');
      expect(within(updatedRow).queryByTestId('prep-mark-all-done-btn')).not.toBeInTheDocument();
    });
    const markAllToast = await screen.findByTestId('timetable-undo-toast');
    expect(markAllToast).toHaveTextContent("Prepped 'Weather Flashcards'");

    // Clicking Undo reverts ONLY the 4 steps just marked done, preserving Print as completed!
    await user.click(within(markAllToast).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      const restoredRow = within(wedLaminateSection).getByTestId('prep-asset-row');
      expect(restoredRow).toHaveAttribute('data-ready', 'false');
      expect(
        within(restoredRow).getByRole('checkbox', { name: /print for weather flashcards/i })
      ).toBeChecked();
      expect(
        within(restoredRow).getByRole('checkbox', { name: /laminate for weather flashcards/i })
      ).not.toBeChecked();
      expect(
        within(restoredRow).getByRole('checkbox', { name: /cut for weather flashcards/i })
      ).not.toBeChecked();
      expect(
        within(restoredRow).getByRole('checkbox', { name: /hole punch for weather flashcards/i })
      ).not.toBeChecked();
      expect(
        within(restoredRow).getByRole('checkbox', { name: /zip bag for weather flashcards/i })
      ).not.toBeChecked();
    });

    // Switch back to `By day` + `All days`, verify Unscheduled Tray section has `Print (1)`
    await user.click(byDayBtn);
    await user.click(within(drawer).getByTestId('prep-scope-all'));
    const unscheduledSection = within(drawer).getByTestId('prep-unscheduled-section');
    const traySectionPrintBtn = within(unscheduledSection).getByTestId(
      'prep-drawer-print-unscheduled-btn'
    );
    expect(traySectionPrintBtn).toHaveTextContent('Print (1)');

    // 4. Switch to `Unscheduled` scope -> primary header CTA is `Print Unscheduled (1)`, prints ONLY tray & auto-marks Print done
    await user.click(within(drawer).getByTestId('prep-scope-unscheduled'));
    const headerPrintUnscheduledBtn = within(drawer).getByTestId(
      'prep-drawer-print-unscheduled-btn'
    );
    expect(headerPrintUnscheduledBtn).toHaveAttribute('data-print-scope', 'unscheduled');
    expect(headerPrintUnscheduledBtn).toHaveTextContent('Print Unscheduled (1)');

    await user.click(headerPrintUnscheduledBtn);
    const trayPrintModal = await screen.findByTestId('print-batch-modal');
    await waitFor(() => {
      expect(within(trayPrintModal).getAllByTestId('print-batch-row')).toHaveLength(1);
    });
    expect(trayPrintModal).toHaveTextContent('Print Batch — Unscheduled Tray');
    expect(trayPrintModal).toHaveTextContent('Tray Backup Sheet');
    expect(trayPrintModal).not.toHaveTextContent('Phonics Sheet');

    // Submit the Unscheduled print batch -> auto-marks Tray Backup Sheet Print done for this week!
    await user.click(within(trayPrintModal).getByRole('button', { name: /^print \(1\)$/i }));
    await waitFor(() => {
      expect(trayPrintModal).toHaveTextContent(/marked print done/i);
    });
    await user.click(within(trayPrintModal).getByRole('button', { name: /close print batch/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('print-batch-modal')).not.toBeInTheDocument();
    });

    // With 0 unscheduled prints left while Monday's Phonics Sheet still needs Print, Unscheduled header falls back cleanly to secondary "Print all week (1)"
    await waitFor(() => {
      expect(
        within(drawer).queryByTestId('prep-drawer-print-unscheduled-btn')
      ).not.toBeInTheDocument();
      const fallbackWeekBtn = within(drawer).getByTestId('prep-drawer-print-week-btn');
      expect(fallbackWeekBtn).toHaveAttribute('data-print-scope', 'all-week');
      expect(fallbackWeekBtn).toHaveTextContent('Print all week (1)');
    });
  });

  it('displays active week date range and live weekly readiness progress bar in Prep Checklist header (F21)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepHeaderProgressF21Vault',
      seed: {
        fileAssets: [
          { key: 'sheet', filename: 'phonics.pdf', title: 'Phonics Sheet' },
          { key: 'cards', filename: 'cards.pdf', title: 'Weather Cards' },
          { key: 'mats', filename: 'mats.pdf', title: 'Reusable Mats' },
        ],
      },
    });

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.cards.id, prepSteps: ['print', 'laminate'] },
    });
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.mats.id, alreadyMade: true },
    });
    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
      },
    });

    const initialSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = initialSnap.timetable!.week;
    const rowId = week.rows[0].id;
    const expectedWeekRange = formatWeekDateRange(
      week.days[0].date,
      week.days[week.days.length - 1].date
    );

    // Monday: Phonics Sheet (Print), Weather Cards (Print + Laminate), Reusable Mats (Already Made)
    // => 3 total Assets, 1 ready initially (33%)
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.cards.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.mats.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // Open Prep Checklist drawer
    await user.click(await screen.findByTestId('timetable-prep-drawer-toggle'));
    const drawer = await screen.findByTestId('timetable-prep-drawer');

    // Active week date range sub-label matches TimetableWorkspace header week range
    const weekLabel = within(drawer).getByTestId('prep-drawer-week-label');
    expect(weekLabel).toHaveTextContent(expectedWeekRange);
    expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(expectedWeekRange);

    // Initial progress bar state: 1/3 ready (33%)
    const progressbar = within(drawer).getByRole('progressbar', {
      name: /weekly prep progress/i,
    });
    expect(progressbar).toHaveAttribute('aria-valuemin', '0');
    expect(progressbar).toHaveAttribute('aria-valuemax', '3');
    expect(progressbar).toHaveAttribute('aria-valuenow', '1');
    expect(within(drawer).getByTestId('prep-drawer-progress-fill')).toHaveStyle('width: 33%');
    const progressLabel = within(drawer).getByTestId('prep-drawer-progress-label');
    expect(progressLabel).toHaveTextContent('1/3 ready');
    expect(progressLabel.className).not.toContain('text-emerald-700');

    // Check off Print on Phonics Sheet -> updates live to 2/3 ready (67%)
    const sheetRow = within(drawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id)!;
    await user.click(within(sheetRow).getByRole('checkbox', { name: /print for phonics sheet/i }));
    await waitFor(() => {
      expect(progressbar).toHaveAttribute('aria-valuenow', '2');
      expect(within(drawer).getByTestId('prep-drawer-progress-fill')).toHaveStyle('width: 67%');
      expect(progressLabel).toHaveTextContent('2/3 ready');
    });

    // Check off only Print on Weather Cards (still needs Laminate) -> remains 2/3 ready
    const cardsRow = within(drawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id)!;
    await user.click(within(cardsRow).getByRole('checkbox', { name: /print for weather cards/i }));
    await waitFor(() => {
      expect(
        within(cardsRow).getByRole('checkbox', { name: /print for weather cards/i })
      ).toBeChecked();
    });
    expect(progressbar).toHaveAttribute('aria-valuenow', '2');
    expect(progressLabel).toHaveTextContent('2/3 ready');

    // Check off Laminate on Weather Cards -> reaches 3/3 ready (100%) and shifts to emerald
    await user.click(
      within(cardsRow).getByRole('checkbox', { name: /laminate for weather cards/i })
    );
    await waitFor(() => {
      expect(progressbar).toHaveAttribute('aria-valuenow', '3');
      expect(within(drawer).getByTestId('prep-drawer-progress-fill')).toHaveStyle('width: 100%');
      expect(progressLabel).toHaveTextContent('3/3 ready');
      expect(progressLabel.className).toContain('text-emerald-700');
      expect(within(drawer).getByTestId('prep-drawer-progress-fill').className).toContain(
        'bg-emerald-600'
      );
    });

    // Navigating to Next Week (0 printable Assets) updates week label and hides progress bar
    await user.click(screen.getByRole('button', { name: /^next week$/i }));
    await waitFor(() => {
      expect(within(drawer).getByTestId('prep-drawer-week-label').textContent?.trim()).not.toBe(
        expectedWeekRange
      );
      expect(
        within(drawer).queryByRole('progressbar', { name: /weekly prep progress/i })
      ).not.toBeInTheDocument();
    });
    expect(within(drawer).getByTestId('prep-drawer-week-label').textContent?.trim()).toBe(
      screen.getByTestId('timetable-week-range').textContent?.trim()
    );
  });

  it('distills day-header Print Day by prep state and renders clickable Unscheduled Tray readiness pill (F23)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'TimetableDistillF23Vault',
      seed: {
        fileAssets: [
          { key: 'monSheet', filename: 'mon-sheet.pdf', title: 'Monday Worksheet' },
          { key: 'wedMats', filename: 'wed-mats.pdf', title: 'Wednesday Mats' },
          { key: 'trayBackup', filename: 'tray-backup.pdf', title: 'Tray Backup Sheet' },
        ],
      },
    });
    ctx.shell.setPrinters([TEST_PRINTER]);

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.wedMats.id, alreadyMade: true },
    });
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.trayBackup.id, prepSteps: ['print', 'laminate'] },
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

    // Monday: needs print (active Print Day)
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.monSheet.id,
      },
    });
    // Tuesday: Day Off (no Print Day)
    await ctx.vault.mutate({
      op: 'setTimetableDayOff',
      input: {
        weekStartDate: week.weekStartDate,
        weekday: 2,
        isDayOff: true,
        reason: 'Holiday',
      },
    });
    // Wednesday: Ready (Already Made -> quiet icon-only Reprint Wednesday)
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 3,
        itemKind: 'asset',
        itemId: ctx.assets.wedMats.id,
      },
    });
    // Thursday & Friday: Empty (0 printable Assets -> Print Day hidden completely)
    // Unscheduled Tray: Tray Backup Sheet (Print + Laminate)
    await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: week.weekStartDate,
        itemKind: 'asset',
        itemId: ctx.assets.trayBackup.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    const headerForDay = (weekday: number) =>
      screen
        .getAllByTestId('timetable-day-header')
        .find((h) => h.getAttribute('data-weekday') === String(weekday))!;

    await waitFor(() => {
      expect(headerForDay(1)).toBeDefined();
    });

    // Monday: compact active Print Day button (icon + remaining print count)
    const monPrintBtn = within(headerForDay(1)).getByTestId('print-day-btn');
    expect(monPrintBtn).toHaveAttribute('data-print-state', 'active');
    expect(monPrintBtn.textContent?.trim()).toBe('1');
    expect(monPrintBtn.className).toContain('tabular-nums');
    expect(monPrintBtn).toHaveAttribute('aria-label', 'Print Monday (1 to print)');
    expect(monPrintBtn).toHaveAttribute('title', 'Print Monday (1 to print)');

    // Tuesday (Day Off) & Thursday (empty): Print Day completely hidden
    expect(within(headerForDay(2)).queryByTestId('print-day-btn')).not.toBeInTheDocument();
    expect(within(headerForDay(4)).queryByTestId('print-day-btn')).not.toBeInTheDocument();

    // Wednesday (Ready): quiet icon-only Reprint button
    const wedPrintBtn = within(headerForDay(3)).getByTestId('print-day-btn');
    expect(wedPrintBtn).toHaveAttribute('data-print-state', 'reprint');
    expect(wedPrintBtn).toHaveAttribute('aria-label', 'Reprint Wednesday');
    expect(wedPrintBtn).toHaveAttribute('title', 'Reprint Wednesday (all already printed)');
    expect(wedPrintBtn.textContent?.trim()).toBe('');

    // Unscheduled Tray header shows clickable readiness pill matching formatRemainingPrepCounts
    const tray = screen.getByTestId('timetable-unscheduled-tray');
    const unscheduledPill = within(tray).getByTestId('unscheduled-prep-pill');
    expect(unscheduledPill).toHaveAttribute('data-prep-ready', 'false');
    expect(unscheduledPill).toHaveTextContent('1 to print · 1 to prep');

    // Clicking unscheduled-prep-pill opens TimetablePrepDrawer scoped to 'unscheduled'
    await user.click(unscheduledPill);
    const drawer = await screen.findByTestId('timetable-prep-drawer');
    expect(within(drawer).getByTestId('prep-scope-unscheduled')).toHaveAttribute(
      'aria-pressed',
      'true'
    );
    expect(within(drawer).getByTestId('prep-unscheduled-section')).toHaveTextContent(
      'Tray Backup Sheet'
    );

    // Complete all prep steps on Tray Backup Sheet -> Unscheduled Tray pill flips to emerald Ready
    const trayRow = within(drawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.trayBackup.id)!;
    await user.click(within(trayRow).getByTestId('prep-mark-all-done-btn'));

    await waitFor(() => {
      const readyPill = within(tray).getByTestId('unscheduled-prep-pill');
      expect(readyPill).toHaveAttribute('data-prep-ready', 'true');
      expect(readyPill).toHaveTextContent('Ready');
    });

    // Navigating to Next Week (0 unscheduled Assets) hides unscheduled-prep-pill
    await user.click(screen.getByRole('button', { name: /^next week$/i }));
    await waitFor(() => {
      expect(within(tray).queryByTestId('unscheduled-prep-pill')).not.toBeInTheDocument();
    });
  });

  it('adapts Timetable header, drawers, and day-header Print buttons with @container/timetable queries (F8)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'TimetableAdaptF8Vault',
      seed: {
        fileAssets: [
          { key: 'sheetA', filename: 'sheet-a.pdf', title: 'Phonics Sheet A' },
          { key: 'sheetB', filename: 'sheet-b.pdf', title: 'Phonics Sheet B' },
        ],
      },
    });
    ctx.shell.setPrinters([TEST_PRINTER]);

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

    // Schedule two printable sheets on Monday -> active day print button shows compact count "2"
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheetA.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheetB.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    const workspace = await screen.findByTestId('timetable-workspace');
    expect(workspace.className).toContain('@container/timetable');

    // Header actions use container queries rather than viewport xl: breakpoints
    const copyBtn = screen.getByRole('button', { name: /copy from previous week/i });
    const scheduleBtn = screen.getByRole('button', { name: /edit schedule template/i });
    expect(copyBtn.className).toContain('@[1080px]/timetable:px-3');
    expect(copyBtn.className).not.toMatch(/\bxl:/);
    expect(copyBtn.innerHTML).toContain('@[1080px]/timetable:hidden');
    expect(copyBtn.innerHTML).toContain('@[1080px]/timetable:inline');
    expect(scheduleBtn.innerHTML).toContain('@[1080px]/timetable:hidden');
    expect(scheduleBtn.innerHTML).toContain('@[1080px]/timetable:inline');

    // Active day-header Print button uses compact count + full accessible label/title
    const mondayHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((h) => h.getAttribute('data-weekday') === '1')!;
    const monPrintBtn = within(mondayHeader).getByTestId('print-day-btn');
    expect(monPrintBtn).toHaveAttribute('data-print-state', 'active');
    expect(monPrintBtn.textContent?.trim()).toBe('2');
    expect(monPrintBtn.className).toContain('tabular-nums');
    expect(monPrintBtn).toHaveAttribute('aria-label', 'Print Monday (2 to print)');
    expect(monPrintBtn).toHaveAttribute('title', 'Print Monday (2 to print)');

    // Open Prep Checklist drawer -> uses container-queried docking + overlay backdrop hidden when docked
    await user.click(screen.getByTestId('timetable-prep-drawer-toggle'));
    const prepDrawer = await screen.findByTestId('timetable-prep-drawer');
    expect(prepDrawer.className).toContain('@[1140px]/timetable:static');
    expect(prepDrawer.className).toContain('@[1140px]/timetable:shadow-none');
    expect(prepDrawer.className).toContain('@[1140px]/timetable:border-l');
    expect(prepDrawer.className).not.toMatch(/\bxl:/);

    const backdrop = screen.getByTestId('prep-drawer-backdrop');
    expect(backdrop.className).toContain('@[1140px]/timetable:hidden');

    // Clicking overlay backdrop dismisses the Prep Checklist drawer
    await user.click(backdrop);
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-prep-drawer')).not.toBeInTheDocument();
    });

    // Vault (Library) drawer also docks via @container/timetable instead of viewport xl:
    await user.click(screen.getByRole('button', { name: /^vault$/i }));
    const libraryDrawer = await screen.findByTestId('timetable-library-drawer');
    expect(libraryDrawer.className).toContain('@[1140px]/timetable:static');
    expect(libraryDrawer.className).toContain('@[1140px]/timetable:shadow-none');
    expect(libraryDrawer.className).not.toMatch(/\bxl:/);
  });

  it('uses overlay chip hover actions (F4), scrolls Inspector to Prep Steps from drawer (F20), deduplicates All days with Also badges, and links Weekly Props (F24)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'TimetableLayoutF4F20F24Vault',
      seed: {
        lessons: [
          {
            key: 'weatherCircle',
            title: 'Weather Circle',
            props: ['Felt Sun', 'Rain Shaker'],
          },
        ],
        fileAssets: [
          {
            key: 'cards',
            filename: 'weather-cards.pdf',
            title: 'Weather Flashcards',
            lessonKey: 'weatherCircle',
          },
          { key: 'monSheet', filename: 'mon-phonics.pdf', title: 'Monday Phonics' },
          { key: 'friCraft', filename: 'fri-craft.pdf', title: 'Friday Craft' },
        ],
      },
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

    // Schedule Weather Circle (with Weather Flashcards + 2 Props) on Mon, Wed, Fri
    for (const weekday of [1, 3, 5]) {
      await ctx.vault.mutate({
        op: 'addTimetableSlotItem',
        input: {
          weekStartDate: week.weekStartDate,
          weekRowId: rowId,
          weekday,
          itemKind: 'lesson',
          itemId: ctx.lessons.weatherCircle.id,
        },
      });
    }
    // Monday also has Monday Phonics; Friday also has Friday Craft; Wednesday has ONLY Weather Circle
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.monSheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 5,
        itemKind: 'asset',
        itemId: ctx.assets.friCraft.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // F4: TimetableItemChip places hover/focus action buttons in an absolute gradient overlay
    const monSheetChip = await waitFor(() => {
      const chip = screen
        .getAllByTestId('timetable-item-chip')
        .find((c) => c.textContent?.includes('Monday Phonics'));
      expect(chip).toBeDefined();
      return chip!;
    });
    expect(monSheetChip.className).toContain('relative');

    const hoverActions = within(monSheetChip).getByTestId('chip-hover-actions');
    expect(hoverActions.className).toContain('absolute');
    expect(hoverActions.className).toContain('inset-y-0');
    expect(hoverActions.className).toContain('right-1');
    expect(hoverActions.className).toContain('bg-gradient-to-l');
    expect(hoverActions.className).toContain('pointer-events-none');
    expect(hoverActions.className).toContain('opacity-0');
    expect(hoverActions.className).toContain('group-hover/chip:pointer-events-auto');
    expect(hoverActions.className).toContain('group-hover/chip:opacity-100');
    expect(hoverActions.className).toContain('group-focus-within/chip:pointer-events-auto');
    expect(hoverActions.className).toContain('group-focus-within/chip:opacity-100');

    // Prep indicator remains outside the hover overlay so it is never hidden behind overlay buttons
    const prepIndicator = within(monSheetChip).getByTestId('chip-prep-indicator');
    expect(hoverActions.contains(prepIndicator)).toBe(false);

    // Opening the chip's action menu keeps the overlay visible and interactive
    const chipMenuBtn = within(hoverActions).getByRole('button', {
      name: /actions for monday phonics/i,
    });
    await user.click(chipMenuBtn);
    expect(await screen.findByTestId('chip-actions-menu')).toBeInTheDocument();
    expect(hoverActions.className).toContain('pointer-events-auto');
    expect(hoverActions.className).toContain('opacity-100');
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('chip-actions-menu')).not.toBeInTheDocument();
    });

    // Open Prep Checklist drawer in All days (By day)
    await user.click(screen.getByTestId('timetable-prep-drawer-toggle'));
    const prepDrawer = await screen.findByTestId('timetable-prep-drawer');

    // F24: All days deduplicates Weather Flashcards onto Monday (earliest active day) with "Also Wed, Fri"
    const allCardRows = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .filter((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id);
    expect(allCardRows).toHaveLength(1);

    const daySection = (weekday: number) =>
      within(prepDrawer)
        .getAllByTestId('prep-day-section')
        .find((s) => s.getAttribute('data-weekday') === String(weekday))!;

    const monSection = daySection(1);
    const wedSection = daySection(3);
    const friSection = daySection(5);

    const monCardsRow = within(monSection)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id)!;
    expect(within(monCardsRow).getByTestId('prep-row-also-days-badge')).toHaveTextContent(
      'Also Wed, Fri'
    );
    expect(monCardsRow).toHaveTextContent('via Weather Circle');
    expect(monCardsRow).not.toHaveTextContent('Used Mon, Wed, Fri');

    // Wednesday has only Assets listed on earlier days -> shows quiet 1-line note (not "All prepped")
    expect(within(wedSection).queryAllByTestId('prep-asset-row')).toHaveLength(0);
    expect(within(wedSection).getByTestId('prep-day-repeated-note')).toHaveTextContent(
      'All Assets for Wednesday are listed on earlier days above.'
    );
    expect(wedSection).not.toHaveTextContent(/all prepped for wednesday/i);

    // Friday lists only its unique Friday Craft (not duplicated Weather Flashcards)
    const friRows = within(friSection).getAllByTestId('prep-asset-row');
    expect(friRows).toHaveLength(1);
    expect(friRows[0]).toHaveAttribute('data-asset-id', ctx.assets.friCraft.id);

    // Filtering to a single day (Wednesday) still displays Weather Flashcards normally
    await user.click(within(prepDrawer).getByTestId('prep-scope-day-3'));
    const singleWedSection = daySection(3);
    const wedRows = within(singleWedSection).getAllByTestId('prep-asset-row');
    expect(wedRows).toHaveLength(1);
    expect(wedRows[0]).toHaveAttribute('data-asset-id', ctx.assets.cards.id);
    expect(within(singleWedSection).queryByTestId('prep-day-repeated-note')).not.toBeInTheDocument();
    expect(within(wedRows[0]).queryByTestId('prep-row-also-days-badge')).not.toBeInTheDocument();
    expect(wedRows[0]).toHaveTextContent('Used Mon, Wed, Fri · via Weather Circle');

    // Switch back to All days
    await user.click(within(prepDrawer).getByTestId('prep-scope-all'));

    // F20: Clickable Asset title has hover underline affordance + inspect icon button opens Inspector scrolled to Prep Steps
    const titleBtn = within(daySection(1)).getByRole('button', { name: /^weather flashcards$/i });
    expect(titleBtn.className).toContain('hover:underline');
    expect(titleBtn.className).toContain('hover:text-emerald-800');

    const inspectBtn = within(
      within(daySection(1))
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id)!
    ).getByTestId('prep-inspect-asset-btn');
    expect(inspectBtn).toHaveAttribute('aria-label', 'Edit default Prep Steps for Weather Flashcards');
    expect(inspectBtn).toHaveAttribute('title', 'Edit default Prep Steps & Print Settings');

    const scrolledSections: Array<string | null> = [];
    const scrollIntoViewMock = vi.fn(function (this: HTMLElement) {
      scrolledSections.push(this.getAttribute('data-section'));
    });
    const originalScrollIntoView = HTMLElement.prototype.scrollIntoView;
    HTMLElement.prototype.scrollIntoView = scrollIntoViewMock;

    try {
      await user.click(inspectBtn);
      const inspectorDrawer = await screen.findByTestId('asset-inspector-drawer');
      const prepSection = await within(inspectorDrawer).findByTestId('asset-prep-settings-section');
      expect(prepSection).toHaveAttribute('data-section', 'prep');
      await waitFor(() => {
        expect(scrolledSections).toContain('prep');
      });

      // Close Inspector, then open Monday Phonics directly from the grid -> must NOT auto-scroll to prep
      await user.click(within(inspectorDrawer).getByRole('button', { name: /close asset inspector/i }));
      await waitFor(() => {
        expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();
      });

      scrolledSections.length = 0;
      await user.click(within(monSheetChip).getByText('Monday Phonics'));
      const directInspector = await screen.findByTestId('asset-inspector-drawer');
      expect(directInspector).toHaveAttribute('aria-label', 'Monday Phonics');
      expect(scrolledSections).toHaveLength(0);

      await user.click(within(directInspector).getByRole('button', { name: /close asset inspector/i }));
      await waitFor(() => {
        expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();
      });
    } finally {
      HTMLElement.prototype.scrollIntoView = originalScrollIntoView;
    }

    // F24: Slim Weekly Props footer link inside Prep Checklist drawer opens Weekly Props popover
    const propsLink = within(prepDrawer).getByTestId('prep-drawer-props-link');
    expect(propsLink).toHaveTextContent('2 physical Props also needed this week →');
    await user.click(propsLink);

    const propsPopover = await screen.findByTestId('timetable-props-popover');
    expect(propsPopover).toHaveTextContent('Felt Sun');
    expect(propsPopover).toHaveTextContent('Rain Shaker');

    // Navigating to Next Week (0 Props) hides the Weekly Props footer link
    await user.click(screen.getByRole('button', { name: /^next week$/i }));
    await waitFor(() => {
      expect(within(prepDrawer).queryByTestId('prep-drawer-props-link')).not.toBeInTheDocument();
    });
  });

  it('manages Prep Checklist drawer focus on open/close and handles Escape across submodes, outside focus, and dialogs (F5)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepFocusEscapeF5Vault',
      seed: {
        fileAssets: [
          { key: 'sheet', filename: 'phonics.pdf', title: 'Phonics Sheet' },
          { key: 'traySheet', filename: 'tray-sheet.pdf', title: 'Tray Backup Sheet' },
        ],
      },
    });
    ctx.shell.setPrinters([TEST_PRINTER]);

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

    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: week.weekStartDate,
        itemKind: 'asset',
        itemId: ctx.assets.traySheet.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // 1. Opening via day prep pill moves focus into the drawer, and Escape from OUTSIDE <aside> closes it and restores focus to the pill
    const monHeader = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-day-header')
        .find((h) => h.getAttribute('data-weekday') === '1');
      expect(el).toBeDefined();
      return el!;
    });
    const monPill = within(monHeader).getByTestId('day-prep-pill');
    await user.click(monPill);

    const drawer = await screen.findByTestId('timetable-prep-drawer');
    await waitFor(() => {
      expect(drawer.contains(document.activeElement)).toBe(true);
    });

    // Move focus OUTSIDE <aside> onto a workspace button, then press Escape -> closes drawer & restores focus to monPill
    const nextWeekBtn = screen.getByRole('button', { name: /^next week$/i });
    nextWeekBtn.focus();
    expect(drawer.contains(document.activeElement)).toBe(false);

    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-prep-drawer')).not.toBeInTheDocument();
      expect(document.activeElement).toBe(monPill);
    });

    // 2. Opening via top-bar button + Escape exits Customize mode & + This week before closing drawer
    const prepToggleBtn = screen.getByTestId('timetable-prep-drawer-toggle');
    await user.click(prepToggleBtn);
    const drawer2 = await screen.findByTestId('timetable-prep-drawer');
    await waitFor(() => {
      expect(drawer2.contains(document.activeElement)).toBe(true);
    });

    const sheetRow = within(drawer2)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id)!;

    // Enter Customize mode -> first Escape exits Customize without closing drawer
    await user.click(within(sheetRow).getByTestId('prep-customize-steps-btn'));
    expect(within(sheetRow).getByTestId('prep-skip-step-btn')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(within(sheetRow).queryByTestId('prep-skip-step-btn')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('timetable-prep-drawer')).toBeInTheDocument();

    // Enter + This week input -> Escape exits + This week without closing drawer
    await user.click(within(sheetRow).getByTestId('prep-add-week-step-btn'));
    const weekStepInput = within(sheetRow).getByTestId('prep-week-step-input');
    weekStepInput.focus();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(within(sheetRow).queryByTestId('prep-week-step-form')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('timetable-prep-drawer')).toBeInTheDocument();

    // Pressing Escape now closes drawer and restores focus to top-bar toggle button
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-prep-drawer')).not.toBeInTheDocument();
      expect(document.activeElement).toBe(prepToggleBtn);
    });

    // 3. Opening via Unscheduled prep pill and closing via Close button / backdrop restores focus
    const tray = screen.getByTestId('timetable-unscheduled-tray');
    const unscheduledPill = within(tray).getByTestId('unscheduled-prep-pill');
    await user.click(unscheduledPill);
    const drawer3 = await screen.findByTestId('timetable-prep-drawer');
    await waitFor(() => {
      expect(drawer3.contains(document.activeElement)).toBe(true);
    });
    await user.click(within(drawer3).getByRole('button', { name: /close prep checklist drawer/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-prep-drawer')).not.toBeInTheDocument();
      expect(document.activeElement).toBe(unscheduledPill);
    });

    // 4. Opening via chip prep indicator and toggling off with P restores focus to chip indicator
    const sheetChip = screen
      .getAllByTestId('timetable-item-chip')
      .find((c) => c.textContent?.includes('Phonics Sheet'))!;
    const chipIndicator = within(sheetChip).getByTestId('chip-prep-indicator');
    await user.click(chipIndicator);
    const drawer4 = await screen.findByTestId('timetable-prep-drawer');
    await waitFor(() => {
      expect(drawer4.contains(document.activeElement)).toBe(true);
    });

    // Opening PrintBatchModal from inside drawer -> Escape closes modal ONLY, keeping prep drawer open
    await user.click(within(drawer4).getByTestId('prep-drawer-print-day-btn'));
    expect(await screen.findByTestId('print-batch-modal')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('print-batch-modal')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('timetable-prep-drawer')).toBeInTheDocument();

    // Toggling off with P closes drawer and restores focus to chipIndicator
    await user.keyboard('p');
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-prep-drawer')).not.toBeInTheDocument();
      expect(document.activeElement).toBe(chipIndicator);
    });
  });

  it('announces all prep checklist mutations and undo actions via aria-live and recovers focus on Clear done and row unmount (F7)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepLiveAnnouncerF7Vault',
      seed: {
        fileAssets: [
          { key: 'cards', filename: 'weather-cards.pdf', title: 'Weather Flashcards' },
          { key: 'sheet', filename: 'phonics-sheet.pdf', title: 'Phonics Sheet' },
          { key: 'craft', filename: 'butterfly-craft.pdf', title: 'Butterfly Craft' },
        ],
      },
    });

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.cards.id, prepSteps: ['print', 'cut'] },
    });
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.craft.id, prepSteps: ['print', 'laminate', 'cut'] },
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

    for (const assetId of [ctx.assets.cards.id, ctx.assets.sheet.id, ctx.assets.craft.id]) {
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

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    const announcer = await screen.findByTestId('timetable-live-announcer');
    expect(announcer).toHaveAttribute('role', 'status');
    expect(announcer).toHaveAttribute('aria-live', 'polite');

    await user.click(screen.getByTestId('timetable-prep-drawer-toggle'));
    const drawer = await screen.findByTestId('timetable-prep-drawer');

    const getRow = (assetId: string) =>
      within(drawer)
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === assetId)!;

    // 1. Single step toggle (1 remaining)
    const cardsPrintCheckbox = within(getRow(ctx.assets.cards.id)).getByRole('checkbox', {
      name: /print for weather flashcards/i,
    });
    await user.click(cardsPrintCheckbox);
    await waitFor(() => {
      expect(announcer).toHaveTextContent(
        'Marked Print done for Weather Flashcards — 1 Prep Step remaining'
      );
    });

    // Uncheck single step
    await user.click(cardsPrintCheckbox);
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Unchecked Print for Weather Flashcards');
    });

    // Complete both steps -> final step announces Ready + Undo announces Undid
    await user.click(cardsPrintCheckbox);
    await waitFor(() => {
      expect(cardsPrintCheckbox).toBeChecked();
    });
    const cardsCutCheckbox = within(getRow(ctx.assets.cards.id)).getByRole('checkbox', {
      name: /cut for weather flashcards/i,
    });
    await user.click(cardsCutCheckbox);
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Marked Cut done for Weather Flashcards — Ready');
    });

    const stepUndoToast = await screen.findByTestId('timetable-undo-toast');
    await user.click(within(stepUndoToast).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Undid marking Cut done for Weather Flashcards');
    });

    // 2. Bulk Mark all done + Undo
    await user.click(within(getRow(ctx.assets.craft.id)).getByTestId('prep-mark-all-done-btn'));
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Marked all Prep Steps done for Butterfly Craft');
    });
    const bulkUndoToast = await screen.findByTestId('timetable-undo-toast');
    await user.click(within(bulkUndoToast).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Undid marking all Prep Steps done for Butterfly Craft');
    });

    // 3. Week step add, skip, and restore
    await user.click(within(getRow(ctx.assets.cards.id)).getByTestId('prep-add-week-step-btn'));
    await user.type(
      within(getRow(ctx.assets.cards.id)).getByTestId('prep-week-step-input'),
      'Zip bag'
    );
    await user.click(within(getRow(ctx.assets.cards.id)).getByTestId('prep-week-step-submit-btn'));
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Added Zip bag to Weather Flashcards for this week');
    });

    await user.click(within(getRow(ctx.assets.cards.id)).getByTestId('prep-customize-steps-btn'));
    await user.click(
      within(getRow(ctx.assets.cards.id)).getByRole('button', {
        name: /skip cut prep step for weather flashcards this week/i,
      })
    );
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Skipped Cut for Weather Flashcards this week');
    });

    await user.click(
      await within(getRow(ctx.assets.cards.id)).findByTestId('prep-restore-default-step-btn')
    );
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Restored Cut for Weather Flashcards this week');
    });

    // 4. Already Made toggle + Undo
    await user.click(within(getRow(ctx.assets.sheet.id)).getByTestId('prep-row-already-made-btn'));
    await waitFor(() => {
      expect(announcer).toHaveTextContent(
        'Marked Phonics Sheet as Already Made across all weeks'
      );
    });
    const alreadyMadeUndoToast = await screen.findByTestId('timetable-undo-toast');
    await user.click(within(alreadyMadeUndoToast).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      expect(announcer).toHaveTextContent('Undid marking Phonics Sheet as Already Made');
    });

    // 5. Focus recovery on "Clear done" — focus transfers cleanly to a remaining row instead of document.body
    await user.click(
      within(getRow(ctx.assets.sheet.id)).getByRole('checkbox', { name: /print for phonics sheet/i })
    );
    const clearDoneBtn = await within(drawer).findByTestId('prep-clear-done-btn');
    await user.click(clearDoneBtn);
    await waitFor(() => {
      const rowIds = within(drawer)
        .getAllByTestId('prep-asset-row')
        .map((r) => r.getAttribute('data-asset-id'));
      expect(rowIds).not.toContain(ctx.assets.sheet.id);
    });
    expect(document.activeElement).not.toBe(document.body);
    expect(drawer.contains(document.activeElement)).toBe(true);
    expect(document.activeElement?.closest('[data-testid="prep-asset-row"]')).not.toBeNull();
  });

  it('renders accessible portaled chip-prep-tooltip on focus and hover, wraps multi-Asset & CJK titles, and consumes Escape without closing drawer (F19)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepChipTooltipF19Vault',
      seed: {
        lessons: [{ key: 'bilingualLesson', title: 'Spring Weather 天气课' }],
        fileAssets: [
          {
            key: 'cjkCards',
            filename: 'weather-cjk.pdf',
            title: 'Weather Flashcards 天气闪卡 (A4 Bilingual Set)',
            lessonKey: 'bilingualLesson',
          },
          {
            key: 'cutout',
            filename: 'cloud-cutout.pdf',
            title: 'Cloud Cutout Template',
            lessonKey: 'bilingualLesson',
          },
          { key: 'readySheet', filename: 'ready-sheet.pdf', title: 'Ready Worksheet' },
        ],
      },
    });

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.cjkCards.id, prepSteps: ['print', 'laminate', 'cut'] },
    });
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.cutout.id, prepSteps: ['print', 'cut'] },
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

    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.bilingualLesson.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 2,
        itemKind: 'asset',
        itemId: ctx.assets.readySheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'setWeekAssetPrepStep',
      input: {
        weekStartDate: week.weekStartDate,
        assetId: ctx.assets.readySheet.id,
        step: 'print',
        completed: true,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // Open Prep Checklist drawer to prove Escape on tooltip does NOT close the parent drawer
    await user.click(await screen.findByTestId('timetable-prep-drawer-toggle'));
    expect(await screen.findByTestId('timetable-prep-drawer')).toBeInTheDocument();

    const lessonChip = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-item-chip')
        .find((c) => c.textContent?.includes('Spring Weather 天气课'));
      expect(el).toBeDefined();
      return el!;
    });
    const lessonIndicator = within(lessonChip).getByTestId('chip-prep-indicator');

    // No native title attribute trap
    expect(lessonIndicator).not.toHaveAttribute('title');
    expect(lessonIndicator).not.toHaveAttribute('aria-describedby');

    // Focusing opens portaled tooltip immediately on document.body with structured multi-Asset + CJK content
    lessonIndicator.focus();
    const tooltip = await screen.findByTestId('chip-prep-tooltip');
    expect(tooltip.parentElement).toBe(document.body);
    expect(tooltip).toHaveAttribute('role', 'tooltip');
    expect(lessonIndicator).toHaveAttribute('aria-describedby', tooltip.id);
    expect(tooltip).toHaveTextContent('Weather Flashcards 天气闪卡 (A4 Bilingual Set)');
    expect(tooltip).toHaveTextContent('Cloud Cutout Template');
    expect(tooltip).toHaveTextContent('Print');
    expect(tooltip).toHaveTextContent('Laminate');
    expect(tooltip).toHaveTextContent('Cut');

    // Pressing Escape dismisses ONLY the tooltip while keeping TimetablePrepDrawer open
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('chip-prep-tooltip')).not.toBeInTheDocument();
      expect(lessonIndicator).not.toHaveAttribute('aria-describedby');
    });
    expect(screen.getByTestId('timetable-prep-drawer')).toBeInTheDocument();

    // Re-focusing then blurring dismisses tooltip cleanly
    lessonIndicator.blur();
    lessonIndicator.focus();
    expect(await screen.findByTestId('chip-prep-tooltip')).toBeInTheDocument();
    lessonIndicator.blur();
    await waitFor(() => {
      expect(screen.queryByTestId('chip-prep-tooltip')).not.toBeInTheDocument();
    });

    // Hovering a Ready chip shows concise Ready status tooltip after delay and dismisses on unhover
    const readyChip = screen
      .getAllByTestId('timetable-item-chip')
      .find((c) => c.textContent?.includes('Ready Worksheet'))!;
    const readyIndicator = within(readyChip).getByTestId('chip-prep-indicator');
    expect(readyIndicator).not.toHaveAttribute('title');

    await user.hover(readyIndicator);
    const readyTooltip = await screen.findByTestId('chip-prep-tooltip');
    expect(readyTooltip).toHaveTextContent('Ready');
    await user.unhover(readyIndicator);
    await waitFor(() => {
      expect(screen.queryByTestId('chip-prep-tooltip')).not.toBeInTheDocument();
    });
  });

  it('enforces F25 typography floor (11px+), py-0.5 padding, slate-500+ contrast, and 24px+ prep click targets', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepTypesetF25Vault',
      seed: {
        fileAssets: [
          { key: 'sheet', filename: 'phonics-sheet.pdf', title: 'Phonics Sheet' },
          { key: 'tray', filename: 'backup-sheet.pdf', title: 'Backup Sheet' },
        ],
      },
    });

    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
      },
    });

    const initialSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = initialSnap.timetable!.week;
    const rowId = week.rows[0].id;

    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.sheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: week.weekStartDate,
        itemKind: 'asset',
        itemId: ctx.assets.tray.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // Top-bar Prep Checklist remaining badge uses py-0.5 and 11px+ (no py-0.2 or text-[10px])
    const topBadge = await screen.findByTestId('timetable-prep-remaining-badge');
    expect(topBadge.className).toContain('py-0.5');
    expect(topBadge.className).toContain('text-[11px]');
    expect(topBadge.className).not.toContain('py-0.2');
    expect(topBadge.className).not.toContain('text-[10px]');

    // Day-header prep pill and Unscheduled Tray prep pill meet min-h-6 (24px) target floor
    const dayPill = await screen.findByTestId('day-prep-pill');
    expect(dayPill.className).toContain('min-h-6');
    const unscheduledPill = await screen.findByTestId('unscheduled-prep-pill');
    expect(unscheduledPill.className).toContain('min-h-6');

    // Chip prep indicator meets 24x24px target floor and 11px+ typography
    const chipIndicators = screen.getAllByTestId('chip-prep-indicator');
    expect(chipIndicators.length).toBeGreaterThan(0);
    for (const indicator of chipIndicators) {
      expect(indicator.className).toContain('min-h-6');
      expect(indicator.className).toContain('min-w-6');
      expect(indicator.className).not.toContain('text-[10px]');
    }

    // Open Prep Checklist drawer and verify zero py-0.2 / text-[10px] / text-slate-400
    await user.click(screen.getByTestId('timetable-prep-drawer-toggle'));
    const drawer = await screen.findByTestId('timetable-prep-drawer');
    const drawerHtml = drawer.innerHTML;
    expect(drawerHtml).not.toContain('py-0.2');
    expect(drawerHtml).not.toContain('text-[10px]');
    expect(drawerHtml).not.toContain('text-slate-400');

    // Interactive drawer pills/buttons enforce min-h-6 / h-6
    expect(within(drawer).getByTestId('prep-scope-all').className).toContain('min-h-6');
    expect(within(drawer).getByTestId('prep-scope-day-1').className).toContain('min-h-6');
    expect(within(drawer).getByTestId('prep-scope-unscheduled').className).toContain('min-h-6');
    expect(within(drawer).getAllByTestId('prep-row-already-made-btn')[0].className).toContain(
      'min-h-6'
    );
    expect(within(drawer).getAllByTestId('prep-customize-steps-btn')[0].className).toContain(
      'min-h-6'
    );
    expect(within(drawer).getAllByTestId('prep-add-week-step-btn')[0].className).toContain(
      'min-h-6'
    );
    expect(
      within(drawer).getByRole('button', { name: /close prep checklist drawer/i }).className
    ).toContain('h-6');

    // Open Asset Inspector prep settings section and verify zero text-slate-400 / placeholder:text-slate-400
    await user.click(within(drawer).getAllByTestId('prep-inspect-asset-btn')[0]);
    const inspectorDrawer = await screen.findByTestId('asset-inspector-drawer');
    const prepSection = await within(inspectorDrawer).findByTestId('asset-prep-settings-section');
    expect(prepSection.innerHTML).not.toContain('text-slate-400');
    expect(prepSection.innerHTML).not.toContain('text-[10px]');
    expect(prepSection.innerHTML).not.toContain('py-0.2');
    expect(within(prepSection).getByTestId('prep-custom-step-input').className).toContain(
      'placeholder:text-slate-500'
    );
  });

  it('animates drawer entrance with lv-drawer-right-enter, uses warm teacher ready copy, and keeps single-day Ready header + inline card visible (F26)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepAnimateReadyF26Vault',
      seed: {
        fileAssets: [
          { key: 'monSheet', filename: 'monday-phonics.pdf', title: 'Monday Phonics' },
          { key: 'traySheet', filename: 'tray-backup.pdf', title: 'Tray Backup' },
        ],
      },
    });
    ctx.shell.setPrinters([TEST_PRINTER]);

    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
      },
    });

    const initialSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = initialSnap.timetable!.week;
    const rowId = week.rows[0].id;

    // Schedule Monday Phonics on Monday and Tray Backup in Unscheduled Tray, both marked Print done -> Ready
    await ctx.vault.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: week.weekStartDate,
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.monSheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: week.weekStartDate,
        itemKind: 'asset',
        itemId: ctx.assets.traySheet.id,
      },
    });
    await ctx.vault.mutate({
      op: 'setWeekAssetPrepStep',
      input: {
        weekStartDate: week.weekStartDate,
        assetId: ctx.assets.monSheet.id,
        step: 'print',
        completed: true,
      },
    });
    await ctx.vault.mutate({
      op: 'setWeekAssetPrepStep',
      input: {
        weekStartDate: week.weekStartDate,
        assetId: ctx.assets.traySheet.id,
        step: 'print',
        completed: true,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

    // Open Prep Checklist drawer under default "Still to do" filter and select Monday (Ready)
    await user.click(await screen.findByTestId('timetable-prep-drawer-toggle'));
    const drawer = await screen.findByTestId('timetable-prep-drawer');

    // 1. Drawer entrance uses lv-drawer-right-enter (matching AssetInspectorDrawer)
    expect(drawer.className).toContain('lv-drawer-right-enter');

    // 2. Single Ready day under "Still to do" (By day) keeps Monday's section header + Ready badge + Reprint + inline ready card
    await user.click(within(drawer).getByTestId('prep-scope-day-1'));
    expect(within(drawer).queryByTestId('prep-drawer-all-ready')).not.toBeInTheDocument();
    const monSection = within(drawer).getByTestId('prep-day-section');
    expect(monSection).toHaveAttribute('data-weekday', '1');
    expect(within(monSection).getByRole('heading', { name: 'Monday' })).toBeInTheDocument();
    expect(monSection).toHaveTextContent('Ready');

    const dayReadyCard = within(monSection).getByTestId('prep-day-ready-card');
    expect(dayReadyCard).toHaveTextContent('Everything for Monday is prepped and ready for class.');
    expect(dayReadyCard).not.toHaveTextContent(/zero remaining Prep Steps/i);

    const showAllDayBtn = within(dayReadyCard).getByTestId('prep-day-show-all-btn');
    expect(showAllDayBtn).toHaveTextContent('Show all Monday Assets');

    // Quiet Reprint button in single-day Ready header opens PrintBatchModal scoped to Monday (no duplicate Print CTA)
    expect(within(drawer).queryByTestId('prep-drawer-print-day-btn')).not.toBeInTheDocument();
    const reprintBtn = within(monSection).getByTestId('prep-drawer-reprint-day-btn');
    expect(reprintBtn).toHaveTextContent('Reprint');
    await user.click(reprintBtn);
    const monPrintModal = await screen.findByTestId('print-batch-modal');
    await waitFor(() => {
      expect(monPrintModal).toHaveTextContent('Monday Phonics');
    });
    expect(monPrintModal).not.toHaveTextContent('Tray Backup');
    await user.click(within(monPrintModal).getByRole('button', { name: /close print batch/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('print-batch-modal')).not.toBeInTheDocument();
    });

    // Clicking "Show all Monday Assets" switches to All and reveals Monday Phonics under Monday's heading
    await user.click(showAllDayBtn);
    await waitFor(() => {
      expect(within(drawer).getByTestId('prep-filter-all')).toHaveAttribute('aria-pressed', 'true');
      expect(within(drawer).getByTestId('prep-day-section')).toHaveTextContent('Monday Phonics');
    });

    // 3. Switch back to Still to do and check By step, All days, and Unscheduled all-ready states use warm teacher copy
    await user.click(within(drawer).getByTestId('prep-filter-remaining'));
    await user.click(within(drawer).getByTestId('prep-group-by-step'));
    const byStepAllReady = await within(drawer).findByTestId('prep-drawer-all-ready');
    expect(byStepAllReady).toHaveTextContent('All prepped for Monday!');
    expect(byStepAllReady).toHaveTextContent('Everything here is prepped and ready for class.');
    expect(byStepAllReady).not.toHaveTextContent(/zero remaining Prep Steps/i);

    await user.click(within(drawer).getByTestId('prep-group-by-day'));
    await user.click(within(drawer).getByTestId('prep-scope-all'));
    const weekAllReady = await within(drawer).findByTestId('prep-drawer-all-ready');
    expect(weekAllReady).toHaveTextContent('All prepped for this week!');
    expect(weekAllReady).toHaveTextContent('Everything here is prepped and ready for class.');
    expect(weekAllReady).not.toHaveTextContent(/zero remaining Prep Steps/i);

    await user.click(within(drawer).getByTestId('prep-scope-unscheduled'));
    const unscheduledAllReady = await within(drawer).findByTestId('prep-drawer-all-ready');
    expect(unscheduledAllReady).toHaveTextContent('All Unscheduled Tray items are prepped!');
    expect(unscheduledAllReady).toHaveTextContent('Everything here is prepped and ready for class.');
    expect(unscheduledAllReady).not.toHaveTextContent(/zero remaining Prep Steps/i);
  });

  it('scrolls focusedAssetId into view respecting reduced motion (F6), uses PackageCheck on Already Made (F13), renders DOCX/PPTX/XLSX/PDF/IMG badges with file-kind icons (F15), and autofocuses/restores focus on inline + This week form (F17)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepPolishF6F13F15F17Vault',
      seed: {
        fileAssets: [
          { key: 'pdfSheet', filename: 'phonics.pdf', title: 'Phonics Worksheet' },
          { key: 'docxDoc', filename: 'handout.docx', title: 'Parent Handout' },
          { key: 'pptxDeck', filename: 'circle-time.pptx', title: 'Circle Slides' },
          { key: 'xlsxSheet', filename: 'attendance.xlsx', title: 'Class Roster' },
          { key: 'pngImg', filename: 'weather-poster.png', title: 'Weather Poster' },
        ],
      },
    });

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.pngImg.id, alreadyMade: true },
    });
    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
      },
    });

    const initialSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = initialSnap.timetable!.week;
    const rowId = week.rows[0].id;

    for (const asset of [
      ctx.assets.pdfSheet,
      ctx.assets.docxDoc,
      ctx.assets.pptxDeck,
      ctx.assets.xlsxSheet,
      ctx.assets.pngImg,
    ]) {
      await ctx.vault.mutate({
        op: 'addTimetableSlotItem',
        input: {
          weekStartDate: week.weekStartDate,
          weekRowId: rowId,
          weekday: 1,
          itemKind: 'asset',
          itemId: asset.id,
        },
      });
    }

    const originalScrollIntoView = HTMLElement.prototype.scrollIntoView;
    const originalMatchMedia = window.matchMedia;
    const scrollCalls: Array<{ assetId: string | null; arg: unknown }> = [];
    let reducedMotion = false;

    HTMLElement.prototype.scrollIntoView = function (arg?: boolean | ScrollIntoViewOptions) {
      scrollCalls.push({ assetId: this.getAttribute('data-asset-id'), arg });
    };
    Object.defineProperty(window, 'matchMedia', {
      configurable: true,
      writable: true,
      value: vi.fn((query: string) => ({
        matches: query.includes('prefers-reduced-motion') ? reducedMotion : false,
        media: query,
        onchange: null,
        addListener: () => {},
        removeListener: () => {},
        addEventListener: () => {},
        removeEventListener: () => {},
        dispatchEvent: () => false,
      })),
    });

    try {
      render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
      await user.click(await screen.findByRole('button', { name: /^timetable$/i }));

      // F6: Clicking a chip prep indicator scrolls the matching row into view smoothly
      const slidesChip = await waitFor(() => {
        const el = screen
          .getAllByTestId('timetable-item-chip')
          .find((c) => c.textContent?.includes('Circle Slides'));
        expect(el).toBeDefined();
        return el!;
      });
      await user.click(within(slidesChip).getByTestId('chip-prep-indicator'));

      const drawer = await screen.findByTestId('timetable-prep-drawer');
      await waitFor(() => {
        expect(
          scrollCalls.some(
            (call) =>
              call.assetId === ctx.assets.pptxDeck.id &&
              typeof call.arg === 'object' &&
              call.arg !== null &&
              (call.arg as ScrollIntoViewOptions).behavior === 'smooth' &&
              (call.arg as ScrollIntoViewOptions).block === 'nearest'
          )
        ).toBe(true);
      });

      // F6: Reduced motion switches scrollIntoView behavior to 'auto'
      reducedMotion = true;
      scrollCalls.length = 0;
      const docxChip = screen
        .getAllByTestId('timetable-item-chip')
        .find((c) => c.textContent?.includes('Parent Handout'))!;
      await user.click(within(docxChip).getByTestId('chip-prep-indicator'));

      await waitFor(() => {
        expect(
          scrollCalls.some(
            (call) =>
              call.assetId === ctx.assets.docxDoc.id &&
              typeof call.arg === 'object' &&
              call.arg !== null &&
              (call.arg as ScrollIntoViewOptions).behavior === 'auto' &&
              (call.arg as ScrollIntoViewOptions).block === 'nearest'
          )
        ).toBe(true);
      });

      // Switch to All so Ready/Already Made Weather Poster (PNG -> IMG) is also visible
      await user.click(within(drawer).getByTestId('prep-filter-all'));

      const getRow = (assetId: string) =>
        within(drawer)
          .getAllByTestId('prep-asset-row')
          .find((r) => r.getAttribute('data-asset-id') === assetId)!;

      // F15: Drawer renders specific format badges (PDF, DOCX, PPTX, XLSX, IMG) + file-kind icons (never raw OFFICE/IMAGE)
      const expectedFormats: Array<{ id: string; badge: string; fileKind: string }> = [
        { id: ctx.assets.pdfSheet.id, badge: 'PDF', fileKind: 'pdf' },
        { id: ctx.assets.docxDoc.id, badge: 'DOCX', fileKind: 'word' },
        { id: ctx.assets.pptxDeck.id, badge: 'PPTX', fileKind: 'powerpoint' },
        { id: ctx.assets.xlsxSheet.id, badge: 'XLSX', fileKind: 'excel' },
        { id: ctx.assets.pngImg.id, badge: 'IMG', fileKind: 'image' },
      ];
      for (const expected of expectedFormats) {
        const row = getRow(expected.id);
        const badge = within(row).getByTestId('prep-row-kind-badge');
        expect(badge).toHaveTextContent(expected.badge);
        expect(badge.textContent?.trim()).not.toBe('office');
        expect(badge.textContent?.trim()).not.toBe('image');

        const iconWrap = within(row).getByTestId('prep-row-kind-icon');
        expect(iconWrap).toHaveAttribute('data-file-kind', expected.fileKind);
        expect(iconWrap.querySelector('svg')).not.toBeNull();
      }

      // F13: Already Made buttons in TimetablePrepDrawer use PackageCheck icon (never Sparkles)
      const alreadyMadeBtns = within(drawer).getAllByTestId('prep-row-already-made-btn');
      expect(alreadyMadeBtns.length).toBeGreaterThan(0);
      for (const btn of alreadyMadeBtns) {
        expect(btn.querySelector('svg.lucide-package-check')).not.toBeNull();
        expect(btn.querySelector('svg.lucide-sparkles')).toBeNull();
      }

      // F17: Inline + This week form autofocuses input on mount and restores focus to row's + This week button on Cancel, Escape, and Submit
      const pdfRow = getRow(ctx.assets.pdfSheet.id);
      await user.click(within(pdfRow).getByTestId('prep-add-week-step-btn'));
      const input1 = within(pdfRow).getByTestId('prep-week-step-input');
      expect(document.activeElement).toBe(input1);

      // Cancel restores focus to that row's + This week button
      await user.click(within(pdfRow).getByRole('button', { name: /cancel adding prep step/i }));
      await waitFor(() => {
        expect(within(pdfRow).queryByTestId('prep-week-step-form')).not.toBeInTheDocument();
        expect(document.activeElement).toBe(within(pdfRow).getByTestId('prep-add-week-step-btn'));
      });

      // Escape restores focus to that row's + This week button and keeps drawer open
      await user.click(within(pdfRow).getByTestId('prep-add-week-step-btn'));
      expect(document.activeElement).toBe(within(pdfRow).getByTestId('prep-week-step-input'));
      await user.keyboard('{Escape}');
      await waitFor(() => {
        expect(within(pdfRow).queryByTestId('prep-week-step-form')).not.toBeInTheDocument();
        expect(document.activeElement).toBe(within(pdfRow).getByTestId('prep-add-week-step-btn'));
      });
      expect(screen.getByTestId('timetable-prep-drawer')).toBeInTheDocument();

      // Submit restores focus to that row's + This week button
      await user.click(within(pdfRow).getByTestId('prep-add-week-step-btn'));
      const input3 = within(pdfRow).getByTestId('prep-week-step-input');
      expect(document.activeElement).toBe(input3);
      await user.type(input3, 'Staple corner');
      await user.click(within(pdfRow).getByTestId('prep-week-step-submit-btn'));
      await waitFor(() => {
        expect(within(pdfRow).queryByTestId('prep-week-step-form')).not.toBeInTheDocument();
        expect(pdfRow).toHaveTextContent('Staple corner');
        expect(document.activeElement).toBe(within(pdfRow).getByTestId('prep-add-week-step-btn'));
      });

      // F13: AssetPrepSettingsSection Already Made status pill also uses PackageCheck (never Sparkles)
      await user.click(within(getRow(ctx.assets.pngImg.id)).getByTestId('prep-inspect-asset-btn'));
      const inspectorDrawer = await screen.findByTestId('asset-inspector-drawer');
      const prepSection = await within(inspectorDrawer).findByTestId('asset-prep-settings-section');
      const statusPill = within(prepSection).getByTestId('prep-status-pill');
      expect(statusPill).toHaveTextContent('Already Made');
      expect(statusPill.querySelector('svg.lucide-package-check')).not.toBeNull();
      expect(statusPill.querySelector('svg.lucide-sparkles')).toBeNull();
    } finally {
      HTMLElement.prototype.scrollIntoView = originalScrollIntoView;
      Object.defineProperty(window, 'matchMedia', {
        configurable: true,
        writable: true,
        value: originalMatchMedia,
      });
    }
  });

  it('shows dimmed pill and Loader2 spinner while prep mutations save and applies returned checklist immediately before syncSnapshot finishes (F22)', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrepPendingSpinnerF22Vault',
      seed: {
        fileAssets: [
          { key: 'sheet', filename: 'phonics-sheet.pdf', title: 'Phonics Sheet' },
          { key: 'cards', filename: 'weather-cards.pdf', title: 'Weather Flashcards' },
        ],
      },
    });

    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: { assetId: ctx.assets.cards.id, prepSteps: ['print', 'laminate'] },
    });
    await ctx.vault.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [{ startTime: '09:00', endTime: '10:00', defaultLabel: 'Morning', slots: [] }],
      },
    });

    const initialSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const week = initialSnap.timetable!.week;
    const rowId = week.rows[0].id;

    for (const assetId of [ctx.assets.sheet.id, ctx.assets.cards.id]) {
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

    // Wrap real Rust Vault calls with controllable gates to inspect pending & immediate-return states
    const baseMutate = ctx.vault.mutate.bind(ctx.vault);
    const baseQuery = ctx.vault.query.bind(ctx.vault);
    let holdNextToggle = false;
    let releaseToggle: (() => void) | null = null;
    let holdNextSnapshot = false;
    let releaseSnapshot: (() => void) | null = null;
    let holdNextAlreadyMade = false;
    let releaseAlreadyMade: (() => void) | null = null;

    ctx.vault.mutate = (async (mutation) => {
      if (mutation.op === 'toggleWeekAssetPrepStep' && holdNextToggle) {
        holdNextToggle = false;
        await new Promise<void>((resolve) => {
          releaseToggle = resolve;
        });
      }
      if (mutation.op === 'updateAssetPrepConfig' && holdNextAlreadyMade) {
        holdNextAlreadyMade = false;
        await new Promise<void>((resolve) => {
          releaseAlreadyMade = resolve;
        });
      }
      return baseMutate(mutation);
    }) as typeof ctx.vault.mutate;

    ctx.vault.query = (async (query) => {
      if (query.op === 'getVaultSnapshot' && holdNextSnapshot) {
        holdNextSnapshot = false;
        await new Promise<void>((resolve) => {
          releaseSnapshot = resolve;
        });
      }
      return baseQuery(query);
    }) as typeof ctx.vault.query;

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await user.click(await screen.findByRole('button', { name: /^timetable$/i }));
    await user.click(await screen.findByTestId('timetable-prep-drawer-toggle'));

    const drawer = await screen.findByTestId('timetable-prep-drawer');
    const getRow = (assetId: string) =>
      within(drawer)
        .getAllByTestId('prep-asset-row')
        .find((r) => r.getAttribute('data-asset-id') === assetId)!;

    // 1. Hold both toggleWeekAssetPrepStep and the follow-up getVaultSnapshot
    holdNextToggle = true;
    holdNextSnapshot = true;

    const sheetRow = getRow(ctx.assets.sheet.id);
    const printPill = within(sheetRow).getByTestId('prep-step-pill');
    const printCheckbox = within(printPill).getByTestId('prep-step-checkbox');
    expect(within(drawer).getByTestId('prep-drawer-progress-label')).toHaveTextContent('0/2 ready');

    // Click checkbox -> enters busy state immediately while mutation is in flight
    void user.click(printCheckbox);
    await waitFor(() => {
      expect(printPill).toHaveAttribute('data-busy', 'true');
      expect(printPill).toHaveAttribute('aria-busy', 'true');
      expect(printPill.className).toContain('opacity-60');
      expect(printCheckbox).toBeDisabled();
      expect(printCheckbox.className).toContain('sr-only');
      const spinner = within(printPill).getByTestId('prep-step-busy-spinner');
      const svg = spinner.querySelector('svg');
      expect(svg).not.toBeNull();
      expect(svg?.getAttribute('class')).toContain('animate-spin');
      expect(svg?.getAttribute('class')).toContain('motion-reduce:animate-none');
    });

    // 2. Resolve the toggle mutation while getVaultSnapshot is STILL held -> checklist updates immediately!
    releaseToggle!();
    await waitFor(() => {
      expect(printCheckbox).toBeChecked();
      expect(within(drawer).getByTestId('prep-drawer-progress-label')).toHaveTextContent('1/2 ready');
    });

    // 3. Release getVaultSnapshot -> busy spinner clears cleanly
    await waitFor(() => {
      expect(releaseSnapshot).not.toBeNull();
    });
    releaseSnapshot!();
    await waitFor(() => {
      expect(printPill).toHaveAttribute('data-busy', 'false');
      expect(printPill.className).not.toContain('opacity-60');
      expect(within(printPill).queryByTestId('prep-step-busy-spinner')).not.toBeInTheDocument();
      expect(printCheckbox).toBeEnabled();
    });

    // 4. Hold Already Made mutation -> button shows Loader2 spinner & aria-busy="true", then clears
    holdNextAlreadyMade = true;
    const cardsRow = getRow(ctx.assets.cards.id);
    const alreadyMadeBtn = within(cardsRow).getByTestId('prep-row-already-made-btn');
    void user.click(alreadyMadeBtn);

    await waitFor(() => {
      expect(alreadyMadeBtn).toHaveAttribute('aria-busy', 'true');
      expect(alreadyMadeBtn).toBeDisabled();
      const spinner = within(alreadyMadeBtn).getByTestId('prep-already-made-busy-spinner');
      expect(spinner.getAttribute('class')).toContain('animate-spin');
      expect(spinner.getAttribute('class')).toContain('motion-reduce:animate-none');
    });

    releaseAlreadyMade!();
    await waitFor(() => {
      expect(alreadyMadeBtn).not.toHaveAttribute('aria-busy');
      expect(
        within(alreadyMadeBtn).queryByTestId('prep-already-made-busy-spinner')
      ).not.toBeInTheDocument();
      expect(within(drawer).getByTestId('prep-drawer-progress-label')).toHaveTextContent('2/2 ready');
    });

    // A late completion still persists, but returning to the same date is a new visit.
    await user.click(within(drawer).getByTestId('prep-filter-all'));
    releaseAlreadyMade = null;
    holdNextAlreadyMade = true;
    await user.click(within(getRow(ctx.assets.cards.id)).getByTestId('prep-row-already-made-btn'));
    await waitFor(() => expect(releaseAlreadyMade).not.toBeNull());
    try {
      await user.click(screen.getByRole('button', { name: /^next week$/i }));
      await waitFor(() => {
        expect(within(drawer).queryByTestId('prep-drawer-progress-label')).not.toBeInTheDocument();
      });
      await user.click(screen.getByRole('button', { name: /^previous week$/i }));
      await waitFor(() => {
        expect(within(drawer).getByTestId('prep-drawer-progress-label')).toHaveTextContent('2/2 ready');
      });
    } finally {
      (releaseAlreadyMade as (() => void) | null)?.();
    }
    await waitFor(() => {
      expect(within(drawer).getByTestId('prep-drawer-progress-label')).toHaveTextContent('1/2 ready');
    });
    expect(screen.queryByTestId('timetable-undo-toast')).not.toBeInTheDocument();
    expect(screen.getByTestId('timetable-live-announcer')).not.toHaveTextContent(/cleared already made/i);
  });
});
