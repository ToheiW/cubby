<script lang="ts">
  import {
    Calendar,
    Check,
    ChevronDown,
    ChevronRight,
    GripVertical,
    Link2,
    Plus,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import type { CalendarTodo } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatEventDateSpan, formatShortIsoDate } from '$lib/utils/calendarDate';
  import { createDragReorder, type DragReorderHandlers } from '$lib/utils/dragReorder.svelte';
  import { getTodayIsoDate } from '$lib/utils/timetableDate';

  interface Props {
    presentation?: 'rail' | 'drawer';
    onClose?: () => void;
  }

  let { presentation = 'rail', onClose }: Props = $props();

  const calendar = useCalendarStore();

  // Pinned inline quick-add composer state (preserved across live-sync refreshes)
  let quickTitle = $state('');
  let quickDueDate = $state('');
  let quickEventId = $state('');
  let dueDateEditorOpen = $state(false);
  let eventPickerOpen = $state(false);
  let isCreating = $state(false);
  let quickInputEl = $state<HTMLInputElement | null>(null);

  // Completed section disclosure (collapsed by default)
  let completedExpanded = $state(false);
  let isClearingCompleted = $state(false);

  // Scopes Upcoming drag-reorder strictly to same-day ties
  let activeUpcomingDueDate = $state<string | null>(null);

  const todayIso = $derived(getTodayIsoDate());
  const isSearchFiltered = $derived(calendar.normalizedSearchQuery.length > 0);

  const visibleOpenTodos = $derived(calendar.filteredOpenTodos);
  const visibleCompletedTodos = $derived(calendar.filteredCompletedTodos);
  const overdueTodos = $derived(calendar.overdueTodos);
  const upcomingTodos = $derived(calendar.upcomingTodos);
  const noDateTodos = $derived(calendar.undatedTodos);

  const upcomingSameDayCounts = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const todo of upcomingTodos) {
      if (todo.dueDate) {
        counts.set(todo.dueDate, (counts.get(todo.dueDate) ?? 0) + 1);
      }
    }
    return counts;
  });

  const noDateDrag = createDragReorder({
    getIds: () => noDateTodos.map((todo) => todo.id),
    onReorder: async (nextIds) => {
      await calendar.reorderTodos(nextIds);
    },
  });

  const upcomingDrag = createDragReorder({
    getIds: () => {
      if (!activeUpcomingDueDate) {
        return [];
      }
      return upcomingTodos
        .filter((todo) => todo.dueDate === activeUpcomingDueDate)
        .map((todo) => todo.id);
    },
    onReorder: async (nextIds) => {
      await calendar.reorderTodos(nextIds);
    },
  });

  const selectedQuickEvent = $derived(
    quickEventId ? (calendar.eventsById.get(quickEventId) ?? null) : null
  );

  const availableEvents = $derived(calendar.sortedEvents);

  $effect(() => {
    if (quickEventId && !calendar.eventsById.has(quickEventId)) {
      quickEventId = '';
    }
  });

  let lastHandledFocusToken = 0;
  $effect(() => {
    const token = calendar.todoComposerFocusToken;
    if (token > lastHandledFocusToken && quickInputEl) {
      lastHandledFocusToken = token;
      quickInputEl.focus();
      quickInputEl.select();
    }
  });

  function canDragUpcomingTodo(todo: CalendarTodo): boolean {
    return (
      !isSearchFiltered &&
      todo.dueDate !== null &&
      (upcomingSameDayCounts.get(todo.dueDate) ?? 0) > 1
    );
  }

  function getUpcomingDragHandlers(todo: CalendarTodo): DragReorderHandlers | null {
    if (!canDragUpcomingTodo(todo) || !todo.dueDate) {
      return null;
    }
    const base = upcomingDrag.handlers(todo.id);
    const dueDate = todo.dueDate;
    return {
      ondragstart: (event) => {
        activeUpcomingDueDate = dueDate;
        base.ondragstart(event);
      },
      ondragover: (event) => {
        if (activeUpcomingDueDate !== dueDate) {
          return;
        }
        base.ondragover(event);
      },
      ondrop: (event) => {
        if (activeUpcomingDueDate !== dueDate) {
          return;
        }
        base.ondrop(event);
        activeUpcomingDueDate = null;
      },
      ondragend: () => {
        activeUpcomingDueDate = null;
        base.ondragend();
      },
    };
  }

  function handleUpcomingKeydown(event: KeyboardEvent, todo: CalendarTodo) {
    if (!canDragUpcomingTodo(todo) || !todo.dueDate) {
      return;
    }
    activeUpcomingDueDate = todo.dueDate;
    upcomingDrag.handleKeydown(event, todo.id);
  }

  async function handleQuickAddSubmit(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = quickTitle.trim();
    if (!trimmed || isCreating) {
      return;
    }

    const prevTitle = quickTitle;
    const prevDueDate = quickDueDate;
    const linkedEventId = selectedQuickEvent?.id ?? null;

    quickTitle = '';
    quickDueDate = '';
    quickEventId = '';
    dueDateEditorOpen = false;
    eventPickerOpen = false;
    isCreating = true;

    try {
      const created = await calendar.createTodo({
        title: trimmed,
        dueDate: prevDueDate.trim().length > 0 ? prevDueDate.trim() : null,
        eventId: linkedEventId,
      });
      if (created) {
        calendar.announce(`Added todo "${created.title}".`);
        quickInputEl?.focus();
      } else {
        quickTitle = prevTitle;
        quickDueDate = prevDueDate;
        quickEventId = linkedEventId ?? '';
      }
    } finally {
      isCreating = false;
    }
  }

  async function handleDeleteCompletedTodo(todo: CalendarTodo) {
    const ok = await calendar.deleteTodo(todo.id);
    if (ok) {
      calendar.announce(`Deleted todo "${todo.title}".`);
    }
  }

  async function handleClearCompleted() {
    if (isClearingCompleted || isSearchFiltered || visibleCompletedTodos.length === 0) {
      return;
    }
    isClearingCompleted = true;
    try {
      const count = await calendar.clearCompletedTodos();
      if (count !== null) {
        completedExpanded = false;
        calendar.announce(
          count === 1 ? 'Cleared 1 completed todo.' : `Cleared ${count} completed todos.`
        );
      }
    } finally {
      isClearingCompleted = false;
    }
  }

  function formatTodoDueLabel(dueDate: string): string {
    if (dueDate === todayIso) {
      return 'Today';
    }
    return formatShortIsoDate(dueDate);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (presentation !== 'drawer' || event.key !== 'Escape') {
      return;
    }
    // Let higher-layer popovers or inspector drawers handle Escape first
    if (
      calendar.selectedEvent ||
      calendar.selectedTodo ||
      calendar.draftEvent ||
      calendar.quickAddPopover ||
      calendar.dayOverflowPopover
    ) {
      return;
    }
    event.preventDefault();
    onClose?.();
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#snippet openTodoRow(
  todo: CalendarTodo,
  options: {
    isOverdue: boolean;
    draggable: boolean;
    isDragging: boolean;
    isDropTarget: boolean;
    dragHandlers: DragReorderHandlers | null;
    onReorderKeydown?: (event: KeyboardEvent) => void;
  }
)}
  {@const linkedEvent = todo.eventId ? (calendar.eventsById.get(todo.eventId) ?? null) : null}
  {@const linkedColor = linkedEvent ? getThemeColorOption(linkedEvent.color) : null}
  {@const isSelected = calendar.selectedTodo?.id === todo.id}
  <li
    data-testid="calendar-todo-item"
    data-todo-id={todo.id}
    draggable={options.draggable}
    ondragstart={options.dragHandlers?.ondragstart}
    ondragover={options.dragHandlers?.ondragover}
    ondrop={options.dragHandlers?.ondrop}
    ondragend={options.dragHandlers?.ondragend}
    class="group flex items-start gap-2 rounded-lg border px-2.5 py-2 transition {options.isDragging
      ? 'opacity-50'
      : ''} {options.isDropTarget
      ? 'border-emerald-500 ring-2 ring-emerald-500/30'
      : isSelected
        ? 'border-emerald-400 bg-emerald-50/40 ring-1 ring-emerald-500/20'
        : 'border-slate-200/80 bg-white hover:border-slate-300 hover:bg-slate-50/60'}"
  >
    <button
      type="button"
      role="checkbox"
      aria-checked="false"
      aria-label="Complete {todo.title}"
      onclick={(e) => {
        e.stopPropagation();
        void calendar.toggleTodoCompleted(todo.id, true);
      }}
      class="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border border-slate-300 bg-white text-transparent transition hover:border-emerald-600 hover:text-emerald-600/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
    >
      <Check class="h-3 w-3" strokeWidth={3} aria-hidden="true" />
    </button>

    <div class="min-w-0 flex-1">
      <button
        type="button"
        onclick={() => calendar.selectTodo(todo.id)}
        onkeydown={options.onReorderKeydown}
        class="block w-full text-left text-xs font-medium leading-snug text-slate-900 focus-visible:outline-none focus-visible:underline"
      >
        {todo.title}
      </button>

      {#if todo.dueDate || linkedEvent}
        <div class="mt-1 flex flex-wrap items-center gap-1.5">
          {#if todo.dueDate}
            <span
              data-testid="todo-due-date"
              data-overdue={options.isOverdue ? 'true' : undefined}
              class="text-[11px] font-medium tabular-nums {options.isOverdue
                ? 'text-rose-700'
                : todo.dueDate === todayIso
                  ? 'text-emerald-700'
                  : 'text-slate-500'}"
            >
              {formatTodoDueLabel(todo.dueDate)}
            </span>
          {/if}

          {#if linkedEvent && linkedColor}
            <button
              type="button"
              data-testid="todo-linked-event-chip"
              onclick={(e) => {
                e.stopPropagation();
                calendar.selectEvent(linkedEvent.id);
              }}
              class="inline-flex max-w-[168px] items-center gap-1 truncate rounded px-1.5 py-0.5 text-[10px] font-medium transition hover:brightness-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {linkedColor.badgeBgClass} {linkedColor.badgeTextClass}"
            >
              <span
                class="h-1.5 w-1.5 shrink-0 rounded-full {linkedColor.swatchClass}"
                aria-hidden="true"
              ></span>
              <span class="truncate">{linkedEvent.title}</span>
            </button>
          {/if}
        </div>
      {/if}
    </div>

    {#if options.draggable}
      <span
        class="mt-0.5 shrink-0 cursor-grab text-slate-300 opacity-0 transition group-hover:opacity-100 group-focus-within:opacity-100 active:cursor-grabbing"
        title="Drag to reorder (or Alt+Up/Down)"
        aria-hidden="true"
      >
        <GripVertical class="h-3.5 w-3.5" />
      </span>
    {/if}
  </li>
{/snippet}

<aside
  role={presentation === 'drawer' ? 'dialog' : undefined}
  aria-label="Todos"
  data-testid="calendar-todos-rail"
  data-presentation={presentation}
  class={presentation === 'drawer'
    ? 'lv-drawer-right-enter fixed inset-y-0 right-0 z-30 flex w-full max-w-sm flex-col border-l border-slate-200 bg-white shadow-2xl'
    : 'flex w-80 shrink-0 flex-col border-l border-slate-200 bg-white'}
>
  <div class="flex items-center justify-between border-b border-slate-200 px-4 py-3">
    <h2 class="text-sm font-semibold text-slate-900">Todos</h2>
    <div class="flex items-center gap-2">
      <span class="text-xs font-medium tabular-nums text-slate-500">
        {visibleOpenTodos.length} open
      </span>
      {#if presentation === 'drawer' && onClose}
        <button
          type="button"
          aria-label="Close Todos drawer"
          onclick={onClose}
          class="flex h-6 w-6 items-center justify-center rounded-md text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          <X class="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      {/if}
    </div>
  </div>

  <!-- Pinned inline quick-add composer -->
  <form
    onsubmit={(e) => void handleQuickAddSubmit(e)}
    data-testid="calendar-todo-quick-add"
    class="shrink-0 border-b border-slate-200 bg-slate-50/70 px-3 py-2.5"
  >
    <div class="flex items-center gap-1.5">
      <label for="calendar-todo-quick-add-input" class="sr-only">Add a todo</label>
      <input
        bind:this={quickInputEl}
        id="calendar-todo-quick-add-input"
        type="text"
        bind:value={quickTitle}
        placeholder="Add a todo…"
        class="h-8 min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-900 placeholder:text-slate-400 transition focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
      />
      <button
        type="submit"
        disabled={isCreating || quickTitle.trim().length === 0}
        aria-label="Save todo"
        class="lv-press flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-slate-900 text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:cursor-not-allowed disabled:opacity-40"
      >
        <Plus class="h-3.5 w-3.5" aria-hidden="true" />
      </button>
    </div>

    <!-- Compact optional due-date & linked-event chips -->
    <div class="mt-2 flex flex-wrap items-center gap-1.5">
      {#if quickDueDate}
        <span
          class="inline-flex items-center gap-1 rounded-md border border-emerald-200 bg-emerald-50 px-1.5 py-0.5 text-[11px] font-medium tabular-nums text-emerald-800"
        >
          <Calendar class="h-3 w-3 shrink-0" aria-hidden="true" />
          <button
            type="button"
            onclick={() => {
              dueDateEditorOpen = !dueDateEditorOpen;
            }}
            class="hover:underline focus-visible:outline-none"
          >
            {formatShortIsoDate(quickDueDate)}
          </button>
          <button
            type="button"
            aria-label="Clear new todo due date"
            onclick={() => {
              quickDueDate = '';
              dueDateEditorOpen = false;
            }}
            class="rounded p-0.5 text-emerald-700/70 hover:bg-emerald-100 hover:text-emerald-900"
          >
            <X class="h-2.5 w-2.5" />
          </button>
        </span>
      {:else}
        <button
          type="button"
          aria-label="Set due date"
          aria-expanded={dueDateEditorOpen}
          onclick={() => {
            dueDateEditorOpen = !dueDateEditorOpen;
          }}
          class="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-slate-300 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          <Calendar class="h-3 w-3 text-slate-400" aria-hidden="true" />
          <span>Due date</span>
        </button>
      {/if}

      {#if selectedQuickEvent}
        {@const quickColor = getThemeColorOption(selectedQuickEvent.color)}
        <span
          class="inline-flex max-w-[170px] items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium {quickColor.badgeBgClass} {quickColor.badgeTextClass}"
        >
          <span
            class="h-1.5 w-1.5 shrink-0 rounded-full {quickColor.swatchClass}"
            aria-hidden="true"
          ></span>
          <span class="truncate">{selectedQuickEvent.title}</span>
          <button
            type="button"
            aria-label="Clear linked calendar event"
            onclick={() => {
              quickEventId = '';
              eventPickerOpen = false;
            }}
            class="rounded p-0.5 opacity-75 hover:opacity-100"
          >
            <X class="h-2.5 w-2.5" />
          </button>
        </span>
      {:else}
        <button
          type="button"
          aria-label="Link calendar event"
          aria-expanded={eventPickerOpen}
          onclick={() => {
            eventPickerOpen = !eventPickerOpen;
          }}
          class="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-slate-300 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          <Link2 class="h-3 w-3 text-slate-400" aria-hidden="true" />
          <span>Link event</span>
        </button>
      {/if}
    </div>

    {#if dueDateEditorOpen}
      <div class="mt-2 flex items-center gap-1.5">
        <label for="calendar-quick-todo-due-date" class="sr-only">New todo due date</label>
        <input
          id="calendar-quick-todo-due-date"
          type="date"
          value={quickDueDate}
          oninput={(e) => {
            quickDueDate = (e.currentTarget as HTMLInputElement).value;
          }}
          onchange={(e) => {
            quickDueDate = (e.currentTarget as HTMLInputElement).value;
          }}
          class="h-7 flex-1 rounded-md border border-slate-200 bg-white px-2 text-[11px] tabular-nums text-slate-800 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>
    {/if}

    {#if eventPickerOpen}
      <div class="mt-2 flex items-center gap-1.5">
        <label for="calendar-quick-todo-event" class="sr-only">Link todo to calendar event</label>
        <select
          id="calendar-quick-todo-event"
          bind:value={quickEventId}
          onchange={() => {
            if (quickEventId) {
              eventPickerOpen = false;
            }
          }}
          class="h-7 w-full rounded-md border border-slate-200 bg-white px-2 text-[11px] text-slate-800 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        >
          <option value="">No linked event</option>
          {#each availableEvents as ev (ev.id)}
            <option value={ev.id}>
              {ev.title} ({formatEventDateSpan(ev.startDate, ev.endDate)})
            </option>
          {/each}
        </select>
      </div>
    {/if}
  </form>

  <!-- Scrollable grouped Todos list -->
  <div data-testid="calendar-todos-list" class="flex-1 space-y-4 overflow-y-auto p-3">
    {#if calendar.filteredTodos.length === 0}
      <div class="rounded-lg border border-dashed border-slate-200 px-4 py-8 text-center">
        <p class="text-xs font-medium text-slate-700">
          {calendar.normalizedSearchQuery ? 'No matching Todos' : 'No Todos yet'}
        </p>
        <p class="mt-1 text-[11px] leading-relaxed text-slate-500">
          {calendar.normalizedSearchQuery
            ? 'Try a different keyword or press Escape to clear search.'
            : 'Jot down permission slips, costume orders, or parent emails above and press Enter.'}
        </p>
      </div>
    {:else}
      {#if overdueTodos.length > 0}
        <section data-testid="todos-group-overdue" aria-label="Overdue Todos">
          <div class="mb-1.5 flex items-center justify-between px-1">
            <h3 class="text-[11px] font-semibold uppercase tracking-wider text-rose-700">
              Overdue
            </h3>
            <span class="text-[11px] font-medium tabular-nums text-rose-600/80">
              {overdueTodos.length}
            </span>
          </div>
          <ul class="space-y-1.5">
            {#each overdueTodos as todo (todo.id)}
              {@render openTodoRow(todo, {
                isOverdue: true,
                draggable: false,
                isDragging: false,
                isDropTarget: false,
                dragHandlers: null,
              })}
            {/each}
          </ul>
        </section>
      {/if}

      {#if upcomingTodos.length > 0}
        <section data-testid="todos-group-upcoming" aria-label="Upcoming Todos">
          <div class="mb-1.5 flex items-center justify-between px-1">
            <h3 class="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
              Upcoming
            </h3>
            <span class="text-[11px] font-medium tabular-nums text-slate-400">
              {upcomingTodos.length}
            </span>
          </div>
          <ul class="space-y-1.5">
            {#each upcomingTodos as todo (todo.id)}
              {@const draggable = canDragUpcomingTodo(todo)}
              {@render openTodoRow(todo, {
                isOverdue: false,
                draggable,
                isDragging: draggable && upcomingDrag.isDragging(todo.id),
                isDropTarget:
                  draggable &&
                  activeUpcomingDueDate === todo.dueDate &&
                  upcomingDrag.isDropTarget(todo.id),
                dragHandlers: getUpcomingDragHandlers(todo),
                onReorderKeydown: draggable
                  ? (event) => handleUpcomingKeydown(event, todo)
                  : undefined,
              })}
            {/each}
          </ul>
        </section>
      {/if}

      {#if noDateTodos.length > 0}
        <section data-testid="todos-group-no-date" aria-label="No Date Todos">
          <div class="mb-1.5 flex items-center justify-between px-1">
            <h3 class="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
              No Date
            </h3>
            <span class="text-[11px] font-medium tabular-nums text-slate-400">
              {noDateTodos.length}
            </span>
          </div>
          <ul class="space-y-1.5">
            {#each noDateTodos as todo (todo.id)}
              {@const draggable = !isSearchFiltered && noDateTodos.length > 1}
              {@render openTodoRow(todo, {
                isOverdue: false,
                draggable,
                isDragging: draggable && noDateDrag.isDragging(todo.id),
                isDropTarget: draggable && noDateDrag.isDropTarget(todo.id),
                dragHandlers: draggable ? noDateDrag.handlers(todo.id) : null,
                onReorderKeydown: draggable
                  ? (event) => noDateDrag.handleKeydown(event, todo.id)
                  : undefined,
              })}
            {/each}
          </ul>
        </section>
      {/if}

      {#if visibleCompletedTodos.length > 0}
        <section
          data-testid="todos-group-completed"
          aria-label="Completed Todos"
          class="border-t border-slate-100 pt-3"
        >
          <div class="flex items-center justify-between gap-2 px-1">
            <button
              type="button"
              aria-expanded={completedExpanded}
              onclick={() => {
                completedExpanded = !completedExpanded;
              }}
              class="inline-flex items-center gap-1.5 rounded-md py-0.5 text-xs font-medium text-slate-600 transition hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
            >
              {#if completedExpanded}
                <ChevronDown class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
              {:else}
                <ChevronRight class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
              {/if}
              <span>Completed ({visibleCompletedTodos.length})</span>
            </button>

            {#if completedExpanded && !isSearchFiltered}
              <button
                type="button"
                disabled={isClearingCompleted}
                onclick={() => void handleClearCompleted()}
                class="rounded-md px-1.5 py-0.5 text-[11px] font-medium text-slate-500 transition hover:bg-rose-50 hover:text-rose-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:opacity-50"
              >
                Clear completed
              </button>
            {/if}
          </div>

          {#if completedExpanded}
            <ul class="mt-2 space-y-1.5">
              {#each visibleCompletedTodos as todo (todo.id)}
                {@const linkedEvent = todo.eventId
                  ? (calendar.eventsById.get(todo.eventId) ?? null)
                  : null}
                {@const linkedColor = linkedEvent ? getThemeColorOption(linkedEvent.color) : null}
                {@const isSelected = calendar.selectedTodo?.id === todo.id}
                <li
                  data-testid="calendar-completed-todo-item"
                  data-todo-id={todo.id}
                  class="group flex items-start gap-2 rounded-lg border px-2.5 py-2 transition {isSelected
                    ? 'border-emerald-400 bg-emerald-50/40'
                    : 'border-slate-200/60 bg-slate-50/70 hover:border-slate-300/80'}"
                >
                  <button
                    type="button"
                    role="checkbox"
                    aria-checked="true"
                    aria-label="Reopen {todo.title}"
                    onclick={(e) => {
                      e.stopPropagation();
                      void calendar.toggleTodoCompleted(todo.id, false);
                    }}
                    class="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border border-emerald-600 bg-emerald-600 text-white transition hover:bg-emerald-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
                  >
                    <Check class="h-3 w-3" strokeWidth={3} aria-hidden="true" />
                  </button>

                  <div class="min-w-0 flex-1">
                    <button
                      type="button"
                      onclick={() => calendar.selectTodo(todo.id)}
                      class="block w-full text-left text-xs font-medium leading-snug text-slate-400 line-through hover:text-slate-600 focus-visible:outline-none focus-visible:underline"
                    >
                      {todo.title}
                    </button>

                    {#if todo.dueDate || linkedEvent}
                      <div class="mt-1 flex flex-wrap items-center gap-1.5">
                        {#if todo.dueDate}
                          <span class="text-[11px] tabular-nums text-slate-400">
                            {formatShortIsoDate(todo.dueDate)}
                          </span>
                        {/if}
                        {#if linkedEvent && linkedColor}
                          <button
                            type="button"
                            onclick={(e) => {
                              e.stopPropagation();
                              calendar.selectEvent(linkedEvent.id);
                            }}
                            class="inline-flex max-w-[156px] items-center gap-1 truncate rounded px-1.5 py-0.5 text-[10px] font-medium opacity-75 transition hover:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {linkedColor.badgeBgClass} {linkedColor.badgeTextClass}"
                          >
                            <span
                              class="h-1.5 w-1.5 shrink-0 rounded-full {linkedColor.swatchClass}"
                              aria-hidden="true"
                            ></span>
                            <span class="truncate">{linkedEvent.title}</span>
                          </button>
                        {/if}
                      </div>
                    {/if}
                  </div>

                  <button
                    type="button"
                    aria-label="Delete {todo.title}"
                    onclick={(e) => {
                      e.stopPropagation();
                      void handleDeleteCompletedTodo(todo);
                    }}
                    class="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded text-slate-400 opacity-0 transition group-hover:opacity-100 hover:bg-rose-50 hover:text-rose-700 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500"
                  >
                    <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </section>
      {/if}
    {/if}
  </div>
</aside>
