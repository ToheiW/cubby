<script lang="ts">
  import { Check } from 'lucide-svelte';
  import type {
    PrepChecklistDaySummary,
    TimetableWeek,
    TimetableWeekRow,
  } from '$lib/types';
  import { getTodayIsoDate, getWeekdayMeta } from '$lib/utils/timetableDate';

  interface Props {
    week: TimetableWeek;
    visibleRows: TimetableWeekRow[];
    selectedDate: string;
    isInactiveWeekendDay: boolean;
    prepDayByWeekday: ReadonlyMap<number, PrepChecklistDaySummary>;
    compactQuietSlots: boolean;
    onSelectDate: (isoDate: string) => void;
    onToggleCompactQuiet: () => void;
  }

  let {
    week,
    visibleRows,
    selectedDate,
    isInactiveWeekendDay,
    prepDayByWeekday,
    compactQuietSlots,
    onSelectDate,
    onToggleCompactQuiet,
  }: Props = $props();

  const todayIso = $derived(getTodayIsoDate());

  const dayItemCounts = $derived.by((): Map<number, number> => {
    const counts = new Map<number, number>();
    for (const day of week.days) {
      counts.set(day.weekday, 0);
    }
    for (const row of visibleRows) {
      for (const slot of row.slots) {
        counts.set(slot.weekday, (counts.get(slot.weekday) ?? 0) + slot.items.length);
      }
    }
    return counts;
  });

  function dayNumber(isoDate: string): string {
    const parts = isoDate.split('-');
    const parsed = Number.parseInt(parts[2] ?? '', 10);
    return Number.isNaN(parsed) ? '' : String(parsed);
  }
</script>

<div
  data-testid="timetable-day-strip"
  class="sticky top-0 z-10 shrink-0 border-b border-slate-200 bg-white px-4 py-2 lg:px-6"
>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div
      role="tablist"
      aria-label="Days of this Timetable Week"
      class="grid min-w-0 flex-1 gap-1.5 max-w-3xl"
      style:grid-template-columns="repeat({Math.max(1, week.days.length)}, minmax(84px, 1fr))"
    >
      {#each week.days as day (day.weekday)}
        {@const meta = getWeekdayMeta(day.weekday)}
        {@const isSelected = !isInactiveWeekendDay && day.date === selectedDate}
        {@const isToday = day.date === todayIso}
        {@const prepSummary = prepDayByWeekday.get(day.weekday)}
        {@const plannedCount = dayItemCounts.get(day.weekday) ?? 0}
        {@const hasPrep = Boolean(prepSummary && prepSummary.totalAssets > 0)}
        {@const remainingSteps = prepSummary?.remainingTotalCount ?? 0}
        {@const isReady = Boolean(prepSummary && prepSummary.totalAssets > 0 && prepSummary.isReady)}
        {@const statusTitle = day.isDayOff
          ? 'Day Off'
          : isReady
            ? 'Ready'
            : remainingSteps > 0
              ? `${remainingSteps} Prep ${remainingSteps === 1 ? 'Step' : 'Steps'} remaining`
              : 'No prep'}

        <button
          type="button"
          role="tab"
          aria-selected={isSelected}
          data-testid="day-strip-tab"
          data-date={day.date}
          data-weekday={day.weekday}
          data-day-off={day.isDayOff ? 'true' : 'false'}
          data-prep-ready={isReady ? 'true' : 'false'}
          onclick={() => onSelectDate(day.date)}
          class="lv-press flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-left transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {isSelected
            ? day.isDayOff
              ? 'border-amber-600 bg-amber-600 text-white shadow-xs'
              : 'border-emerald-700 bg-emerald-700 text-white shadow-xs'
            : isToday
              ? 'border-emerald-300 bg-emerald-50/50 text-slate-900 hover:bg-emerald-50'
              : day.isDayOff
                ? 'border-slate-200 bg-amber-50/40 text-slate-600 hover:bg-amber-50'
                : 'border-slate-200 bg-slate-50/60 text-slate-800 hover:border-slate-300 hover:bg-white'}"
        >
          <div class="min-w-0">
            <div class="flex items-center gap-1.5">
              <span class="text-xs font-semibold {isSelected ? 'text-white' : 'text-slate-900'}">
                {meta.shortLabel}
              </span>
              <span class="text-xs tabular-nums {isSelected ? 'text-white/80' : 'text-slate-500'}">
                {dayNumber(day.date)}
              </span>
              {#if isToday && !isSelected}
                <span class="h-1.5 w-1.5 rounded-full bg-emerald-600" title="Today"></span>
              {/if}
              {#if day.isExtraDay}
                <span
                  class="rounded px-1 text-[10px] font-semibold leading-tight {isSelected
                    ? 'bg-white/20 text-white'
                    : 'bg-sky-100 text-sky-800'}"
                >
                  +
                </span>
              {/if}
            </div>
            <div class="mt-0.5 truncate text-[11px] {isSelected ? 'text-white/80' : 'text-slate-500'}">
              {#if day.isDayOff}
                Day Off
              {:else if plannedCount === 0}
                Unplanned
              {:else}
                {plannedCount} {plannedCount === 1 ? 'item' : 'items'}
              {/if}
            </div>
          </div>

          <div class="shrink-0" title={statusTitle} data-testid="day-strip-readiness">
            {#if day.isDayOff}
              <span
                class="rounded px-1 py-0.5 text-[10px] font-semibold leading-none {isSelected
                  ? 'bg-white/20 text-white'
                  : 'bg-amber-100 text-amber-800'}"
              >
                Off
              </span>
            {:else if isReady}
              <span
                class="inline-flex h-4 w-4 items-center justify-center rounded-full {isSelected
                  ? 'bg-white/20 text-white'
                  : 'bg-emerald-50 text-emerald-700'}"
              >
                <Check class="h-2.5 w-2.5" aria-hidden="true" />
              </span>
            {:else if hasPrep && remainingSteps > 0}
              <span
                class="inline-flex items-center justify-center rounded-full px-1.5 py-0.5 text-[10px] font-bold leading-none tabular-nums {isSelected
                  ? 'bg-white/20 text-white'
                  : 'bg-amber-100 text-amber-800'}"
              >
                {remainingSteps}
              </span>
            {:else}
              <span
                class="block h-1.5 w-1.5 rounded-full {isSelected
                  ? 'bg-white/60'
                  : 'bg-slate-300'}"
              ></span>
            {/if}
          </div>
        </button>
      {/each}
    </div>

    <div class="flex shrink-0 items-center gap-2">
      <button
        type="button"
        data-testid="toggle-quiet-slots-btn"
        onclick={onToggleCompactQuiet}
        class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-50 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        {compactQuietSlots ? 'Show Lunch/Nap full' : 'Collapse Lunch/Nap'}
      </button>
    </div>
  </div>
</div>
