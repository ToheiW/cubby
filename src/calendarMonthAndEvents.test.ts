import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { VaultStore } from './lib/store/vaultStore.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { createTestVault, renderApp } from './test/testVaultHarness';

afterEach(() => {
  vi.useRealTimers();
});

async function openCalendar(user: ReturnType<typeof userEvent.setup>) {
  const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
  await user.click(within(nav).getByRole('button', { name: /calendar/i }));
  return screen.findByTestId('calendar-workspace');
}

describe('Calendar — Month grid, header controls, keyboard shortcuts, and inline grid Todos', () => {
  it('renders Monday-start Month grid with multi-day ribbons, Today highlight, weekend tint, inline dated Todos (excluding undated), and supports header navigation, keyboard shortcuts, jump picker, search, and toggles', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarMonthGridVault' });

    const spiritWeek = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Spirit Week',
        startDate: '2026-12-14',
        endDate: '2026-12-18',
        color: 'violet',
        notes: 'Dress up days all week',
      },
    });
    const performance = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-18',
        startTime: '17:30',
        endTime: '19:00',
        color: 'amber',
        notes: 'Main auditorium',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Spring Field Trip',
        startDate: '2027-05-12',
        color: 'emerald',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Send costume note',
        dueDate: '2026-12-10',
        eventId: performance.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Buy stage tinsel',
        eventId: performance.id,
      },
    });

    await openCalendar(user);

    // Monday-start 7-column weekday header
    const monthGrid = await screen.findByTestId('calendar-month-grid');
    const weekdayHeaders = within(monthGrid)
      .getAllByTestId('calendar-weekday-header')
      .map((el) => el.textContent?.trim());
    expect(weekdayHeaders).toEqual(['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']);

    // Today (2026-12-09) highlighted and weekend column marked
    const todayCell = monthGrid.querySelector('[data-testid="calendar-day-cell"][data-date="2026-12-09"]');
    expect(todayCell).toHaveAttribute('data-today', 'true');
    const satCell = monthGrid.querySelector('[data-testid="calendar-day-cell"][data-date="2026-12-12"]');
    expect(satCell).toHaveAttribute('data-weekend', 'true');

    // Multi-day event renders as a single continuous ribbon across 5 columns
    const spiritRibbons = within(monthGrid)
      .getAllByTestId('calendar-event-ribbon')
      .filter((el) => el.getAttribute('data-event-id') === spiritWeek.id);
    expect(spiritRibbons).toHaveLength(1);
    expect(spiritRibbons[0]).toHaveAttribute('data-multiday', 'true');
    expect(spiritRibbons[0]).toHaveAttribute('data-col-span', '5');
    expect(spiritRibbons[0]).toHaveTextContent('Spirit Week');

    // Dated open Todo appears inline on its due date with subtle linked-event dot; undated linked Todo does NOT appear on grid
    const dec10Cell = monthGrid.querySelector('[data-testid="calendar-day-cell"][data-date="2026-12-10"]') as HTMLElement;
    const gridTodoRow = within(dec10Cell).getByTestId('calendar-grid-todo-row');
    expect(gridTodoRow).toHaveTextContent('Send costume note');
    expect(within(gridTodoRow).getByTestId('grid-todo-event-dot')).toBeInTheDocument();
    expect(within(monthGrid).queryByText('Buy stage tinsel')).not.toBeInTheDocument();

    // Toggling "Todos on grid" hides inline dated Todos while keeping event ribbons visible
    const todosOnGridBtn = screen.getByRole('button', { name: /todos on grid/i });
    expect(todosOnGridBtn).toHaveAttribute('aria-pressed', 'true');
    await user.click(todosOnGridBtn);
    expect(todosOnGridBtn).toHaveAttribute('aria-pressed', 'false');
    expect(within(monthGrid).queryByText('Send costume note')).not.toBeInTheDocument();
    expect(within(monthGrid).getByText('Spirit Week')).toBeInTheDocument();

    // Re-enable and check off the Todo directly on the Month grid -> persists to Rust Vault
    await user.click(todosOnGridBtn);
    const todoCheckbox = await within(dec10Cell).findByRole('checkbox', {
      name: /complete send costume note/i,
    });
    await user.click(todoCheckbox);
    await waitFor(() => {
      expect(within(monthGrid).queryByText('Send costume note')).not.toBeInTheDocument();
    });

    // Keyboard shortcuts: ] next month, [ prev month, T today
    await fireEvent.keyDown(window, { key: ']' });
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('January 2027');
    await fireEvent.keyDown(window, { key: '[' });
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('December 2026');
    await fireEvent.keyDown(window, { key: ']' });
    await fireEvent.keyDown(window, { key: ']' });
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('February 2027');
    await fireEvent.keyDown(window, { key: 't' });
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('December 2026');

    // Search filters events & ignores `[`/`]`/`T` shortcuts while focused, and Escape clears search
    const searchInput = screen.getByRole('searchbox', { name: /search calendar/i });
    await user.click(searchInput);
    await user.type(searchInput, 'Christmas');
    expect(within(monthGrid).getByText('Christmas Performance')).toBeInTheDocument();
    expect(within(monthGrid).queryByText('Spirit Week')).not.toBeInTheDocument();

    // Typing `]` or `t` inside search input must not navigate months
    await user.type(searchInput, 't');
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('December 2026');

    // Escape clears search input
    await user.keyboard('{Escape}');
    expect(searchInput).toHaveValue('');
    expect(within(monthGrid).getByText('Spirit Week')).toBeInTheDocument();

    // Month/Year jump picker jumps straight to May 2027
    await user.click(screen.getByRole('button', { name: /jump to month or year/i }));
    const jumpPicker = await screen.findByTestId('calendar-month-jump-popover');
    await user.click(within(jumpPicker).getByRole('button', { name: /next year/i }));
    await user.click(within(jumpPicker).getByRole('button', { name: /^may$/i }));
    expect(screen.getByTestId('calendar-month-label')).toHaveTextContent('May 2027');
    expect(within(screen.getByTestId('calendar-month-grid')).getByText('Spring Field Trip')).toBeInTheDocument();

    // Todos rail collapse toggle hides and restores the right-hand Todos rail
    expect(screen.getByTestId('calendar-todos-rail')).toBeInTheDocument();
    const toggleRailBtn = screen.getByRole('button', { name: /toggle todos rail/i });
    await user.click(toggleRailBtn);
    expect(screen.queryByTestId('calendar-todos-rail')).not.toBeInTheDocument();
    await user.click(toggleRailBtn);
    expect(screen.getByTestId('calendar-todos-rail')).toBeInTheDocument();
  });

  it('creates single-day and dragged multi-day events via the anchored quick-add popover with time validation and color swatches', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    await renderApp(App, { vaultName: 'CalendarQuickAddVault' });
    await openCalendar(user);

    const monthGrid = await screen.findByTestId('calendar-month-grid');

    // Click day "+" button on Dec 18 -> anchored quick-add opens pre-filled with 2026-12-18
    const addDec18Btn = within(monthGrid).getByRole('button', {
      name: /add event on 2026-12-18/i,
    });
    await user.click(addDec18Btn);

    const popover = await screen.findByTestId('calendar-quick-add-popover');
    expect(within(popover).getByLabelText(/start date/i)).toHaveValue('2026-12-18');
    expect(within(popover).getByLabelText(/end date/i)).toHaveValue('2026-12-18');

    await user.type(within(popover).getByLabelText(/event title/i), 'Christmas Performance');
    await user.click(within(popover).getByRole('button', { name: /amber/i }));

    // Reveal optional time inputs and verify validation catches endTime < startTime
    await user.click(within(popover).getByRole('button', { name: /add time/i }));
    await user.type(within(popover).getByLabelText(/start time/i), '18:00');
    await user.type(within(popover).getByLabelText(/end time/i), '17:00');
    await user.click(within(popover).getByRole('button', { name: /^add event$/i }));
    expect(within(popover).getByRole('alert')).toHaveTextContent(/end time/i);

    // Fix end time and press Enter to save immediately
    const endTimeInput = within(popover).getByLabelText(/end time/i);
    await user.clear(endTimeInput);
    await user.type(endTimeInput, '19:30{Enter}');

    await waitFor(() => {
      expect(screen.queryByTestId('calendar-quick-add-popover')).not.toBeInTheDocument();
      expect(within(monthGrid).getByText('Christmas Performance')).toBeInTheDocument();
      expect(within(monthGrid).getByText('18:00–19:30')).toBeInTheDocument();
    });

    // Drag across consecutive days (Dec 14 -> Dec 18) to create multi-day "Spirit Week"
    const dec14Cell = monthGrid.querySelector(
      '[data-testid="calendar-day-cell"][data-date="2026-12-14"]'
    ) as HTMLElement;
    const dec18Cell = monthGrid.querySelector(
      '[data-testid="calendar-day-cell"][data-date="2026-12-18"]'
    ) as HTMLElement;

    await fireEvent.mouseDown(dec14Cell, { button: 0 });
    await fireEvent.mouseEnter(dec18Cell);
    await fireEvent.mouseUp(window);

    const dragPopover = await screen.findByTestId('calendar-quick-add-popover');
    expect(within(dragPopover).getByLabelText(/start date/i)).toHaveValue('2026-12-14');
    expect(within(dragPopover).getByLabelText(/end date/i)).toHaveValue('2026-12-18');

    await user.click(within(dragPopover).getByRole('button', { name: /violet/i }));
    await user.type(within(dragPopover).getByLabelText(/event title/i), 'Spirit Week{Enter}');

    await waitFor(() => {
      expect(screen.queryByTestId('calendar-quick-add-popover')).not.toBeInTheDocument();
      const ribbons = within(monthGrid).getAllByTestId('calendar-event-ribbon');
      const spirit = ribbons.find((el) => el.textContent?.includes('Spirit Week'));
      expect(spirit).toBeDefined();
      expect(spirit).toHaveAttribute('data-multiday', 'true');
      expect(spirit).toHaveAttribute('data-col-span', '5');
    });
  });

  it('collapses crowded days behind +N more, opens anchored day-overflow popover listing all items, and navigates to Timetable week', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarOverflowVault' });

    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: { title: 'Morning Assembly', startDate: '2026-12-10', startTime: '08:30', color: 'sky' },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: { title: 'Choir Rehearsal', startDate: '2026-12-10', startTime: '11:00', color: 'amber' },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: { title: 'Parent Coffee', startDate: '2026-12-10', startTime: '15:00', color: 'rose' },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Print choir lyrics', dueDate: '2026-12-10' },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Set out sign-in sheet', dueDate: '2026-12-10' },
    });

    await openCalendar(user);

    const monthGrid = await screen.findByTestId('calendar-month-grid');
    const dec10Cell = monthGrid.querySelector(
      '[data-testid="calendar-day-cell"][data-date="2026-12-10"]'
    ) as HTMLElement;

    const overflowBtn = await within(dec10Cell).findByTestId('calendar-day-overflow-btn');
    expect(overflowBtn).toHaveTextContent('+2 more');

    await user.click(overflowBtn);
    const overflowPopover = await screen.findByTestId('calendar-day-overflow-popover');
    expect(within(overflowPopover).getByText('Morning Assembly')).toBeInTheDocument();
    expect(within(overflowPopover).getByText('Choir Rehearsal')).toBeInTheDocument();
    expect(within(overflowPopover).getByText('Parent Coffee')).toBeInTheDocument();
    expect(within(overflowPopover).getByText('Print choir lyrics')).toBeInTheDocument();
    expect(within(overflowPopover).getByText('Set out sign-in sheet')).toBeInTheDocument();

    // One-click "Open week in Timetable" jumps to Timetable Day View on Dec 10, 2026
    await user.click(within(overflowPopover).getByRole('button', { name: /open week in timetable/i }));
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: /^timetable$/i })).toBeInTheDocument();
      expect(screen.getByTestId('timetable-day-date')).toHaveTextContent('Thursday, Dec 10, 2026');
    });
  });

  it('renders Upcoming agenda grouped chronologically by month with spans, times, notes preview, linked-Todo progress chips, search filtering, and Timetable navigation', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarUpcomingVault' });

    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: { title: 'Early December Workshop', startDate: '2026-12-03', color: 'sky' },
    });
    const performance = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-18',
        startTime: '17:30',
        endTime: '19:00',
        color: 'amber',
        notes: 'Main auditorium, bring risers',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'New Term Welcome',
        startDate: '2027-01-05',
        endDate: '2027-01-07',
        color: 'emerald',
      },
    });

    const doneTodo = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Reserve auditorium', eventId: performance.id },
    });
    await ctx.bridge.mutate({
      op: 'setCalendarTodoCompleted',
      input: { id: doneTodo.id, completed: true },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Buy stage tinsel', eventId: performance.id },
    });

    await openCalendar(user);

    await user.click(screen.getByRole('tab', { name: /^upcoming$/i }));

    const upcoming = await screen.findByTestId('calendar-upcoming-view');
    expect(within(upcoming).getByText('December 2026')).toBeInTheDocument();
    expect(within(upcoming).getByText('January 2027')).toBeInTheDocument();
    expect(within(upcoming).queryByText('Early December Workshop')).not.toBeInTheDocument();

    const perfCard = within(upcoming)
      .getAllByTestId('calendar-upcoming-event')
      .find((el) => el.textContent?.includes('Christmas Performance')) as HTMLElement;
    expect(perfCard).toBeDefined();
    expect(perfCard).toHaveTextContent('17:30–19:00');
    expect(perfCard).toHaveTextContent('Main auditorium, bring risers');
    expect(within(perfCard).getByTestId('event-todo-progress')).toHaveTextContent('1/2');

    // Search filters upcoming agenda cleanly
    const searchInput = screen.getByRole('searchbox', { name: /search calendar/i });
    await user.type(searchInput, 'Welcome');
    expect(within(upcoming).getByText('New Term Welcome')).toBeInTheDocument();
    expect(within(upcoming).queryByText('Christmas Performance')).not.toBeInTheDocument();
    await user.keyboard('{Escape}');

    // One-click "Open week in Timetable" jumps to that event's date (Jan 5, 2027)
    const janCard = within(upcoming)
      .getAllByTestId('calendar-upcoming-event')
      .find((el) => el.textContent?.includes('New Term Welcome')) as HTMLElement;
    await user.click(within(janCard).getByRole('button', { name: /open week in timetable/i }));
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: /^timetable$/i })).toBeInTheDocument();
      expect(screen.getByTestId('timetable-day-date')).toHaveTextContent('Tuesday, Jan 5, 2027');
    });
  });

  it('opens right-edge Event inspector keeping Month grid visible, edits fields while leaving linked Todo due dates untouched, manages inline linked Todos, duplicates, and promotes More details', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarInspectorVault' });

    const performance = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-18',
        color: 'amber',
        notes: 'Initial note',
      },
    });
    const costumeTodo = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Send costume note',
        dueDate: '2026-12-10',
        eventId: performance.id,
      },
    });

    await openCalendar(user);

    const monthGrid = await screen.findByTestId('calendar-month-grid');
    await user.click(within(monthGrid).getByText('Christmas Performance'));

    // Right-edge slide-over inspector opens with lv-drawer-right-enter while Month grid stays visible
    const drawer = await screen.findByTestId('calendar-event-inspector-drawer');
    expect(drawer.className).toContain('lv-drawer-right-enter');
    expect(screen.getByTestId('calendar-month-grid')).toBeInTheDocument();

    // Edit title, color, reschedule date (Dec 18 -> Dec 20), set time, and update notes
    const titleInput = within(drawer).getByLabelText(/event title/i);
    await user.clear(titleInput);
    await user.type(titleInput, 'Winter Holiday Concert');

    await user.click(within(drawer).getByRole('button', { name: /rose/i }));

    const startDateInput = within(drawer).getByLabelText(/start date/i);
    const endDateInput = within(drawer).getByLabelText(/end date/i);
    await fireEvent.input(startDateInput, { target: { value: '2026-12-20' } });
    await fireEvent.change(startDateInput, { target: { value: '2026-12-20' } });
    await fireEvent.input(endDateInput, { target: { value: '2026-12-20' } });
    await fireEvent.change(endDateInput, { target: { value: '2026-12-20' } });

    await user.type(within(drawer).getByLabelText(/start time/i), '17:30');
    await user.type(within(drawer).getByLabelText(/end time/i), '19:00');

    const notesInput = within(drawer).getByLabelText(/notes/i);
    await user.clear(notesInput);
    await user.type(notesInput, 'Main auditorium, doors at 17:00');

    await user.click(within(drawer).getByRole('button', { name: /save changes/i }));

    await waitFor(async () => {
      expect(within(monthGrid).getByText('Winter Holiday Concert')).toBeInTheDocument();
      const todos = await ctx.bridge.query({
        op: 'listCalendarTodos',
        filter: { includeCompleted: true },
      });
      // Rescheduling the event must leave explicit linked Todo dueDate untouched
      expect(todos.find((t) => t.id === costumeTodo.id)?.dueDate).toBe('2026-12-10');
    });

    // Manage inline Linked Todos: check off existing, add undated + dated linked Todos
    expect(within(drawer).getByText('Send costume note')).toBeInTheDocument();
    await user.click(
      within(drawer).getByRole('checkbox', { name: /toggle send costume note/i })
    );
    await waitFor(() => {
      expect(within(drawer).getByTestId('inspector-linked-todo-progress')).toHaveTextContent('1/1');
    });

    const addTodoInput = within(drawer).getByLabelText(/add todo for this event/i);
    await user.type(addTodoInput, 'Buy stage tinsel{Enter}');
    await waitFor(() => {
      expect(within(drawer).getByText('Buy stage tinsel')).toBeInTheDocument();
      expect(within(drawer).getByTestId('inspector-linked-todo-progress')).toHaveTextContent('1/2');
    });
    // Undated linked Todo must NOT appear on Month grid
    expect(within(monthGrid).queryByText('Buy stage tinsel')).not.toBeInTheDocument();

    // Add dated linked Todo -> appears on Dec 19 on Month grid
    const todoDueInput = within(drawer).getByLabelText(/linked todo due date/i);
    await fireEvent.input(todoDueInput, { target: { value: '2026-12-19' } });
    await fireEvent.change(todoDueInput, { target: { value: '2026-12-19' } });
    await user.type(addTodoInput, 'Confirm mic check{Enter}');
    await waitFor(() => {
      expect(within(drawer).getByText('Confirm mic check')).toBeInTheDocument();
      const dec19Cell = monthGrid.querySelector(
        '[data-testid="calendar-day-cell"][data-date="2026-12-19"]'
      ) as HTMLElement;
      expect(within(dec19Cell).getByText('Confirm mic check')).toBeInTheDocument();
    });

    // Duplicate creates a new copy without duplicating linked Todos
    await user.click(within(drawer).getByRole('button', { name: /^duplicate$/i }));
    await waitFor(async () => {
      const events = await ctx.bridge.query({ op: 'listCalendarEvents' });
      expect(events.filter((e) => e.title === 'Winter Holiday Concert')).toHaveLength(2);
      // Selected duplicated event has 0 linked Todos
      expect(within(drawer).queryByText('Buy stage tinsel')).not.toBeInTheDocument();
    });

    // Close inspector and verify "More details..." in Quick Add promotes into an unsaved draft inspector
    await user.click(within(drawer).getByRole('button', { name: /close event inspector/i }));
    expect(screen.queryByTestId('calendar-event-inspector-drawer')).not.toBeInTheDocument();

    const eventsBeforeDraft = await ctx.bridge.query({ op: 'listCalendarEvents' });

    await user.click(within(monthGrid).getByRole('button', { name: /add event on 2026-12-22/i }));
    const quickAdd = await screen.findByTestId('calendar-quick-add-popover');
    await user.type(within(quickAdd).getByLabelText(/event title/i), 'Staff Holiday Brunch');
    await user.click(within(quickAdd).getByRole('button', { name: /more details/i }));

    const promotedDrawer = await screen.findByTestId('calendar-event-inspector-drawer');
    expect(within(promotedDrawer).getByLabelText(/event title/i)).toHaveValue(
      'Staff Holiday Brunch'
    );
    expect(within(promotedDrawer).getByLabelText(/start date/i)).toHaveValue('2026-12-22');
    expect(
      within(promotedDrawer).getByRole('button', { name: /^create event$/i })
    ).toBeInTheDocument();

    // Must NOT persist prematurely to vault.db before clicking Create Event
    const eventsWhileDraftOpen = await ctx.bridge.query({ op: 'listCalendarEvents' });
    expect(eventsWhileDraftOpen).toHaveLength(eventsBeforeDraft.length);
  });

  it('safely deletes events via InlineConfirmBanner (default keep-unlinked vs opt-in delete-linked) and navigates to Timetable from inspector', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarDeleteAndNavVault' });

    const eventKeep = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: { title: 'Science Fair', startDate: '2026-12-15', color: 'emerald' },
    });
    const keptTodo = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Order tri-fold boards', dueDate: '2026-12-11', eventId: eventKeep.id },
    });

    const eventCascade = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: { title: 'Field Trip', startDate: '2026-12-16', color: 'sky' },
    });
    const deletedTodo = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Collect bus slips', dueDate: '2026-12-12', eventId: eventCascade.id },
    });

    await openCalendar(user);
    const monthGrid = await screen.findByTestId('calendar-month-grid');

    // 1. Delete Science Fair with default (unchecked) -> keeps Todo standalone (eventId === null)
    await user.click(within(monthGrid).getByText('Science Fair'));
    let drawer = await screen.findByTestId('calendar-event-inspector-drawer');

    await user.click(within(drawer).getByRole('button', { name: /^delete event$/i }));
    const confirmKeep = await within(drawer).findByTestId('calendar-event-delete-confirm');
    expect(confirmKeep).toHaveTextContent(/1 linked todo/i);
    const deleteLinkedCheckbox1 = within(confirmKeep).getByTestId(
      'delete-linked-todos-checkbox'
    ) as HTMLInputElement;
    expect(deleteLinkedCheckbox1.checked).toBe(false);

    await user.click(within(confirmKeep).getByRole('button', { name: /^delete event$/i }));
    await waitFor(async () => {
      expect(screen.queryByTestId('calendar-event-inspector-drawer')).not.toBeInTheDocument();
      const todos = await ctx.bridge.query({ op: 'listCalendarTodos' });
      const surviving = todos.find((t) => t.id === keptTodo.id);
      expect(surviving).toBeDefined();
      expect(surviving?.eventId).toBeNull();
    });

    // 2. Open Field Trip, verify Open week in Timetable works, then return and delete WITH linked Todo opt-in
    await user.click(within(monthGrid).getByText('Field Trip'));
    drawer = await screen.findByTestId('calendar-event-inspector-drawer');

    await user.click(within(drawer).getByRole('button', { name: /open week in timetable/i }));
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: /^timetable$/i })).toBeInTheDocument();
      expect(screen.getByTestId('timetable-day-date')).toHaveTextContent('Wednesday, Dec 16, 2026');
    });

    // Return to Calendar and delete Field Trip WITH "Also delete 1 linked Todo" checked
    await openCalendar(user);
    await user.click(within(screen.getByTestId('calendar-month-grid')).getByText('Field Trip'));
    drawer = await screen.findByTestId('calendar-event-inspector-drawer');

    await user.click(within(drawer).getByRole('button', { name: /^delete event$/i }));
    const confirmCascade = await within(drawer).findByTestId('calendar-event-delete-confirm');
    const deleteLinkedCheckbox2 = within(confirmCascade).getByTestId(
      'delete-linked-todos-checkbox'
    ) as HTMLInputElement;
    await user.click(deleteLinkedCheckbox2);
    expect(deleteLinkedCheckbox2.checked).toBe(true);

    await user.click(within(confirmCascade).getByRole('button', { name: /^delete event$/i }));
    await waitFor(async () => {
      expect(screen.queryByTestId('calendar-event-inspector-drawer')).not.toBeInTheDocument();
      const todos = await ctx.bridge.query({ op: 'listCalendarTodos' });
      expect(todos.find((t) => t.id === deletedTodo.id)).toBeUndefined();
    });
  });

  it('supports bidirectional cross-navigation helpers openCalendarForEvent(eventId) and openTimetableForDate(isoDate)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const ctx = await createTestVault({ vaultName: 'CalendarCrossNavVault' });
    const springTrip = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Spring Botanical Trip',
        startDate: '2027-05-14',
        endDate: '2027-05-14',
        color: 'emerald',
      },
    });

    const store = new VaultStore(ctx.vault, ctx.shell);
    await store.initialize();

    // Start in Timetable on a December week
    await store.openTimetableForDate('2026-12-18');
    expect(store.navSelection).toEqual({ kind: 'timetable' });
    expect(store.timetable.displayedWeekStart).toBe('2026-12-14');

    // Cross-navigate directly to the May 2027 Calendar Event -> clears stale non-matching search, jumps to May 2027 + opens inspector
    store.calendar.setSearchQuery('unrelated-filter');
    await store.openCalendarForEvent(springTrip.id);
    expect(store.navSelection).toEqual({ kind: 'calendar' });
    expect(store.calendar.viewMode).toBe('month');
    expect(store.calendar.displayedMonth).toBe('2027-05');
    expect(store.calendar.searchQuery).toBe('');
    expect(store.calendar.selectedEvent?.id).toBe(springTrip.id);
  });

  it('preserves Saved badge and unsaved local edits across live sync, updates subsequent drafts cleanly, and keeps inspector open when Escape dismisses the month jump picker', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarInspectorRegressionVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const event = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Winter Assembly',
        startDate: '2026-12-15',
        color: 'sky',
        notes: 'Initial note',
      },
    });

    await openCalendar(user);
    const monthGrid = await screen.findByTestId('calendar-month-grid');

    // Open event inspector, save an edit, and verify "Saved" badge persists after syncSnapshot
    await user.click(within(monthGrid).getByText('Winter Assembly'));
    const drawer = await screen.findByTestId('calendar-event-inspector-drawer');
    const titleInput = within(drawer).getByLabelText(/event title/i);
    await user.clear(titleInput);
    await user.type(titleInput, 'Winter Choir Assembly');
    await user.click(within(drawer).getByRole('button', { name: /save changes/i }));

    await waitFor(() => {
      expect(within(drawer).getByText('Saved')).toBeInTheDocument();
    });

    // Opening month/year jump picker while inspector is open and pressing Escape closes ONLY the picker
    await user.click(screen.getByRole('button', { name: /jump to month or year/i }));
    expect(await screen.findByTestId('calendar-month-jump-popover')).toBeInTheDocument();
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('calendar-month-jump-popover')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('calendar-event-inspector-drawer')).toBeInTheDocument();

    // Start editing notes locally (unsaved) -> external write must NOT clobber local unsaved edits
    const notesInput = within(drawer).getByLabelText(/notes/i);
    await user.clear(notesInput);
    await user.type(notesInput, 'Unsaved local draft note');

    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });
      await externalClient.mutate({
        op: 'updateCalendarEvent',
        input: {
          id: event.id,
          notes: 'External note overwrite attempt',
        },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();
    // Wait for snapshot refresh to settle and confirm local edits survived
    await waitFor(async () => {
      const latest = await ctx.bridge.query({ op: 'listCalendarEvents' });
      expect(latest.find((e) => e.id === event.id)?.notes).toBe('External note overwrite attempt');
    });
    expect(within(drawer).getByLabelText(/notes/i)).toHaveValue('Unsaved local draft note');

    // Close inspector, open Quick Add on Dec 16 -> More details (unsaved draft) -> open Quick Add on Dec 22 -> More details
    // Verify second draft updates startDate/endDate cleanly and cancelling persists nothing
    await user.click(within(drawer).getByRole('button', { name: /close event inspector/i }));

    await user.click(within(monthGrid).getByRole('button', { name: /add event on 2026-12-16/i }));
    let quickAdd = await screen.findByTestId('calendar-quick-add-popover');
    await user.type(within(quickAdd).getByLabelText(/event title/i), 'First Draft Event');
    await user.click(within(quickAdd).getByRole('button', { name: /more details/i }));

    const draftDrawer = await screen.findByTestId('calendar-event-inspector-drawer');
    expect(within(draftDrawer).getByLabelText(/event title/i)).toHaveValue('First Draft Event');
    expect(within(draftDrawer).getByLabelText(/start date/i)).toHaveValue('2026-12-16');

    // Without closing the first draft, open Quick Add on Dec 22 and promote a second draft
    await user.click(within(monthGrid).getByRole('button', { name: /add event on 2026-12-22/i }));
    quickAdd = await screen.findByTestId('calendar-quick-add-popover');
    await user.type(within(quickAdd).getByLabelText(/event title/i), 'Second Draft Event');
    await user.click(within(quickAdd).getByRole('button', { name: /more details/i }));

    await waitFor(() => {
      expect(within(draftDrawer).getByLabelText(/event title/i)).toHaveValue('Second Draft Event');
      expect(within(draftDrawer).getByLabelText(/start date/i)).toHaveValue('2026-12-22');
      expect(within(draftDrawer).getByLabelText(/end date/i)).toHaveValue('2026-12-22');
    });

    // Escape closes draft without persisting either draft to vault.db
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('calendar-event-inspector-drawer')).not.toBeInTheDocument();
    });
    const finalEvents = await ctx.bridge.query({ op: 'listCalendarEvents' });
    expect(finalEvents).toHaveLength(1);
    expect(finalEvents[0].id).toBe(event.id);
  });
});
