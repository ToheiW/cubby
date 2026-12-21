import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  CalendarEvent,
  CalendarSelectedItem,
  CalendarTodo,
  CalendarViewMode,
  CreateCalendarEventInput,
  CreateCalendarTodoInput,
  DeleteCalendarEventInput,
  UpdateCalendarEventInput,
  UpdateCalendarTodoInput,
} from '$lib/types';
import {
  formatMonthYearLabel,
  getCurrentMonthKey,
  getMonthDateRange,
  isValidMonthKey,
  monthKeyFromIsoDate,
  shiftMonthKey,
} from '$lib/utils/calendarDate';
import {
  buildMonthGridLayout,
  groupUpcomingEventsByMonth,
  type CalendarGridWeekLayout,
  type UpcomingEventMonthGroup,
} from '$lib/utils/calendarGrid';
import { getTodayIsoDate } from '$lib/utils/timetableDate';

export interface CalendarQuickAddState {
  startDate: string;
  endDate: string;
  triggerKey: string;
  anchor?: HTMLElement | null;
}

export interface CalendarDayOverflowState {
  isoDate: string;
  triggerKey: string;
  anchor?: HTMLElement | null;
}

export interface CalendarDraftEventInput {
  title: string;
  startDate: string;
  endDate: string;
  startTime: string;
  endTime: string;
  color: string;
  notes: string;
}

export interface CalendarDraftEvent extends CalendarDraftEventInput {
  token: number;
}

export interface CalendarTodoUndoToast {
  todoId: string;
  title: string;
  completed: boolean;
  previousCompleted: boolean;
}

export interface CalendarStoreDeps {
  vault: VaultClient;
  syncSnapshot: () => Promise<void>;
  getVaultGeneration: () => number;
  openCalendarNav: () => Promise<void>;
  openTimetableForDate: (isoDate: string) => Promise<void>;
}

export class CalendarStore {
  events = $state<CalendarEvent[]>([]);
  todos = $state<CalendarTodo[]>([]);
  displayedMonth = $state<string>(getCurrentMonthKey());
  viewMode = $state<CalendarViewMode>('month');
  searchQuery = $state<string>('');
  showTodosOnGrid = $state<boolean>(true);
  todosRailOpen = $state<boolean>(true);
  todosRailCompact = $state<boolean>(false);
  selectedItem = $state<CalendarSelectedItem | null>(null);
  draftEvent = $state<CalendarDraftEvent | null>(null);
  quickAddPopover = $state<CalendarQuickAddState | null>(null);
  dayOverflowPopover = $state<CalendarDayOverflowState | null>(null);
  statusAnnouncement = $state<string>('');
  todoUndoToast = $state<CalendarTodoUndoToast | null>(null);
  errorMessage = $state<string | null>(null);
  isMutating = $state<boolean>(false);
  externalSyncCounter = $state(0);
  todoComposerFocusToken = $state(0);

  private todoUndoTimer: ReturnType<typeof setTimeout> | null = null;
  private desktopTodosRailOpen = true;
  private nextDraftToken = 0;

  monthRange = $derived(getMonthDateRange(this.displayedMonth));
  monthLabel = $derived(formatMonthYearLabel(this.displayedMonth));

  normalizedSearchQuery = $derived(this.searchQuery.trim().toLowerCase());

  eventsById = $derived.by(() => {
    const map = new Map<string, CalendarEvent>();
    for (const event of this.events) {
      map.set(event.id, event);
    }
    return map;
  });

  sortedEvents = $derived(
    [...this.events].sort(
      (a, b) => a.startDate.localeCompare(b.startDate) || a.title.localeCompare(b.title)
    )
  );

  filteredEvents = $derived.by(() => {
    const query = this.normalizedSearchQuery;
    if (!query) {
      return this.events;
    }
    return this.events.filter((event) => this.eventMatchesSearch(event, query));
  });

  filteredTodos = $derived.by(() => {
    const query = this.normalizedSearchQuery;
    if (!query) {
      return this.todos;
    }
    return this.todos.filter((todo) => {
      if (todo.title.toLowerCase().includes(query)) {
        return true;
      }
      if (todo.notes && todo.notes.toLowerCase().includes(query)) {
        return true;
      }
      if (todo.eventId) {
        const linked = this.eventsById.get(todo.eventId);
        if (linked && linked.title.toLowerCase().includes(query)) {
          return true;
        }
      }
      return false;
    });
  });

  todosByEventId = $derived.by(() => {
    const map = new Map<string, CalendarTodo[]>();
    for (const todo of this.todos) {
      if (!todo.eventId) {
        continue;
      }
      const list = map.get(todo.eventId);
      if (list) {
        list.push(todo);
      } else {
        map.set(todo.eventId, [todo]);
      }
    }
    return map;
  });

  monthGridWeeks = $derived.by((): CalendarGridWeekLayout[] =>
    buildMonthGridLayout(
      this.displayedMonth,
      this.filteredEvents,
      this.filteredTodos,
      this.showTodosOnGrid
    )
  );

  upcomingEventGroups = $derived.by((): UpcomingEventMonthGroup[] =>
    groupUpcomingEventsByMonth(this.filteredEvents, getTodayIsoDate())
  );

  openTodos = $derived(this.todos.filter((todo) => todo.completedAt === null));

  filteredOpenTodos = $derived(this.filteredTodos.filter((todo) => todo.completedAt === null));
  filteredCompletedTodos = $derived(
    this.filteredTodos.filter((todo) => todo.completedAt !== null)
  );

  overdueTodos = $derived.by(() => {
    const today = getTodayIsoDate();
    return this.filteredOpenTodos.filter((todo) => todo.dueDate !== null && todo.dueDate < today);
  });

  upcomingTodos = $derived.by(() => {
    const today = getTodayIsoDate();
    return this.filteredOpenTodos.filter((todo) => todo.dueDate !== null && todo.dueDate >= today);
  });

  undatedTodos = $derived(this.filteredOpenTodos.filter((todo) => todo.dueDate === null));

  /**
   * Quiet sidebar badge count: open Todos that are overdue or due today.
   */
  urgentTodoCount = $derived.by(() => {
    const today = getTodayIsoDate();
    let count = 0;
    for (const todo of this.todos) {
      if (todo.completedAt === null && todo.dueDate !== null && todo.dueDate <= today) {
        count += 1;
      }
    }
    return count;
  });

  selectedEvent = $derived.by(() => {
    if (this.selectedItem?.kind !== 'event') {
      return null;
    }
    return this.eventsById.get(this.selectedItem.id) ?? null;
  });

  selectedTodo = $derived.by(() => {
    if (this.selectedItem?.kind !== 'todo') {
      return null;
    }
    return this.todos.find((todo) => todo.id === this.selectedItem?.id) ?? null;
  });

  constructor(private readonly deps: CalendarStoreDeps) {}

  applySnapshot(
    nextEvents: CalendarEvent[],
    nextTodos: CalendarTodo[],
    options?: { external?: boolean }
  ): void {
    const eventsChanged = !structuralEqual(this.events, nextEvents);
    const todosChanged = !structuralEqual(this.todos, nextTodos);

    this.events = reconcileListByKey(this.events, nextEvents, (event) => event.id);
    this.todos = reconcileListByKey(this.todos, nextTodos, (todo) => todo.id);

    if (this.selectedItem) {
      const stillExists =
        this.selectedItem.kind === 'event'
          ? this.events.some((event) => event.id === this.selectedItem?.id)
          : this.todos.some((todo) => todo.id === this.selectedItem?.id);
      if (!stillExists) {
        this.selectedItem = null;
      }
    }

    if (this.todoUndoToast && !this.todos.some((todo) => todo.id === this.todoUndoToast?.todoId)) {
      this.dismissTodoUndoToast();
    }

    if (options?.external && (eventsChanged || todosChanged)) {
      this.externalSyncCounter += 1;
    }
  }

  reset(): void {
    this.events = [];
    this.todos = [];
    this.displayedMonth = getCurrentMonthKey();
    this.viewMode = 'month';
    this.searchQuery = '';
    this.showTodosOnGrid = true;
    this.todosRailOpen = true;
    this.todosRailCompact = false;
    this.desktopTodosRailOpen = true;
    this.selectedItem = null;
    this.draftEvent = null;
    this.quickAddPopover = null;
    this.dayOverflowPopover = null;
    this.statusAnnouncement = '';
    this.dismissTodoUndoToast();
    this.errorMessage = null;
    this.isMutating = false;
    this.externalSyncCounter = 0;
    this.todoComposerFocusToken = 0;
  }

  announce(message: string): void {
    this.statusAnnouncement = '';
    queueMicrotask(() => {
      this.statusAnnouncement = message;
    });
  }

  dismissTodoUndoToast(): void {
    if (this.todoUndoTimer !== null) {
      clearTimeout(this.todoUndoTimer);
      this.todoUndoTimer = null;
    }
    this.todoUndoToast = null;
  }

  private showTodoUndoToast(toast: CalendarTodoUndoToast): void {
    this.dismissTodoUndoToast();
    this.todoUndoToast = toast;
    this.todoUndoTimer = setTimeout(() => {
      this.todoUndoToast = null;
      this.todoUndoTimer = null;
    }, 6000);
  }

  openQuickAdd(
    startDate: string,
    endDate: string = startDate,
    triggerKey: string = `calendar-day-add:${startDate}`,
    anchor?: HTMLElement | null
  ): void {
    const normalizedStart = startDate <= endDate ? startDate : endDate;
    const normalizedEnd = startDate <= endDate ? endDate : startDate;
    this.dayOverflowPopover = null;
    this.quickAddPopover = {
      startDate: normalizedStart,
      endDate: normalizedEnd,
      triggerKey,
      anchor: anchor ?? null,
    };
  }

  closeQuickAdd(): void {
    this.quickAddPopover = null;
  }

  openDayOverflow(isoDate: string, triggerKey: string, anchor?: HTMLElement | null): void {
    this.quickAddPopover = null;
    this.dayOverflowPopover = {
      isoDate,
      triggerKey,
      anchor: anchor ?? null,
    };
  }

  closeDayOverflow(): void {
    this.dayOverflowPopover = null;
  }

  openDraftEvent(draft: CalendarDraftEventInput): void {
    this.quickAddPopover = null;
    this.dayOverflowPopover = null;
    this.selectedItem = null;
    this.nextDraftToken += 1;
    this.draftEvent = { ...draft, token: this.nextDraftToken };
  }

  closeDraftEvent(): void {
    this.draftEvent = null;
  }

  clearError(): void {
    this.errorMessage = null;
  }

  setDisplayedMonth(monthKey: string): void {
    if (isValidMonthKey(monthKey)) {
      this.displayedMonth = monthKey.trim();
    }
  }

  goToPreviousMonth(): void {
    this.displayedMonth = shiftMonthKey(this.displayedMonth, -1);
  }

  goToNextMonth(): void {
    this.displayedMonth = shiftMonthKey(this.displayedMonth, 1);
  }

  goToToday(): void {
    this.displayedMonth = getCurrentMonthKey();
  }

  setViewMode(mode: CalendarViewMode): void {
    this.viewMode = mode;
  }

  setSearchQuery(query: string): void {
    this.searchQuery = query;
  }

  clearSearch(): void {
    this.searchQuery = '';
  }

  toggleShowTodosOnGrid(): void {
    this.showTodosOnGrid = !this.showTodosOnGrid;
  }

  toggleTodosRail(): void {
    this.todosRailOpen = !this.todosRailOpen;
    if (!this.todosRailCompact) {
      this.desktopTodosRailOpen = this.todosRailOpen;
    }
  }

  setTodosRailOpen(open: boolean): void {
    this.todosRailOpen = open;
    if (!this.todosRailCompact) {
      this.desktopTodosRailOpen = open;
    }
  }

  setCompactLayout(compact: boolean): void {
    if (this.todosRailCompact === compact) {
      return;
    }
    this.todosRailCompact = compact;
    if (compact) {
      this.todosRailOpen = false;
    } else {
      this.todosRailOpen = this.desktopTodosRailOpen;
    }
  }

  selectEvent(id: string): void {
    this.draftEvent = null;
    this.quickAddPopover = null;
    this.dayOverflowPopover = null;
    this.selectedItem = { kind: 'event', id };
  }

  selectTodo(id: string): void {
    this.draftEvent = null;
    this.quickAddPopover = null;
    this.dayOverflowPopover = null;
    this.selectedItem = { kind: 'todo', id };
  }

  clearSelection(): void {
    this.selectedItem = null;
    this.draftEvent = null;
  }

  private eventMatchesSearch(event: CalendarEvent, query: string): boolean {
    if (!query) {
      return true;
    }
    const titleMatch = event.title.toLowerCase().includes(query);
    const notesMatch = event.notes ? event.notes.toLowerCase().includes(query) : false;
    return titleMatch || notesMatch;
  }

  private focusEvent(eventId: string): void {
    const event = this.eventsById.get(eventId);
    if (!event) {
      return;
    }
    if (this.normalizedSearchQuery && !this.eventMatchesSearch(event, this.normalizedSearchQuery)) {
      this.searchQuery = '';
    }
    const monthKey = monthKeyFromIsoDate(event.startDate);
    if (monthKey) {
      this.displayedMonth = monthKey;
    }
    this.selectedItem = { kind: 'event', id: event.id };
  }

  async openEvent(eventId: string): Promise<void> {
    this.draftEvent = null;
    this.quickAddPopover = null;
    this.dayOverflowPopover = null;
    this.viewMode = 'month';
    this.focusEvent(eventId);
    await this.deps.openCalendarNav();
    this.focusEvent(eventId);
  }

  async openTodo(todoId: string): Promise<void> {
    this.draftEvent = null;
    this.quickAddPopover = null;
    this.dayOverflowPopover = null;
    this.setTodosRailOpen(true);
    const todo = this.todos.find((item) => item.id === todoId);
    if (todo && this.normalizedSearchQuery) {
      const visible = this.filteredTodos.some((item) => item.id === todoId);
      if (!visible) {
        this.searchQuery = '';
      }
    }
    this.selectedItem = { kind: 'todo', id: todoId };
    await this.deps.openCalendarNav();
    this.setTodosRailOpen(true);
    this.selectedItem = { kind: 'todo', id: todoId };
  }

  focusNewTodoComposer(): void {
    this.draftEvent = null;
    this.quickAddPopover = null;
    this.dayOverflowPopover = null;
    this.setTodosRailOpen(true);
    this.todoComposerFocusToken += 1;
  }

  openTimetableForDate = async (isoDate: string): Promise<void> => {
    this.quickAddPopover = null;
    this.dayOverflowPopover = null;
    await this.deps.openTimetableForDate(isoDate);
  };

  getEventsForDate(isoDate: string): CalendarEvent[] {
    return this.events.filter(
      (event) => event.startDate <= isoDate && event.endDate >= isoDate
    );
  }

  getTodosDueOnDate(isoDate: string): CalendarTodo[] {
    return this.todos.filter((todo) => todo.dueDate === isoDate);
  }

  private async runMutation<T>(action: () => Promise<T>): Promise<T | null> {
    this.errorMessage = null;
    this.isMutating = true;
    const generation = this.deps.getVaultGeneration();
    try {
      const result = await action();
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      await this.deps.syncSnapshot();
      return result;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isMutating = false;
      }
    }
  }

  async createEvent(input: CreateCalendarEventInput): Promise<CalendarEvent | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({ op: 'createCalendarEvent', input })
    );
  }

  async updateEvent(input: UpdateCalendarEventInput): Promise<CalendarEvent | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({ op: 'updateCalendarEvent', input })
    );
  }

  async deleteEvent(input: DeleteCalendarEventInput): Promise<boolean> {
    const result = await this.runMutation(async () => {
      await this.deps.vault.mutate({ op: 'deleteCalendarEvent', input });
      return true;
    });
    if (result && this.selectedItem?.kind === 'event' && this.selectedItem.id === input.id) {
      this.selectedItem = null;
    }
    return result === true;
  }

  async duplicateEvent(id: string): Promise<CalendarEvent | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({ op: 'duplicateCalendarEvent', id })
    );
  }

  async createTodo(input: CreateCalendarTodoInput): Promise<CalendarTodo | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({ op: 'createCalendarTodo', input })
    );
  }

  async updateTodo(input: UpdateCalendarTodoInput): Promise<CalendarTodo | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({ op: 'updateCalendarTodo', input })
    );
  }

  async setTodoCompleted(id: string, completed: boolean): Promise<CalendarTodo | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'setCalendarTodoCompleted',
        input: { id, completed },
      })
    );
  }

  async toggleTodoCompleted(id: string, nextCompleted?: boolean): Promise<CalendarTodo | null> {
    const existing = this.todos.find((todo) => todo.id === id);
    if (!existing) {
      return null;
    }
    const previousCompleted = existing.completedAt !== null;
    const targetCompleted = nextCompleted ?? !previousCompleted;
    const updated = await this.setTodoCompleted(id, targetCompleted);
    if (updated) {
      this.announce(
        targetCompleted ? `Completed "${existing.title}".` : `Reopened "${existing.title}".`
      );
      this.showTodoUndoToast({
        todoId: existing.id,
        title: existing.title,
        completed: targetCompleted,
        previousCompleted,
      });
    }
    return updated;
  }

  async undoLastTodoToggle(): Promise<CalendarTodo | null> {
    const toast = this.todoUndoToast;
    if (!toast) {
      return null;
    }
    this.dismissTodoUndoToast();
    const updated = await this.setTodoCompleted(toast.todoId, toast.previousCompleted);
    if (updated) {
      this.announce(
        toast.previousCompleted
          ? `Restored "${toast.title}" as completed.`
          : `Restored "${toast.title}" to open.`
      );
    }
    return updated;
  }

  async reorderTodos(orderedIds: string[]): Promise<CalendarTodo[] | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'reorderCalendarTodos',
        input: { orderedIds },
      })
    );
  }

  async deleteTodo(id: string): Promise<boolean> {
    const result = await this.runMutation(async () => {
      await this.deps.vault.mutate({ op: 'deleteCalendarTodo', id });
      return true;
    });
    if (result && this.selectedItem?.kind === 'todo' && this.selectedItem.id === id) {
      this.selectedItem = null;
    }
    return result === true;
  }

  async clearCompletedTodos(): Promise<number | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({ op: 'clearCompletedCalendarTodos' })
    );
  }
}
