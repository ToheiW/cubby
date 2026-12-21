<script lang="ts">
  import {
    Calendar,
    CalendarCog,
    CalendarDays,
    CalendarOff,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ClipboardCheck,
    Copy,
    Library,
    Printer,
    X,
  } from 'lucide-svelte';
  import { useCalendarStore, useTimetableStore } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import type { CalendarEvent } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatCalendarEventAriaLabel, formatCalendarEventTooltip } from '$lib/utils/calendarDate';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import {
    getCurrentWeekStartDate,
    getTodayIsoDate,
    getWeekdayMeta,
    isoDateForWeekday,
    isWeekendIsoDate,
    shiftIsoDate,
    shiftWeekStartDate,
  } from '$lib/utils/timetableDate';
  import type { TimetablePopovers } from '$lib/utils/timetablePopovers.svelte';
  import TimetableDayOffPopover from './TimetableDayOffPopover.svelte';
  import TimetableWeekNote from './TimetableWeekNote.svelte';

  interface Props {
    popovers: TimetablePopovers;
    announce: (message: string) => void;
    showFirstRunSetup: boolean;
    togglePrepDrawerWithFocus: (trigger: HTMLElement) => void;
  }

  let {
    popovers,
    announce,
    showFirstRunSetup,
    togglePrepDrawerWithFocus,
  }: Props = $props();

  const timetable = useTimetableStore();
  const week = $derived(timetable.week);
  const calendar = useCalendarStore();
  const shellModals = tryUseShellModals();
  const isDayMode = $derived(timetable.viewMode === 'day');
  const selectedDay = $derived(timetable.selectedDay);
  const selectedDayPrep = $derived(
    selectedDay ? (timetable.prepDayByWeekday.get(selectedDay.weekday) ?? null) : null
  );
  const openDayOffWeekday = $derived(
    popovers.active?.kind === 'day-off' ? popovers.active.weekday : null
  );
  interface InactiveWeekendCalendarEvent {
    event: CalendarEvent;
    dayLabel: string;
  }

  function handleOpenCalendarEvent(eventId: string) {
    popovers.close();
    void calendar.openEvent(eventId);
  }

  const inactiveWeekendCalendarEvents = $derived.by((): InactiveWeekendCalendarEvent[] => {
    if (!week || calendar.events.length === 0) {
      return [];
    }
    const activeWeekdays = new Set(week.days.map((day) => day.weekday));
    const inactiveSatDate = activeWeekdays.has(6)
      ? null
      : isoDateForWeekday(week.weekStartDate, 6);
    const inactiveSunDate = activeWeekdays.has(7)
      ? null
      : isoDateForWeekday(week.weekStartDate, 7);

    if (!inactiveSatDate && !inactiveSunDate) {
      return [];
    }

    const result: InactiveWeekendCalendarEvent[] = [];
    for (const event of calendar.events) {
      const overlapsSat =
        inactiveSatDate !== null &&
        event.startDate <= inactiveSatDate &&
        event.endDate >= inactiveSatDate;
      const overlapsSun =
        inactiveSunDate !== null &&
        event.startDate <= inactiveSunDate &&
        event.endDate >= inactiveSunDate;

      if (overlapsSat && overlapsSun) {
        result.push({ event, dayLabel: 'Sat–Sun' });
      } else if (overlapsSat) {
        result.push({ event, dayLabel: 'Sat' });
      } else if (overlapsSun) {
        result.push({ event, dayLabel: 'Sun' });
      }
    }
    return result;
  });
  const todayIso = $derived(getTodayIsoDate());
  const currentWeekStartIso = $derived(getCurrentWeekStartDate());
  const showWeekendNextWeekCue = $derived(
    !isDayMode &&
      week !== null &&
      timetable.isCurrentWeek &&
      isWeekendIsoDate(todayIso) &&
      !week.days.some((d) => d.date === todayIso)
  );
  const weekJumpPresets = $derived([
    { label: 'This Week', weekStart: currentWeekStartIso },
    { label: 'Next Week', weekStart: shiftWeekStartDate(currentWeekStartIso, 1) },
    { label: '+2 Weeks', weekStart: shiftWeekStartDate(currentWeekStartIso, 2) },
    { label: '+4 Weeks', weekStart: shiftWeekStartDate(currentWeekStartIso, 4) },
  ]);
  const dayJumpPresets = $derived([
    { label: 'Today', isoDate: todayIso },
    { label: 'Tomorrow', isoDate: shiftIsoDate(todayIso, 1) },
    { label: 'Next Week', isoDate: shiftWeekStartDate(currentWeekStartIso, 1) },
    { label: '+2 Weeks', isoDate: shiftWeekStartDate(currentWeekStartIso, 2) },
  ]);

  async function handleSetDayOff(
    weekday: number,
    isDayOff: boolean,
    reason: string | null
  ): Promise<boolean> {
    const saved = await timetable.setDayOff(weekday, isDayOff, reason);
    if (saved) {
      const meta = getWeekdayMeta(weekday);
      announce(
        isDayOff ? `Marked ${meta.longLabel} as Day Off` : `Cleared Day Off for ${meta.longLabel}`
      );
    }
    return saved;
  }

  const activeWeekHasContent = $derived.by(() => {
    if (!week) {
      return false;
    }
    if (week.unscheduledItems.length > 0) {
      return true;
    }
    for (const row of week.rows) {
      for (const slot of row.slots) {
        if (slot.items.length > 0 || (slot.freeformNote ?? '').trim().length > 0) {
          return true;
        }
      }
    }
    return false;
  });

  async function handleCopyFromPreviousWeek(): Promise<void> {
    const copied = await timetable.copyFromPreviousWeek();
    if (copied) {
      announce('Copied items from previous week');
    }
  }
</script>

<header
  class="flex min-h-14 shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-2 border-b border-slate-200 bg-white px-4 py-2 @[1080px]/timetable:px-6"
>
  <div class="flex min-w-0 items-center gap-2 @[1080px]/timetable:gap-3">
    <span
      class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
    >
      <CalendarDays class="h-4 w-4" />
    </span>
    <h1 class="text-sm font-semibold tracking-tight text-slate-900 @[1080px]/timetable:text-base">
      Timetable
    </h1>

    <div
      role="tablist"
      aria-label="Timetable view mode"
      data-testid="timetable-view-mode-switch"
      class="inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-slate-100/80 p-0.5"
    >
      <button
        type="button"
        role="tab"
        aria-selected={timetable.viewMode === 'week'}
        title="Week View (W)"
        onclick={() => {
          popovers.close();
          timetable.setViewMode('week');
        }}
        class="rounded-md px-2.5 py-1 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {timetable.viewMode === 'week'
          ? 'bg-white text-slate-900 shadow-2xs'
          : 'text-slate-600 hover:text-slate-900'}"
      >
        Week
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={timetable.viewMode === 'day'}
        title="Day View (D)"
        onclick={() => {
          popovers.close();
          timetable.setViewMode('day');
        }}
        class="rounded-md px-2.5 py-1 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {timetable.viewMode === 'day'
          ? 'bg-white text-emerald-700 shadow-2xs'
          : 'text-slate-600 hover:text-slate-900'}"
      >
        Day
      </button>
    </div>

    <div
      role="group"
      aria-label={isDayMode ? 'Day navigation' : 'Week navigation'}
      class="inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-slate-50 p-0.5"
    >
      <button
        type="button"
        aria-label={isDayMode ? 'Previous Day' : 'Previous Week'}
        title={isDayMode ? 'Previous Day ([)' : 'Previous Week ([)'}
        onclick={() =>
          void (isDayMode ? timetable.goToPreviousDay() : timetable.goToPreviousWeek())}
        class="rounded-md p-1.5 text-slate-600 transition-colors hover:bg-white hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <ChevronLeft class="h-4 w-4" />
      </button>
      <button
        type="button"
        title="Today (T)"
        onclick={() => void timetable.goToToday()}
        class="rounded-md px-2 py-1 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 @[1080px]/timetable:px-2.5 {(isDayMode
          ? timetable.isSelectedDateToday
          : timetable.isCurrentWeek)
          ? 'bg-white text-emerald-700 shadow-2xs'
          : 'text-slate-700 hover:bg-white hover:text-slate-900'}"
      >
        Today
      </button>
      <button
        type="button"
        aria-label={isDayMode ? 'Next Day' : 'Next Week'}
        title={isDayMode ? 'Next Day (])' : 'Next Week (])'}
        onclick={() => void (isDayMode ? timetable.goToNextDay() : timetable.goToNextWeek())}
        class="rounded-md p-1.5 text-slate-600 transition-colors hover:bg-white hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <ChevronRight class="h-4 w-4" />
      </button>
    </div>

    <div class="relative min-w-0">
      <button
        type="button"
        data-testid={isDayMode ? 'timetable-day-date' : 'timetable-week-range'}
        aria-haspopup="dialog"
        aria-expanded={popovers.active?.kind === 'week-jump'}
        data-popover-trigger="week-jump"
        title={isDayMode ? 'Jump to any date' : 'Jump to any week'}
        onclick={() => {
          popovers.toggle('week-jump');
        }}
        class="inline-flex max-w-full items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 @[1080px]/timetable:text-sm {popovers.active?.kind === 'week-jump'
          ? 'bg-slate-100 text-slate-900'
          : ''}"
      >
        <span class="truncate">
          {isDayMode ? timetable.selectedDateLabel : timetable.weekDateRangeLabel}
        </span>
        <ChevronDown
          class="h-3.5 w-3.5 shrink-0 text-slate-500 transition-transform duration-150 ease-[var(--ease-out)] motion-reduce:transition-none {popovers.active?.kind === 'week-jump'
            ? 'rotate-180'
            : ''}"
          aria-hidden="true"
        />
      </button>

      {#if popovers.active?.kind === 'week-jump'}
        <div
          use:portalPopover={{ triggerKey: 'week-jump' }}
          use:popoverDismiss={{
            onClose: () => {
              popovers.close('week-jump');
            },
            triggerKey: 'week-jump',
          }}
          use:focusTrap={{ trap: false }}
          role="dialog"
          aria-label={isDayMode ? 'Jump to date' : 'Jump to week'}
          data-testid={isDayMode ? 'day-jump-popover' : 'week-jump-popover'}
          class="lv-popover-enter origin-top-left fixed z-50 w-64 rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
        >
          <div class="flex items-center justify-between gap-2 pb-2">
            <span class="text-xs font-semibold text-slate-900">
              {isDayMode ? 'Jump to date' : 'Jump to week'}
            </span>
            <button
              type="button"
              aria-label={isDayMode ? 'Close date picker' : 'Close week picker'}
              onclick={() => popovers.close('week-jump')}
              class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
            >
              <X class="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          </div>

          <label class="block">
            <span class="mb-1 block text-[11px] font-medium text-slate-600">Pick any date</span>
            <input
              type="date"
              data-autofocus
              aria-label="Jump to date"
              value={isDayMode ? timetable.selectedDate : timetable.displayedWeekStart}
              onchange={(event) => {
                const picked = (event.currentTarget as HTMLInputElement).value;
                if (picked) {
                  popovers.close('week-jump');
                  void (isDayMode ? timetable.selectDate(picked) : timetable.goToWeek(picked));
                }
              }}
              class="w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-800 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
            />
          </label>

          {#if isDayMode}
            <div class="mt-2.5 grid grid-cols-2 gap-1.5 border-t border-slate-100 pt-2.5">
              {#each dayJumpPresets as preset (preset.label)}
                {@const isActivePreset = timetable.selectedDate === preset.isoDate}
                <button
                  type="button"
                  onclick={() => {
                    popovers.close('week-jump');
                    void timetable.selectDate(preset.isoDate);
                  }}
                  class="rounded-lg border px-2 py-1.5 text-xs font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {isActivePreset
                    ? 'border-emerald-200 bg-emerald-50 font-semibold text-emerald-800'
                    : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
                >
                  {preset.label}
                </button>
              {/each}
            </div>
          {:else}
            <div class="mt-2.5 grid grid-cols-2 gap-1.5 border-t border-slate-100 pt-2.5">
              {#each weekJumpPresets as preset (preset.label)}
                {@const isActivePreset = timetable.displayedWeekStart === preset.weekStart}
                <button
                  type="button"
                  onclick={() => {
                    popovers.close('week-jump');
                    void timetable.goToWeek(preset.weekStart);
                  }}
                  class="rounded-lg border px-2 py-1.5 text-xs font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {isActivePreset
                    ? 'border-emerald-200 bg-emerald-50 font-semibold text-emerald-800'
                    : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
                >
                  {preset.label}
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>

    {#if showWeekendNextWeekCue}
      <button
        type="button"
        data-testid="weekend-next-week-cue"
        onclick={() => void timetable.goToNextWeek()}
        class="inline-flex shrink-0 items-center gap-1 rounded-full border border-emerald-200 bg-emerald-50 px-2.5 py-0.5 text-[11px] font-semibold text-emerald-800 transition hover:border-emerald-300 hover:bg-emerald-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        Weekend · Next Week →
      </button>
    {/if}
  </div>

  <div class="flex shrink-0 items-center gap-1.5 @[1080px]/timetable:gap-2">
    {#if isDayMode && week && !showFirstRunSetup && selectedDay}
      <div class="relative">
        <button
          type="button"
          data-testid="timetable-header-day-off-btn"
          aria-haspopup="dialog"
          aria-expanded={openDayOffWeekday === selectedDay.weekday}
          data-popover-trigger="day-off:{selectedDay.weekday}"
          title={selectedDay.isDayOff ? 'Edit Day Off' : 'Mark Day Off'}
          onclick={() => {
            popovers.active =
              openDayOffWeekday === selectedDay.weekday
                ? null
                : { kind: 'day-off', weekday: selectedDay.weekday };
          }}
          class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg border px-2.5 py-1.5 text-xs font-semibold shadow-2xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {selectedDay.isDayOff
            ? 'border-amber-300 bg-amber-50 text-amber-900 hover:bg-amber-100'
            : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
        >
          <CalendarOff
            class="h-3.5 w-3.5 shrink-0 {selectedDay.isDayOff ? 'text-amber-700' : 'text-slate-500'}"
            aria-hidden="true"
          />
          <span>{selectedDay.isDayOff ? 'Day Off' : 'Mark Day Off'}</span>
        </button>

        {#if openDayOffWeekday === selectedDay.weekday}
          <TimetableDayOffPopover
            day={selectedDay}
            alignRight={true}
            onSave={(isDayOff, reason) => handleSetDayOff(selectedDay.weekday, isDayOff, reason)}
            onRemoveExtraDay={selectedDay.isExtraDay
              ? () => timetable.toggleExtraDay(selectedDay.weekday, false)
              : undefined}
            onClose={() => {
              if (openDayOffWeekday === selectedDay.weekday) {
                popovers.close('day-off');
              }
            }}
          />
        {/if}
      </div>

      <button
        type="button"
        data-testid="timetable-header-print-day-btn"
        disabled={selectedDay.isDayOff}
        title={selectedDay.isDayOff
          ? 'Day is marked as Day Off'
          : `Print ${getWeekdayMeta(selectedDay.weekday).longLabel} (⌘P)`}
        onclick={() =>
          shellModals?.openPrintBatch({
            kind: 'timetableDay',
            weekStartDate: week.weekStartDate,
            weekday: selectedDay.weekday,
          })}
        class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:cursor-not-allowed disabled:opacity-45"
      >
        <Printer class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
        <span>Print Day</span>
        {#if selectedDayPrep && selectedDayPrep.remainingPrintCount > 0}
          <span
            data-testid="timetable-header-print-day-badge"
            class="rounded-full bg-slate-100 px-1.5 py-0.5 text-[11px] font-bold leading-none tabular-nums text-slate-700"
          >
            {selectedDayPrep.remainingPrintCount}
          </span>
        {/if}
      </button>
    {/if}

    {#if !isDayMode}
      <div class="relative">
      <button
        type="button"
        aria-label={timetable.isCopyingPreviousWeek
          ? 'Copying from previous week'
          : 'Copy from previous week'}
        aria-haspopup={activeWeekHasContent ? 'dialog' : undefined}
        aria-expanded={activeWeekHasContent ? popovers.active?.kind === 'copy' : undefined}
        data-popover-trigger="copy-prev-week"
        disabled={!timetable.previousWeekHasContent || timetable.isCopyingPreviousWeek}
        title={timetable.previousWeekHasContent
          ? 'Copy scheduled items, Slot notes, and Unscheduled Tray items from the previous week'
          : 'Previous week has no scheduled items, Slot notes, or Unscheduled Tray items to copy'}
        onclick={() => {
          if (!activeWeekHasContent) {
            popovers.close();
            void handleCopyFromPreviousWeek();
            return;
          }
          popovers.toggle('copy');
        }}
        class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:cursor-not-allowed disabled:opacity-50 @[1080px]/timetable:px-3"
      >
        <Copy class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
        {#if timetable.isCopyingPreviousWeek}
          <span>Copying…</span>
        {:else}
          <span class="@[1080px]/timetable:hidden">Copy prev</span>
          <span class="hidden @[1080px]/timetable:inline">Copy from previous week</span>
        {/if}
      </button>

      {#if popovers.active?.kind === 'copy'}
        <div
          use:portalPopover={{ triggerKey: 'copy-prev-week', preferAlignRight: true }}
          use:popoverDismiss={{
            onClose: () => {
              popovers.close('copy');
            },
            triggerKey: 'copy-prev-week',
          }}
          use:focusTrap={{ trap: false }}
          role="dialog"
          aria-label="Confirm copy from previous week"
          data-testid="copy-week-confirm-popover"
          class="lv-popover-enter origin-top-right fixed z-50 w-72 rounded-xl border border-slate-200 bg-white p-3.5 shadow-xl ring-1 ring-slate-900/5"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="flex items-center gap-1.5">
              <Copy class="h-3.5 w-3.5 shrink-0 text-slate-600" aria-hidden="true" />
              <span class="text-xs font-semibold text-slate-900">Copy from previous week?</span>
            </div>
            <button
              type="button"
              aria-label="Close confirmation"
              onclick={() => popovers.close('copy')}
              class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-700"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
          <p class="mt-2 text-xs leading-relaxed text-slate-600">
            This week already has scheduled items or notes. Items and Slot notes from the previous
            week will be added alongside existing ones without overwriting them.
          </p>
          <div class="mt-3 flex items-center justify-end gap-2">
            <button
              type="button"
              onclick={() => popovers.close('copy')}
              class="rounded-lg px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={timetable.isCopyingPreviousWeek}
              onclick={() => {
                popovers.close('copy');
                void handleCopyFromPreviousWeek();
              }}
              class="rounded-lg bg-slate-900 px-3 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
            >
              Copy Previous Week
            </button>
          </div>
        </div>
      {/if}
      </div>
    {/if}

    {#if week && !showFirstRunSetup}
      {@const weekPrep = timetable.prepChecklist}
      {@const prepButtonLabel =
        weekPrep && weekPrep.remainingTotalCount > 0
          ? `Prep Checklist — ${weekPrep.remainingTotalCount} ${weekPrep.remainingTotalCount === 1 ? 'Prep Step' : 'Prep Steps'} remaining`
          : weekPrep && weekPrep.totalAssets > 0 && weekPrep.isWeekReady
            ? 'Prep Checklist — Ready'
            : 'Prep Checklist'}
      <button
        type="button"
        data-testid="timetable-prep-drawer-toggle"
        aria-expanded={timetable.prepDrawerOpen}
        aria-controls="timetable-prep-drawer"
        aria-label={prepButtonLabel}
        title="{prepButtonLabel} (P)"
        onclick={(event) => togglePrepDrawerWithFocus(event.currentTarget)}
        class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg border px-2.5 py-1.5 text-xs font-semibold shadow-2xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 @[1080px]/timetable:px-3 {timetable.prepDrawerOpen
          ? 'border-slate-900 bg-slate-900 text-white hover:bg-slate-800'
          : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
      >
        <ClipboardCheck
          class="h-3.5 w-3.5 shrink-0 {timetable.prepDrawerOpen
            ? 'text-emerald-400'
            : 'text-slate-500'}"
          aria-hidden="true"
        />
        <span>Prep Checklist</span>
        {#if weekPrep && weekPrep.remainingTotalCount > 0}
          <span
            data-testid="timetable-prep-remaining-badge"
            aria-hidden="true"
            class="rounded-full px-1.5 py-0.5 text-[11px] font-bold leading-none tabular-nums {timetable.prepDrawerOpen
              ? 'bg-amber-400/25 text-amber-200'
              : 'bg-amber-100 text-amber-800'}"
          >
            {weekPrep.remainingTotalCount}
          </span>
        {:else if weekPrep && weekPrep.totalAssets > 0 && weekPrep.isWeekReady}
          <span
            data-testid="timetable-prep-ready-badge"
            aria-hidden="true"
            class="inline-flex items-center gap-0.5 rounded-full px-1.5 py-0.5 text-[11px] font-semibold leading-none {timetable.prepDrawerOpen
              ? 'bg-emerald-500/25 text-emerald-200'
              : 'bg-emerald-50 text-emerald-700'}"
          >
            <Check class="h-3 w-3" aria-hidden="true" />
            <span>Ready</span>
          </span>
        {/if}
      </button>

      <button
        type="button"
        aria-expanded={timetable.libraryDrawerOpen}
        aria-controls="timetable-vault-drawer"
        title="Toggle Vault drawer (⌘L)"
        onclick={() => timetable.toggleLibraryDrawer()}
        class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg border px-2.5 py-1.5 text-xs font-semibold shadow-2xs transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 @[1080px]/timetable:px-3 {timetable.libraryDrawerOpen
          ? 'border-slate-900 bg-slate-900 text-white hover:bg-slate-800'
          : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
      >
        <Library class="h-3.5 w-3.5 shrink-0 {timetable.libraryDrawerOpen ? 'text-emerald-400' : 'text-slate-500'}" />
        <span>Vault</span>
      </button>
    {/if}

    <button
      type="button"
      aria-label="Edit Schedule Template"
      onclick={() => timetable.openScheduleModal()}
      class="inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 @[1080px]/timetable:px-3"
    >
      <CalendarCog class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
      <span class="@[1080px]/timetable:hidden">Schedule Template</span>
      <span class="hidden @[1080px]/timetable:inline">Edit Schedule Template</span>
    </button>
  </div>
</header>

{#if !isDayMode}
  <TimetableWeekNote {popovers} {showFirstRunSetup} />
{/if}

{#if !isDayMode && week && inactiveWeekendCalendarEvents.length > 0}
  <div
    data-testid="timetable-weekend-events-note"
    class="flex shrink-0 items-center gap-2 overflow-x-auto border-b border-slate-200/80 bg-slate-50/70 px-4 py-1.5 text-xs text-slate-600 lg:px-6"
  >
    <span class="inline-flex shrink-0 items-center gap-1.5 font-medium text-slate-500">
      <Calendar class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
      <span>Weekend:</span>
    </span>
    <div class="flex min-w-0 items-center gap-1.5">
      {#each inactiveWeekendCalendarEvents as entry (entry.event.id)}
        {@const colorOption = getThemeColorOption(entry.event.color)}
        <button
          type="button"
          data-testid="timetable-weekend-calendar-event"
          data-event-id={entry.event.id}
          title={formatCalendarEventTooltip(entry.event)}
          aria-label={formatCalendarEventAriaLabel(entry.event, entry.dayLabel)}
          onclick={() => handleOpenCalendarEvent(entry.event.id)}
          class="inline-flex max-w-[260px] shrink-0 items-center gap-1.5 rounded-md px-2 py-0.5 text-[11px] font-medium transition hover:brightness-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
        >
          <span
            class="h-1.5 w-1.5 shrink-0 rounded-full {colorOption.swatchClass}"
            aria-hidden="true"
          ></span>
          <span class="shrink-0 font-semibold opacity-80">{entry.dayLabel}</span>
          {#if entry.event.startTime}
            <span class="shrink-0 tabular-nums opacity-85">{entry.event.startTime}</span>
          {/if}
          <span class="truncate">{entry.event.title}</span>
        </button>
      {/each}
    </div>
  </div>
{/if}
