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
  eventOverlapsRange,
  formatMonthYearLabel,
  getCurrentMonthKey,
  getMonthDateRange,
  isValidMonthKey,
  monthKeyFromIsoDate,
  shiftMonthKey,
} from '$lib/utils/calendarDate';
import { getTodayIsoDate } from '$lib/utils/timetableDate';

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
  selectedItem = $state<CalendarSelectedItem | null>(null);
  errorMessage = $state<string | null>(null);
  isMutating = $state<boolean>(false);
  externalSyncCounter = $state(0);

  monthRange = $derived(getMonthDateRange(this.displayedMonth));
  monthLabel = $derived(formatMonthYearLabel(this.displayedMonth));

  eventsById = $derived.by(() => {
    const map = new Map<string, CalendarEvent>();
    for (const event of this.events) {
      map.set(event.id, event);
    }
    return map;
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

  eventsForDisplayedMonth = $derived.by(() => {
    const { startDate, endDate } = this.monthRange;
    return this.events.filter((event) => eventOverlapsRange(event, startDate, endDate));
  });

  openTodos = $derived(this.todos.filter((todo) => todo.completedAt === null));
  completedTodos = $derived(this.todos.filter((todo) => todo.completedAt !== null));

  overdueTodos = $derived.by(() => {
    const today = getTodayIsoDate();
    return this.openTodos.filter((todo) => todo.dueDate !== null && todo.dueDate < today);
  });

  dueTodayTodos = $derived.by(() => {
    const today = getTodayIsoDate();
    return this.openTodos.filter((todo) => todo.dueDate !== null && todo.dueDate === today);
  });

  upcomingTodos = $derived.by(() => {
    const today = getTodayIsoDate();
    return this.openTodos.filter((todo) => todo.dueDate !== null && todo.dueDate >= today);
  });

  undatedTodos = $derived(this.openTodos.filter((todo) => todo.dueDate === null));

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
    this.selectedItem = null;
    this.errorMessage = null;
    this.isMutating = false;
    this.externalSyncCounter = 0;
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
  }

  setTodosRailOpen(open: boolean): void {
    this.todosRailOpen = open;
  }

  selectEvent(id: string): void {
    this.selectedItem = { kind: 'event', id };
  }

  selectTodo(id: string): void {
    this.selectedItem = { kind: 'todo', id };
  }

  clearSelection(): void {
    this.selectedItem = null;
  }

  async openEvent(eventId: string): Promise<void> {
    const event = this.eventsById.get(eventId);
    if (event) {
      const monthKey = monthKeyFromIsoDate(event.startDate);
      if (monthKey) {
        this.displayedMonth = monthKey;
      }
      this.selectedItem = { kind: 'event', id: event.id };
    }
    await this.deps.openCalendarNav();
  }

  async openTimetableForDate(isoDate: string): Promise<void> {
    await this.deps.openTimetableForDate(isoDate);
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
