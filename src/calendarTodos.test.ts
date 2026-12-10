import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function openCalendar(user: ReturnType<typeof userEvent.setup>) {
  const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
  await user.click(within(nav).getByRole('button', { name: /calendar/i }));
  return screen.findByTestId('calendar-workspace');
}

describe('Calendar Todos — inline capture, grouping, reorder, undo toast, inspector, responsive rail & live sync', () => {
  it('shows empty prompt, captures undated/dated/event-linked Todos inline with Enter, groups into Overdue/Upcoming/No Date, and opens Event inspector from linked event chip', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarTodosCaptureVault' });

    const performance = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-18',
        color: 'amber',
      },
    });

    await openCalendar(user);

    const rail = await screen.findByTestId('calendar-todos-rail');
    expect(within(rail).getByText(/no todos yet/i)).toBeInTheDocument();

    const quickAddInput = within(rail).getByPlaceholderText(/add a todo/i);

    // 1. Capture an undated standalone Todo with Enter (zero modal)
    await user.click(quickAddInput);
    await user.type(quickAddInput, 'Fix broken easel{Enter}');

    await waitFor(() => {
      const noDateGroup = within(rail).getByTestId('todos-group-no-date');
      expect(within(noDateGroup).getByText('Fix broken easel')).toBeInTheDocument();
    });
    expect(quickAddInput).toHaveValue('');
    // Undated Todo must not appear on the Month grid
    expect(
      within(screen.getByTestId('calendar-month-grid')).queryByText('Fix broken easel')
    ).not.toBeInTheDocument();

    // 2. Capture an overdue dated Todo via the compact due-date chip + Enter
    await user.click(within(rail).getByRole('button', { name: /set due date/i }));
    const dueDateInput = within(rail).getByLabelText(/new todo due date/i);
    await fireEvent.input(dueDateInput, { target: { value: '2026-12-07' } });
    await user.click(quickAddInput);
    await user.type(quickAddInput, 'Submit report card comments{Enter}');

    await waitFor(() => {
      const overdueGroup = within(rail).getByTestId('todos-group-overdue');
      expect(within(overdueGroup).getByText('Submit report card comments')).toBeInTheDocument();
      expect(within(overdueGroup).getByText('Dec 7')).toBeInTheDocument();
    });

    // 3. Capture an upcoming dated Todo via due-date chip + Enter
    await user.click(within(rail).getByRole('button', { name: /set due date/i }));
    const upcomingDateInput = within(rail).getByLabelText(/new todo due date/i);
    await fireEvent.input(upcomingDateInput, { target: { value: '2026-12-12' } });
    await user.click(quickAddInput);
    await user.type(quickAddInput, 'Order class snacks{Enter}');

    await waitFor(() => {
      const upcomingGroup = within(rail).getByTestId('todos-group-upcoming');
      expect(within(upcomingGroup).getByText('Order class snacks')).toBeInTheDocument();
      expect(within(upcomingGroup).getByText('Dec 12')).toBeInTheDocument();
    });
    // Dated Todo appears on its due date cell in Month grid
    const dec12Cell = screen
      .getByTestId('calendar-month-grid')
      .querySelector('[data-testid="calendar-day-cell"][data-date="2026-12-12"]') as HTMLElement;
    expect(within(dec12Cell).getByText('Order class snacks')).toBeInTheDocument();

    // 4. Capture an undated event-linked Todo via compact linked-event chip + Enter
    await user.click(within(rail).getByRole('button', { name: /link calendar event/i }));
    const eventSelect = within(rail).getByLabelText(/link todo to calendar event/i);
    await user.selectOptions(eventSelect, performance.id);
    await user.click(quickAddInput);
    await user.type(quickAddInput, 'Buy stage tinsel{Enter}');

    await waitFor(() => {
      const noDateGroup = within(rail).getByTestId('todos-group-no-date');
      expect(within(noDateGroup).getByText('Buy stage tinsel')).toBeInTheDocument();
      expect(
        within(noDateGroup).getByRole('button', { name: /christmas performance/i })
      ).toBeInTheDocument();
    });

    // Undated event-linked Todo never auto-inherits the event's Dec 18 date onto the Month grid
    const dec18Cell = screen
      .getByTestId('calendar-month-grid')
      .querySelector('[data-testid="calendar-day-cell"][data-date="2026-12-18"]') as HTMLElement;
    expect(within(dec18Cell).queryByText('Buy stage tinsel')).not.toBeInTheDocument();

    // Verify group vertical ordering: Overdue -> Upcoming -> No Date
    const groups = within(rail).getAllByTestId(/^todos-group-/);
    expect(groups.map((el) => el.getAttribute('data-testid'))).toEqual([
      'todos-group-overdue',
      'todos-group-upcoming',
      'todos-group-no-date',
    ]);

    // Clicking linked event chip opens the Calendar Event inspector (not Todo inspector)
    const noDateGroup = within(rail).getByTestId('todos-group-no-date');
    await user.click(within(noDateGroup).getByRole('button', { name: /christmas performance/i }));
    const eventInspector = await screen.findByTestId('calendar-event-inspector-drawer');
    expect(within(eventInspector).getByLabelText(/event title/i)).toHaveValue(
      'Christmas Performance'
    );
  });

  it('persists manual drag-reorder in No Date and same-day Upcoming ties, and manages collapsed Completed disclosure (uncheck, delete, Clear completed)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarTodosReorderVault' });

    // Seed same-day Upcoming ties (Dec 10) + later Upcoming item (Dec 14)
    const dec10First = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Confirm bus driver', dueDate: '2026-12-10' },
    });
    const dec10Second = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Print permission slips', dueDate: '2026-12-10' },
    });
    const dec14Item = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Pack field trip snacks', dueDate: '2026-12-14' },
    });

    // Seed No Date items
    const noDateA = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Order dry-erase markers' },
    });
    const noDateB = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Organize art bin' },
    });
    const noDateC = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Fix laminator jam' },
    });

    // Seed 3 completed Todos
    const done1 = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Send welcome email' },
    });
    const done2 = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Order glue sticks' },
    });
    const done3 = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Return library cart' },
    });
    for (const item of [done1, done2, done3]) {
      await ctx.bridge.mutate({
        op: 'setCalendarTodoCompleted',
        input: { id: item.id, completed: true },
      });
    }

    await openCalendar(user);
    const rail = await screen.findByTestId('calendar-todos-rail');

    // 1. Reorder No Date items via drag-and-drop: drag noDateC onto noDateA -> [C, A, B]
    const noDateGroup = within(rail).getByTestId('todos-group-no-date');
    const getNoDateTitles = () =>
      within(noDateGroup)
        .getAllByTestId('calendar-todo-item')
        .map((el) => el.getAttribute('data-todo-id'));

    expect(getNoDateTitles()).toEqual([noDateA.id, noDateB.id, noDateC.id]);

    const itemC = noDateGroup.querySelector(`[data-todo-id="${noDateC.id}"]`) as HTMLElement;
    const itemA = noDateGroup.querySelector(`[data-todo-id="${noDateA.id}"]`) as HTMLElement;
    await fireEvent.dragStart(itemC);
    await fireEvent.dragOver(itemA);
    await fireEvent.drop(itemA);
    await fireEvent.dragEnd(itemC);

    await waitFor(() => {
      expect(getNoDateTitles()).toEqual([noDateC.id, noDateA.id, noDateB.id]);
    });

    // Verify persistence in Rust Vault
    const persistedAfterNoDate = await ctx.bridge.query({
      op: 'listCalendarTodos',
      filter: { includeCompleted: false, undatedOnly: true },
    });
    expect(persistedAfterNoDate.map((t) => t.id)).toEqual([noDateC.id, noDateA.id, noDateB.id]);

    // 2. Reorder same-day tie in Upcoming (Dec 10): drag dec10Second onto dec10First
    const upcomingGroup = within(rail).getByTestId('todos-group-upcoming');
    const getUpcomingIds = () =>
      within(upcomingGroup)
        .getAllByTestId('calendar-todo-item')
        .map((el) => el.getAttribute('data-todo-id'));

    expect(getUpcomingIds()).toEqual([dec10First.id, dec10Second.id, dec14Item.id]);

    const secondEl = upcomingGroup.querySelector(`[data-todo-id="${dec10Second.id}"]`) as HTMLElement;
    const firstEl = upcomingGroup.querySelector(`[data-todo-id="${dec10First.id}"]`) as HTMLElement;
    await fireEvent.dragStart(secondEl);
    await fireEvent.dragOver(firstEl);
    await fireEvent.drop(firstEl);
    await fireEvent.dragEnd(secondEl);

    await waitFor(() => {
      expect(getUpcomingIds()).toEqual([dec10Second.id, dec10First.id, dec14Item.id]);
    });

    // Verify cross-date drag (Dec 10 onto Dec 14) is ignored and date ordering stays intact
    const dec14El = upcomingGroup.querySelector(`[data-todo-id="${dec14Item.id}"]`) as HTMLElement;
    await fireEvent.dragStart(secondEl);
    await fireEvent.dragOver(dec14El);
    await fireEvent.drop(dec14El);
    await fireEvent.dragEnd(secondEl);
    expect(getUpcomingIds()).toEqual([dec10Second.id, dec10First.id, dec14Item.id]);

    // Verify same-day tie order persisted in Rust Vault
    const persistedUpcoming = await ctx.bridge.query({
      op: 'listCalendarTodos',
      filter: { includeCompleted: false, dueBefore: '2026-12-10', dueAfter: '2026-12-10' },
    });
    expect(persistedUpcoming.map((t) => t.id)).toEqual([dec10Second.id, dec10First.id]);

    // 3. Completed (3) disclosure is collapsed by default
    const completedToggle = within(rail).getByRole('button', { name: /completed \(3\)/i });
    expect(completedToggle).toHaveAttribute('aria-expanded', 'false');
    expect(within(rail).queryByText('Send welcome email')).not.toBeInTheDocument();

    // Expand Completed (3)
    await user.click(completedToggle);
    expect(completedToggle).toHaveAttribute('aria-expanded', 'true');
    const completedGroup = within(rail).getByTestId('todos-group-completed');
    expect(within(completedGroup).getByText('Send welcome email')).toBeInTheDocument();
    expect(within(completedGroup).getByText('Order glue sticks')).toBeInTheDocument();
    expect(within(completedGroup).getByText('Return library cart')).toBeInTheDocument();

    // Uncheck "Send welcome email" -> returns to No Date open list, Completed drops to (2)
    await user.click(
      within(completedGroup).getByRole('checkbox', { name: /reopen send welcome email/i })
    );
    await waitFor(() => {
      expect(within(noDateGroup).getByText('Send welcome email')).toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: /completed \(2\)/i })).toBeInTheDocument();
    });

    // Individual delete on "Order glue sticks" -> removed, Completed drops to (1)
    await user.click(
      within(completedGroup).getByRole('button', { name: /delete order glue sticks/i })
    );
    await waitFor(() => {
      expect(within(completedGroup).queryByText('Order glue sticks')).not.toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: /completed \(1\)/i })).toBeInTheDocument();
    });

    // Click "Clear completed" -> deletes remaining completed Todo from Rust Vault
    await user.click(within(rail).getByRole('button', { name: /clear completed/i }));
    await waitFor(() => {
      expect(within(rail).queryByTestId('todos-group-completed')).not.toBeInTheDocument();
    });

    const remainingAll = await ctx.bridge.query({
      op: 'listCalendarTodos',
      filter: { includeCompleted: true },
    });
    expect(remainingAll.filter((t) => t.completedAt !== null)).toHaveLength(0);
    expect(remainingAll.some((t) => t.title === 'Send welcome email')).toBe(true);
  });

  it('synchronizes completion toggle with aria-live announcement and reversible undo toast across Todos rail, Month grid, and Event inspector, plus grid visibility toggle', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarTodoUndoVault' });

    const performance = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-18',
        color: 'amber',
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

    await openCalendar(user);
    const workspace = screen.getByTestId('calendar-workspace');
    const rail = screen.getByTestId('calendar-todos-rail');
    const monthGrid = screen.getByTestId('calendar-month-grid');
    const liveRegion = within(workspace).getByRole('status');

    // 1. Toggle completion from the Todos rail -> moves to Completed, announces, shows undo toast
    await user.click(within(rail).getByRole('checkbox', { name: /complete send costume note/i }));

    await waitFor(() => {
      expect(within(rail).getByRole('button', { name: /completed \(1\)/i })).toBeInTheDocument();
      expect(within(monthGrid).queryByText('Send costume note')).not.toBeInTheDocument();
      expect(liveRegion).toHaveTextContent(/completed "send costume note"/i);
    });

    const undoToast1 = await screen.findByTestId('calendar-todo-undo-toast');
    expect(undoToast1).toHaveTextContent(/send costume note/i);
    await user.click(within(undoToast1).getByRole('button', { name: /undo/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('calendar-todo-undo-toast')).not.toBeInTheDocument();
      expect(within(rail).queryByTestId('todos-group-completed')).not.toBeInTheDocument();
      expect(within(monthGrid).getByText('Send costume note')).toBeInTheDocument();
      expect(liveRegion).toHaveTextContent(/restored "send costume note"/i);
    });

    // 2. Toggle "Todos on grid" hides from Month grid while keeping visible in Todos rail
    const todosOnGridBtn = screen.getByRole('button', { name: /todos on grid/i });
    await user.click(todosOnGridBtn);
    expect(within(monthGrid).queryByText('Send costume note')).not.toBeInTheDocument();
    expect(within(rail).getByText('Send costume note')).toBeInTheDocument();
    await user.click(todosOnGridBtn);
    expect(within(monthGrid).getByText('Send costume note')).toBeInTheDocument();

    // 3. Toggle completion from the Month grid -> updates rail, announces, shows undo toast -> Undo restores
    const dec10Cell = monthGrid.querySelector(
      '[data-testid="calendar-day-cell"][data-date="2026-12-10"]'
    ) as HTMLElement;
    await user.click(
      within(dec10Cell).getByRole('checkbox', { name: /complete send costume note/i })
    );

    await waitFor(() => {
      expect(within(monthGrid).queryByText('Send costume note')).not.toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: /completed \(1\)/i })).toBeInTheDocument();
      expect(liveRegion).toHaveTextContent(/completed "send costume note"/i);
    });

    const undoToast2 = await screen.findByTestId('calendar-todo-undo-toast');
    await user.click(within(undoToast2).getByRole('button', { name: /undo/i }));

    await waitFor(() => {
      expect(within(monthGrid).getByText('Send costume note')).toBeInTheDocument();
      expect(within(rail).queryByTestId('todos-group-completed')).not.toBeInTheDocument();
    });

    // 4. Toggle completion from the Calendar Event inspector -> same undo toast & announcement -> Undo restores
    await user.click(within(monthGrid).getByText('Christmas Performance'));
    const eventInspector = await screen.findByTestId('calendar-event-inspector-drawer');
    await user.click(
      within(eventInspector).getByRole('checkbox', { name: /toggle send costume note/i })
    );

    await waitFor(() => {
      expect(within(eventInspector).getByTestId('inspector-linked-todo-progress')).toHaveTextContent(
        '1/1'
      );
      expect(liveRegion).toHaveTextContent(/completed "send costume note"/i);
    });

    const undoToast3 = await screen.findByTestId('calendar-todo-undo-toast');
    await user.click(within(undoToast3).getByRole('button', { name: /undo/i }));

    await waitFor(() => {
      expect(within(eventInspector).getByTestId('inspector-linked-todo-progress')).toHaveTextContent(
        '0/1'
      );
      expect(within(monthGrid).getByText('Send costume note')).toBeInTheDocument();
    });
  });

  it('opens right-edge Todo inspector from row body, edits title/completion/dueDate/eventId/notes, preserves undated linked invariant, jumps to linked event, and deletes Todo', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarTodoInspectorVault' });

    const performance = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Christmas Performance',
        startDate: '2026-12-18',
        color: 'amber',
      },
    });
    const todo = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Buy stage tinsel',
      },
    });

    await openCalendar(user);
    const rail = await screen.findByTestId('calendar-todos-rail');
    const monthGrid = screen.getByTestId('calendar-month-grid');

    // Click row body -> opens right-edge Todo inspector drawer
    await user.click(within(rail).getByRole('button', { name: 'Buy stage tinsel' }));
    const inspector = await screen.findByTestId('calendar-todo-inspector-drawer');
    expect(inspector.className).toContain('lv-drawer-right-enter');

    // Edit title, link to Christmas Performance (leaving dueDate blank!), and add notes
    const titleInput = within(inspector).getByLabelText(/todo title/i);
    await user.clear(titleInput);
    await user.type(titleInput, 'Buy gold stage tinsel');

    const eventSelect = within(inspector).getByLabelText(/linked calendar event/i);
    await user.selectOptions(eventSelect, performance.id);

    const notesInput = within(inspector).getByLabelText(/notes/i);
    await user.type(notesInput, '2 packs from craft shop');

    await user.click(within(inspector).getByRole('button', { name: /save changes/i }));

    await waitFor(() => {
      const noDateGroup = within(rail).getByTestId('todos-group-no-date');
      expect(within(noDateGroup).getByText('Buy gold stage tinsel')).toBeInTheDocument();
    });

    // Undated linked Todo must NOT auto-inherit Dec 18 onto the Month grid
    const dec18Cell = monthGrid.querySelector(
      '[data-testid="calendar-day-cell"][data-date="2026-12-18"]'
    ) as HTMLElement;
    expect(within(dec18Cell).queryByText('Buy gold stage tinsel')).not.toBeInTheDocument();

    // Jump to linked event directly from Todo inspector -> opens Event inspector
    await user.click(within(inspector).getByRole('button', { name: /open event/i }));
    const eventInspector = await screen.findByTestId('calendar-event-inspector-drawer');
    expect(within(eventInspector).getByLabelText(/event title/i)).toHaveValue(
      'Christmas Performance'
    );
    expect(screen.queryByTestId('calendar-todo-inspector-drawer')).not.toBeInTheDocument();

    // Re-open Todo inspector by clicking the linked Todo inside Event inspector
    await user.click(within(eventInspector).getByRole('button', { name: 'Buy gold stage tinsel' }));
    const inspectorAgain = await screen.findByTestId('calendar-todo-inspector-drawer');

    // Set explicit dueDate -> save -> appears on Dec 11 cell
    const dueDateInput = within(inspectorAgain).getByLabelText(/due date/i);
    await fireEvent.input(dueDateInput, { target: { value: '2026-12-11' } });
    await user.click(within(inspectorAgain).getByRole('button', { name: /save changes/i }));

    const dec11Cell = monthGrid.querySelector(
      '[data-testid="calendar-day-cell"][data-date="2026-12-11"]'
    ) as HTMLElement;
    await waitFor(() => {
      expect(within(dec11Cell).getByText('Buy gold stage tinsel')).toBeInTheDocument();
    });

    // Clear dueDate and clear event link -> save -> moves back to No Date & unlinked
    await user.click(within(inspectorAgain).getByRole('button', { name: /clear due date/i }));
    await user.click(within(inspectorAgain).getByRole('button', { name: /clear event/i }));
    await user.click(within(inspectorAgain).getByRole('button', { name: /save changes/i }));

    await waitFor(() => {
      expect(within(dec11Cell).queryByText('Buy gold stage tinsel')).not.toBeInTheDocument();
      const noDateGroup = within(rail).getByTestId('todos-group-no-date');
      expect(within(noDateGroup).getByText('Buy gold stage tinsel')).toBeInTheDocument();
      expect(
        within(noDateGroup).queryByTestId('todo-linked-event-chip')
      ).not.toBeInTheDocument();
    });

    // Toggle completion directly inside Todo inspector
    await user.click(
      within(inspectorAgain).getByRole('checkbox', { name: /mark todo completed/i })
    );
    await waitFor(() => {
      expect(within(rail).getByRole('button', { name: /completed \(1\)/i })).toBeInTheDocument();
    });

    // Delete Todo via inline confirmation inside Todo inspector
    await user.click(within(inspectorAgain).getByRole('button', { name: /delete todo/i }));
    const confirmBanner = await within(inspectorAgain).findByTestId('calendar-todo-delete-confirm');
    await user.click(within(confirmBanner).getByRole('button', { name: /^delete todo$/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('calendar-todo-inspector-drawer')).not.toBeInTheDocument();
    });

    const persisted = await ctx.bridge.query({
      op: 'listCalendarTodos',
      filter: { includeCompleted: true },
    });
    expect(persisted.find((item) => item.id === todo.id)).toBeUndefined();
  });

  it('auto-collapses the Todos rail below 1024px container width into a toggleable slide-over drawer and restores docked rail above 1024px', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const resizeCallbacks = new Set<ResizeObserverCallback>();
    const observedElements = new Map<ResizeObserverCallback, Element>();
    class MockResizeObserver implements ResizeObserver {
      private readonly cb: ResizeObserverCallback;
      constructor(cb: ResizeObserverCallback) {
        this.cb = cb;
        resizeCallbacks.add(cb);
      }
      observe(target: Element) {
        observedElements.set(this.cb, target);
      }
      unobserve() {}
      disconnect() {
        resizeCallbacks.delete(this.cb);
        observedElements.delete(this.cb);
      }
    }
    vi.stubGlobal('ResizeObserver', MockResizeObserver);

    function emitContainerWidth(width: number) {
      for (const cb of resizeCallbacks) {
        const target = observedElements.get(cb);
        if (!target) {
          continue;
        }
        cb(
          [
            {
              target,
              contentRect: {
                width,
                height: 800,
                top: 0,
                left: 0,
                bottom: 800,
                right: width,
                x: 0,
                y: 0,
                toJSON: () => ({}),
              },
            } as ResizeObserverEntry,
          ],
          {} as ResizeObserver
        );
      }
    }

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarResponsiveRailVault' });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Prepare classroom labels' },
    });

    await openCalendar(user);

    // Desktop width (>= 1024px): docked rail open by default
    emitContainerWidth(1200);
    await waitFor(() => {
      const rail = screen.getByTestId('calendar-todos-rail');
      expect(rail).toHaveAttribute('data-presentation', 'rail');
    });

    // Shrink below 1024px -> auto-collapses so Month grid stays uncramped
    emitContainerWidth(900);
    await waitFor(() => {
      expect(screen.queryByTestId('calendar-todos-rail')).not.toBeInTheDocument();
    });

    // Click header Todos rail toggle -> opens as slide-over drawer
    await user.click(screen.getByRole('button', { name: /toggle todos rail/i }));
    const drawerRail = await screen.findByTestId('calendar-todos-rail');
    expect(drawerRail).toHaveAttribute('data-presentation', 'drawer');
    expect(drawerRail.className).toContain('lv-drawer-right-enter');
    expect(within(drawerRail).getByText('Prepare classroom labels')).toBeInTheDocument();

    // Pressing Escape dismisses the slide-over Todos drawer
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('calendar-todos-rail')).not.toBeInTheDocument();
    });

    // Widen back to >= 1024px -> restores docked rail presentation
    emitContainerWidth(1200);
    await waitFor(() => {
      const rail = screen.getByTestId('calendar-todos-rail');
      expect(rail).toHaveAttribute('data-presentation', 'rail');
    });
  });

  it('refreshes Todos live from external vault.db writes without losing quick-add draft text and syncs or closes open Todo inspector cleanly', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarTodoLiveSyncVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const existingTodo = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Draft newsletter', notes: 'Initial draft' },
    });

    await openCalendar(user);
    const rail = await screen.findByTestId('calendar-todos-rail');

    // User starts typing in quick-add composer and opens inspector on existingTodo
    const quickInput = within(rail).getByPlaceholderText(/add a todo/i);
    await user.type(quickInput, 'Call art supplier');
    await user.click(within(rail).getByRole('button', { name: 'Draft newsletter' }));
    const inspector = await screen.findByTestId('calendar-todo-inspector-drawer');
    expect(within(inspector).getByLabelText(/todo title/i)).toHaveValue('Draft newsletter');

    // External process (simulating lesson-vault-mcp) updates existingTodo and adds a new overdue Todo
    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });

      await externalClient.mutate({
        op: 'updateCalendarTodo',
        input: {
          id: existingTodo.id,
          title: 'Finalize winter newsletter',
          notes: 'Updated externally via MCP',
        },
      });
      await externalClient.mutate({
        op: 'createCalendarTodo',
        input: {
          title: 'Approve bus invoice',
          dueDate: '2026-12-08',
        },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();

    // Live refresh updates open inspector (clean fields) and adds external overdue Todo while keeping quick-add draft intact
    await waitFor(() => {
      expect(within(inspector).getByLabelText(/todo title/i)).toHaveValue(
        'Finalize winter newsletter'
      );
      expect(within(inspector).getByLabelText(/notes/i)).toHaveValue(
        'Updated externally via MCP'
      );
      expect(within(rail).getByText('Approve bus invoice')).toBeInTheDocument();
    });
    expect(quickInput).toHaveValue('Call art supplier');

    // External deletion of the currently inspected Todo closes the inspector cleanly without error
    const externalDeleter = new StdioVaultClient();
    try {
      await externalDeleter.resetSession();
      await externalDeleter.session({ op: 'openVault', path: vaultRoot });
      await externalDeleter.mutate({
        op: 'deleteCalendarTodo',
        id: existingTodo.id,
      });
    } finally {
      await externalDeleter.close();
    }

    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(screen.queryByTestId('calendar-todo-inspector-drawer')).not.toBeInTheDocument();
    });
    expect(quickInput).toHaveValue('Call art supplier');
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('clears stale quick-add event link after external event deletion and hides Clear completed while search is active', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'CalendarTodoEdgeCasesVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const concert = await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Winter Concert',
        startDate: '2026-12-18',
        color: 'amber',
      },
    });
    const doneAlpha = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Completed alpha task' },
    });
    const doneBeta = await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: { title: 'Completed beta task' },
    });
    await ctx.bridge.mutate({
      op: 'setCalendarTodoCompleted',
      input: { id: doneAlpha.id, completed: true },
    });
    await ctx.bridge.mutate({
      op: 'setCalendarTodoCompleted',
      input: { id: doneBeta.id, completed: true },
    });

    await openCalendar(user);
    const rail = await screen.findByTestId('calendar-todos-rail');

    // 1. Link concert in quick-add bar, then externally delete concert -> submitting Todo succeeds as standalone
    await user.click(within(rail).getByRole('button', { name: /link calendar event/i }));
    const eventSelect = within(rail).getByLabelText(/link todo to calendar event/i);
    await user.selectOptions(eventSelect, concert.id);

    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });
      await externalClient.mutate({
        op: 'deleteCalendarEvent',
        input: { id: concert.id, deleteLinkedTodos: false },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();
    await waitFor(() => {
      expect(within(rail).queryByText('Winter Concert')).not.toBeInTheDocument();
    });

    const quickInput = within(rail).getByPlaceholderText(/add a todo/i);
    await user.type(quickInput, 'Order extra chairs{Enter}');

    await waitFor(() => {
      expect(within(rail).getByText('Order extra chairs')).toBeInTheDocument();
    });
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    const persistedTodos = await ctx.bridge.query({
      op: 'listCalendarTodos',
      filter: { includeCompleted: true },
    });
    const createdTodo = persistedTodos.find((t) => t.title === 'Order extra chairs');
    expect(createdTodo).toBeDefined();
    expect(createdTodo?.eventId).toBeNull();

    // 2. While search filter is active, expanding Completed hides "Clear completed" to protect hidden completed Todos
    const searchInput = screen.getByRole('searchbox', { name: /search calendar/i });
    await user.type(searchInput, 'alpha');

    const filteredCompletedToggle = within(rail).getByRole('button', { name: /completed \(1\)/i });
    await user.click(filteredCompletedToggle);
    expect(within(rail).getByText('Completed alpha task')).toBeInTheDocument();
    expect(
      within(rail).queryByRole('button', { name: /clear completed/i })
    ).not.toBeInTheDocument();

    // Clearing search restores "Clear completed" and shows both completed Todos
    await user.click(screen.getByRole('button', { name: /clear search/i }));
    expect(within(rail).getByRole('button', { name: /completed \(2\)/i })).toBeInTheDocument();
    expect(within(rail).getByRole('button', { name: /clear completed/i })).toBeInTheDocument();
  });
});
