import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderApp } from './test/testVaultHarness';
import App from './App.svelte';

afterEach(() => {
  vi.useRealTimers();
});

async function seedTwoRowTemplate(ctx: Awaited<ReturnType<typeof renderApp>>) {
  return ctx.bridge.mutate({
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
        {
          startTime: '10:30',
          endTime: '11:15',
          defaultLabel: 'IB',
          slots: [
            {
              weekday: 2,
              labelOverride: 'P.E.',
              noPlanNeeded: true,
            },
            {
              weekday: 3,
              labelOverride: 'Music',
              noPlanNeeded: false,
            },
          ],
        },
      ],
    },
  });
}

function dragAndDrop(source: Element, target: Element) {
  fireEvent.dragStart(source);
  fireEvent.dragOver(target);
  fireEvent.drop(target);
  fireEvent.dragEnd(source);
}

describe('Timetable — Flexible week overrides (Days Off, extra days, Slot & row tweaks)', () => {
  it('replaces the active popover even when keyboard activation skips outside mousedown', async () => {
    const ctx = await renderApp(App, { vaultName: 'TimetablePopoverVault' });
    await seedTwoRowTemplate(ctx);
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await fireEvent.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    const week = screen.getByTestId('timetable-week-range');
    const day = screen.getByRole('button', { name: /day off settings for thursday/i });
    await fireEvent.click(week);
    expect(week).toHaveAttribute('aria-expanded', 'true');
    await fireEvent.click(day);
    expect(week).toHaveAttribute('aria-expanded', 'false');
    expect(day).toHaveAttribute('aria-expanded', 'true');
    await fireEvent.click(day);
    expect(day).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByTestId('day-off-popover')).not.toBeInTheDocument();
  });

  it('toggles Day Off with reason, dims the column non-destructively, allows dragging items off Day Off, and isolates Schedule Template and other weeks', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableDayOffVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Rainy Circle' }],
        textAssets: [{ key: 'song', title: 'Hello Chant', notesMarkdown: 'Wave hello' }],
      },
    });
    const template = await seedTwoRowTemplate(ctx);

    // Pre-populate Tuesday Row 0 with a Lesson, an Asset, and a freeform note
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 2,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 2,
        itemKind: 'asset',
        itemId: ctx.assets.song.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'updateTimetableSlot',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 2,
        freeformNote: 'Fire drill at 08:45',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Open Tuesday's Day Off popover, toggle Day Off with reason "Public Holiday"
    const tueHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '2')!;
    expect(tueHeader).toHaveAttribute('data-day-off', 'false');

    await user.click(within(tueHeader).getByRole('button', { name: /day off.*tuesday/i }));
    const popover = await screen.findByTestId('day-off-popover');
    await user.click(within(popover).getByRole('checkbox', { name: /mark as day off/i }));
    await user.type(within(popover).getByLabelText(/day off reason/i), 'Public Holiday');
    await user.click(within(popover).getByRole('button', { name: /^save$/i }));

    // Tuesday header dims & shows reason banner; all Tuesday slots dim while keeping items & note intact
    await waitFor(() => {
      const updatedTueHeader = screen
        .getAllByTestId('timetable-day-header')
        .find((el) => el.getAttribute('data-weekday') === '2')!;
      expect(updatedTueHeader).toHaveAttribute('data-day-off', 'true');
      expect(within(updatedTueHeader).getByTestId('day-off-banner')).toHaveTextContent(
        /public holiday/i
      );
    });

    const rows = screen.getAllByTestId('timetable-row');
    const tueSlot0 = within(rows[0])
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '2')!;
    expect(tueSlot0).toHaveAttribute('data-day-off', 'true');
    expect(within(tueSlot0).getByText('Rainy Circle')).toBeInTheDocument();
    expect(within(tueSlot0).getByText('Hello Chant')).toBeInTheDocument();
    expect(within(tueSlot0).getByTestId('slot-freeform-note')).toHaveTextContent(
      'Fire drill at 08:45'
    );

    // Drag Rainy Circle off dimmed Tuesday into active Wednesday Row 0, and Hello Chant into Unscheduled Tray
    const wedSlot0 = within(rows[0])
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '3')!;
    const tray = screen.getByTestId('timetable-unscheduled-tray');

    const circleChip = within(tueSlot0)
      .getAllByTestId('timetable-item-chip')
      .find((el) => el.textContent?.includes('Rainy Circle'))!;
    dragAndDrop(circleChip, wedSlot0);

    await waitFor(() => {
      expect(within(wedSlot0).getByText('Rainy Circle')).toBeInTheDocument();
    });

    const songChip = within(tueSlot0)
      .getAllByTestId('timetable-item-chip')
      .find((el) => el.textContent?.includes('Hello Chant'))!;
    dragAndDrop(songChip, tray);

    await waitFor(() => {
      expect(within(tray).getByText('Hello Chant')).toBeInTheDocument();
      expect(within(tueSlot0).queryAllByTestId('timetable-item-chip')).toHaveLength(0);
    });

    // Next week is completely untouched (not Day Off)
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(/Mar 16/);
    });
    const nextTueHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '2')!;
    expect(nextTueHeader).toHaveAttribute('data-day-off', 'false');
    expect(within(nextTueHeader).queryByTestId('day-off-banner')).not.toBeInTheDocument();
  });

  it('activates a temporary Saturday extra day for one week only and moves its placed items safely to the Unscheduled Tray when turned off', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableExtraDayVault',
      seed: {
        lessons: [{ key: 'makeup', title: 'Saturday Make-Up Circle' }],
        textAssets: [{ key: 'chant', title: 'Weekend Chant' }],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    expect(screen.getAllByTestId('timetable-day-header')).toHaveLength(5);

    // Open Extra Day menu and activate Saturday
    await user.click(screen.getByRole('button', { name: /^extra day$/i }));
    const extraPopover = await screen.findByTestId('extra-day-popover');
    await user.click(within(extraPopover).getByRole('button', { name: /add saturday/i }));

    await waitFor(() => {
      const headers = screen.getAllByTestId('timetable-day-header');
      expect(headers).toHaveLength(6);
      const satHeader = headers.find((el) => el.getAttribute('data-weekday') === '6');
      expect(satHeader).toHaveAttribute('data-extra-day', 'true');
      expect(satHeader).toHaveTextContent(/saturday/i);
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 14, 2026');
    });

    // Place a Lesson in Saturday Row 0 and an Asset in Saturday Row 1 via inline + picker
    const rows = screen.getAllByTestId('timetable-row');
    const satSlot0 = within(rows[0])
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '6')!;
    await user.click(within(satSlot0).getByRole('button', { name: /^add item to /i }));
    let picker = await screen.findByTestId('slot-picker-popover');
    await user.click(
      await within(picker).findByRole('button', { name: /saturday make-up circle/i })
    );
    await waitFor(() => {
      expect(within(satSlot0).getByText('Saturday Make-Up Circle')).toBeInTheDocument();
    });

    const satSlot1 = within(rows[1])
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '6')!;
    await user.click(within(satSlot1).getByRole('button', { name: /^add item to /i }));
    picker = await screen.findByTestId('slot-picker-popover');
    await user.click(await within(picker).findByRole('button', { name: /weekend chant/i }));
    await waitFor(() => {
      expect(within(satSlot1).getByText('Weekend Chant')).toBeInTheDocument();
    });

    // Next week remains Mon–Fri (no Saturday)
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(/Mar 16/);
    });
    expect(screen.getAllByTestId('timetable-day-header')).toHaveLength(5);

    // Return to current week and remove Saturday extra day -> items move safely to Unscheduled Tray
    await user.click(screen.getByRole('button', { name: /^today$/i }));
    await waitFor(() => {
      expect(screen.getAllByTestId('timetable-day-header')).toHaveLength(6);
    });

    await user.click(screen.getByRole('button', { name: /^extra day$/i }));
    const extraPopoverAgain = await screen.findByTestId('extra-day-popover');
    await user.click(within(extraPopoverAgain).getByRole('button', { name: /remove saturday/i }));

    await waitFor(() => {
      expect(screen.getAllByTestId('timetable-day-header')).toHaveLength(5);
      const tray = screen.getByTestId('timetable-unscheduled-tray');
      expect(within(tray).getByText('Saturday Make-Up Circle')).toBeInTheDocument();
      expect(within(tray).getByText('Weekend Chant')).toBeInTheDocument();
    });
  });

  it('overrides a single Slot label, highlighted time, and soft no-plan-needed state for one week only, accepts items on quiet Slots, and resets cleanly while preserving notes', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableSlotOverrideVault',
      seed: {
        lessons: [{ key: 'craft', title: 'Rainy Craft' }],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    const getWedSlot1 = () =>
      within(screen.getAllByTestId('timetable-row')[1])
        .getAllByTestId('timetable-slot')
        .find((el) => el.getAttribute('data-weekday') === '3')!;

    expect(getWedSlot1()).toHaveTextContent('Music');
    expect(getWedSlot1()).toHaveAttribute('data-no-plan-needed', 'false');

    // Add a freeform note first to ensure Reset to default preserves it
    await user.click(within(getWedSlot1()).getByRole('button', { name: /^add note to /i }));
    const noteInput = within(getWedSlot1()).getByLabelText(/slot note/i);
    await user.type(noteInput, 'Assembly shift{Enter}');
    await waitFor(() => {
      expect(within(getWedSlot1()).getByTestId('slot-freeform-note')).toHaveTextContent(
        'Assembly shift'
      );
    });

    // Open Slot override popover and customize label, time, and no-plan-needed
    await user.click(within(getWedSlot1()).getByRole('button', { name: /^override .* slot$/i }));
    const overridePopover = await screen.findByTestId('slot-override-popover');
    await user.type(within(overridePopover).getByLabelText(/slot label/i), 'Indoor Craft');
    await user.type(within(overridePopover).getByLabelText(/displayed time/i), '11:00');
    await user.click(within(overridePopover).getByRole('checkbox', { name: /no plan needed/i }));
    await user.click(within(overridePopover).getByRole('button', { name: /^save$/i }));

    await waitFor(() => {
      const slot = getWedSlot1();
      expect(slot).toHaveTextContent('Indoor Craft');
      expect(within(slot).getByTestId('slot-time-override')).toHaveTextContent('11:00');
      expect(slot).toHaveAttribute('data-no-plan-needed', 'true');
    });

    // Soft constraint: placing a Lesson into the "no plan needed" Slot succeeds without blocking
    await user.click(within(getWedSlot1()).getByRole('button', { name: /^add item to /i }));
    const picker = await screen.findByTestId('slot-picker-popover');
    await user.click(await within(picker).findByRole('button', { name: /rainy craft/i }));
    await waitFor(() => {
      expect(within(getWedSlot1()).getByText('Rainy Craft')).toBeInTheDocument();
    });

    // Next week remains untouched
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(/Mar 16/);
    });
    const nextWedSlot1 = within(screen.getAllByTestId('timetable-row')[1])
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '3')!;
    expect(nextWedSlot1).toHaveTextContent('Music');
    expect(within(nextWedSlot1).queryByTestId('slot-time-override')).not.toBeInTheDocument();
    expect(nextWedSlot1).toHaveAttribute('data-no-plan-needed', 'false');

    // Return to current week and click "Reset to default" -> reverts overrides, keeps note & Lesson
    await user.click(screen.getByRole('button', { name: /^today$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(/Mar 9/);
    });
    const currentWedSlot1 = within(screen.getAllByTestId('timetable-row')[1])
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '3')!;
    await user.click(within(currentWedSlot1).getByRole('button', { name: /^override .* slot$/i }));
    const resetPopover = await screen.findByTestId('slot-override-popover');
    await user.click(within(resetPopover).getByRole('button', { name: /reset to default/i }));

    await waitFor(() => {
      expect(currentWedSlot1).toHaveTextContent('Music');
      expect(within(currentWedSlot1).queryByTestId('slot-time-override')).not.toBeInTheDocument();
      expect(currentWedSlot1).toHaveAttribute('data-no-plan-needed', 'false');
      expect(within(currentWedSlot1).getByTestId('slot-freeform-note')).toHaveTextContent(
        'Assembly shift'
      );
      expect(within(currentWedSlot1).getByText('Rainy Craft')).toBeInTheDocument();
    });
  });

  it('adds a week-only row, edits row time/label, reorders rows, and non-destructively hides and restores a row with preserved items and notes without affecting template or other weeks', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableWeekRowsVault',
      seed: {
        lessons: [{ key: 'opening', title: 'Opening Song' }],
      },
    });
    const template = await seedTwoRowTemplate(ctx);

    // Pre-populate Row 0 Monday with a Lesson and a freeform note
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.opening.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'updateTimetableSlot',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        freeformNote: 'Bring nametags',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    expect(screen.getAllByTestId('timetable-row')).toHaveLength(2);

    // 1. Add week-only row 15:00–16:00 · Parent Showcase
    await user.click(screen.getByRole('button', { name: /^add row$/i }));
    const addRowPopover = await screen.findByTestId('week-row-popover');
    const startInput = within(addRowPopover).getByLabelText(/start time/i);
    await user.clear(startInput);
    await user.type(startInput, '15:00');
    await user.type(within(addRowPopover).getByLabelText(/end time/i), '16:00');
    await user.type(within(addRowPopover).getByLabelText(/default label/i), 'Parent Showcase');
    await user.click(within(addRowPopover).getByRole('button', { name: /^add row$/i }));

    await waitFor(() => {
      const rows = screen.getAllByTestId('timetable-row');
      expect(rows).toHaveLength(3);
      expect(rows[2]).toHaveTextContent('15:00–16:00');
      expect(rows[2]).toHaveTextContent('Parent Showcase');
    });

    // 2. Edit Row 0 (Circle Time -> 08:45–09:15 · Morning Gathering)
    const row0 = screen.getAllByTestId('timetable-row')[0];
    await user.click(within(row0).getByRole('button', { name: /row actions for/i }));
    const rowMenu0 = await screen.findByTestId('row-actions-menu');
    await user.click(within(rowMenu0).getByRole('menuitem', { name: /edit row/i }));
    const editRowPopover = await screen.findByTestId('week-row-popover');
    const editStart = within(editRowPopover).getByLabelText(/start time/i);
    const editEnd = within(editRowPopover).getByLabelText(/end time/i);
    const editLabel = within(editRowPopover).getByLabelText(/default label/i);
    await user.clear(editStart);
    await user.type(editStart, '08:45');
    await user.clear(editEnd);
    await user.type(editEnd, '09:15');
    await user.clear(editLabel);
    await user.type(editLabel, 'Morning Gathering');
    await user.click(within(editRowPopover).getByRole('button', { name: /^save$/i }));

    await waitFor(() => {
      const updatedRow0 = screen.getAllByTestId('timetable-row')[0];
      expect(updatedRow0).toHaveTextContent('08:45–09:15');
      expect(updatedRow0).toHaveTextContent('Morning Gathering');
      expect(updatedRow0).toHaveTextContent('Opening Song');
      expect(updatedRow0).toHaveTextContent('Bring nametags');
    });

    // 3. Reorder: move Parent Showcase (index 2) up to index 1
    const showcaseRow = screen.getAllByTestId('timetable-row')[2];
    await user.click(within(showcaseRow).getByRole('button', { name: /row actions for/i }));
    const showcaseMenu = await screen.findByTestId('row-actions-menu');
    await user.click(within(showcaseMenu).getByRole('menuitem', { name: /move row.*up/i }));

    await waitFor(() => {
      const rows = screen.getAllByTestId('timetable-row');
      expect(rows[0]).toHaveTextContent('Morning Gathering');
      expect(rows[1]).toHaveTextContent('Parent Showcase');
      expect(rows[2]).toHaveTextContent('10:30–11:15');
    });

    // 4. Non-destructively hide Morning Gathering -> disappears from grid, appears in hidden rows bar
    const firstRow = screen.getAllByTestId('timetable-row')[0];
    await user.click(within(firstRow).getByRole('button', { name: /row actions for/i }));
    const firstRowMenu = await screen.findByTestId('row-actions-menu');
    await user.click(within(firstRowMenu).getByRole('menuitem', { name: /hide row/i }));

    await waitFor(() => {
      const visibleRows = screen.getAllByTestId('timetable-row');
      expect(visibleRows).toHaveLength(2);
      expect(visibleRows[0]).toHaveTextContent('Parent Showcase');
      const hiddenBar = screen.getByTestId('hidden-rows-bar');
      expect(hiddenBar).toHaveTextContent('08:45–09:15');
      expect(hiddenBar).toHaveTextContent('Morning Gathering');
    });

    // 5. Restore Morning Gathering -> returns with preserved Lesson and freeform note
    const hiddenBar = screen.getByTestId('hidden-rows-bar');
    await user.click(within(hiddenBar).getByRole('button', { name: /restore/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('hidden-rows-bar')).not.toBeInTheDocument();
      const restoredRows = screen.getAllByTestId('timetable-row');
      expect(restoredRows).toHaveLength(3);
      expect(restoredRows[0]).toHaveTextContent('Morning Gathering');
      expect(restoredRows[0]).toHaveTextContent('Opening Song');
      expect(restoredRows[0]).toHaveTextContent('Bring nametags');
    });

    // 6. Next week and Schedule Template remain untouched
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(/Mar 16/);
    });
    const nextRows = screen.getAllByTestId('timetable-row');
    expect(nextRows).toHaveLength(2);
    expect(nextRows[0]).toHaveTextContent('08:30–09:00');
    expect(nextRows[0]).toHaveTextContent('Circle Time');
    expect(nextRows[1]).toHaveTextContent('10:30–11:15');
  });

  it('preserves unsaved drafts in Day Off, Slot Override, and Week Row popovers across background snapshot refreshes', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'PopoverRefreshDraftVault' });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    const triggerBackgroundRefresh = async (markerName: string) => {
      await ctx.bridge.mutate({
        op: 'createTheme',
        input: { name: markerName, icon: 'sun', color: 'sky' },
      });
      ctx.shell.emitInboxChanged();
      await within(nav).findByText(markerName);
    };

    // 1. Day Off popover preserves draft
    const tueHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '2')!;
    await user.click(within(tueHeader).getByRole('button', { name: /day off.*tuesday/i }));
    const dayOffPopover = await screen.findByTestId('day-off-popover');
    await user.type(within(dayOffPopover).getByLabelText(/day off reason/i), 'Unsaved Holiday');
    await triggerBackgroundRefresh('Refresh Marker 1');
    expect(within(dayOffPopover).getByLabelText(/day off reason/i)).toHaveValue('Unsaved Holiday');
    expect(within(dayOffPopover).getByRole('checkbox', { name: /mark as day off/i })).toBeChecked();
    await user.keyboard('{Escape}');

    // 2. Slot Override popover preserves draft
    const firstRow = screen.getAllByTestId('timetable-row')[0];
    const monSlot = within(firstRow).getAllByTestId('timetable-slot')[0];
    await user.click(within(monSlot).getByRole('button', { name: /^override .* slot$/i }));
    const slotPopover = await screen.findByTestId('slot-override-popover');
    await user.type(within(slotPopover).getByLabelText(/slot label/i), 'Unsaved Assembly');
    await user.type(within(slotPopover).getByLabelText(/displayed time/i), '08:45');
    await triggerBackgroundRefresh('Refresh Marker 2');
    expect(within(slotPopover).getByLabelText(/slot label/i)).toHaveValue('Unsaved Assembly');
    expect(within(slotPopover).getByLabelText(/displayed time/i)).toHaveValue('08:45');
    await user.keyboard('{Escape}');

    // 3. Week Row popover preserves draft
    await user.click(within(firstRow).getByRole('button', { name: /row actions for/i }));
    const rowMenu = await screen.findByTestId('row-actions-menu');
    await user.click(within(rowMenu).getByRole('menuitem', { name: /edit row/i }));
    const rowPopover = await screen.findByTestId('week-row-popover');
    const rowLabelInput = within(rowPopover).getByLabelText(/default label/i);
    await user.clear(rowLabelInput);
    await user.type(rowLabelInput, 'Unsaved Row Title');
    await triggerBackgroundRefresh('Refresh Marker 3');
    expect(within(rowPopover).getByLabelText(/default label/i)).toHaveValue('Unsaved Row Title');
  });

  it('toggles all 5 Timetable popovers closed via their trigger buttons and closes open popovers when opening the Unscheduled Tray picker', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'PopoverToggleCloseVault' });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // 1. Extra Day popover toggles closed on second trigger click
    const extraDayBtn = screen.getByRole('button', { name: /^extra day$/i });
    await user.click(extraDayBtn);
    expect(await screen.findByTestId('extra-day-popover')).toBeInTheDocument();
    await user.click(extraDayBtn);
    expect(screen.queryByTestId('extra-day-popover')).not.toBeInTheDocument();

    // 2. Day Off popover toggles closed on second trigger click
    const tueHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '2')!;
    const dayOffBtn = within(tueHeader).getByRole('button', { name: /day off.*tuesday/i });
    await user.click(dayOffBtn);
    expect(await screen.findByTestId('day-off-popover')).toBeInTheDocument();
    await user.click(dayOffBtn);
    expect(screen.queryByTestId('day-off-popover')).not.toBeInTheDocument();

    // 3. Row actions menu & Week Row popover (edit & add) toggle closed on second trigger click
    const firstRow = screen.getAllByTestId('timetable-row')[0];
    const rowActionsBtn = within(firstRow).getByRole('button', { name: /row actions for/i });
    await user.click(rowActionsBtn);
    expect(await screen.findByTestId('row-actions-menu')).toBeInTheDocument();
    await user.click(rowActionsBtn);
    expect(screen.queryByTestId('row-actions-menu')).not.toBeInTheDocument();

    await user.click(rowActionsBtn);
    const editMenu = await screen.findByTestId('row-actions-menu');
    await user.click(within(editMenu).getByRole('menuitem', { name: /edit row/i }));
    expect(await screen.findByTestId('week-row-popover')).toBeInTheDocument();
    await user.click(rowActionsBtn);
    expect(screen.queryByTestId('week-row-popover')).not.toBeInTheDocument();

    const addRowBtn = screen.getByRole('button', { name: /^add row$/i });
    await user.click(addRowBtn);
    expect(await screen.findByTestId('week-row-popover')).toBeInTheDocument();
    await user.click(addRowBtn);
    expect(screen.queryByTestId('week-row-popover')).not.toBeInTheDocument();

    // 4. Slot Override popover toggles closed on second trigger click
    const monSlot = within(firstRow).getAllByTestId('timetable-slot')[0];
    const overrideBtn = within(monSlot).getByRole('button', { name: /^override .* slot$/i });
    await user.click(overrideBtn);
    expect(await screen.findByTestId('slot-override-popover')).toBeInTheDocument();
    await user.click(overrideBtn);
    expect(screen.queryByTestId('slot-override-popover')).not.toBeInTheDocument();

    // 5. Slot Picker popover (Slot & Unscheduled Tray) toggles closed on second trigger click
    const slotPickerBtn = within(monSlot).getByRole('button', { name: /add item/i });
    await user.click(slotPickerBtn);
    expect(await screen.findByTestId('slot-picker-popover')).toBeInTheDocument();
    await user.click(slotPickerBtn);
    expect(screen.queryByTestId('slot-picker-popover')).not.toBeInTheDocument();

    const tray = screen.getByTestId('timetable-unscheduled-tray');
    const trayPickerBtn = within(tray).getByRole('button', { name: /add unscheduled item/i });
    await user.click(trayPickerBtn);
    expect(await screen.findByTestId('slot-picker-popover')).toBeInTheDocument();
    await user.click(trayPickerBtn);
    expect(screen.queryByTestId('slot-picker-popover')).not.toBeInTheDocument();

    // 6. Keyboard-activating Unscheduled Tray picker closes any other open popover
    await user.click(extraDayBtn);
    expect(await screen.findByTestId('extra-day-popover')).toBeInTheDocument();
    trayPickerBtn.focus();
    await user.keyboard('{Enter}');
    expect(await screen.findByTestId('slot-picker-popover')).toBeInTheDocument();
    expect(screen.queryByTestId('extra-day-popover')).not.toBeInTheDocument();
  });

  it('rejects endTime <= startTime in TimetableWeekRowPopover and TimetableSlotOverridePopover and clarifies displayed time label (F19)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'TimeRangeValidationVault' });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // 1. TimetableWeekRowPopover rejects endTime <= startTime
    await user.click(screen.getByRole('button', { name: /^add row$/i }));
    const rowPopover = await screen.findByTestId('week-row-popover');
    const rowStart = within(rowPopover).getByLabelText(/start time/i);
    const rowEnd = within(rowPopover).getByLabelText(/end time/i);
    await user.clear(rowStart);
    await user.type(rowStart, '15:00');
    await user.type(rowEnd, '15:00');
    await user.click(within(rowPopover).getByRole('button', { name: /^add row$/i }));
    expect(within(rowPopover).getByRole('alert')).toHaveTextContent(
      /end time must be after start time/i
    );

    await user.clear(rowEnd);
    await user.type(rowEnd, '14:30');
    await user.click(within(rowPopover).getByRole('button', { name: /^add row$/i }));
    expect(within(rowPopover).getByRole('alert')).toHaveTextContent(
      /end time must be after start time/i
    );
    await user.keyboard('{Escape}');

    // 2. TimetableSlotOverridePopover shows clarified label and rejects reversed/equal ranges
    const firstRow = screen.getAllByTestId('timetable-row')[0];
    const monSlot = within(firstRow).getAllByTestId('timetable-slot')[0];
    await user.click(within(monSlot).getByRole('button', { name: /^override .* slot$/i }));
    const slotPopover = await screen.findByTestId('slot-override-popover');
    const displayedTimeInput = within(slotPopover).getByLabelText(
      /displayed time \(hh:mm or hh:mm–hh:mm\)/i
    );

    await user.type(displayedTimeInput, '11:00–10:30');
    await user.click(within(slotPopover).getByRole('button', { name: /^save$/i }));
    expect(within(slotPopover).getByRole('alert')).toHaveTextContent(
      /end time must be after start time/i
    );

    await user.clear(displayedTimeInput);
    await user.type(displayedTimeInput, '11:00-11:00');
    await user.click(within(slotPopover).getByRole('button', { name: /^save$/i }));
    expect(within(slotPopover).getByRole('alert')).toHaveTextContent(
      /end time must be after start time/i
    );

    // Valid range saves cleanly
    await user.clear(displayedTimeInput);
    await user.type(displayedTimeInput, '11:00–11:45');
    await user.click(within(slotPopover).getByRole('button', { name: /^save$/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('slot-override-popover')).not.toBeInTheDocument();
      const updatedMonSlot = within(screen.getAllByTestId('timetable-row')[0]).getAllByTestId(
        'timetable-slot'
      )[0];
      expect(within(updatedMonSlot).getByTestId('slot-time-override')).toHaveTextContent(
        '11:00–11:45'
      );
    });
  });
});
