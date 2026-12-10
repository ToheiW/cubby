<script lang="ts">
  import { CheckCircle2, Circle } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatShortIsoDate } from '$lib/utils/calendarDate';
  import { getTodayIsoDate } from '$lib/utils/timetableDate';

  /**
   * Lightweight Todos right-rail placeholder/summary.
   * Ticket 03 replaces this component's internals with the full inline capture
   * composer, grouped sections (Overdue / Upcoming / No Date / Completed),
   * manual drag-reorder, and undo-toast check-off flow.
   */
  const calendar = useCalendarStore();

  const todayIso = $derived(getTodayIsoDate());
  const visibleOpenTodos = $derived(
    calendar.filteredTodos.filter((todo) => todo.completedAt === null)
  );
  const visibleCompletedTodos = $derived(
    calendar.filteredTodos.filter((todo) => todo.completedAt !== null)
  );
</script>

<aside
  aria-label="Todos"
  data-testid="calendar-todos-rail"
  class="flex w-80 shrink-0 flex-col border-l border-slate-200 bg-white"
>
  <div class="flex items-center justify-between border-b border-slate-200 px-4 py-3">
    <h2 class="text-sm font-semibold text-slate-900">Todos</h2>
    <span class="text-xs font-medium tabular-nums text-slate-500">
      {visibleOpenTodos.length} open
    </span>
  </div>

  <div data-testid="calendar-todos-list" class="flex-1 overflow-y-auto p-3">
    {#if calendar.filteredTodos.length === 0}
      <div class="rounded-lg border border-dashed border-slate-200 px-4 py-8 text-center">
        <p class="text-xs font-medium text-slate-600">
          {calendar.normalizedSearchQuery ? 'No matching Todos' : 'No Todos yet'}
        </p>
        <p class="mt-1 text-[11px] text-slate-500">
          Non-prep reminders like permission slips or costume orders stay organized here.
        </p>
      </div>
    {:else}
      <ul class="space-y-1.5">
        {#each visibleOpenTodos as todo (todo.id)}
          {@const linkedEvent = todo.eventId
            ? (calendar.eventsById.get(todo.eventId) ?? null)
            : null}
          {@const isOverdue = todo.dueDate !== null && todo.dueDate < todayIso}
          <li
            data-testid="calendar-todo-item"
            class="flex items-start gap-2.5 rounded-lg border border-slate-200/80 bg-slate-50/50 px-3 py-2"
          >
            <Circle class="mt-0.5 h-4 w-4 shrink-0 text-slate-400" aria-hidden="true" />
            <div class="min-w-0 flex-1">
              <div class="text-xs font-medium text-slate-900">{todo.title}</div>
              {#if todo.dueDate || linkedEvent}
                <div class="mt-1 flex flex-wrap items-center gap-1.5">
                  {#if todo.dueDate}
                    <span
                      class="text-[11px] font-medium tabular-nums {isOverdue
                        ? 'text-rose-700'
                        : 'text-slate-500'}"
                    >
                      {formatShortIsoDate(todo.dueDate)}
                    </span>
                  {/if}
                  {#if linkedEvent}
                    {@const linkedColor = getThemeColorOption(linkedEvent.color)}
                    <button
                      type="button"
                      onclick={() => calendar.selectEvent(linkedEvent.id)}
                      class="inline-flex max-w-[160px] items-center gap-1 truncate rounded px-1.5 py-0.5 text-[10px] font-medium transition hover:brightness-95 {linkedColor.badgeBgClass} {linkedColor.badgeTextClass}"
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
          </li>
        {/each}
      </ul>

      {#if visibleCompletedTodos.length > 0}
        <div class="mt-4 border-t border-slate-100 pt-3">
          <div class="flex items-center gap-1.5 px-1 text-xs font-medium text-slate-500">
            <CheckCircle2 class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
            <span>Completed ({visibleCompletedTodos.length})</span>
          </div>
        </div>
      {/if}
    {/if}
  </div>
</aside>
