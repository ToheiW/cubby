<script lang="ts">
  import {
    Calendar,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ListChecks,
    PanelRight,
    Plus,
    Search,
    X,
  } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import {
    getMonthKeyFromYearMonth,
    LONG_MONTHS,
    parseMonthKey,
    SHORT_MONTHS,
  } from '$lib/utils/calendarDate';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import { getTodayIsoDate } from '$lib/utils/timetableDate';

  const calendar = useCalendarStore();

  let jumpPickerOpen = $state(false);
  let pickerYear = $state(parseMonthKey(calendar.displayedMonth).year);
  let newEventBtnEl = $state<HTMLButtonElement | null>(null);

  const parsedMonth = $derived(parseMonthKey(calendar.displayedMonth));

  function toggleJumpPicker() {
    if (!jumpPickerOpen) {
      pickerYear = parsedMonth.year;
    }
    jumpPickerOpen = !jumpPickerOpen;
  }

  function closeJumpPicker() {
    jumpPickerOpen = false;
  }

  function selectPickerMonth(monthIndex1Based: number) {
    calendar.setDisplayedMonth(getMonthKeyFromYearMonth(pickerYear, monthIndex1Based));
    calendar.setViewMode('month');
    jumpPickerOpen = false;
  }

  function handleSearchKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && calendar.searchQuery.length > 0) {
      event.preventDefault();
      event.stopPropagation();
      calendar.clearSearch();
    }
  }

  function handleNewEventClick() {
    const today = getTodayIsoDate();
    const { startDate, endDate } = calendar.monthRange;
    const defaultDate = today >= startDate && today <= endDate ? today : startDate;
    calendar.openQuickAdd(defaultDate, defaultDate, 'calendar-new-event', newEventBtnEl);
  }
</script>

<header
  data-testid="calendar-header"
  class="flex h-14 shrink-0 items-center justify-between gap-3 border-b border-slate-200 bg-white px-5"
>
  <!-- Left cluster: workspace identity, month nav, jump picker, view segmented control -->
  <div class="flex min-w-0 items-center gap-2.5">
    <div class="flex shrink-0 items-center gap-2">
      <span
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
      >
        <Calendar class="h-4 w-4" aria-hidden="true" />
      </span>
      <h1 class="text-base font-semibold tracking-tight text-slate-900">Calendar</h1>
    </div>

    <div
      role="group"
      aria-label="Month navigation"
      class="ml-1 inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-white p-0.5 shadow-2xs"
    >
      <button
        type="button"
        aria-label="Previous month"
        title="Previous month ([)"
        onclick={() => calendar.goToPreviousMonth()}
        class="rounded-md p-1 text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        <ChevronLeft class="h-4 w-4" />
      </button>
      <button
        type="button"
        title="Jump to today (T)"
        onclick={() => calendar.goToToday()}
        class="rounded-md px-2.5 py-1 text-xs font-semibold text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        Today
      </button>
      <button
        type="button"
        aria-label="Next month"
        title="Next month (])"
        onclick={() => calendar.goToNextMonth()}
        class="rounded-md p-1 text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        <ChevronRight class="h-4 w-4" />
      </button>
    </div>

    <button
      type="button"
      data-popover-trigger="calendar-month-jump"
      aria-label="Jump to month or year"
      aria-expanded={jumpPickerOpen}
      aria-haspopup="dialog"
      onclick={toggleJumpPicker}
      class="inline-flex shrink-0 items-center gap-1 rounded-lg px-2 py-1.5 text-sm font-semibold tabular-nums text-slate-800 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
    >
      <span data-testid="calendar-month-label">{calendar.monthLabel}</span>
      <ChevronDown class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
    </button>

    <div
      role="tablist"
      aria-label="Calendar view"
      class="ml-1 inline-flex shrink-0 items-center rounded-lg bg-slate-100 p-0.5"
    >
      <button
        type="button"
        role="tab"
        aria-selected={calendar.viewMode === 'month'}
        onclick={() => calendar.setViewMode('month')}
        class="rounded-md px-2.5 py-1 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {calendar.viewMode ===
        'month'
          ? 'bg-white text-slate-900 shadow-2xs'
          : 'text-slate-600 hover:text-slate-900'}"
      >
        Month
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={calendar.viewMode === 'upcoming'}
        onclick={() => calendar.setViewMode('upcoming')}
        class="rounded-md px-2.5 py-1 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {calendar.viewMode ===
        'upcoming'
          ? 'bg-white text-slate-900 shadow-2xs'
          : 'text-slate-600 hover:text-slate-900'}"
      >
        Upcoming
      </button>
    </div>
  </div>

  <!-- Right cluster: search, todos-on-grid toggle, rail toggle, + New Event -->
  <div class="flex min-w-0 shrink-0 items-center gap-2">
    <div class="relative w-44 sm:w-52">
      <Search
        class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-slate-400"
        aria-hidden="true"
      />
      <input
        type="search"
        aria-label="Search calendar"
        placeholder="Search events & todos…"
        value={calendar.searchQuery}
        oninput={(e) => calendar.setSearchQuery((e.currentTarget as HTMLInputElement).value)}
        onkeydown={handleSearchKeydown}
        class="h-8 w-full rounded-lg border border-slate-200 bg-slate-50 pr-7 pl-8 text-xs text-slate-800 placeholder:text-slate-400 transition focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
      />
      {#if calendar.searchQuery.length > 0}
        <button
          type="button"
          aria-label="Clear search"
          onclick={() => calendar.clearSearch()}
          class="absolute top-1/2 right-1.5 flex h-5 w-5 -translate-y-1/2 items-center justify-center rounded text-slate-400 hover:bg-slate-200/70 hover:text-slate-700"
        >
          <X class="h-3 w-3" />
        </button>
      {/if}
    </div>

    {#if calendar.viewMode === 'month'}
      <button
        type="button"
        aria-pressed={calendar.showTodosOnGrid}
        onclick={() => calendar.toggleShowTodosOnGrid()}
        title="Show or hide dated Todos on the Month grid"
        class="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg border px-2.5 text-xs font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {calendar.showTodosOnGrid
          ? 'border-emerald-200 bg-emerald-50 text-emerald-800 hover:bg-emerald-100/70'
          : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50 hover:text-slate-900'}"
      >
        <ListChecks class="h-3.5 w-3.5" aria-hidden="true" />
        <span class="hidden xl:inline">Todos on grid</span>
        <span class="xl:hidden">Grid todos</span>
      </button>
    {/if}

    <button
      type="button"
      aria-label="Toggle Todos rail"
      aria-pressed={calendar.todosRailOpen}
      onclick={() => calendar.toggleTodosRail()}
      title={calendar.todosRailOpen ? 'Hide Todos rail' : 'Show Todos rail'}
      class="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg border px-2.5 text-xs font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {calendar.todosRailOpen
        ? 'border-slate-300 bg-slate-100 text-slate-900'
        : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50 hover:text-slate-900'}"
    >
      <PanelRight class="h-3.5 w-3.5" aria-hidden="true" />
      <span class="tabular-nums">{calendar.openTodos.length}</span>
    </button>

    <button
      bind:this={newEventBtnEl}
      type="button"
      data-popover-trigger="calendar-new-event"
      onclick={handleNewEventClick}
      class="lv-press inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg bg-slate-900 px-3 text-xs font-semibold text-white shadow-2xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1"
    >
      <Plus class="h-3.5 w-3.5" aria-hidden="true" />
      <span>New Event</span>
    </button>
  </div>
</header>

{#if jumpPickerOpen}
  <div
    use:portalPopover={{ triggerKey: 'calendar-month-jump' }}
    use:popoverDismiss={{
      onClose: closeJumpPicker,
      triggerKey: 'calendar-month-jump',
      stopEscapePropagation: true,
    }}
    use:focusTrap={{ trap: false }}
    role="dialog"
    aria-label="Choose month and year"
    data-testid="calendar-month-jump-popover"
    class="lv-popover-enter fixed z-50 w-64 origin-top-left rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
  >
    <div class="mb-2.5 flex items-center justify-between">
      <button
        type="button"
        aria-label="Previous year"
        onclick={() => {
          pickerYear -= 1;
        }}
        class="flex h-7 w-7 items-center justify-center rounded-lg text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        <ChevronLeft class="h-4 w-4" />
      </button>
      <span data-testid="calendar-jump-year" class="text-sm font-semibold tabular-nums text-slate-900">
        {pickerYear}
      </span>
      <button
        type="button"
        aria-label="Next year"
        onclick={() => {
          pickerYear += 1;
        }}
        class="flex h-7 w-7 items-center justify-center rounded-lg text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        <ChevronRight class="h-4 w-4" />
      </button>
    </div>

    <div class="grid grid-cols-3 gap-1">
      {#each SHORT_MONTHS as shortLabel, idx}
        {@const monthNum = idx + 1}
        {@const isCurrent = pickerYear === parsedMonth.year && monthNum === parsedMonth.month}
        <button
          type="button"
          aria-label={LONG_MONTHS[idx]}
          aria-pressed={isCurrent}
          onclick={() => selectPickerMonth(monthNum)}
          class="rounded-lg py-1.5 text-xs font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {isCurrent
            ? 'bg-emerald-600 font-semibold text-white'
            : 'text-slate-700 hover:bg-slate-100 hover:text-slate-900'}"
        >
          {shortLabel}
        </button>
      {/each}
    </div>
  </div>
{/if}
