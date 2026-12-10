<script lang="ts">
  import { CalendarDays, Check, Plus, X } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import type { CalendarDayOverflowState } from '$lib/store/calendar.svelte';
  import type { CalendarTodo } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { eventOverlapsRange, formatLongDayDate } from '$lib/utils/calendarDate';
  import { compareCalendarEvents } from '$lib/utils/calendarGrid';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import { formatTimeRange } from '$lib/utils/timetableDate';

  interface Props {
    state: CalendarDayOverflowState;
    onClose: () => void;
  }

  let { state: overflow, onClose }: Props = $props();

  const calendar = useCalendarStore();

  const dayEvents = $derived.by(() =>
    calendar.filteredEvents
      .filter((event) => eventOverlapsRange(event, overflow.isoDate, overflow.isoDate))
      .sort(compareCalendarEvents)
  );

  const dayTodos = $derived.by(() => {
    if (!calendar.showTodosOnGrid) {
      return [];
    }
    return calendar.filteredTodos
      .filter((todo) => todo.completedAt === null && todo.dueDate === overflow.isoDate)
      .sort((a, b) => a.sortOrder - b.sortOrder || a.createdAt.localeCompare(b.createdAt));
  });

  async function handleCompleteTodo(todo: CalendarTodo) {
    const updated = await calendar.setTodoCompleted(todo.id, true);
    if (updated) {
      calendar.announce(`Completed "${todo.title}".`);
    }
  }
</script>

<div
  use:portalPopover={{
    triggerKey: overflow.triggerKey,
    anchor: overflow.anchor ?? null,
  }}
  use:popoverDismiss={{ onClose, triggerKey: overflow.triggerKey, stopEscapePropagation: true }}
  use:focusTrap={{ trap: false }}
  role="dialog"
  aria-label="Items on {formatLongDayDate(overflow.isoDate)}"
  data-testid="calendar-day-overflow-popover"
  class="lv-popover-enter fixed z-50 max-h-[calc(100vh-16px)] w-72 overflow-y-auto rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="mb-2.5 flex items-center justify-between gap-2 border-b border-slate-100 pb-2">
    <h2 class="truncate text-xs font-semibold text-slate-900">
      {formatLongDayDate(overflow.isoDate)}
    </h2>
    <button
      type="button"
      aria-label="Close day overflow"
      onclick={onClose}
      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <div class="space-y-1.5">
    {#if dayEvents.length > 0}
      <div class="space-y-1">
        {#each dayEvents as event (event.id)}
          {@const colorOption = getThemeColorOption(event.color)}
          <button
            type="button"
            onclick={() => calendar.selectEvent(event.id)}
            class="flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-xs font-medium transition hover:brightness-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
          >
            <span
              class="h-2 w-2 shrink-0 rounded-full {colorOption.swatchClass}"
              aria-hidden="true"
            ></span>
            {#if event.startTime}
              <span class="shrink-0 text-[10px] font-semibold tabular-nums opacity-80">
                {formatTimeRange(event.startTime, event.endTime)}
              </span>
            {/if}
            <span class="min-w-0 flex-1 truncate">{event.title}</span>
          </button>
        {/each}
      </div>
    {/if}

    {#if dayTodos.length > 0}
      <div class="space-y-1 {dayEvents.length > 0 ? 'pt-1' : ''}">
        {#each dayTodos as todo (todo.id)}
          {@const linkedEvent = todo.eventId
            ? (calendar.eventsById.get(todo.eventId) ?? null)
            : null}
          {@const linkedColor = linkedEvent ? getThemeColorOption(linkedEvent.color) : null}
          <div
            class="flex items-center gap-1.5 rounded-md border border-slate-200/80 bg-white px-2 py-1 text-xs text-slate-700"
          >
            <button
              type="button"
              role="checkbox"
              aria-checked="false"
              aria-label="Complete {todo.title}"
              onclick={() => void handleCompleteTodo(todo)}
              class="flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded border border-slate-300 bg-white text-transparent transition hover:border-emerald-600 hover:text-emerald-600/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
            >
              <Check class="h-2.5 w-2.5" strokeWidth={3} aria-hidden="true" />
            </button>

            {#if linkedColor}
              <span
                class="h-1.5 w-1.5 shrink-0 rounded-full {linkedColor.swatchClass}"
                title={linkedEvent?.title}
                aria-hidden="true"
              ></span>
            {/if}

            <button
              type="button"
              onclick={() => calendar.selectTodo(todo.id)}
              class="min-w-0 flex-1 truncate text-left font-medium text-slate-700 hover:underline focus-visible:outline-none focus-visible:underline"
            >
              {todo.title}
            </button>
          </div>
        {/each}
      </div>
    {/if}

    {#if dayEvents.length === 0 && dayTodos.length === 0}
      <p class="py-2 text-center text-xs text-slate-500">No items on this day.</p>
    {/if}
  </div>

  <div class="mt-3 flex items-center justify-between gap-2 border-t border-slate-100 pt-2.5">
    <button
      type="button"
      onclick={() =>
        calendar.openQuickAdd(
          overflow.isoDate,
          overflow.isoDate,
          `calendar-day-add:${overflow.isoDate}`,
          overflow.anchor ?? null
        )}
      class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
    >
      <Plus class="h-3.5 w-3.5" aria-hidden="true" />
      <span>Add event</span>
    </button>

    <button
      type="button"
      onclick={() => void calendar.openTimetableForDate(overflow.isoDate)}
      class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-emerald-700 transition hover:bg-emerald-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
    >
      <CalendarDays class="h-3.5 w-3.5" aria-hidden="true" />
      <span>Open week in Timetable</span>
    </button>
  </div>
</div>
