import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import type { PrinterConfig } from '$lib/types';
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
    // Turn No prep needed back off
    await user.click(noPrepToggle);
    await waitFor(() => {
      expect(noPrepToggle).not.toBeChecked();
      expect(printBtn).toBeEnabled();
    });

    // Toggle Already Made on -> shows Already Made pill and persists to real Rust Vault
    const alreadyMadeToggle = within(prepSection).getByTestId('prep-already-made-toggle');
    await user.click(alreadyMadeToggle);
    await waitFor(() => {
      expect(alreadyMadeToggle).toBeChecked();
      expect(within(prepSection).getByTestId('prep-status-pill')).toHaveTextContent(/already made/i);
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

    // Verify item chip tooltips
    const cardsChip = screen
      .getAllByTestId('timetable-item-chip')
      .find((chip) => chip.textContent?.includes('Weather Flashcards'))!;
    const cardsIndicator = within(cardsChip).getByTestId('chip-prep-indicator');
    expect(cardsIndicator).toHaveAttribute('title', 'Needs: Print, Laminate, Cut');

    const matsChip = screen
      .getAllByTestId('timetable-item-chip')
      .find((chip) => chip.textContent?.includes('Reusable Mats'))!;
    const matsIndicator = within(matsChip).getByTestId('chip-prep-indicator');
    expect(matsIndicator).toHaveAttribute('data-prep-ready', 'true');
    expect(matsIndicator).toHaveAttribute('title', 'Already made');

    // Click Monday's pill -> opens Prep Checklist drawer filtered to Monday
    await user.click(monPill);
    const prepDrawer = await screen.findByTestId('timetable-prep-drawer');
    expect(within(prepDrawer).getByTestId('prep-scope-day-1')).toHaveAttribute(
      'aria-pressed',
      'true'
    );

    // Check off Print on Phonics Sheet -> disappears from "Still to do" filter
    const sheetRow = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.sheet.id)!;
    const sheetPrintCheckbox = within(sheetRow).getByTestId('prep-step-checkbox');
    await user.click(sheetPrintCheckbox);

    await waitFor(() => {
      const remainingIds = within(prepDrawer)
        .getAllByTestId('prep-asset-row')
        .map((r) => r.getAttribute('data-asset-id'));
      expect(remainingIds).not.toContain(ctx.assets.sheet.id);
    });

    // Add a one-off per-week Prep Step to Weather Flashcards
    const cardsRow = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.cards.id)!;
    await user.click(within(cardsRow).getByTestId('prep-add-week-step-btn'));
    await user.type(within(cardsRow).getByTestId('prep-week-step-input'), 'Put in zip bag');
    await user.click(within(cardsRow).getByTestId('prep-week-step-submit-btn'));

    await waitFor(() => {
      expect(cardsRow).toHaveTextContent('Put in zip bag');
    });

    // Toggle Already Made on Weather Flashcards -> Monday turns Ready!
    await user.click(within(cardsRow).getByTestId('prep-row-already-made-btn'));
    await waitFor(() => {
      expect(within(monHeader).getByTestId('day-prep-pill')).toHaveAttribute(
        'data-prep-ready',
        'true'
      );
    });

    // Switch to All days -> Backup Sheet in Unscheduled Tray still needs Print
    await user.click(within(prepDrawer).getByTestId('prep-scope-all'));
    const unscheduledSection = await within(prepDrawer).findByTestId('prep-unscheduled-section');
    expect(unscheduledSection).toHaveTextContent('Backup Sheet');

    // Click Print remaining (Week) -> opens PrintBatchModal with Backup Sheet checked
    await user.click(within(prepDrawer).getByTestId('prep-drawer-print-week-btn'));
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

    // 1. Multi-Asset Lesson chip tooltip lists both grouped Assets & remaining steps
    const lessonChip = await waitFor(() => {
      const el = screen
        .getAllByTestId('timetable-item-chip')
        .find((chip) => chip.textContent?.includes('Butterfly Craft Lesson'));
      expect(el).toBeDefined();
      return el!;
    });
    const lessonIndicator = within(lessonChip).getByTestId('chip-prep-indicator');
    expect(lessonIndicator.getAttribute('title')).toMatch(/Wing Template: Print, Cut/);
    expect(lessonIndicator.getAttribute('title')).toMatch(/Body Template: Print/);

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

    // 5. Skip default "Cut" step on Wing Template, then restore it via Restore Cut chip
    const wingRow = within(prepDrawer)
      .getAllByTestId('prep-asset-row')
      .find((r) => r.getAttribute('data-asset-id') === ctx.assets.wingTemplate.id)!;
    await user.click(
      within(wingRow).getByRole('button', { name: /skip cut prep step for wing template this week/i })
    );
    const restoreBtn = await within(wingRow).findByTestId('prep-restore-default-step-btn');
    expect(restoreBtn).toHaveTextContent(/restore cut/i);
    await user.click(restoreBtn);
    await waitFor(() => {
      expect(within(wingRow).queryByTestId('prep-restore-default-step-btn')).not.toBeInTheDocument();
      expect(
        within(wingRow).getByRole('checkbox', { name: /cut for wing template/i })
      ).toBeInTheDocument();
    });

    // 6. Clicking grouped Lesson-linked Asset title opens AssetInspectorDrawer (regression for F1/S2)
    await user.click(within(wingRow).getByRole('button', { name: /^wing template$/i }));
    const inspectorDrawer = await screen.findByTestId('asset-inspector-drawer');
    expect(inspectorDrawer).toHaveAttribute('aria-label', 'Wing Template');
  });
});
