<script lang="ts">
  import { Check, Plus } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import type { CalendarEvent, CalendarTodo } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatEventDateSpan } from '$lib/utils/calendarDate';
  import { formatTimeRange, getTodayIsoDate } from '$lib/utils/timetableDate';

  const WEEKDAY_HEADERS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as const;
  const TRACK_HEIGHT_PX = 24;

  const calendar = useCalendarStore();

  const todayIso = $derived(getTodayIsoDate());
  const weeks = $derived(calendar.monthGridWeeks);

  // Drag-across-days multi-day span selection state
  let dragAnchorDate = $state<string | null>(null);
  let dragCurrentDate = $state<string | null>(null);
  let dragEndCellEl = $state<HTMLElement | null>(null);

  const dragSpan = $derived.by(() => {
    if (!dragAnchorDate || !dragCurrentDate) {
      return null;
    }
    return dragAnchorDate <= dragCurrentDate
      ? { start: dragAnchorDate, end: dragCurrentDate }
      : { start: dragCurrentDate, end: dragAnchorDate };
  });

  function isDateInDragSpan(isoDate: string): boolean {
    return dragSpan !== null && isoDate >= dragSpan.start && isoDate <= dragSpan.end;
  }

  function handleDayMouseDown(event: MouseEvent, isoDate: string, cellEl: HTMLElement) {
    if (event.button !== 0) {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (target?.closest('button, input, a, [role="checkbox"]')) {
      return;
    }
    dragAnchorDate = isoDate;
    dragCurrentDate = isoDate;
    dragEndCellEl = cellEl;
  }

  function handleDayMouseEnter(isoDate: string, cellEl: HTMLElement) {
    if (!dragAnchorDate) {
      return;
    }
    dragCurrentDate = isoDate;
    dragEndCellEl = cellEl;
  }

  function handleWindowMouseUp() {
    if (!dragAnchorDate || !dragCurrentDate) {
      return;
    }
    const start = dragAnchorDate <= dragCurrentDate ? dragAnchorDate : dragCurrentDate;
    const end = dragAnchorDate <= dragCurrentDate ? dragCurrentDate : dragAnchorDate;
    const anchorEl = dragEndCellEl;

    dragAnchorDate = null;
    dragCurrentDate = null;
    dragEndCellEl = null;

    if (start !== end) {
      calendar.openQuickAdd(start, end, `calendar-drag:${start}:${end}`, anchorEl);
    }
  }

  function handleDayDoubleClick(event: MouseEvent, isoDate: string, cellEl: HTMLElement) {
    const target = event.target as HTMLElement | null;
    if (target?.closest('button, input, a, [role="checkbox"]')) {
      return;
    }
    calendar.openQuickAdd(isoDate, isoDate, `calendar-day-add:${isoDate}`, cellEl);
  }

  function buildEventTooltip(event: CalendarEvent): string {
    const parts = [event.title, formatEventDateSpan(event.startDate, event.endDate)];
    if (event.startTime) {
      parts.push(formatTimeRange(event.startTime, event.endTime));
    }
    if (event.notes) {
      parts.push(event.notes);
    }
    return parts.join(' · ');
  }

  async function handleToggleGridTodo(todo: CalendarTodo) {
    const updated = await calendar.setTodoCompleted(todo.id, true);
    if (updated) {
      calendar.announce(`Completed "${todo.title}".`);
    }
  }
</script>

<svelte:window onmouseup={handleWindowMouseUp} />

<div
  data-testid="calendar-month-grid"
  class="flex min-h-0 flex-1 flex-col overflow-hidden bg-white select-none"
>
  <!-- Monday-start weekday header -->
  <div class="grid shrink-0 grid-cols-7 border-b border-slate-200 bg-slate-50/80">
    {#each WEEKDAY_HEADERS as label, idx}
      {@const isWeekend = idx >= 5}
      <div
        data-testid="calendar-weekday-header"
        class="border-r border-slate-200/70 px-2.5 py-2 text-[11px] font-semibold uppercase tracking-wider last:border-r-0 {isWeekend
          ? 'bg-slate-100/60 text-slate-500'
          : 'text-slate-600'}"
      >
        {label}
      </div>
    {/each}
  </div>

  <!-- Week rows with horizontal band allocation -->
  <div class="flex min-h-0 flex-1 flex-col overflow-y-auto">
    {#each weeks as week (week.weekStart)}
      <div
        data-testid="calendar-week-row"
        data-week-start={week.weekStart}
        class="relative grid min-h-[126px] flex-1 grid-cols-7 border-b border-slate-200/80 last:border-b-0"
      >
        <!-- Day cells layer -->
        {#each week.days as day (day.isoDate)}
          {@const isToday = day.isoDate === todayIso}
          {@const isDragSelected = isDateInDragSpan(day.isoDate)}
          <div
            role="presentation"
            data-testid="calendar-day-cell"
            data-date={day.isoDate}
            data-today={isToday ? 'true' : undefined}
            data-weekend={day.isWeekend ? 'true' : undefined}
            data-in-month={day.inDisplayedMonth ? 'true' : 'false'}
            data-drag-selected={isDragSelected ? 'true' : undefined}
            onmousedown={(e) => handleDayMouseDown(e, day.isoDate, e.currentTarget)}
            onmouseenter={(e) => handleDayMouseEnter(day.isoDate, e.currentTarget)}
            ondblclick={(e) => handleDayDoubleClick(e, day.isoDate, e.currentTarget)}
            class="group relative flex flex-col border-r border-slate-200/70 px-1.5 pt-1 pb-1.5 transition-colors last:border-r-0 {isDragSelected
              ? 'bg-emerald-50/90 ring-1 ring-inset ring-emerald-400/70'
              : day.isWeekend
                ? 'bg-slate-50/70'
                : 'bg-white'} {isToday && !isDragSelected ? 'ring-1 ring-inset ring-emerald-500/35' : ''}"
          >
            <!-- Day numeral + hover/focus '+' quick-add affordance -->
            <div class="flex h-6 items-center justify-between gap-1">
              <span
                class="inline-flex h-5 min-w-5 items-center justify-center rounded-full px-1 text-xs tabular-nums {isToday
                  ? 'bg-emerald-600 font-semibold text-white'
                  : day.inDisplayedMonth
                    ? 'font-medium text-slate-800'
                    : 'font-normal text-slate-400'}"
              >
                {day.dayOfMonth}
              </span>

              <button
                type="button"
                aria-label="Add event on {day.isoDate}"
                data-popover-trigger="calendar-day-add:{day.isoDate}"
                onclick={(e) => {
                  e.stopPropagation();
                  calendar.openQuickAdd(
                    day.isoDate,
                    day.isoDate,
                    `calendar-day-add:${day.isoDate}`,
                    e.currentTarget
                  );
                }}
                class="flex h-5 w-5 items-center justify-center rounded-md text-slate-400 opacity-0 transition group-hover:opacity-100 hover:bg-slate-200/80 hover:text-slate-700 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
              >
                <Plus class="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            </div>

            <!-- Inline dated open Todos & +N more rendered below this day's visible event ribbon tracks -->
            <div
              class="flex flex-1 flex-col gap-0.5"
              style="margin-top: {day.visibleEventTrackSlots * TRACK_HEIGHT_PX}px;"
            >
              {#each day.visibleTodos as todo (todo.id)}
                {@const linkedEvent = todo.eventId
                  ? (calendar.eventsById.get(todo.eventId) ?? null)
                  : null}
                {@const linkedColor = linkedEvent ? getThemeColorOption(linkedEvent.color) : null}
                <div
                  data-testid="calendar-grid-todo-row"
                  data-todo-id={todo.id}
                  class="flex h-[22px] items-center gap-1 rounded border border-slate-200/80 bg-white px-1.5 text-[11px] text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
                >
                  <button
                    type="button"
                    role="checkbox"
                    aria-checked="false"
                    aria-label="Complete {todo.title}"
                    onclick={(e) => {
                      e.stopPropagation();
                      void handleToggleGridTodo(todo);
                    }}
                    class="flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded border border-slate-300 bg-white text-transparent transition hover:border-emerald-600 hover:text-emerald-600/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
                  >
                    <Check class="h-2.5 w-2.5" strokeWidth={3} aria-hidden="true" />
                  </button>

                  {#if linkedColor}
                    <span
                      data-testid="grid-todo-event-dot"
                      title={linkedEvent?.title}
                      class="h-1.5 w-1.5 shrink-0 rounded-full {linkedColor.swatchClass}"
                      aria-hidden="true"
                    ></span>
                  {/if}

                  <button
                    type="button"
                    onclick={(e) => {
                      e.stopPropagation();
                      calendar.selectTodo(todo.id);
                    }}
                    class="min-w-0 flex-1 truncate text-left font-medium text-slate-700 focus-visible:outline-none focus-visible:underline"
                  >
                    {todo.title}
                  </button>
                </div>
              {/each}

              {#if day.hiddenCount > 0}
                <button
                  type="button"
                  data-testid="calendar-day-overflow-btn"
                  data-popover-trigger="calendar-day-overflow:{day.isoDate}"
                  onclick={(e) => {
                    e.stopPropagation();
                    calendar.openDayOverflow(
                      day.isoDate,
                      `calendar-day-overflow:${day.isoDate}`,
                      e.currentTarget
                    );
                  }}
                  class="mt-0.5 self-start rounded px-1.5 py-0.5 text-[11px] font-semibold tabular-nums text-slate-600 transition hover:bg-slate-200/70 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
                >
                  +{day.hiddenCount} more
                </button>
              {/if}
            </div>
          </div>
        {/each}

        <!-- Horizontal Calendar Event ribbon bands overlay (multi-day + single-day) -->
        {#if week.visibleEventSegments.length > 0}
          <div
            class="pointer-events-none absolute inset-x-0 top-7 grid grid-cols-7 gap-y-0.5 px-1"
            style="grid-auto-rows: 22px;"
          >
            {#each week.visibleEventSegments as seg (`${week.weekStart}:${seg.event.id}`)}
              {@const colorOption = getThemeColorOption(seg.event.color)}
              {@const isSelected = calendar.selectedEvent?.id === seg.event.id}
              <button
                type="button"
                data-testid="calendar-event-ribbon"
                data-event-id={seg.event.id}
                data-multiday={seg.isMultiDay ? 'true' : 'false'}
                data-col-span={seg.colSpan}
                title={buildEventTooltip(seg.event)}
                onclick={(e) => {
                  e.stopPropagation();
                  calendar.selectEvent(seg.event.id);
                }}
                style="grid-column: {seg.startCol + 1} / span {seg.colSpan}; grid-row: {seg.track + 1};"
                class="pointer-events-auto mx-0.5 flex h-[22px] min-w-0 items-center gap-1.5 px-1.5 text-left text-[11px] font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {colorOption.badgeBgClass} {colorOption.badgeTextClass} {seg.continuesBefore
                  ? 'rounded-l-none pl-1.5'
                  : 'rounded-l-md'} {seg.continuesAfter ? 'rounded-r-none pr-1.5' : 'rounded-r-md'} {isSelected
                  ? 'ring-2 ring-emerald-600'
                  : 'hover:brightness-95'}"
              >
                {#if !seg.continuesBefore}
                  <span
                    class="h-1.5 w-1.5 shrink-0 rounded-full {colorOption.swatchClass}"
                    aria-hidden="true"
                  ></span>
                {/if}
                {#if seg.event.startTime && !seg.continuesBefore}
                  <span class="shrink-0 text-[10px] font-semibold tabular-nums opacity-80">
                    {formatTimeRange(seg.event.startTime, seg.event.endTime)}
                  </span>
                {/if}
                <span class="min-w-0 flex-1 truncate">{seg.event.title}</span>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
  </div>
</div>
