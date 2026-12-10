<script lang="ts">
  import { Calendar, CheckCircle2, ChevronLeft, ChevronRight, Circle, Clock } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatEventDateSpan, formatShortIsoDate } from '$lib/utils/calendarDate';
  import { formatTimeRange, getTodayIsoDate } from '$lib/utils/timetableDate';

  const calendar = useCalendarStore();

  const todayIso = $derived(getTodayIsoDate());
</script>

<div
  data-testid="calendar-workspace"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[#f5f6f8]"
>
  <!-- Dedicated 56px Calendar header -->
  <header
    class="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-slate-200 bg-white px-6"
  >
    <div class="flex min-w-0 items-center gap-3">
      <span
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
      >
        <Calendar class="h-4 w-4" aria-hidden="true" />
      </span>
      <h1 class="truncate text-base font-semibold tracking-tight text-slate-900">Calendar</h1>

      <div
        role="group"
        aria-label="Month navigation"
        class="ml-2 inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-white p-0.5 shadow-2xs"
      >
        <button
          type="button"
          aria-label="Previous month"
          onclick={() => calendar.goToPreviousMonth()}
          class="rounded-md p-1 text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          <ChevronLeft class="h-4 w-4" />
        </button>
        <button
          type="button"
          onclick={() => calendar.goToToday()}
          class="rounded-md px-2.5 py-1 text-xs font-semibold text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          Today
        </button>
        <button
          type="button"
          aria-label="Next month"
          onclick={() => calendar.goToNextMonth()}
          class="rounded-md p-1 text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          <ChevronRight class="h-4 w-4" />
        </button>
      </div>

      <span
        data-testid="calendar-month-label"
        class="truncate text-sm font-semibold tabular-nums text-slate-800"
      >
        {calendar.monthLabel}
      </span>
    </div>

    <div class="flex shrink-0 items-center gap-2 text-xs text-slate-500 tabular-nums">
      <span>
        {calendar.eventsForDisplayedMonth.length}
        {calendar.eventsForDisplayedMonth.length === 1 ? 'Event' : 'Events'}
      </span>
      <span aria-hidden="true" class="text-slate-300">·</span>
      <span>
        {calendar.openTodos.length} open {calendar.openTodos.length === 1 ? 'Todo' : 'Todos'}
      </span>
    </div>
  </header>

  {#if calendar.errorMessage}
    <div
      role="alert"
      class="mx-6 mt-4 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-800"
    >
      <span>{calendar.errorMessage}</span>
      <button
        type="button"
        onclick={() => calendar.clearError()}
        class="text-xs font-medium text-rose-700 hover:text-rose-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  <!-- Split workspace shell: Calendar Events for displayed month + Todos rail -->
  <div class="flex min-h-0 flex-1 overflow-hidden">
    <section
      aria-label="Calendar Events"
      data-testid="calendar-events-list"
      class="min-w-0 flex-1 overflow-y-auto p-6"
    >
      <div class="mx-auto max-w-4xl">
        <div class="mb-3 flex items-center justify-between">
          <h2 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
            Events in {calendar.monthLabel}
          </h2>
        </div>

        {#if calendar.eventsForDisplayedMonth.length === 0}
          <div
            class="rounded-xl border border-dashed border-slate-300 bg-white px-6 py-10 text-center"
          >
            <p class="text-sm font-medium text-slate-700">
              No Calendar Events in {calendar.monthLabel}
            </p>
            <p class="mt-1 text-xs text-slate-500">
              School happenings, performances, and multi-day events for this month will appear here.
            </p>
          </div>
        {:else}
          <ul class="space-y-2">
            {#each calendar.eventsForDisplayedMonth as event (event.id)}
              {@const colorOption = getThemeColorOption(event.color)}
              <li
                data-testid="calendar-event-item"
                class="flex items-start justify-between gap-4 rounded-xl border border-slate-200 bg-white px-4 py-3 shadow-2xs"
              >
                <div class="flex min-w-0 items-start gap-3">
                  <span
                    class="mt-1.5 h-2.5 w-2.5 shrink-0 rounded-full {colorOption.swatchClass}"
                    aria-hidden="true"
                  ></span>
                  <div class="min-w-0">
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="truncate text-sm font-semibold text-slate-900">
                        {event.title}
                      </span>
                      <span
                        class="inline-flex items-center rounded-md px-2 py-0.5 text-[11px] font-medium tabular-nums {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                      >
                        {formatEventDateSpan(event.startDate, event.endDate)}
                      </span>
                      {#if event.startTime}
                        <span
                          class="inline-flex items-center gap-1 text-xs tabular-nums text-slate-500"
                        >
                          <Clock class="h-3 w-3 text-slate-400" aria-hidden="true" />
                          {formatTimeRange(event.startTime, event.endTime)}
                        </span>
                      {/if}
                    </div>
                    {#if event.notes}
                      <p class="mt-1 text-xs text-slate-600">{event.notes}</p>
                    {/if}
                  </div>
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    </section>

    <aside
      aria-label="Todos"
      data-testid="calendar-todos-list"
      class="flex w-80 shrink-0 flex-col border-l border-slate-200 bg-white"
    >
      <div class="flex items-center justify-between border-b border-slate-200 px-4 py-3">
        <h2 class="text-sm font-semibold text-slate-900">Todos</h2>
        <span class="text-xs font-medium tabular-nums text-slate-500">
          {calendar.openTodos.length} open
        </span>
      </div>

      <div class="flex-1 overflow-y-auto p-3">
        {#if calendar.todos.length === 0}
          <div class="rounded-lg border border-dashed border-slate-200 px-4 py-8 text-center">
            <p class="text-xs font-medium text-slate-600">No Todos yet</p>
            <p class="mt-1 text-[11px] text-slate-500">
              Non-prep reminders like permission slips or costume orders stay organized here.
            </p>
          </div>
        {:else}
          <ul class="space-y-1.5">
            {#each calendar.openTodos as todo (todo.id)}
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
                        <span
                          class="inline-flex max-w-[160px] items-center gap-1 truncate rounded px-1.5 py-0.5 text-[10px] font-medium {linkedColor.badgeBgClass} {linkedColor.badgeTextClass}"
                        >
                          <span
                            class="h-1.5 w-1.5 shrink-0 rounded-full {linkedColor.swatchClass}"
                            aria-hidden="true"
                          ></span>
                          <span class="truncate">{linkedEvent.title}</span>
                        </span>
                      {/if}
                    </div>
                  {/if}
                </div>
              </li>
            {/each}
          </ul>

          {#if calendar.completedTodos.length > 0}
            <div class="mt-4 border-t border-slate-100 pt-3">
              <div class="flex items-center gap-1.5 px-1 text-xs font-medium text-slate-500">
                <CheckCircle2 class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
                <span>Completed ({calendar.completedTodos.length})</span>
              </div>
            </div>
          {/if}
        {/if}
      </div>
    </aside>
  </div>
</div>
