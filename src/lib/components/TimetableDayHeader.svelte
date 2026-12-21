<script lang="ts">
  import { CalendarOff, Check, Printer } from 'lucide-svelte';
  import { useCalendarStore, useTimetableStore } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import type { TimetableWeekDay } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatCalendarEventAriaLabel, formatCalendarEventTooltip } from '$lib/utils/calendarDate';
  import { formatDayPrepPill } from '$lib/utils/prepDisplay';
  import { formatDayHeaderDate, getTodayIsoDate, getWeekdayMeta } from '$lib/utils/timetableDate';
  import TimetableDayOffPopover from './TimetableDayOffPopover.svelte';
  import type { TimetablePopovers } from '$lib/utils/timetablePopovers.svelte';
  import type { OpenPrepDrawer } from '$lib/utils/timetablePrep.svelte';

  interface Props {
    popovers: TimetablePopovers;
    announce: (message: string) => void;
    openPrepDrawerWithFocus: OpenPrepDrawer;
    day: TimetableWeekDay;
    weekStartDate: string;
    alignRight: boolean;
  }

  let {
    popovers,
    announce,
    openPrepDrawerWithFocus,
    day,
    weekStartDate,
    alignRight,
  }: Props = $props();

  const timetable = useTimetableStore();
  const calendar = useCalendarStore();
  const shellModals = tryUseShellModals();
  const openDayOffWeekday = $derived(popovers.active?.kind === 'day-off' ? popovers.active.weekday : null);
  const todayIso = $derived(getTodayIsoDate());

  const meta = $derived(getWeekdayMeta(day.weekday));
  const isToday = $derived(day.date === todayIso);
  const dayPrep = $derived(timetable.prepDayByWeekday.get(day.weekday));
  const dayCalendarEvents = $derived(
    calendar.events.filter((event) => event.startDate <= day.date && event.endDate >= day.date)
  );

  function handleOpenCalendarEvent(eventId: string) {
    popovers.close();
    void calendar.openEvent(eventId);
  }

  function toggleDayOff(weekday: number) {
    popovers.active = openDayOffWeekday === weekday ? null : { kind: 'day-off', weekday };
  }

  async function handleSetDayOff(
    weekday: number,
    isDayOff: boolean,
    reason: string | null
  ): Promise<boolean> {
    const saved = await timetable.setDayOff(weekday, isDayOff, reason);
    if (saved) {
      const meta = getWeekdayMeta(weekday);
      announce(isDayOff ? `Marked ${meta.longLabel} as Day Off` : `Cleared Day Off for ${meta.longLabel}`);
    }
    return saved;
  }
</script>

<div
  data-testid="timetable-day-header"
  data-weekday={day.weekday}
  data-date={day.date}
  data-day-off={day.isDayOff ? 'true' : 'false'}
  data-extra-day={day.isExtraDay ? 'true' : 'false'}
  class="relative flex flex-col justify-between gap-1.5 border-r border-slate-200 px-3 py-2.5 last:rounded-tr-2xl last:border-r-0 {day.isDayOff
    ? 'bg-amber-50/70'
    : isToday
      ? 'bg-emerald-50/60'
      : ''}"
>
  <div class="flex flex-col gap-1.5">
    <div class="flex items-start justify-between gap-1.5">
      <div class="min-w-0">
        <button
          type="button"
          data-testid="timetable-day-header-zoom"
          title="Open {meta.longLabel} in Day View"
          onclick={() => {
            popovers.close();
            void timetable.openDay(day.date);
          }}
          class="group -mx-1 -my-0.5 block min-w-0 max-w-full rounded-md px-1 py-0.5 text-left transition hover:bg-slate-200/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <div class="flex items-center gap-1.5">
            <span
              class="truncate text-xs font-semibold group-hover:underline {day.isDayOff
                ? 'text-slate-500 line-through decoration-amber-500/70'
                : isToday
                  ? 'text-emerald-800'
                  : 'text-slate-900'}"
            >
              {meta.longLabel}
            </span>
            {#if day.isExtraDay}
              <span
                class="rounded bg-sky-100 px-1.5 py-0.5 text-[11px] font-semibold uppercase tracking-wide text-sky-800"
              >
                Extra
              </span>
            {/if}
          </div>
          <div
            class="text-[11px] {day.isDayOff
              ? 'text-slate-600'
              : isToday
                ? 'font-medium text-emerald-700'
                : 'text-slate-600'}"
          >
            {formatDayHeaderDate(day.date)}
          </div>
        </button>
      </div>

      <div class="flex shrink-0 items-center gap-1">
        {#if isToday}
          <span
            class="rounded-full bg-emerald-700 px-2 py-0.5 text-[11px] font-semibold text-white"
          >
            Today
          </span>
        {/if}
        {#if !day.isDayOff && dayPrep && dayPrep.totalAssets > 0}
          {#if dayPrep.remainingPrintCount > 0}
            <button
              type="button"
              data-testid="print-day-btn"
              data-print-state="active"
              aria-label="Print {dayPrep.dayName} ({dayPrep.remainingPrintCount} to print)"
              title="Print {dayPrep.dayName} ({dayPrep.remainingPrintCount} to print)"
              onclick={() =>
                shellModals?.openPrintBatch({
                  kind: 'timetableDay',
                  weekStartDate,
                  weekday: day.weekday,
                })}
              class="inline-flex h-6 items-center gap-1 rounded-md px-1.5 text-[11px] font-semibold tabular-nums text-slate-700 transition hover:bg-slate-200/70 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
            >
              <Printer class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <span>{dayPrep.remainingPrintCount}</span>
            </button>
          {:else}
            <button
              type="button"
              data-testid="print-day-btn"
              data-print-state="reprint"
              aria-label="Reprint {dayPrep.dayName}"
              title="Reprint {dayPrep.dayName} (all already printed)"
              onclick={() =>
                shellModals?.openPrintBatch({
                  kind: 'timetableDay',
                  weekStartDate,
                  weekday: day.weekday,
                })}
              class="flex h-6 w-6 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-200/60 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
            >
              <Printer class="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          {/if}
        {/if}
        <button
          type="button"
          aria-label="Day Off settings for {meta.longLabel}"
          aria-haspopup="dialog"
          aria-expanded={openDayOffWeekday === day.weekday}
          data-popover-trigger="day-off:{day.weekday}"
          title={day.isDayOff ? 'Edit Day Off' : 'Mark Day Off'}
          onclick={() => {
            toggleDayOff(day.weekday);
          }}
          class="flex h-6 w-6 items-center justify-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {day.isDayOff
            ? 'bg-amber-100 text-amber-800 hover:bg-amber-200/80'
            : 'text-slate-500 hover:bg-slate-200/60 hover:text-slate-700'}"
        >
          <CalendarOff class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

    {#if dayCalendarEvents.length > 0}
      <div data-testid="timetable-day-calendar-events" class="flex flex-col gap-1">
        {#each dayCalendarEvents as calEvent (calEvent.id)}
          {@const colorOption = getThemeColorOption(calEvent.color)}
          <button
            type="button"
            data-testid="timetable-day-calendar-event"
            data-event-id={calEvent.id}
            title={formatCalendarEventTooltip(calEvent)}
            aria-label={formatCalendarEventAriaLabel(calEvent)}
            onclick={() => handleOpenCalendarEvent(calEvent.id)}
            class="inline-flex min-h-5 w-full items-center gap-1.5 rounded-md px-1.5 py-0.5 text-left text-[11px] font-medium transition hover:brightness-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
          >
            <span
              class="h-1.5 w-1.5 shrink-0 rounded-full {colorOption.swatchClass}"
              aria-hidden="true"
            ></span>
            {#if calEvent.startTime}
              <span class="shrink-0 font-semibold tabular-nums opacity-85">
                {calEvent.startTime}
              </span>
            {/if}
            <span class="truncate">{calEvent.title}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>

  {#if day.isDayOff}
    <button
      type="button"
      aria-haspopup="dialog"
      aria-expanded={openDayOffWeekday === day.weekday}
      data-testid="day-off-banner"
      data-popover-trigger="day-off:{day.weekday}"
      onclick={() => {
        toggleDayOff(day.weekday);
      }}
      class="flex w-full items-center gap-1 rounded-md border border-amber-200/90 bg-amber-100/80 px-2 py-0.5 text-left text-[11px] font-semibold text-amber-900 transition hover:bg-amber-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
    >
      <span
        class="truncate"
        title={day.dayOffReason ? `Day Off · ${day.dayOffReason}` : 'Day Off'}
      >
        {day.dayOffReason ? `Day Off · ${day.dayOffReason}` : 'Day Off'}
      </span>
    </button>
  {:else}
    {@const dayPrepPill = formatDayPrepPill(dayPrep)}
    {#if dayPrepPill}
      <button
        type="button"
        data-testid="day-prep-pill"
        data-weekday={day.weekday}
        data-prep-ready={dayPrepPill.isReady ? 'true' : 'false'}
        title="Open Prep Checklist for {meta.longLabel}"
        onclick={(event) => {
          popovers.close();
          openPrepDrawerWithFocus(
            {
              scope: day.weekday,
              statusFilter: dayPrepPill.isReady ? 'all' : 'remaining',
            },
            event.currentTarget
          );
        }}
        class="inline-flex min-h-6 w-fit max-w-full items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {dayPrepPill.isReady
          ? 'bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200/80 hover:bg-emerald-100'
          : 'bg-amber-50 text-amber-800 ring-1 ring-amber-200/90 hover:bg-amber-100'}"
      >
        {#if dayPrepPill.isReady}
          <Check class="h-3 w-3 shrink-0" aria-hidden="true" />
        {:else}
          <span class="h-1.5 w-1.5 shrink-0 rounded-full bg-amber-500" aria-hidden="true"></span>
        {/if}
        <span class="truncate">{dayPrepPill.label}</span>
      </button>
    {/if}
  {/if}

  {#if openDayOffWeekday === day.weekday}
    <TimetableDayOffPopover
      {day}
      {alignRight}
      onSave={(isDayOff, reason) => handleSetDayOff(day.weekday, isDayOff, reason)}
      onRemoveExtraDay={day.isExtraDay
        ? () => timetable.toggleExtraDay(day.weekday, false)
        : undefined}
      onClose={() => {
        if (openDayOffWeekday === day.weekday) {
          popovers.close('day-off');
        }
      }}
    />
  {/if}
</div>
