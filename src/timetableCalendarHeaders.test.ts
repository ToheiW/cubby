import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';
import { readZipEntryNames, readZipTextEntry } from './test/zipUtils';

afterEach(() => {
  vi.useRealTimers();
});

async function seedMonFriTemplate(ctx: Awaited<ReturnType<typeof renderApp>>) {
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
      ],
    },
  });
}

describe('Timetable — read-only Calendar Event day headers, weekend note & Bundle export', () => {
  it('renders read-only day-header event pills with tooltips, keeps event-free weeks clean, preserves ADR-0009/0012/0013 isolation, and jumps to Calendar on click', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    // Wednesday Dec 9, 2026 -> Mon Dec 7 – Fri Dec 11, 2026
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableCalendarHeadersVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Winter Circle' }],
        fileAssets: [
          {
            key: 'cards',
            filename: 'winter_cards.pdf',
            title: 'Winter Cards',
            content: '%PDF-1.4 cards',
            lessonKey: 'circle',
          },
        ],
      },
    });
    const template = await seedMonFriTemplate(ctx);
    const row0 = template.rows[0].id;

    // Schedule a printable lesson on Monday Dec 7 so Prep Checklist has real content to compare against
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-12-07',
        weekRowId: row0,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });

    // Multi-day all-day event Mon–Wed (Dec 7 – Dec 9)
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Spirit Week',
        startDate: '2026-12-07',
        endDate: '2026-12-09',
        color: 'emerald',
      },
    });

    // Single-day timed event on Thu (Dec 10)
    const performance = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-10',
        startTime: '17:30',
        endTime: '19:00',
        color: 'amber',
        notes: 'Main auditorium',
      },
    });

    // Untouched future week Dec 21–25: Winter Break multi-day event
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Winter Break',
        startDate: '2026-12-21',
        endDate: '2026-12-25',
        color: 'rose',
      },
    });

    // Cross-month future event in January 2027 (week of Jan 4, 2027)
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'New Term Welcome',
        startDate: '2027-01-06',
        startTime: '09:00',
        color: 'sky',
        notes: 'Front courtyard',
      },
    });

    // Calendar Todos (linked + standalone) that must NEVER appear in Timetable or Prep Checklist
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Send costume note',
        dueDate: '2026-12-08',
        eventId: performance.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Buy stage tinsel',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    const grid = await screen.findByTestId('timetable-grid');

    // Verify day-header Calendar Event pills on Mon–Fri (Dec 7–11)
    const headers = within(grid).getAllByTestId('timetable-day-header');
    expect(headers).toHaveLength(5);

    // Mon, Tue, Wed each show Spirit Week
    for (const idx of [0, 1, 2]) {
      const pills = within(headers[idx]).getAllByTestId('timetable-day-calendar-event');
      expect(pills).toHaveLength(1);
      expect(pills[0]).toHaveTextContent('Spirit Week');
      expect(pills[0]).toHaveAttribute('title', expect.stringContaining('Spirit Week'));
      expect(pills[0]).toHaveAttribute('title', expect.stringContaining('Dec 7–9'));
    }

    // Thu shows Christmas Performance with 17:30 start time & full tooltip details
    const thuPills = within(headers[3]).getAllByTestId('timetable-day-calendar-event');
    expect(thuPills).toHaveLength(1);
    expect(thuPills[0]).toHaveTextContent('17:30');
    expect(thuPills[0]).toHaveTextContent('Christmas Performance');
    expect(thuPills[0]).toHaveAttribute('title', expect.stringContaining('Christmas Performance'));
    expect(thuPills[0]).toHaveAttribute('title', expect.stringContaining('17:30–19:00'));
    expect(thuPills[0]).toHaveAttribute('title', expect.stringContaining('Main auditorium'));

    // Fri has no events -> renders nothing extra
    expect(within(headers[4]).queryByTestId('timetable-day-calendar-events')).not.toBeInTheDocument();
    expect(within(headers[4]).queryByTestId('timetable-day-calendar-event')).not.toBeInTheDocument();

    // No weekend events in Dec 7–13 -> no weekend note rendered
    expect(screen.queryByTestId('timetable-weekend-events-note')).not.toBeInTheDocument();

    // ADR-0012 / ADR-0013: Todos never appear in Timetable or Prep Checklist
    expect(screen.queryByText('Send costume note')).not.toBeInTheDocument();
    expect(screen.queryByText('Buy stage tinsel')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /prep checklist/i }));
    const prepDrawer = await screen.findByTestId('timetable-prep-drawer');
    expect(within(prepDrawer).getByText('Winter Cards')).toBeInTheDocument();
    expect(within(prepDrawer).queryByText('Send costume note')).not.toBeInTheDocument();
    expect(within(prepDrawer).queryByText('Buy stage tinsel')).not.toBeInTheDocument();
    await user.click(within(prepDrawer).getByRole('button', { name: /close prep checklist/i }));

    // Next week (Dec 14–18) has zero events -> zero pills & zero wrappers
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Dec 14 – 18, 2026');
    });
    expect(screen.queryByTestId('timetable-day-calendar-events')).not.toBeInTheDocument();
    expect(screen.queryByTestId('timetable-day-calendar-event')).not.toBeInTheDocument();
    expect(screen.queryByTestId('timetable-weekend-events-note')).not.toBeInTheDocument();

    // Next week (Dec 21–25) has Winter Break -> pills render, but untouched week stays unmaterialized & no Day Off overrides created
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Dec 21 – 25, 2026');
    });
    const breakPills = screen.getAllByTestId('timetable-day-calendar-event');
    expect(breakPills).toHaveLength(5);
    for (const pill of breakPills) {
      expect(pill).toHaveTextContent('Winter Break');
    }

    const futureSnapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: {
        navSelection: { kind: 'timetable' },
        activeTagId: null,
        assetFilterTagIds: [],
        assetFilterKind: null,
        assetUnusedOnly: false,
        searchQuery: '',
        activeLessonId: null,
        inspectedAssetId: null,
        inspectedAssetGroupId: null,
        bundleLessonIds: [],
        timetableWeekStart: '2026-12-21',
      },
    });
    expect(futureSnapshot.timetable?.week.isMaterialized).toBe(false);
    expect(futureSnapshot.timetable?.week.days.every((d) => !d.isDayOff)).toBe(true);

    // Jump two weeks ahead to Jan 4–8, 2027 and click New Term Welcome -> navigates directly to Calendar on January 2027
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Jan 4 – 8, 2027');
    });
    const janEventPill = screen.getByRole('button', { name: /new term welcome/i });
    await user.click(janEventPill);

    const calendarWorkspace = await screen.findByTestId('calendar-workspace');
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('January 2027');
    expect(within(calendarWorkspace).getAllByText('New Term Welcome').length).toBeGreaterThan(0);
  });

  it('shows a quiet weekend event note for inactive Saturday/Sunday events, adapts when Extra Days are toggled, and navigates to Calendar on click', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableWeekendNoteVault',
    });
    await seedMonFriTemplate(ctx);

    // Saturday-only timed event (Dec 12) + Sat–Sun all-day event (Dec 12–13)
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Fair',
        startDate: '2026-12-12',
        startTime: '10:00',
        endTime: '14:00',
        color: 'sky',
        notes: 'School courtyard',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Holiday Bake Sale',
        startDate: '2026-12-12',
        endDate: '2026-12-13',
        color: 'rose',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Weekend note appears with both weekend events (Sat–Sun deduplicated)
    const weekendNote = await screen.findByTestId('timetable-weekend-events-note');
    const weekendButtons = within(weekendNote).getAllByTestId('timetable-weekend-calendar-event');
    expect(weekendButtons).toHaveLength(2);
    expect(weekendNote).toHaveTextContent('Sat');
    expect(weekendNote).toHaveTextContent('10:00');
    expect(weekendNote).toHaveTextContent('Christmas Fair');
    expect(weekendNote).toHaveTextContent('Sat–Sun');
    expect(weekendNote).toHaveTextContent('Holiday Bake Sale');

    // Enable Saturday as Extra Day -> Saturday events move into Saturday's column header;
    // weekend note now shows only inactive Sunday's Holiday Bake Sale
    await user.click(screen.getByRole('button', { name: /extra day/i }));
    const extraPopover = await screen.findByRole('dialog', { name: /extra day/i });
    await user.click(within(extraPopover).getByRole('button', { name: /add saturday/i }));

    await waitFor(() => {
      const headers = screen.getAllByTestId('timetable-day-header');
      const satHeader = headers.find((h) => h.getAttribute('data-weekday') === '6');
      expect(satHeader).toBeDefined();
      expect(within(satHeader!).getByText('Christmas Fair')).toBeInTheDocument();
      expect(within(satHeader!).getByText('Holiday Bake Sale')).toBeInTheDocument();
    });

    const updatedWeekendNote = screen.getByTestId('timetable-weekend-events-note');
    expect(within(updatedWeekendNote).queryByText('Christmas Fair')).not.toBeInTheDocument();
    expect(within(updatedWeekendNote).getByText('Holiday Bake Sale')).toBeInTheDocument();
    expect(updatedWeekendNote).toHaveTextContent('Sun');

    // Clicking the remaining weekend event pill jumps directly to Calendar on December 2026
    await user.click(
      within(updatedWeekendNote).getByRole('button', { name: /holiday bake sale/i })
    );
    const calendarWorkspace = await screen.findByTestId('calendar-workspace');
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('December 2026');
    expect(within(calendarWorkspace).getAllByText('Holiday Bake Sale').length).toBeGreaterThan(0);
  });

  it('includes weekday and weekend Calendar Events in exported 00_Weekly_Timetable.txt while excluding Todos', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableCalendarExportVault',
      seed: {
        lessons: [{ key: 'winterSong', title: 'Winter Song', props: ['Jingle bells'] }],
      },
    });
    const template = await seedMonFriTemplate(ctx);
    const row0 = template.rows[0].id;

    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-12-07',
        weekRowId: row0,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.winterSong.id,
      },
    });

    const event = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-10',
        startTime: '17:30',
        endTime: '19:00',
        color: 'amber',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Fair',
        startDate: '2026-12-12',
        startTime: '10:00',
        endTime: '14:00',
        color: 'sky',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Order extra chairs',
        dueDate: '2026-12-09',
        eventId: event.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    await user.click(screen.getByRole('button', { name: /export week as bundle/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-bundle-export-success')).toHaveTextContent(
        'Exported Week_Prep_2026-12-07.zip'
      );
    });

    const zipPath = ctx.shell.getRevealedPaths()[0];
    const overview = readZipTextEntry(zipPath, '00_Weekly_Timetable.txt');
    expect(overview).toContain('Christmas Performance');
    expect(overview).toContain('17:30–19:00');
    expect(overview).toContain('Weekend Calendar Events');
    expect(overview).toContain('Christmas Fair');
    expect(overview).toContain('10:00–14:00');

    for (const entryName of readZipEntryNames(zipPath)) {
      if (entryName.endsWith('.txt')) {
        expect(readZipTextEntry(zipPath, entryName)).not.toContain('Order extra chairs');
      }
    }
  });

  it('refreshes Timetable Calendar Event day headers and weekend note live on external vault.db writes', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableLiveCalendarSyncVault',
    });
    await seedMonFriTemplate(ctx);
    const vaultRoot = ctx.vaultInfo!.path;

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    expect(screen.queryByTestId('timetable-day-calendar-event')).not.toBeInTheDocument();
    expect(screen.queryByTestId('timetable-weekend-events-note')).not.toBeInTheDocument();

    // External Rust process writes weekday + weekend Calendar Events (simulating MCP server)
    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });
      await externalClient.mutate({
        op: 'createCalendarEvent',
        input: {
          title: 'Staff Meeting',
          startDate: '2026-12-09',
          startTime: '15:30',
          color: 'violet',
        },
      });
      await externalClient.mutate({
        op: 'createCalendarEvent',
        input: {
          title: 'Weekend Open House',
          startDate: '2026-12-12',
          color: 'teal',
        },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      const wedHeader = screen
        .getAllByTestId('timetable-day-header')
        .find((el) => el.getAttribute('data-weekday') === '3')!;
      expect(within(wedHeader).getByText('Staff Meeting')).toBeInTheDocument();
      expect(within(wedHeader).getByText('15:30')).toBeInTheDocument();
      expect(screen.getByTestId('timetable-weekend-events-note')).toHaveTextContent(
        'Weekend Open House'
      );
    });
  });
});
