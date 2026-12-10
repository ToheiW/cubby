<script lang="ts">
  import { CalendarDays, CheckCircle2, Clock, Plus } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import type { CalendarEvent } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatEventDateSpan, formatShortWeekdayDate } from '$lib/utils/calendarDate';
  import { formatTimeRange, getTodayIsoDate } from '$lib/utils/timetableDate';

  const calendar = useCalendarStore();

  const groups = $derived(calendar.upcomingEventGroups);
  let emptyAddBtnEl = $state<HTMLButtonElement | null>(null);

  function getLinkedTodoProgress(eventId: string): { done: number; total: number } {
    const linked = calendar.todosByEventId.get(eventId) ?? [];
    let done = 0;
    for (const todo of linked) {
      if (todo.completedAt !== null) {
        done += 1;
      }
    }
    return { done, total: linked.length };
  }

  function handleOpenEvent(event: CalendarEvent) {
    calendar.selectEvent(event.id);
  }
</script>

<div
  data-testid="calendar-upcoming-view"
  class="min-h-0 flex-1 overflow-y-auto bg-[#f5f6f8] px-6 py-5"
>
  <div class="mx-auto max-w-3xl space-y-6">
    {#if groups.length === 0}
      <div
        class="rounded-xl border border-dashed border-slate-300 bg-white px-6 py-12 text-center shadow-2xs"
      >
        <p class="text-sm font-semibold text-slate-800">
          {calendar.normalizedSearchQuery
            ? `No upcoming events match "${calendar.searchQuery.trim()}"`
            : 'No upcoming Calendar Events'}
        </p>
        <p class="mt-1 text-xs text-slate-500">
          {calendar.normalizedSearchQuery
            ? 'Try a different keyword or press Escape to clear the search.'
            : 'Add school performances, spirit weeks, parent conferences, or field trips to see them here.'}
        </p>
        {#if !calendar.normalizedSearchQuery}
          <button
            bind:this={emptyAddBtnEl}
            type="button"
            data-popover-trigger="calendar-upcoming-new-event"
            onclick={() => {
              const today = getTodayIsoDate();
              calendar.openQuickAdd(today, today, 'calendar-upcoming-new-event', emptyAddBtnEl);
            }}
            class="lv-press mt-4 inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
          >
            <Plus class="h-3.5 w-3.5" aria-hidden="true" />
            <span>New Event</span>
          </button>
        {/if}
      </div>
    {:else}
      {#each groups as group (group.monthKey)}
        <section aria-label={group.label} class="space-y-2.5">
          <div class="flex items-center justify-between">
            <h2 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
              {group.label}
            </h2>
            <span class="text-[11px] font-medium tabular-nums text-slate-400">
              {group.events.length} {group.events.length === 1 ? 'event' : 'events'}
            </span>
          </div>

          <ul class="space-y-2">
            {#each group.events as event (event.id)}
              {@const colorOption = getThemeColorOption(event.color)}
              {@const progress = getLinkedTodoProgress(event.id)}
              {@const isSelected = calendar.selectedEvent?.id === event.id}
              <li
                data-testid="calendar-upcoming-event"
                data-event-id={event.id}
                class="group relative flex items-stretch gap-3 rounded-xl border bg-white px-4 py-3 shadow-2xs transition {isSelected
                  ? 'border-emerald-500 ring-2 ring-emerald-500/20'
                  : 'border-slate-200 hover:border-slate-300'}"
              >
                <span
                  class="w-1 shrink-0 rounded-full {colorOption.swatchClass}"
                  aria-hidden="true"
                ></span>

                <button
                  type="button"
                  onclick={() => handleOpenEvent(event)}
                  class="min-w-0 flex-1 text-left focus-visible:outline-none"
                >
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="text-sm font-semibold text-slate-900 group-hover:text-slate-950">
                      {event.title}
                    </span>
                    <span
                      class="inline-flex items-center rounded-md px-2 py-0.5 text-[11px] font-medium tabular-nums {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                    >
                      {event.startDate === event.endDate
                        ? formatShortWeekdayDate(event.startDate)
                        : formatEventDateSpan(event.startDate, event.endDate)}
                    </span>
                    {#if event.startTime}
                      <span
                        class="inline-flex items-center gap-1 text-xs tabular-nums text-slate-500"
                      >
                        <Clock class="h-3 w-3 text-slate-400" aria-hidden="true" />
                        {formatTimeRange(event.startTime, event.endTime)}
                      </span>
                    {:else}
                      <span class="text-[11px] text-slate-400">All day</span>
                    {/if}

                    {#if progress.total > 0}
                      <span
                        data-testid="event-todo-progress"
                        title="{progress.done} of {progress.total} linked Todos completed"
                        class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium tabular-nums {progress.done ===
                        progress.total
                          ? 'bg-emerald-50 text-emerald-700'
                          : 'bg-slate-100 text-slate-600'}"
                      >
                        <CheckCircle2 class="h-3 w-3" aria-hidden="true" />
                        <span>{progress.done}/{progress.total}</span>
                      </span>
                    {/if}
                  </div>

                  {#if event.notes}
                    <p class="mt-1.5 line-clamp-2 text-xs leading-relaxed text-slate-600">
                      {event.notes}
                    </p>
                  {/if}
                </button>

                <div class="flex shrink-0 items-center self-center">
                  <button
                    type="button"
                    onclick={(e) => {
                      e.stopPropagation();
                      void calendar.openTimetableForDate(event.startDate);
                    }}
                    class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
                  >
                    <CalendarDays class="h-3.5 w-3.5 text-slate-400 group-hover:text-emerald-600" aria-hidden="true" />
                    <span>Open week in Timetable</span>
                  </button>
                </div>
              </li>
            {/each}
          </ul>
        </section>
      {/each}
    {/if}
  </div>
</div>
