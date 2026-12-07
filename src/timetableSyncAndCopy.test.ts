import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderApp } from './test/testVaultHarness';
import App from './App.svelte';

afterEach(() => {
  vi.useRealTimers();
});

async function seedThreeRowTemplate(ctx: Awaited<ReturnType<typeof renderApp>>) {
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
          ],
        },
        {
          startTime: '14:00',
          endTime: null,
          defaultLabel: 'Music',
          slots: [],
        },
      ],
    },
  });
}

describe('Timetable — Apply current schedule sync & Copy from previous week', () => {
  it('shows non-intrusive Schedule changed banner on materialized weeks after Schedule Template edits and applies changes safely while moving removed-row and removed-weekday items to the Unscheduled Tray', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableApplySyncVault',
      seed: {
        lessons: [
          { key: 'circle', title: 'Morning Circle Lesson' },
          { key: 'music', title: 'Afternoon Rhythm Lesson' },
        ],
        textAssets: [
          { key: 'fridaySong', title: 'Friday Goodbye Song', notesMarkdown: 'Wave goodbye' },
          { key: 'satStory', title: 'Saturday Story Book', notesMarkdown: 'Extra day story' },
        ],
      },
    });
    const template = await seedThreeRowTemplate(ctx);
    const circleRowId = template.rows[0].id;
    const musicRowId = template.rows[2].id;

    // Populate current week (2026-03-09) so it is materialized with rich week state
    await ctx.bridge.mutate({
      op: 'setTimetableWeekNote',
      input: {
        weekStartDate: '2026-03-09',
        note: 'Spring Theme Week',
      },
    });
    await ctx.bridge.mutate({
      op: 'setTimetableDayOff',
      input: {
        weekStartDate: '2026-03-09',
        weekday: 1,
        isDayOff: true,
        reason: 'Staff Prep',
      },
    });
    await ctx.bridge.mutate({
      op: 'toggleTimetableExtraDay',
      input: {
        weekStartDate: '2026-03-09',
        weekday: 6,
        enabled: true,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: circleRowId,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'updateTimetableSlot',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: circleRowId,
        weekday: 1,
        freeformNote: 'Bring cushions',
        labelOverride: 'Special Welcome',
        timeOverride: '08:40',
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: circleRowId,
        weekday: 5,
        itemKind: 'asset',
        itemId: ctx.assets.fridaySong.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: circleRowId,
        weekday: 6,
        itemKind: 'asset',
        itemId: ctx.assets.satStory.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: musicRowId,
        weekday: 3,
        itemKind: 'lesson',
        itemId: ctx.lessons.music.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // No drift banner initially
    expect(screen.queryByTestId('template-differs-banner')).not.toBeInTheDocument();

    // Edit Schedule Template through the Edit Schedule modal:
    // - Turn off Friday (non-extra weekday)
    // - Update Row 1 (Circle Time) start time to 08:15 & default label to "Morning Gathering"
    // - Remove Row 3 (Music)
    // - Add a new row 11:30 Story Time
    await user.click(screen.getByRole('button', { name: /edit schedule/i }));
    const dialog = await screen.findByRole('dialog', { name: /edit schedule template/i });

    await user.click(within(dialog).getByRole('button', { name: /toggle friday/i }));

    const row1Start = within(dialog).getByLabelText(/row 1 start time/i);
    await user.clear(row1Start);
    await user.type(row1Start, '08:15');
    const row1Label = within(dialog).getByLabelText(/row 1 default label/i);
    await user.clear(row1Label);
    await user.type(row1Label, 'Morning Gathering');

    await user.click(within(dialog).getByRole('button', { name: /remove row 3/i }));
    await user.click(within(dialog).getByRole('button', { name: /add time row/i }));

    const row3Start = within(dialog).getByLabelText(/row 3 start time/i);
    await user.clear(row3Start);
    await user.type(row3Start, '11:30');
    const row3Label = within(dialog).getByLabelText(/row 3 default label/i);
    await user.type(row3Label, 'Story Time');

    await user.click(within(dialog).getByRole('button', { name: /save schedule template/i }));

    // Current materialized week keeps its snapshot (NOT auto-overwritten) & shows the non-intrusive banner with concrete diff preview
    const banner = await screen.findByTestId('template-differs-banner');
    expect(banner).toHaveTextContent(/schedule template changed/i);
    expect(within(banner).getByTestId('template-diff-preview')).toHaveTextContent(
      /1 row added · 1 row removed · 1 row updated · 1 day removed · 2 placed items will move safely to the Unscheduled Tray/i
    );
    expect(within(banner).getByRole('button', { name: /apply schedule template/i })).toBeEnabled();

    // Snapshot is still old layout (Circle Time at 08:30, Music row still visible, Friday still present)
    expect(screen.getAllByTestId('timetable-row')[0]).toHaveTextContent('Circle Time');
    expect(screen.getAllByTestId('timetable-row')[2]).toHaveTextContent('Music');
    expect(
      screen
        .getAllByTestId('timetable-day-header')
        .some((el) => el.getAttribute('data-weekday') === '5')
    ).toBe(true);

    // Untouched next week immediately inherits the updated template with NO drift banner
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(/Mar 16/);
    });
    expect(screen.queryByTestId('template-differs-banner')).not.toBeInTheDocument();
    expect(screen.getAllByTestId('timetable-row')[0]).toHaveTextContent('Morning Gathering');
    expect(screen.getAllByTestId('timetable-row')[2]).toHaveTextContent('Story Time');
    expect(
      screen
        .getAllByTestId('timetable-day-header')
        .some((el) => el.getAttribute('data-weekday') === '5')
    ).toBe(false);

    // Return to current week and click "Apply Schedule Template"
    await user.click(screen.getByRole('button', { name: /^today$/i }));
    const bannerAgain = await screen.findByTestId('template-differs-banner');
    await user.click(within(bannerAgain).getByRole('button', { name: /apply schedule template/i }));

    // Banner disappears and week updates cleanly
    await waitFor(() => {
      expect(screen.queryByTestId('template-differs-banner')).not.toBeInTheDocument();
      const rows = screen.getAllByTestId('timetable-row');
      expect(rows).toHaveLength(3);
      expect(rows[0]).toHaveTextContent('08:15–09:00');
      expect(rows[0]).toHaveTextContent('Morning Gathering');
      expect(rows[2]).toHaveTextContent('11:30');
      expect(rows[2]).toHaveTextContent('Story Time');
    });

    // Friday removed; Monday Day Off & extra Saturday preserved; week note preserved
    const headers = screen.getAllByTestId('timetable-day-header');
    expect(headers.map((el) => el.getAttribute('data-weekday'))).toEqual(['1', '2', '3', '4', '6']);
    expect(headers[0]).toHaveAttribute('data-day-off', 'true');
    expect(within(headers[0]).getByTestId('day-off-banner')).toHaveTextContent(/staff prep/i);
    expect(headers[4]).toHaveAttribute('data-extra-day', 'true');
    expect(screen.getByLabelText(/week title or note/i)).toHaveValue('Spring Theme Week');

    // Matched Monday Slot kept its Lesson, freeform note, and explicit overrides
    const row0 = screen.getAllByTestId('timetable-row')[0];
    const monSlot = within(row0)
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '1')!;
    expect(within(monSlot).getByText('Morning Circle Lesson')).toBeInTheDocument();
    expect(within(monSlot).getByTestId('slot-freeform-note')).toHaveTextContent('Bring cushions');
    expect(monSlot).toHaveTextContent('Special Welcome');
    expect(within(monSlot).getByTestId('slot-time-override')).toHaveTextContent('08:40');

    // Extra Saturday kept its placed Asset on matched row
    const satSlot = within(row0)
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '6')!;
    expect(within(satSlot).getByText('Saturday Story Book')).toBeInTheDocument();

    // Removed-row Lesson & removed-Friday Asset moved safely into the Unscheduled Tray
    const tray = screen.getByTestId('timetable-unscheduled-tray');
    expect(within(tray).getByText('Afternoon Rhythm Lesson')).toBeInTheDocument();
    expect(within(tray).getByText('Friday Goodbye Song')).toBeInTheDocument();
  });

  it('disables Copy from previous week when prior week is empty, then copies Lessons, Assets, Asset Groups, Slot notes, unmatched row overflow, and Unscheduled Tray items without copying prior Day Off flags', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-18T10:00:00')); // Current week = 2026-03-16; previous = 2026-03-09

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableCopyPrevVault',
      seed: {
        lessons: [
          { key: 'circle', title: 'Recurring Circle Lesson' },
          { key: 'showcase', title: 'One-Off Showcase Lesson' },
        ],
        textAssets: [
          { key: 'helloSong', title: 'Hello Song', notesMarkdown: 'Clap hands' },
          { key: 'trayBackup', title: 'Rainy Day Rhyme', notesMarkdown: 'Backup game' },
        ],
      },
    });
    const template = await seedThreeRowTemplate(ctx);
    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Weather Craft Kit',
        assetIds: [],
        themeIds: [],
        tagNames: [],
      },
    });

    // Previous week (2026-03-09) has ONLY a Day Off & week note -> Copy button must stay disabled
    await ctx.bridge.mutate({
      op: 'setTimetableWeekNote',
      input: {
        weekStartDate: '2026-03-09',
        note: 'Last Week Only Note',
      },
    });
    await ctx.bridge.mutate({
      op: 'setTimetableDayOff',
      input: {
        weekStartDate: '2026-03-09',
        weekday: 1,
        isDayOff: true,
        reason: 'National Holiday',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    const copyBtnEmpty = screen.getByRole('button', { name: /copy from previous week/i });
    expect(copyBtnEmpty).toBeDisabled();

    // Populate previous week (2026-03-09) with:
    // - Row 0 Mon: Lesson + Asset + freeform note (on the Day Off Monday!)
    // - Row 1 Wed: Asset Group
    // - Week-only row (4th row, no match in target): Lesson -> should overflow to target Tray
    // - Unscheduled Tray: Rainy Day Rhyme
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.helloSong.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'updateTimetableSlot',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        freeformNote: 'Wear raincoats',
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[1].id,
        weekday: 3,
        itemKind: 'assetGroup',
        itemId: group.id,
      },
    });
    const prevWithExtraRow = await ctx.bridge.mutate({
      op: 'upsertTimetableWeekRow',
      input: {
        weekStartDate: '2026-03-09',
        startTime: '15:30',
        endTime: '16:00',
        defaultLabel: 'Parent Visit',
      },
    });
    const weekOnlyRow = prevWithExtraRow.rows.find((r) => r.sourceTemplateRowId === null)!;
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: weekOnlyRow.id,
        weekday: 4,
        itemKind: 'lesson',
        itemId: ctx.lessons.showcase.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-03-09',
        itemKind: 'asset',
        itemId: ctx.assets.trayBackup.id,
      },
    });

    // Navigate Previous -> Today to refresh current week (2026-03-16) snapshot
    await user.click(screen.getByRole('button', { name: /^previous week$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(/Mar 9/);
    });
    await user.click(screen.getByRole('button', { name: /^today$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent(/Mar 16/);
    });

    const copyBtn = screen.getByRole('button', { name: /copy from previous week/i });
    expect(copyBtn).toBeEnabled();

    await user.click(copyBtn);

    // Target week (2026-03-16) receives copied items & notes in matching Slots
    await waitFor(() => {
      const rows = screen.getAllByTestId('timetable-row');
      const monSlot0 = within(rows[0])
        .getAllByTestId('timetable-slot')
        .find((el) => el.getAttribute('data-weekday') === '1')!;
      expect(within(monSlot0).getByText('Recurring Circle Lesson')).toBeInTheDocument();
      expect(within(monSlot0).getByText('Hello Song')).toBeInTheDocument();
      expect(within(monSlot0).getByTestId('slot-freeform-note')).toHaveTextContent('Wear raincoats');

      const wedSlot1 = within(rows[1])
        .getAllByTestId('timetable-slot')
        .find((el) => el.getAttribute('data-weekday') === '3')!;
      expect(within(wedSlot1).getByText('Weather Craft Kit')).toBeInTheDocument();
    });

    // Unmatched week-only row Lesson + prior Unscheduled Tray Asset both appear in target Tray
    const tray = screen.getByTestId('timetable-unscheduled-tray');
    expect(within(tray).getByText('One-Off Showcase Lesson')).toBeInTheDocument();
    expect(within(tray).getByText('Rainy Day Rhyme')).toBeInTheDocument();

    // Prior Monday Day Off flag/reason and prior week note were NOT copied!
    const monHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '1')!;
    expect(monHeader).toHaveAttribute('data-day-off', 'false');
    expect(within(monHeader).queryByTestId('day-off-banner')).not.toBeInTheDocument();
    expect(screen.getByLabelText(/week title or note/i)).toHaveValue('');
  });

  it('asks for confirmation before copying from previous week when the active week already has content', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-18T10:00:00')); // Current = 2026-03-16; prev = 2026-03-09

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableCopyConfirmVault',
      seed: {
        lessons: [
          { key: 'prevLesson', title: 'Previous Week Lesson' },
          { key: 'currLesson', title: 'Existing Current Lesson' },
        ],
      },
    });
    const template = await seedThreeRowTemplate(ctx);

    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.prevLesson.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-16',
        weekRowId: template.rows[0].id,
        weekday: 2,
        itemKind: 'lesson',
        itemId: ctx.lessons.currLesson.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Clicking Copy from previous week opens confirmation popover instead of copying immediately
    await user.click(screen.getByRole('button', { name: /copy from previous week/i }));
    const confirmPopover = await screen.findByTestId('copy-week-confirm-popover');
    expect(confirmPopover).toHaveTextContent(/without overwriting them/i);
    expect(screen.queryByText('Previous Week Lesson')).not.toBeInTheDocument();

    // Cancel closes the popover without copying
    await user.click(within(confirmPopover).getByRole('button', { name: /^cancel$/i }));
    expect(screen.queryByTestId('copy-week-confirm-popover')).not.toBeInTheDocument();
    expect(screen.queryByText('Previous Week Lesson')).not.toBeInTheDocument();

    // Confirm merges previous week items alongside existing ones
    await user.click(screen.getByRole('button', { name: /copy from previous week/i }));
    const confirmAgain = await screen.findByTestId('copy-week-confirm-popover');
    await user.click(within(confirmAgain).getByRole('button', { name: /copy previous week/i }));

    await waitFor(() => {
      expect(screen.getByText('Previous Week Lesson')).toBeInTheDocument();
      expect(screen.getByText('Existing Current Lesson')).toBeInTheDocument();
    });
  });

  it('shows Undo toast to restore a removed Slot item, a hidden week row, and a deleted Schedule Template draft row', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableUndoVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Morning Circle 晨间圆圈' }],
      },
    });
    const template = await seedThreeRowTemplate(ctx);
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // 1. Remove placed item from Slot -> Undo toast appears -> clicking Undo restores it
    await user.click(screen.getByRole('button', { name: /remove morning circle 晨间圆圈/i }));
    const itemUndoToast = await screen.findByTestId('timetable-undo-toast');
    expect(itemUndoToast).toHaveTextContent(/removed 'morning circle 晨间圆圈'/i);
    expect(screen.queryByText('Morning Circle 晨间圆圈')).not.toBeInTheDocument();

    await user.click(within(itemUndoToast).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      expect(screen.getByText('Morning Circle 晨间圆圈')).toBeInTheDocument();
    });

    // 2. Hide row with 1 placed item -> Undo toast shows preserved count -> Undo restores row & item
    await user.click(screen.getByRole('button', { name: /row actions for 08:30–09:00 circle time/i }));
    const menu = await screen.findByTestId('row-actions-menu');
    await user.click(within(menu).getByRole('menuitem', { name: /hide row 08:30–09:00 circle time/i }));

    const rowUndoToast = await screen.findByTestId('timetable-undo-toast');
    expect(rowUndoToast).toHaveTextContent(/hid 08:30–09:00 circle time \(1 item preserved\)/i);
    expect(screen.getAllByTestId('timetable-row')).toHaveLength(2);

    await user.click(within(rowUndoToast).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      expect(screen.getAllByTestId('timetable-row')).toHaveLength(3);
      expect(screen.getByText('Morning Circle 晨间圆圈')).toBeInTheDocument();
    });

    // 3. ScheduleTemplateModal row delete -> in-modal Undo restores the deleted row at its original index
    await user.click(screen.getByRole('button', { name: /edit schedule template/i }));
    const modal = await screen.findByRole('dialog', { name: /edit schedule template/i });
    expect(within(modal).getAllByTestId('template-row-editor')).toHaveLength(3);

    await user.click(within(modal).getByRole('button', { name: /remove row 2/i }));
    expect(within(modal).getAllByTestId('template-row-editor')).toHaveLength(2);
    const modalUndo = await within(modal).findByTestId('template-row-undo');
    expect(modalUndo).toHaveTextContent(/removed row 'ib'/i);

    await user.click(within(modalUndo).getByRole('button', { name: /^undo$/i }));
    expect(within(modal).getAllByTestId('template-row-editor')).toHaveLength(3);
    expect(within(modal).getByLabelText(/row 2 default label/i)).toHaveValue('IB');
  });

  it('preserves user drafts and shows inline error alerts when Day Off or inline Slot note save fails', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableSaveErrorVault',
    });
    await seedThreeRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // 1. Day Off popover stays open with draft preserved when mutation fails
    ctx.vault.setFault('setTimetableDayOff', 'Disk is read-only');
    await user.click(screen.getByRole('button', { name: /day off settings for monday/i }));
    const dayOffPopover = await screen.findByTestId('day-off-popover');
    const reasonInput = within(dayOffPopover).getByLabelText(/day off reason/i);
    await user.type(reasonInput, 'Sports Day Rainout');
    await user.click(within(dayOffPopover).getByRole('button', { name: /^save$/i }));

    await waitFor(() => {
      expect(within(dayOffPopover).getByRole('alert')).toHaveTextContent(/could not save day off/i);
    });
    expect(screen.getByTestId('day-off-popover')).toBeInTheDocument();
    expect(within(dayOffPopover).getByLabelText(/day off reason/i)).toHaveValue(
      'Sports Day Rainout'
    );

    // Clearing fault and retrying succeeds and closes the popover
    ctx.vault.clearFaults();
    await user.click(within(dayOffPopover).getByRole('button', { name: /^save$/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('day-off-popover')).not.toBeInTheDocument();
    });

    // 2. Inline Slot note keeps input open with draft preserved and alert shown when save fails
    ctx.vault.setFault('updateTimetableSlot', 'Simulated write error');
    const row0 = screen.getAllByTestId('timetable-row')[0];
    const tueSlot = within(row0)
      .getAllByTestId('timetable-slot')
      .find((el) => el.getAttribute('data-weekday') === '2')!;
    await user.click(within(tueSlot).getByRole('button', { name: /add note/i }));
    const noteInput = within(tueSlot).getByLabelText(/slot note/i);
    await user.type(noteInput, 'Bring tambourines{Enter}');

    await waitFor(() => {
      expect(within(tueSlot).getByRole('alert')).toHaveTextContent(/could not save slot note/i);
    });
    expect(within(tueSlot).getByLabelText(/slot note/i)).toHaveValue('Bring tambourines');

    // Clearing fault and pressing Enter commits and closes editor
    ctx.vault.clearFaults();
    await user.type(within(tueSlot).getByLabelText(/slot note/i), '{Enter}');
    await waitFor(() => {
      expect(within(tueSlot).getByTestId('slot-freeform-note')).toHaveTextContent(
        'Bring tambourines'
      );
    });
  });

  it('protects active week note draft and open popovers during same-week external MCP refresh and announces the external update', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableExternalSyncVault',
      seed: {
        lessons: [{ key: 'mcpLesson', title: 'MCP Added Lesson' }],
      },
    });
    const template = await seedThreeRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Type an unsaved week note draft (leave input dirty) and open a Day Off popover
    const weekNoteInput = screen.getByLabelText(/week title or note/i);
    await user.type(weekNoteInput, 'Unsaved Parent Visit Note');

    // Prevent commitWeekNote from saving while we open popover by simulating external write BEFORE blur:
    // First test while week note input is focused:
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 3,
        itemKind: 'lesson',
        itemId: ctx.lessons.mcpLesson.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'setTimetableWeekNote',
      input: {
        weekStartDate: '2026-03-09',
        note: 'Server Note From MCP',
      },
    });

    // Trigger external live-sync event (same pathway as MCP watcher)
    ctx.shell.emitVaultChanged();

    // External update lands & shows non-blocking toast, while active noteDraft is NOT overwritten
    await waitFor(() => {
      expect(screen.getByText('MCP Added Lesson')).toBeInTheDocument();
      expect(screen.getByTestId('timetable-external-sync-toast')).toHaveTextContent(
        /timetable updated externally/i
      );
    });
    expect(weekNoteInput).toHaveValue('Unsaved Parent Visit Note');

    // Now open a Day Off popover and trigger another same-week external update — popover stays open!
    await user.click(screen.getByRole('button', { name: /day off settings for thursday/i }));
    const popover = await screen.findByTestId('day-off-popover');
    await user.type(within(popover).getByLabelText(/day off reason/i), 'Field Trip');

    await ctx.bridge.mutate({
      op: 'setTimetableWeekNote',
      input: {
        weekStartDate: '2026-03-09',
        note: 'Second MCP Update',
      },
    });
    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(screen.getByLabelText(/week title or note/i)).toHaveValue('Second MCP Update');
    });
    expect(screen.getByTestId('day-off-popover')).toBeInTheDocument();
    expect(within(popover).getByLabelText(/day off reason/i)).toHaveValue('Field Trip');
  });
});
