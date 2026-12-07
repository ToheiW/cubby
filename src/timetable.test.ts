import path from 'node:path';
import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderApp } from './test/testVaultHarness';
import App from './App.svelte';

afterEach(() => {
  vi.useRealTimers();
});

describe('Timetable — shell, Schedule Template editor, week navigation & Vault isolation', () => {
  it('shows Timetable alongside Inbox, hides library tabs and manual Bundle drawer, opens current week, supports first-run starter schedule and week navigation', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    // Wednesday, March 11, 2026 -> Monday week start is March 9, 2026 (Mar 9 – 15, 2026)
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    await renderApp(App, {
      vaultName: 'TimetableShellVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Morning Circle Song' }],
      },
    });

    // Open manual Bundle drawer on library view first to prove Timetable hides it cleanly
    await user.click(await screen.findByRole('button', { name: /toggle bundle drawer/i }));
    expect(screen.getByRole('heading', { name: /^weekly bundle$/i })).toBeInTheDocument();

    // Timetable appears alongside Inbox above All and Unassigned in primary sidebar nav
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    const navButtons = within(nav).getAllByRole('button');
    const inboxIdx = navButtons.findIndex((b) => /inbox/i.test(b.textContent ?? ''));
    const timetableIdx = navButtons.findIndex((b) => /timetable/i.test(b.textContent ?? ''));
    const allIdx = navButtons.findIndex((b) => /^all$/i.test((b.textContent ?? '').trim()));
    const unassignedIdx = navButtons.findIndex((b) => /no theme/i.test(b.textContent ?? ''));

    expect(inboxIdx).toBeGreaterThanOrEqual(0);
    expect(timetableIdx).toBeGreaterThanOrEqual(0);
    expect(timetableIdx).toBeLessThan(allIdx);
    expect(allIdx).toBeLessThan(unassignedIdx);

    // Click Timetable
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));

    // Library Lessons|Assets tab switcher and manual Bundle drawer/toggle are hidden
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: /^timetable$/i })).toBeInTheDocument();
    });
    expect(screen.queryByRole('tablist', { name: /vault view/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /toggle bundle drawer/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: /^weekly bundle$/i })).not.toBeInTheDocument();

    // Opens directly to the current Monday–Friday visible week (Mar 9 – 13, 2026)
    expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');

    // Calm first-run setup state appears when Schedule Template has no rows yet
    const setup = await screen.findByTestId('timetable-empty-setup');
    expect(within(setup).getByText(/set up your weekly timetable/i)).toBeInTheDocument();
    expect(within(setup).getByTestId('starter-schedule-preview')).toHaveTextContent(
      /Mon–Fri · 6 rows: Circle Time, Morning Lesson, IB \/ P\.E\. \/ Music \/ Art, Lunch, Nap, Story & Play/i
    );
    expect(
      within(setup).getByRole('button', { name: /use kindergarten starter schedule/i })
    ).toBeInTheDocument();
    expect(within(setup).getByRole('button', { name: /edit schedule template/i })).toBeInTheDocument();

    // One-click starter preset populates an editable kindergarten schedule immediately
    await user.click(
      within(setup).getByRole('button', { name: /use kindergarten starter schedule/i })
    );

    const grid = await screen.findByTestId('timetable-grid');
    const dayHeaders = within(grid).getAllByTestId('timetable-day-header');
    expect(dayHeaders.map((el) => el.getAttribute('data-date'))).toEqual([
      '2026-03-09',
      '2026-03-10',
      '2026-03-11',
      '2026-03-12',
      '2026-03-13',
    ]);
    // Wednesday Mar 11 is highlighted as Today
    expect(within(dayHeaders[2]).getByText(/^today$/i)).toBeInTheDocument();

    // Effective per-weekday Slot labels and quiet "no plan needed" styling render properly
    expect(within(grid).getByText('08:30–09:00')).toBeInTheDocument();
    expect(within(grid).getAllByText('Circle Time').length).toBeGreaterThan(0);
    expect(within(grid).getByText('Music')).toBeInTheDocument();
    expect(within(grid).getByText('Art')).toBeInTheDocument();

    const rows = within(grid).getAllByTestId('timetable-row');
    // Row 3 (10:30–11:15) has Tuesday & Friday P.E. flagged as no plan needed
    const activitySlots = within(rows[2]).getAllByTestId('timetable-slot');
    expect(activitySlots[0]).toHaveTextContent('IB');
    expect(activitySlots[0]).toHaveAttribute('data-no-plan-needed', 'false');
    expect(activitySlots[1]).toHaveTextContent('P.E.');
    expect(activitySlots[1]).toHaveAttribute('data-no-plan-needed', 'true');
    expect(activitySlots[2]).toHaveTextContent('Music');
    expect(activitySlots[2]).toHaveAttribute('data-no-plan-needed', 'false');

    // Week navigation: Previous Week (<), Next Week (>), and Today
    await user.click(screen.getByRole('button', { name: /^previous week$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 2 – 6, 2026');
    });

    await user.click(screen.getByRole('button', { name: /next week/i }));
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });

    await user.click(screen.getByRole('button', { name: /^today$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
    });

    // Returning to All restores library tabs and manual Bundle drawer
    await user.click(within(nav).getByRole('button', { name: /^all$/i }));
    await waitFor(() => {
      expect(screen.getByRole('tablist', { name: /vault view/i })).toBeInTheDocument();
    });
    expect(screen.getByRole('button', { name: /toggle bundle drawer/i })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: /^weekly bundle$/i })).toBeInTheDocument();
  });

  it('edits Schedule Template, lazily materializes week on note edit, isolates materialized weeks, and updates untouched future weeks', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    await renderApp(App, { vaultName: 'TemplateEvolutionVault' });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-empty-setup');

    // Open Edit Schedule modal and configure two rows from scratch
    await user.click(screen.getAllByRole('button', { name: /edit schedule/i })[0]);
    const dialog = await screen.findByRole('dialog', { name: /edit schedule template/i });

    await user.click(within(dialog).getByRole('button', { name: /add time row/i }));
    await user.click(within(dialog).getByRole('button', { name: /add time row/i }));

    // Row 1: 08:30–09:00 Circle Time
    const row1Start = within(dialog).getByLabelText(/row 1 start time/i);
    await user.clear(row1Start);
    await user.type(row1Start, '08:30');
    const row1End = within(dialog).getByLabelText(/row 1 end time/i);
    await user.clear(row1End);
    await user.type(row1End, '09:00');
    await user.type(within(dialog).getByLabelText(/row 1 default label/i), 'Circle Time');

    // Row 2: 10:30 (no end time), default IB, Tue = P.E. (no plan needed), Wed = Music
    const row2Start = within(dialog).getByLabelText(/row 2 start time/i);
    await user.clear(row2Start);
    await user.type(row2Start, '10:30');
    await user.clear(within(dialog).getByLabelText(/row 2 end time/i));
    await user.type(within(dialog).getByLabelText(/row 2 default label/i), 'IB');
    const varyToggles = within(dialog).getAllByTestId('vary-by-weekday-toggle');
    await user.click(varyToggles[1]);
    await user.type(within(dialog).getByLabelText(/row 2 tuesday label/i), 'P.E.');
    await user.click(within(dialog).getByLabelText(/row 2 tuesday no plan needed/i));
    await user.type(within(dialog).getByLabelText(/row 2 wednesday label/i), 'Music');

    await user.click(within(dialog).getByRole('button', { name: /save schedule/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });

    const grid = await screen.findByTestId('timetable-grid');
    let rows = within(grid).getAllByTestId('timetable-row');
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent('08:30–09:00');
    expect(rows[1]).toHaveTextContent('10:30');
    const row2Slots = within(rows[1]).getAllByTestId('timetable-slot');
    expect(row2Slots[0]).toHaveTextContent('IB');
    expect(row2Slots[1]).toHaveTextContent('P.E.');
    expect(row2Slots[1]).toHaveAttribute('data-no-plan-needed', 'true');
    expect(row2Slots[2]).toHaveTextContent('Music');

    // Set a week note on current week (Mar 9 – 15) -> lazily materializes its snapshot
    const noteInput = screen.getByLabelText(/week title or note/i);
    await user.type(noteInput, 'Spring Showcase Week{Enter}');
    await waitFor(() => {
      expect(screen.getByLabelText(/week title or note/i)).toHaveValue('Spring Showcase Week');
    });

    // Navigate to untouched next week (Mar 16 – 20)
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });
    expect(screen.getByLabelText(/week title or note/i)).toHaveValue('');

    // Edit Schedule Template: enable Saturday, move row 2 above row 1, change start time & Saturday label
    await user.click(screen.getByRole('button', { name: /edit schedule/i }));
    const editDialog = await screen.findByRole('dialog', { name: /edit schedule template/i });

    await user.click(within(editDialog).getByRole('button', { name: /toggle saturday/i }));
    await user.click(within(editDialog).getByRole('button', { name: /move row 2 up/i }));

    const movedRow1Start = within(editDialog).getByLabelText(/row 1 start time/i);
    await user.clear(movedRow1Start);
    await user.type(movedRow1Start, '09:45');
    await user.type(within(editDialog).getByLabelText(/row 1 saturday label/i), 'Saturday Club');

    await user.click(within(editDialog).getByRole('button', { name: /save schedule/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });

    // Untouched next week (Mar 16 – 21) adopts the edited Schedule Template immediately (6 days, 09:45 first)
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 21, 2026');
      const updatedGrid = screen.getByTestId('timetable-grid');
      expect(within(updatedGrid).getAllByTestId('timetable-day-header')).toHaveLength(6);
      const updatedRows = within(updatedGrid).getAllByTestId('timetable-row');
      expect(updatedRows[0]).toHaveTextContent('09:45');
      expect(updatedRows[0]).toHaveTextContent('Saturday Club');
      expect(updatedRows[1]).toHaveTextContent('08:30–09:00');
    });

    // Materialized previous week (Mar 9 – 13) retains its original snapshot (5 days, 08:30 first, note intact)
    await user.click(screen.getByRole('button', { name: /^previous week$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
    });

    const pastGrid = screen.getByTestId('timetable-grid');
    expect(within(pastGrid).getAllByTestId('timetable-day-header')).toHaveLength(5);
    rows = within(pastGrid).getAllByTestId('timetable-row');
    expect(rows[0]).toHaveTextContent('08:30–09:00');
    expect(rows[1]).toHaveTextContent('10:30');
    expect(within(rows[1]).getAllByTestId('timetable-slot')[1]).toHaveTextContent('P.E.');
    expect(screen.getByLabelText(/week title or note/i)).toHaveValue('Spring Showcase Week');
  });

  it('resets transient Timetable navigation state cleanly when switching Vaults and loads the target Vault schedule', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'VaultA' });
    const vaultAPath = ctx.vaultInfo!.path;
    const vaultBPath = path.join(ctx.paths.vaultsDir, 'VaultB');

    // Seed Vault A's Schedule Template via real Rust bridge and navigate to Next Week with a note
    await ctx.bridge.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [
          {
            startTime: '08:30',
            endTime: '09:00',
            defaultLabel: 'Vault A Morning',
            slots: [],
          },
        ],
      },
    });

    const navA = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(navA).getByRole('button', { name: /^timetable$/i }));
    await waitFor(() => {
      expect(screen.getAllByText('Vault A Morning').length).toBeGreaterThan(0);
    });

    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });
    await user.type(screen.getByLabelText(/week title or note/i), 'Vault A Field Trip{Enter}');
    await waitFor(() => {
      expect(screen.getByLabelText(/week title or note/i)).toHaveValue('Vault A Field Trip');
    });

    // Switch to a brand new Vault B
    ctx.shell.queueFolderResponse(vaultBPath);
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(screen.getByRole('menuitem', { name: /create new vault/i }));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: /switch vault/i })).toHaveTextContent('VaultB');
    });

    // Open Timetable in Vault B -> starts fresh on current week (Mar 9 – 15) with empty setup (zero state leak from Vault A)
    const navB = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(navB).getByRole('button', { name: /^timetable$/i }));

    await waitFor(() => {
      expect(screen.getByTestId('timetable-empty-setup')).toBeInTheDocument();
    });
    expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
    expect(screen.queryByText('Vault A Morning')).not.toBeInTheDocument();
    expect(screen.getByLabelText(/week title or note/i)).toHaveValue('');

    // Switch back to Vault A -> resets back to current week, loads Vault A template, and preserves Next Week's note
    ctx.shell.queueFolderResponse(vaultAPath);
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(screen.getByRole('menuitem', { name: /open existing vault/i }));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: /switch vault/i })).toHaveTextContent('VaultA');
    });

    const navA2 = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(navA2).getByRole('button', { name: /^timetable$/i }));

    await waitFor(() => {
      expect(screen.getByTestId('timetable-grid')).toBeInTheDocument();
    });
    expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
    expect(screen.getAllByText('Vault A Morning').length).toBeGreaterThan(0);

    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
      expect(screen.getByLabelText(/week title or note/i)).toHaveValue('Vault A Field Trip');
    });
  });

  it('preserves unsaved ScheduleTemplateModal edits across background snapshot refreshes', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ModalRefreshDraftVault' });

    await ctx.bridge.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [
          {
            startTime: '08:30',
            endTime: '09:00',
            defaultLabel: 'Circle Time',
            slots: [],
          },
        ],
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    await user.click(screen.getByRole('button', { name: /edit schedule/i }));
    const dialog = await screen.findByRole('dialog', { name: /edit schedule template/i });

    // Edit unsaved draft state in the open modal
    await user.click(within(dialog).getByRole('button', { name: /toggle saturday/i }));
    const labelInput = within(dialog).getByLabelText(/row 1 default label/i);
    await user.clear(labelInput);
    await user.type(labelInput, 'Morning Assembly Draft');

    // Trigger a real background refreshSnapshot() and wait until it completes (new sidebar Theme appears)
    await ctx.bridge.mutate({
      op: 'createTheme',
      input: { name: 'Background Refresh Marker', icon: 'sun', color: 'sky' },
    });
    ctx.shell.emitInboxChanged();
    await within(nav).findByText('Background Refresh Marker');

    // Unsaved edits in ScheduleTemplateModal must remain intact
    expect(within(dialog).getByLabelText(/row 1 default label/i)).toHaveValue(
      'Morning Assembly Draft'
    );
    expect(within(dialog).getByRole('button', { name: /toggle saturday/i })).toHaveAttribute(
      'aria-pressed',
      'true'
    );
  });

  it('displays backend save errors inside ScheduleTemplateModal and uses Glossary Slot terminology', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ModalSaveErrorVault' });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-empty-setup');

    await user.click(screen.getAllByRole('button', { name: /edit schedule/i })[0]);
    const dialog = await screen.findByRole('dialog', { name: /edit schedule template/i });

    // Glossary compliance: uses "Slots", not "periods"
    expect(within(dialog).getByText(/flag routine slots like p\.e\. or lunch/i)).toBeInTheDocument();
    expect(dialog.textContent).not.toMatch(/\bperiods\b/i);

    await user.click(within(dialog).getByRole('button', { name: /add time row/i }));

    // Backend save failure stays visible inside the modal's alert banner
    ctx.vault.setFault('saveScheduleTemplate', 'Disk full saving schedule');
    await user.click(within(dialog).getByRole('button', { name: /save schedule/i }));

    await waitFor(() => {
      expect(within(dialog).getByRole('alert')).toHaveTextContent(/disk full saving schedule/i);
    });
    expect(screen.getByRole('dialog', { name: /edit schedule template/i })).toBeInTheDocument();

    // Clearing fault and retrying succeeds and closes modal
    ctx.vault.clearFaults();
    await user.click(within(dialog).getByRole('button', { name: /save schedule/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /edit schedule template/i })).not.toBeInTheDocument();
    });
    expect(await screen.findByTestId('timetable-grid')).toBeInTheDocument();
  });

  it('collapses uniform rows behind Vary by weekday, auto-expands varying rows, auto-advances new row times, and rejects endTime <= startTime (F19)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    await renderApp(App, { vaultName: 'TemplateDistillVault' });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    const setup = await screen.findByTestId('timetable-empty-setup');

    // Load Kindergarten Starter Schedule and open Edit Schedule Template
    await user.click(
      within(setup).getByRole('button', { name: /use kindergarten starter schedule/i })
    );
    await screen.findByTestId('timetable-grid');

    await user.click(screen.getByRole('button', { name: /edit schedule template/i }));
    const dialog = await screen.findByRole('dialog', { name: /edit schedule template/i });

    const rowEditors = within(dialog).getAllByTestId('template-row-editor');
    expect(rowEditors).toHaveLength(6);

    // Uniform rows (Circle Time, Morning Lesson, Lunch, Nap, Story & Play) start collapsed;
    // Varying row (index 2: IB / P.E. / Music / Art) auto-expands
    const toggles = within(dialog).getAllByTestId('vary-by-weekday-toggle');
    expect(toggles[0]).toHaveAttribute('aria-expanded', 'false');
    expect(toggles[1]).toHaveAttribute('aria-expanded', 'false');
    expect(toggles[2]).toHaveAttribute('aria-expanded', 'true');
    expect(toggles[3]).toHaveAttribute('aria-expanded', 'false');
    expect(toggles[4]).toHaveAttribute('aria-expanded', 'false');
    expect(toggles[5]).toHaveAttribute('aria-expanded', 'false');

    // Collapsed uniform Lunch row (index 3) shows checked row-level "No plan needed" checkbox;
    // toggling row-level checkbox on Circle Time (index 0) applies to all active weekdays
    expect(within(rowEditors[3]).getByLabelText(/row 4 no plan needed/i)).toBeChecked();
    const row1NoPlan = within(rowEditors[0]).getByLabelText(/row 1 no plan needed/i);
    expect(row1NoPlan).not.toBeChecked();
    await user.click(row1NoPlan);
    expect(row1NoPlan).toBeChecked();

    // Expanding Row 1 confirms all 5 active weekdays now have noPlanNeeded checked
    await user.click(toggles[0]);
    expect(toggles[0]).toHaveAttribute('aria-expanded', 'true');
    expect(within(rowEditors[0]).getByLabelText(/row 1 monday no plan needed/i)).toBeChecked();
    expect(within(rowEditors[0]).getByLabelText(/row 1 friday no plan needed/i)).toBeChecked();

    // Add Time Row auto-advances from last row's endTime (15:15 -> 15:15–16:00)
    await user.click(within(dialog).getByRole('button', { name: /add time row/i }));
    expect(within(dialog).getByLabelText(/row 7 start time/i)).toHaveValue('15:15');
    expect(within(dialog).getByLabelText(/row 7 end time/i)).toHaveValue('16:00');

    // Clearing Row 7 endTime and adding Row 8 advances from Row 7 startTime + 45m (15:15 + 45m -> 16:00–16:45)
    await user.clear(within(dialog).getByLabelText(/row 7 end time/i));
    await user.click(within(dialog).getByRole('button', { name: /add time row/i }));
    expect(within(dialog).getByLabelText(/row 8 start time/i)).toHaveValue('16:00');
    expect(within(dialog).getByLabelText(/row 8 end time/i)).toHaveValue('16:45');

    // Setting endTime <= startTime on Row 8 is rejected with a clear inline alert
    const row8End = within(dialog).getByLabelText(/row 8 end time/i);
    await user.clear(row8End);
    await user.type(row8End, '16:00');
    await user.click(within(dialog).getByRole('button', { name: /save schedule template/i }));
    expect(within(dialog).getByRole('alert')).toHaveTextContent(/end time must be after start time/i);

    await user.clear(row8End);
    await user.type(row8End, '15:30');
    await user.click(within(dialog).getByRole('button', { name: /save schedule template/i }));
    expect(within(dialog).getByRole('alert')).toHaveTextContent(/end time must be after start time/i);

    // Fixing Row 8 endTime allows saving cleanly and persists Row 1's uniform noPlanNeeded across weekdays
    await user.clear(row8End);
    await user.type(row8End, '16:45');
    await user.click(within(dialog).getByRole('button', { name: /save schedule template/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /edit schedule template/i })).not.toBeInTheDocument();
    });

    const grid = await screen.findByTestId('timetable-grid');
    const row1Slots = within(within(grid).getAllByTestId('timetable-row')[0]).getAllByTestId(
      'timetable-slot'
    );
    expect(row1Slots).toHaveLength(5);
    for (const slot of row1Slots) {
      expect(slot).toHaveAttribute('data-no-plan-needed', 'true');
    }
  });

  it('supports week-jump popover (Next Week, +2 Weeks, date input), keyboard shortcuts ([, ], T, ⌘L), and weekend Next Week cue (F15)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    // Saturday, March 14, 2026 -> current week is Mar 9 – 13, 2026 (Mon–Fri)
    vi.setSystemTime(new Date('2026-03-14T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'WeekJumpShortcutsVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Morning Circle Song' }],
      },
    });
    await ctx.bridge.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [
          {
            startTime: '08:30',
            endTime: '09:00',
            defaultLabel: 'Circle Time',
            slots: [],
          },
        ],
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');

    // Weekend cue appears on Saturday for current Mon–Fri week and jumps to next week
    const weekendCue = screen.getByTestId('weekend-next-week-cue');
    expect(weekendCue).toHaveTextContent(/weekend · next week/i);
    await user.click(weekendCue);
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });
    expect(screen.queryByTestId('weekend-next-week-cue')).not.toBeInTheDocument();

    // Open week-jump popover via clickable week-range button -> jump via +2 Weeks
    await user.click(screen.getByTestId('timetable-week-range'));
    let jumpPopover = await screen.findByTestId('week-jump-popover');
    await user.click(within(jumpPopover).getByRole('button', { name: /\+2 weeks/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('week-jump-popover')).not.toBeInTheDocument();
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 23 – 27, 2026');
    });

    // Re-open week-jump popover -> jump via Next Week
    await user.click(screen.getByTestId('timetable-week-range'));
    jumpPopover = await screen.findByTestId('week-jump-popover');
    await user.click(within(jumpPopover).getByRole('button', { name: /^next week$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });

    // Re-open week-jump popover -> pick Thursday 2026-04-09 via date input (normalizes to Mon Apr 6)
    await user.click(screen.getByTestId('timetable-week-range'));
    jumpPopover = await screen.findByTestId('week-jump-popover');
    const dateInput = within(jumpPopover).getByLabelText(/jump to date/i);
    fireEvent.change(dateInput, { target: { value: '2026-04-09' } });
    await waitFor(() => {
      expect(screen.queryByTestId('week-jump-popover')).not.toBeInTheDocument();
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Apr 6 – 10, 2026');
    });

    // Keyboard shortcuts: T returns to current week, [ goes previous, ] goes next
    fireEvent.keyDown(window, { key: 't' });
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
    });

    fireEvent.keyDown(window, { key: '[' });
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 2 – 6, 2026');
    });

    fireEvent.keyDown(window, { key: ']' });
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
    });

    // Plain single-key shortcuts are ignored while typing in the week note input
    const weekNoteInput = screen.getByLabelText(/week title or note/i);
    weekNoteInput.focus();
    fireEvent.keyDown(weekNoteInput, { key: ']' });
    expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
    weekNoteInput.blur();

    // ⌘L toggles the Vault drawer open and closed
    expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'l', metaKey: true });
    expect(await screen.findByTestId('timetable-library-drawer')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'l', metaKey: true });
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();
    });
  });
});
