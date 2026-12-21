<script lang="ts">
  import { Check, ClipboardCheck, Printer } from 'lucide-svelte';
  import type {
    CalendarEvent,
    CalendarTodo,
    LessonDetail,
    PrepChecklistAssetItem,
    Theme,
    TimetableItemTarget,
    TimetablePlacedItem,
    TimetableWeekDay,
    TimetableWeekRow,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { getWeekdayMeta } from '$lib/utils/timetableDate';
  import {
    computeDayPrepStats,
    getDayPrepRows,
    getDayProps,
    getTargetThemeIds,
    getTargetThemeSwatch,
    getTargetTitle,
  } from '$lib/utils/timetableDayDisplay';
  import {
    getTargetId,
    UNSCHEDULED_ZONE_KEY,
    type TimetableDndController,
  } from '$lib/utils/timetableDnd.svelte';
  import { isStepDone, type TimetablePrep } from '$lib/utils/timetablePrep.svelte';
  import TimetableDayPrepStepPills from './TimetableDayPrepStepPills.svelte';

  interface Props {
    selectedDate: string;
    selectedDay: TimetableWeekDay | null;
    visibleRows: TimetableWeekRow[];
    prepAssetsById: ReadonlyMap<string, PrepChecklistAssetItem>;
    prep: TimetablePrep;
    lessonDetailsById: ReadonlyMap<string, LessonDetail>;
    calendarEvents: CalendarEvent[];
    todosDue: CalendarTodo[];
    unscheduledItems: TimetablePlacedItem[];
    themesById: ReadonlyMap<string, Theme>;
    dnd: TimetableDndController;
    onPrintDayRemaining: () => void;
    onOpenFullPrepDrawer: () => void;
    onInspectCalendarEvent: (eventId: string) => void;
    onToggleTodo: (todoId: string, completed: boolean) => void;
    onInspectPrepAsset: (assetId: string) => void;
    onInspectItem: (target: TimetableItemTarget) => void;
    onPlaceUnscheduledItem: (placementId: string) => void;
  }

  let {
    selectedDate,
    selectedDay,
    visibleRows,
    prepAssetsById,
    prep,
    lessonDetailsById,
    calendarEvents,
    todosDue,
    unscheduledItems,
    themesById,
    dnd,
    onPrintDayRemaining,
    onOpenFullPrepDrawer,
    onInspectCalendarEvent,
    onToggleTodo,
    onInspectPrepAsset,
    onInspectItem,
    onPlaceUnscheduledItem,
  }: Props = $props();

  let prepFilter = $state<'remaining' | 'all'>('all');

  const dayMeta = $derived(
    selectedDay ? getWeekdayMeta(selectedDay.weekday) : { shortLabel: 'Day', longLabel: selectedDate }
  );
  const shortDayLabel = $derived(dayMeta.shortLabel);
  const longDayLabel = $derived(dayMeta.longLabel);

  const dayPrepRows = $derived(
    getDayPrepRows(selectedDay, visibleRows, prepAssetsById, lessonDetailsById)
  );
  const prepStats = $derived(computeDayPrepStats(dayPrepRows));
  const visiblePrepRows = $derived(
    prepFilter === 'remaining'
      ? dayPrepRows.filter(
          ({ item }) =>
            !item.alreadyMade && item.steps.some((step) => !isStepDone(item, step))
        )
      : dayPrepRows
  );
  const dayProps = $derived(getDayProps(selectedDay, visibleRows, lessonDetailsById));
  const openTodoCount = $derived(todosDue.filter((todo) => !todo.completedAt).length);
  const isTrayDropOver = $derived(dnd.isZoneOver(UNSCHEDULED_ZONE_KEY));

  function eventColorClasses(color: string): { dot: string; bg: string; text: string } {
    const opt = getThemeColorOption(color);
    return {
      dot: opt.swatchClass,
      bg: opt.badgeBgClass,
      text: opt.badgeTextClass,
    };
  }
</script>

<aside
  data-testid="timetable-day-rail"
  class="w-full shrink-0 space-y-3.5 md:w-72 lg:w-80 md:sticky md:top-0 md:self-start"
>
  <!-- 1. Day Prep Steps (top priority) -->
  <section
    data-testid="day-rail-prep"
    class="rounded-2xl border border-slate-200 bg-white p-4 shadow-2xs"
  >
    <div class="flex items-center justify-between gap-2">
      <div class="flex items-center gap-1.5">
        <ClipboardCheck class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
        <h2 class="text-xs font-semibold text-slate-900">{shortDayLabel} Prep Steps</h2>
      </div>
      {#if prepStats.totalAssets === 0}
        <span class="text-[11px] text-slate-500">None</span>
      {:else if prepStats.isReady}
        <span
          class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700"
        >
          <Check class="h-3 w-3" aria-hidden="true" />
          <span>Ready</span>
        </span>
      {:else}
        <span
          class="rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-bold tabular-nums text-amber-800"
        >
          {prepStats.remainingSteps} left
        </span>
      {/if}
    </div>

    {#if dayPrepRows.length > 0}
      <div class="mt-2.5 flex items-center justify-between gap-2">
        <div
          role="group"
          aria-label="Filter day Prep Steps"
          class="inline-flex rounded-md border border-slate-200 bg-slate-50 p-0.5 text-[11px]"
        >
          <button
            type="button"
            aria-pressed={prepFilter === 'remaining'}
            onclick={() => (prepFilter = 'remaining')}
            class="rounded px-2 py-0.5 font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {prepFilter === 'remaining'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            Remaining{prepStats.remainingSteps > 0 ? ` (${prepStats.remainingSteps})` : ''}
          </button>
          <button
            type="button"
            aria-pressed={prepFilter === 'all'}
            onclick={() => (prepFilter = 'all')}
            class="rounded px-2 py-0.5 font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {prepFilter === 'all'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            All ({dayPrepRows.length})
          </button>
        </div>
        {#if prepStats.totalSteps > 0}
          <span class="text-[11px] tabular-nums text-slate-500">
            {prepStats.doneSteps}/{prepStats.totalSteps}
          </span>
        {/if}
      </div>
    {/if}

    {#if dayPrepRows.length === 0}
      <p class="mt-2 text-xs text-slate-500">No Prep Steps scheduled for {longDayLabel}.</p>
    {:else if visiblePrepRows.length === 0}
      <div
        class="mt-3 flex items-center gap-2 rounded-xl border border-emerald-200/70 bg-emerald-50/70 px-3 py-2.5 text-xs font-medium text-emerald-800"
      >
        <Check class="h-4 w-4 shrink-0 text-emerald-600" aria-hidden="true" />
        <span>All {longDayLabel} Prep Steps complete.</span>
      </div>
    {:else}
      <div class="mt-3 divide-y divide-slate-100">
        {#each visiblePrepRows as row (row.item.assetId)}
          <div class="py-2.5 first:pt-0 last:pb-0">
            <div class="flex items-baseline justify-between gap-2">
              <button
                type="button"
                onclick={() => onInspectPrepAsset(row.item.assetId)}
                class="truncate text-left text-xs font-medium text-slate-800 hover:text-emerald-700 hover:underline focus-visible:outline-none focus-visible:underline"
              >
                {row.item.title}
              </button>
              <span class="shrink-0 text-[11px] tabular-nums text-slate-400">{row.slotTime}</span>
            </div>
            {#if row.parentTitle}
              <div class="mt-0.5 truncate text-[11px] text-slate-500">{row.parentTitle}</div>
            {/if}
            <div class="mt-1.5 flex flex-wrap gap-1.5">
              <TimetableDayPrepStepPills prepItem={row.item} {prep} testId="rail-prep-step" />
            </div>
          </div>
        {/each}
      </div>
    {/if}

    <div class="mt-3 flex items-center justify-between gap-2 border-t border-slate-100 pt-2.5">
      {#if prepStats.remainingPrint > 0}
        <button
          type="button"
          data-testid="rail-print-remaining-btn"
          onclick={onPrintDayRemaining}
          class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-2.5 py-1.5 text-[11px] font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <Printer class="h-3 w-3" aria-hidden="true" />
          <span>Print {prepStats.remainingPrint} remaining</span>
        </button>
      {:else}
        <span></span>
      {/if}
      <button
        type="button"
        data-testid="rail-full-week-prep-btn"
        onclick={onOpenFullPrepDrawer}
        class="text-[11px] font-semibold text-slate-600 hover:text-emerald-700 focus-visible:outline-none focus-visible:underline"
      >
        Full week →
      </button>
    </div>
  </section>

  <!-- 2. Calendar Events (read-only) -->
  <section
    data-testid="day-rail-events"
    class="rounded-2xl border border-slate-200 bg-white p-4 shadow-2xs"
  >
    <div class="flex items-center justify-between gap-2">
      <h2 class="text-xs font-semibold text-slate-900">Calendar Events</h2>
      <span class="text-[11px] tabular-nums text-slate-500">{calendarEvents.length}</span>
    </div>
    {#if calendarEvents.length === 0}
      <p class="mt-2 text-xs text-slate-500">No Calendar Events on {longDayLabel}.</p>
    {:else}
      <div class="mt-2.5 space-y-1.5">
        {#each calendarEvents as event (event.id)}
          {@const style = eventColorClasses(event.color)}
          <button
            type="button"
            data-testid="day-rail-event-btn"
            onclick={() => onInspectCalendarEvent(event.id)}
            class="flex w-full items-center gap-2 rounded-lg border border-slate-200/70 {style.bg} px-2.5 py-2 text-left text-xs {style.text} transition hover:brightness-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
          >
            <span class="h-2 w-2 shrink-0 rounded-full {style.dot}" aria-hidden="true"></span>
            <div class="min-w-0 flex-1">
              <div class="truncate font-medium">{event.title}</div>
              <div class="text-[11px] tabular-nums opacity-80">
                {event.startTime ? event.startTime : 'All day'}
              </div>
            </div>
          </button>
        {/each}
      </div>
    {/if}
  </section>

  <!-- 3. Day Props -->
  <section
    data-testid="day-rail-props"
    class="rounded-2xl border border-slate-200 bg-white p-4 shadow-2xs"
  >
    <div class="flex items-center justify-between gap-2">
      <h2 class="text-xs font-semibold text-slate-900">{shortDayLabel} Props</h2>
      <span class="text-[11px] tabular-nums text-slate-500">{dayProps.length}</span>
    </div>
    {#if dayProps.length === 0}
      <p class="mt-2 text-xs text-slate-500">No classroom Props required for {longDayLabel}.</p>
    {:else}
      <ul class="mt-2.5 space-y-2">
        {#each dayProps as propEntry (propEntry.label)}
          <li class="flex items-start gap-2 text-xs">
            <span class="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-600" aria-hidden="true"></span>
            <div class="min-w-0">
              <div class="font-medium text-slate-800">{propEntry.label}</div>
              <div class="text-[11px] text-slate-500">
                {propEntry.occurrences.map((occ) => `${occ.time} · ${occ.lessonTitle}`).join(', ')}
              </div>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <!-- 4. Todos Due [Day] (strictly conditional: hidden when 0 Todos) -->
  {#if todosDue.length > 0}
    <section
      data-testid="day-rail-todos"
      class="rounded-2xl border border-slate-200 bg-white p-4 shadow-2xs"
    >
      <div class="flex items-center justify-between gap-2">
        <h2 class="text-xs font-semibold text-slate-900">Todos Due {shortDayLabel}</h2>
        <span class="text-[11px] tabular-nums text-slate-500">{openTodoCount} open</span>
      </div>
      <div class="mt-2.5 space-y-1.5">
        {#each todosDue as todo (todo.id)}
          {@const completed = Boolean(todo.completedAt)}
          <label
            data-testid="day-rail-todo-item"
            class="flex cursor-pointer items-start gap-2 rounded-lg p-1.5 text-xs transition hover:bg-slate-50"
          >
            <input
              type="checkbox"
              checked={completed}
              onchange={() => onToggleTodo(todo.id, !completed)}
              class="mt-0.5 h-3.5 w-3.5 rounded border-slate-300 accent-emerald-600"
            />
            <div class="min-w-0">
              <div class={completed ? 'text-slate-400 line-through' : 'font-medium text-slate-800'}>
                {todo.title}
              </div>
            </div>
          </label>
        {/each}
      </div>
    </section>
  {/if}

  <!-- 5. Unscheduled Tray (drop zone + drag source + quick + Place) -->
  <section
    aria-label="Unscheduled Tray"
    data-testid="day-rail-unscheduled"
    data-drop-over={isTrayDropOver ? 'true' : 'false'}
    ondragover={(event) => dnd.handleZoneDragOver(event, UNSCHEDULED_ZONE_KEY)}
    ondragleave={(event) => dnd.handleZoneDragLeave(event, UNSCHEDULED_ZONE_KEY)}
    ondrop={(event) => dnd.handleDropOnZone(event, { kind: 'unscheduled' })}
    class="rounded-2xl border p-4 shadow-2xs transition-colors {isTrayDropOver
      ? 'border-emerald-400 bg-emerald-50/40 ring-2 ring-emerald-300/60'
      : 'border-slate-200 bg-white'}"
  >
    <div class="flex items-center justify-between gap-2">
      <h2 class="text-xs font-semibold text-slate-900">Unscheduled Tray</h2>
      <span class="text-[11px] tabular-nums text-slate-500">{unscheduledItems.length} this week</span>
    </div>
    {#if unscheduledItems.length === 0}
      <p class="mt-2 text-xs text-slate-500">All weekly items have been placed in Slots.</p>
    {:else}
      <div role="list" class="mt-2.5 space-y-1.5">
        {#each unscheduledItems as item (item.id)}
          {@const title = getTargetTitle(item.target)}
          {@const swatch = getTargetThemeSwatch(getTargetThemeIds(item.target), themesById)}
          <div
            role="listitem"
            draggable="true"
            data-testid="day-rail-unscheduled-item"
            data-placement-id={item.id}
            data-item-id={getTargetId(item.target)}
            ondragstart={(event) => dnd.startPlacedDrag(event, item.id)}
            ondragend={() => dnd.endDrag()}
            class="flex cursor-grab items-center justify-between gap-2 rounded-lg border border-slate-200/80 bg-slate-50/70 px-2.5 py-2 active:cursor-grabbing"
          >
            <button
              type="button"
              onclick={() => onInspectItem(item.target)}
              class="min-w-0 flex-1 text-left focus-visible:outline-none focus-visible:underline"
            >
              <div class="flex items-center gap-1.5">
                <span class="h-2 w-2 shrink-0 rounded-full {swatch}" aria-hidden="true"></span>
                <span class="truncate text-xs font-medium text-slate-800">{title}</span>
              </div>
              <div class="text-[11px] text-slate-500">
                {item.target.itemKind === 'lesson'
                  ? 'Lesson'
                  : item.target.itemKind === 'assetGroup'
                    ? 'Asset Group'
                    : 'Asset'}
              </div>
            </button>
            <button
              type="button"
              data-testid="day-rail-place-unscheduled-btn"
              onclick={() => onPlaceUnscheduledItem(item.id)}
              title="Place in next open Slot on {longDayLabel}"
              class="shrink-0 rounded-md border border-slate-200 bg-white px-2 py-1 text-[11px] font-semibold text-emerald-700 transition hover:border-emerald-300 hover:bg-emerald-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
            >
              + Place
            </button>
          </div>
        {/each}
      </div>
    {/if}
  </section>
</aside>
