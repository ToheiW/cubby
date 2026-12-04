<script lang="ts">
  import {
    ArrowDown,
    ArrowUp,
    CalendarDays,
    CalendarOff,
    CalendarPlus,
    ChevronLeft,
    ChevronRight,
    Copy,
    Eye,
    EyeOff,
    Library,
    Pencil,
    Plus,
    RefreshCw,
    SlidersHorizontal,
    Sparkles,
    StickyNote,
  } from 'lucide-svelte';
  import {
    useAssetInspector,
    useTimetableStore,
    useVaultStore,
  } from '$lib/context/appContext';
  import type {
    SaveScheduleTemplateInput,
    TimetableItemTarget,
    TimetableSlot,
  } from '$lib/types';
  import { createTimetableDnd } from '$lib/utils/timetableDnd.svelte';
  import {
    formatDayHeaderDate,
    formatTimeRange,
    getTodayIsoDate,
    getWeekdayMeta,
  } from '$lib/utils/timetableDate';
  import ScheduleTemplateModal from './ScheduleTemplateModal.svelte';
  import TimetableDayOffPopover from './TimetableDayOffPopover.svelte';
  import TimetableExportBar from './TimetableExportBar.svelte';
  import TimetableExtraDayPopover from './TimetableExtraDayPopover.svelte';
  import TimetableLibraryDrawer from './TimetableLibraryDrawer.svelte';
  import TimetableSlotCard from './TimetableSlotCard.svelte';
  import TimetableUnscheduledTray from './TimetableUnscheduledTray.svelte';
  import TimetableWeekRowPopover from './TimetableWeekRowPopover.svelte';

  const vaultStore = useVaultStore();
  const inspector = useAssetInspector();
  const timetable = useTimetableStore();

  let noteDraft = $state('');
  let lastSyncedWeekKey = $state<string | null>(null);
  let openPickerKey = $state<string | null>(null);
  let openSlotOverrideKey = $state<string | null>(null);
  let openDayOffWeekday = $state<number | null>(null);
  let extraDayMenuOpen = $state(false);
  let editingRowId = $state<string | null>(null);
  let addRowPopoverOpen = $state(false);

  const dnd = createTimetableDnd({
    onDropLibrary: async (itemKind, itemId, destination, targetIndex) => {
      openPickerKey = null;
      if (destination.kind === 'unscheduled') {
        await timetable.addUnscheduledItem(itemKind, itemId, targetIndex);
      } else {
        await timetable.addSlotItem(
          destination.weekRowId,
          destination.weekday,
          itemKind,
          itemId,
          targetIndex
        );
      }
    },
    onMovePlaced: async (placementId, destination, targetIndex) => {
      openPickerKey = null;
      await timetable.movePlacement(placementId, destination, targetIndex);
    },
  });

  const week = $derived(timetable.week);
  const themesById = $derived(new Map(vaultStore.themes.map((t) => [t.id, t])));
  const visibleRows = $derived((week?.rows ?? []).filter((row) => !row.isHidden));
  const hiddenRows = $derived((week?.rows ?? []).filter((row) => row.isHidden));
  const showFirstRunSetup = $derived(
    week !== null && !timetable.hasTemplateRows && visibleRows.length === 0 && hiddenRows.length === 0
  );
  const canManageExtraDays = $derived(
    week !== null &&
      !showFirstRunSetup &&
      (week.days.length < 7 || week.days.some((day) => day.isExtraDay))
  );
  const todayIso = $derived(getTodayIsoDate());

  $effect(() => {
    if (showFirstRunSetup && timetable.libraryDrawerOpen) {
      timetable.closeLibraryDrawer();
    }
  });

  $effect(() => {
    const weekStart = week?.weekStartDate ?? null;
    const serverNote = week?.note ?? '';
    const syncKey = `${weekStart ?? ''}::${serverNote}`;
    if (syncKey !== lastSyncedWeekKey) {
      noteDraft = serverNote;
      lastSyncedWeekKey = syncKey;
      openPickerKey = null;
      openSlotOverrideKey = null;
      openDayOffWeekday = null;
      extraDayMenuOpen = false;
      editingRowId = null;
      addRowPopoverOpen = false;
    }
  });

  async function commitWeekNote() {
    const currentWeek = timetable.week;
    if (!currentWeek) {
      return;
    }
    const nextTrimmed = noteDraft.trim();
    const currentTrimmed = (currentWeek.note ?? '').trim();
    if (nextTrimmed === currentTrimmed) {
      return;
    }
    await timetable.setWeekNote(nextTrimmed.length > 0 ? nextTrimmed : null);
  }

  function handleNoteKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      (event.currentTarget as HTMLInputElement).blur();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      noteDraft = timetable.week?.note ?? '';
      (event.currentTarget as HTMLInputElement).blur();
    }
  }

  function findSlotForDay(slots: TimetableSlot[], weekday: number): TimetableSlot | null {
    return slots.find((slot) => slot.weekday === weekday) ?? null;
  }

  function handleInspectItem(target: TimetableItemTarget) {
    closeAllPopovers();
    switch (target.itemKind) {
      case 'lesson':
        void vaultStore.openLesson(target.lesson.id);
        break;
      case 'asset':
        void inspector.open(target.asset);
        break;
      case 'assetGroup':
        void inspector.openGroup(target.group);
        break;
    }
  }

  function closeAllPopovers() {
    openPickerKey = null;
    openSlotOverrideKey = null;
    openDayOffWeekday = null;
    extraDayMenuOpen = false;
    editingRowId = null;
    addRowPopoverOpen = false;
  }

  async function moveVisibleRow(rowIdx: number, delta: -1 | 1) {
    const targetIdx = rowIdx + delta;
    if (targetIdx < 0 || targetIdx >= visibleRows.length) {
      return;
    }
    const reordered = visibleRows.map((row) => row.id);
    const [moved] = reordered.splice(rowIdx, 1);
    reordered.splice(targetIdx, 0, moved);
    await timetable.reorderWeekRows(reordered);
  }

  async function handleSaveSchedule(input: SaveScheduleTemplateInput): Promise<boolean> {
    const saved = await timetable.saveScheduleTemplate(input);
    if (saved) {
      timetable.closeScheduleModal();
    }
    return saved;
  }
</script>

<div class="flex min-h-0 min-w-0 flex-1 flex-col bg-[#f5f6f8]">
  <!-- Timetable header -->
  <header
    class="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-slate-200 bg-white px-6"
  >
    <div class="flex min-w-0 items-center gap-3">
      <span
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
      >
        <CalendarDays class="h-4 w-4" />
      </span>
      <h1 class="text-base font-semibold tracking-tight text-slate-900">Timetable</h1>

      <div
        role="group"
        aria-label="Week navigation"
        class="ml-1 inline-flex items-center rounded-lg border border-slate-200 bg-slate-50 p-0.5"
      >
        <button
          type="button"
          aria-label="Previous Week"
          title="Previous Week"
          onclick={() => void timetable.goToPreviousWeek()}
          class="rounded-md p-1.5 text-slate-600 transition hover:bg-white hover:text-slate-900 hover:shadow-2xs"
        >
          <ChevronLeft class="h-4 w-4" />
        </button>
        <button
          type="button"
          onclick={() => void timetable.goToToday()}
          class="rounded-md px-2.5 py-1 text-xs font-semibold transition {timetable.isCurrentWeek
            ? 'bg-white text-emerald-700 shadow-2xs'
            : 'text-slate-700 hover:bg-white hover:text-slate-900'}"
        >
          Today
        </button>
        <button
          type="button"
          aria-label="Next Week"
          title="Next Week"
          onclick={() => void timetable.goToNextWeek()}
          class="rounded-md p-1.5 text-slate-600 transition hover:bg-white hover:text-slate-900 hover:shadow-2xs"
        >
          <ChevronRight class="h-4 w-4" />
        </button>
      </div>

      <span
        data-testid="timetable-week-range"
        class="truncate text-sm font-medium text-slate-700"
      >
        {timetable.weekDateRangeLabel}
      </span>
    </div>

    <div class="flex shrink-0 items-center gap-2">
      {#if week && !showFirstRunSetup}
        <TimetableExportBar section="controls" />
      {/if}

      <button
        type="button"
        disabled={!timetable.previousWeekHasContent || timetable.isCopyingPreviousWeek}
        title={timetable.previousWeekHasContent
          ? 'Copy scheduled items, Slot notes, and Unscheduled Tray items from the previous week'
          : 'Previous week has no scheduled items, Slot notes, or Unscheduled Tray items to copy'}
        onclick={() => {
          closeAllPopovers();
          void timetable.copyFromPreviousWeek();
        }}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50"
      >
        <Copy class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
        <span>{timetable.isCopyingPreviousWeek ? 'Copying…' : 'Copy from previous week'}</span>
      </button>

      {#if week && !showFirstRunSetup}
        <button
          type="button"
          aria-pressed={timetable.libraryDrawerOpen}
          aria-expanded={timetable.libraryDrawerOpen}
          onclick={() => timetable.toggleLibraryDrawer()}
          class="inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-semibold shadow-2xs transition {timetable.libraryDrawerOpen
            ? 'border-slate-900 bg-slate-900 text-white hover:bg-slate-800'
            : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
        >
          <Library class="h-3.5 w-3.5 {timetable.libraryDrawerOpen ? 'text-emerald-400' : 'text-slate-500'}" />
          <span>Library</span>
        </button>
      {/if}

      <button
        type="button"
        onclick={() => timetable.openScheduleModal()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
      >
        <SlidersHorizontal class="h-3.5 w-3.5 text-slate-500" />
        <span>Edit Schedule</span>
      </button>
    </div>
  </header>

  <!-- Inline week title / note bar + week-level controls -->
  {#if week}
    <div
      class="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200/80 bg-white/80 px-6 py-2"
    >
      <div class="flex min-w-0 flex-1 items-center gap-2.5">
        <StickyNote class="h-3.5 w-3.5 shrink-0 text-slate-400" aria-hidden="true" />
        <input
          type="text"
          aria-label="Week title or note"
          placeholder="Add week title or note (e.g. Christmas Week, Parent Visit Thursday)…"
          bind:value={noteDraft}
          onblur={() => void commitWeekNote()}
          onkeydown={handleNoteKeydown}
          disabled={timetable.isSavingWeekNote}
          class="w-full max-w-xl rounded-md border border-transparent bg-transparent px-2 py-1 text-xs font-medium text-slate-800 placeholder:text-slate-400 transition hover:border-slate-200 hover:bg-slate-50/80 focus:border-slate-300 focus:bg-white focus:outline-none"
        />
        {#if timetable.isSavingWeekNote}
          <span class="text-[11px] text-slate-400">Saving…</span>
        {/if}
      </div>

      {#if canManageExtraDays}
        <div class="relative shrink-0">
          <button
            type="button"
            aria-expanded={extraDayMenuOpen}
            data-popover-trigger="extra-day"
            onclick={() => {
              const wasOpen = extraDayMenuOpen;
              closeAllPopovers();
              extraDayMenuOpen = !wasOpen;
            }}
            class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-indigo-300 hover:bg-indigo-50/50 hover:text-indigo-700"
          >
            <CalendarPlus class="h-3.5 w-3.5 text-indigo-500" aria-hidden="true" />
            <span>+ Extra Day</span>
          </button>

          {#if extraDayMenuOpen}
            <TimetableExtraDayPopover
              weekStartDate={week.weekStartDate}
              days={week.days}
              onToggleExtraDay={async (weekday, enabled) => {
                await timetable.toggleExtraDay(weekday, enabled);
              }}
              onClose={() => (extraDayMenuOpen = false)}
            />
          {/if}
        </div>
      {/if}
    </div>
    <TimetableExportBar section="banners" />
  {/if}

  {#if week && timetable.templateDiffers}
    <div
      role="status"
      data-testid="template-differs-banner"
      class="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-amber-200 bg-amber-50/90 px-6 py-2 text-xs text-amber-950"
    >
      <div class="flex min-w-0 items-center gap-2">
        <span class="font-semibold text-amber-900">Schedule changed</span>
        <span class="text-amber-800">
          This week uses an earlier Schedule Template snapshot. Applying updates matching rows and
          moves any removed-row items safely to the Unscheduled Tray.
        </span>
      </div>
      <button
        type="button"
        disabled={timetable.isApplyingTemplate}
        onclick={() => {
          closeAllPopovers();
          void timetable.applyCurrentSchedule();
        }}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-1 text-xs font-semibold text-amber-900 shadow-2xs transition hover:border-amber-400 hover:bg-amber-100/70 disabled:opacity-60"
      >
        <RefreshCw class="h-3.5 w-3.5 text-amber-700" aria-hidden="true" />
        <span>{timetable.isApplyingTemplate ? 'Applying…' : 'Apply current schedule'}</span>
      </button>
    </div>
  {/if}

  {#if timetable.error && !timetable.scheduleModalOpen}
    <div
      role="alert"
      class="mx-6 mt-4 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs text-rose-800"
    >
      <span>{timetable.error}</span>
      <button
        type="button"
        onclick={() => timetable.clearError()}
        class="font-semibold text-rose-700 hover:text-rose-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  <!-- Workspace body + collapsible Library drawer -->
  <div class="flex min-h-0 flex-1 overflow-hidden">
    <div class="min-h-0 min-w-0 flex-1 overflow-auto p-6">
      {#if !week}
        <div class="flex h-full items-center justify-center text-sm text-slate-400">
          Loading Timetable…
        </div>
      {:else if showFirstRunSetup}
        <!-- Calm first-run setup state -->
        <div
          data-testid="timetable-empty-setup"
          class="mx-auto mt-10 max-w-lg rounded-2xl border border-slate-200 bg-white p-8 text-center shadow-2xs"
        >
          <div
            class="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-emerald-50 text-emerald-600"
          >
            <CalendarDays class="h-6 w-6" />
          </div>
          <h2 class="mt-4 text-base font-semibold text-slate-900">
            Set up your weekly Timetable
          </h2>
          <p class="mt-2 text-sm leading-relaxed text-slate-500">
            Define your normal Schedule Template with daily time rows and per-weekday Slot labels, or
            start from an editable kindergarten schedule in one click.
          </p>

          <div class="mt-6 flex flex-wrap items-center justify-center gap-3">
            <button
              type="button"
              disabled={timetable.isSavingTemplate}
              onclick={() => void timetable.applyStarterSchedule()}
              class="inline-flex items-center gap-2 rounded-xl bg-slate-900 px-4 py-2.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:opacity-60"
            >
              <Sparkles class="h-3.5 w-3.5 text-emerald-400" />
              <span>Use Kindergarten Starter Schedule</span>
            </button>

            <button
              type="button"
              onclick={() => timetable.openScheduleModal()}
              class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
            >
              <SlidersHorizontal class="h-3.5 w-3.5 text-slate-500" />
              <span>Edit Schedule</span>
            </button>
          </div>
        </div>
      {:else}
        <!-- Weekly grid -->
        <div
          data-testid="timetable-grid"
          class="min-w-[680px] rounded-2xl border border-slate-200 bg-white shadow-2xs"
        >
          <div
            class="grid rounded-t-2xl border-b border-slate-200 bg-slate-50/90"
            style:grid-template-columns="116px repeat({week.days.length}, minmax(130px, 1fr))"
          >
            <div
              class="flex items-center rounded-tl-2xl border-r border-slate-200 px-3.5 py-2.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400"
            >
              Time
            </div>
            {#each week.days as day, dayIdx (day.weekday)}
              {@const meta = getWeekdayMeta(day.weekday)}
              {@const isToday = day.date === todayIso}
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
                <div class="flex items-start justify-between gap-1.5">
                  <div class="min-w-0">
                    <div class="flex items-center gap-1.5">
                      <span
                        class="truncate text-xs font-semibold {day.isDayOff
                          ? 'text-slate-500 line-through decoration-amber-500/70'
                          : isToday
                            ? 'text-emerald-800'
                            : 'text-slate-900'}"
                      >
                        {meta.longLabel}
                      </span>
                      {#if day.isExtraDay}
                        <span
                          class="rounded bg-indigo-100 px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wide text-indigo-700"
                        >
                          Extra
                        </span>
                      {/if}
                    </div>
                    <div
                      class="text-[11px] {day.isDayOff
                        ? 'text-slate-400'
                        : isToday
                          ? 'font-medium text-emerald-600'
                          : 'text-slate-500'}"
                    >
                      {formatDayHeaderDate(day.date)}
                    </div>
                  </div>

                  <div class="flex shrink-0 items-center gap-1">
                    {#if isToday}
                      <span
                        class="rounded-full bg-emerald-600 px-2 py-0.5 text-[10px] font-semibold text-white"
                      >
                        Today
                      </span>
                    {/if}
                    <button
                      type="button"
                      aria-label="Day Off settings for {meta.longLabel}"
                      aria-expanded={openDayOffWeekday === day.weekday}
                      data-popover-trigger="day-off:{day.weekday}"
                      title={day.isDayOff ? 'Edit Day Off' : 'Mark Day Off'}
                      onclick={() => {
                        const wasOpen = openDayOffWeekday === day.weekday;
                        closeAllPopovers();
                        openDayOffWeekday = wasOpen ? null : day.weekday;
                      }}
                      class="flex h-6 w-6 items-center justify-center rounded-md transition {day.isDayOff
                        ? 'bg-amber-100 text-amber-800 hover:bg-amber-200/80'
                        : 'text-slate-400 hover:bg-slate-200/60 hover:text-slate-700'}"
                    >
                      <CalendarOff class="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>

                {#if day.isDayOff}
                  <button
                    type="button"
                    data-testid="day-off-banner"
                    data-popover-trigger="day-off:{day.weekday}"
                    onclick={() => {
                      const wasOpen = openDayOffWeekday === day.weekday;
                      closeAllPopovers();
                      openDayOffWeekday = wasOpen ? null : day.weekday;
                    }}
                    class="flex w-full items-center gap-1 rounded-md border border-amber-200/90 bg-amber-100/80 px-2 py-0.5 text-left text-[10px] font-semibold text-amber-900 transition hover:bg-amber-100"
                  >
                    <span class="truncate">
                      {day.dayOffReason ? `Day Off · ${day.dayOffReason}` : 'Day Off'}
                    </span>
                  </button>
                {/if}

                {#if openDayOffWeekday === day.weekday}
                  <TimetableDayOffPopover
                    {day}
                    alignRight={week.days.length > 2 && dayIdx >= week.days.length - 1}
                    onSave={async (isDayOff, reason) => {
                      await timetable.setDayOff(day.weekday, isDayOff, reason);
                    }}
                    onRemoveExtraDay={day.isExtraDay
                      ? async () => {
                          await timetable.toggleExtraDay(day.weekday, false);
                        }
                      : undefined}
                    onClose={() => {
                      if (openDayOffWeekday === day.weekday) {
                        openDayOffWeekday = null;
                      }
                    }}
                  />
                {/if}
              </div>
            {/each}
          </div>

          <div class="divide-y divide-slate-200">
            {#if visibleRows.length === 0 && hiddenRows.length > 0}
              <div class="px-6 py-10 text-center text-xs text-slate-400">
                All daily rows are hidden for this week. Restore a hidden row below or add a new row.
              </div>
            {/if}
            {#each visibleRows as row, rowIdx (row.id)}
              {@const rowDisplayName = row.defaultLabel
                ? `${formatTimeRange(row.startTime, row.endTime)} ${row.defaultLabel}`
                : formatTimeRange(row.startTime, row.endTime)}
              <div
                data-testid="timetable-row"
                data-row-id={row.id}
                class="grid"
                style:grid-template-columns="116px repeat({week.days.length}, minmax(130px, 1fr))"
              >
                <!-- Time rail -->
                <div
                  data-testid="timetable-row-rail"
                  class="relative flex flex-col justify-between gap-2 border-r border-slate-200 bg-slate-50/40 px-3 py-2.5"
                >
                  <div class="min-w-0">
                    <div class="text-xs font-semibold tabular-nums text-slate-800">
                      {formatTimeRange(row.startTime, row.endTime)}
                    </div>
                    {#if row.defaultLabel}
                      <div class="mt-0.5 truncate text-[11px] text-slate-500" title={row.defaultLabel}>
                        {row.defaultLabel}
                      </div>
                    {/if}
                    {#if row.sourceTemplateRowId === null}
                      <span
                        class="mt-1 inline-block rounded bg-indigo-50 px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wide text-indigo-600"
                      >
                        Week only
                      </span>
                    {/if}
                  </div>

                  <div class="flex items-center gap-0.5">
                    <button
                      type="button"
                      aria-label="Edit row {rowDisplayName}"
                      data-popover-trigger="week-row:{row.id}"
                      title="Edit row for this week"
                      onclick={() => {
                        const wasOpen = editingRowId === row.id;
                        closeAllPopovers();
                        editingRowId = wasOpen ? null : row.id;
                      }}
                      class="flex h-5 w-5 items-center justify-center rounded text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700"
                    >
                      <Pencil class="h-3 w-3" />
                    </button>
                    <button
                      type="button"
                      aria-label="Move row {rowDisplayName} up"
                      title="Move row up"
                      disabled={rowIdx === 0}
                      onclick={() => void moveVisibleRow(rowIdx, -1)}
                      class="flex h-5 w-5 items-center justify-center rounded text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700 disabled:opacity-30"
                    >
                      <ArrowUp class="h-3 w-3" />
                    </button>
                    <button
                      type="button"
                      aria-label="Move row {rowDisplayName} down"
                      title="Move row down"
                      disabled={rowIdx === visibleRows.length - 1}
                      onclick={() => void moveVisibleRow(rowIdx, 1)}
                      class="flex h-5 w-5 items-center justify-center rounded text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700 disabled:opacity-30"
                    >
                      <ArrowDown class="h-3 w-3" />
                    </button>
                    <button
                      type="button"
                      aria-label="Hide row {rowDisplayName}"
                      title="Hide row for this week (preserves items and notes)"
                      onclick={() => void timetable.hideWeekRow(row.id)}
                      class="flex h-5 w-5 items-center justify-center rounded text-slate-400 transition hover:bg-amber-100 hover:text-amber-800"
                    >
                      <EyeOff class="h-3 w-3" />
                    </button>
                  </div>

                  {#if editingRowId === row.id}
                    <TimetableWeekRowPopover
                      {row}
                      onSave={async (input) => timetable.upsertWeekRow(input)}
                      onClose={() => {
                        if (editingRowId === row.id) {
                          editingRowId = null;
                        }
                      }}
                    />
                  {/if}
                </div>

                <!-- Day Slots -->
                {#each week.days as day, dayIdx (day.weekday)}
                  {@const slot = findSlotForDay(row.slots, day.weekday)}
                  {@const slotKey = `slot:${row.id}:${day.weekday}`}
                  <TimetableSlotCard
                    {row}
                    {day}
                    {slot}
                    {themesById}
                    {dnd}
                    isPickerOpen={openPickerKey === slotKey}
                    isOverrideOpen={openSlotOverrideKey === slotKey}
                    alignPickerRight={week.days.length > 2 && dayIdx >= week.days.length - 1}
                    onOpenPicker={() => {
                      closeAllPopovers();
                      openPickerKey = slotKey;
                    }}
                    onClosePicker={() => {
                      if (openPickerKey === slotKey) {
                        openPickerKey = null;
                      }
                    }}
                    onOpenOverride={() => {
                      closeAllPopovers();
                      openSlotOverrideKey = slotKey;
                    }}
                    onCloseOverride={() => {
                      if (openSlotOverrideKey === slotKey) {
                        openSlotOverrideKey = null;
                      }
                    }}
                    onAddItem={async (itemKind, itemId) => {
                      await timetable.addSlotItem(row.id, day.weekday, itemKind, itemId);
                    }}
                    onRemoveItem={async (placementId) => {
                      await timetable.removePlacement(placementId);
                    }}
                    onInspectItem={handleInspectItem}
                    onSaveNote={async (note) => {
                      await timetable.setSlotFreeformNote(row.id, day.weekday, note);
                    }}
                    onSaveOverrides={async (overrides) => {
                      return timetable.updateSlotOverrides(row.id, day.weekday, overrides);
                    }}
                    queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
                  />
                {/each}
              </div>
            {/each}
          </div>

          <!-- Week-only row footer: + Add Row & compact Hidden Rows restore controls -->
          <div
            class="flex flex-wrap items-center justify-between gap-2 rounded-b-2xl border-t border-slate-200 bg-slate-50/70 px-3.5 py-2"
          >
            <div class="relative">
              <button
                type="button"
                aria-expanded={addRowPopoverOpen}
                data-popover-trigger="week-row:new"
                onclick={() => {
                  const wasOpen = addRowPopoverOpen;
                  closeAllPopovers();
                  addRowPopoverOpen = !wasOpen;
                }}
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
              >
                <Plus class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <span>+ Add Row</span>
              </button>

              {#if addRowPopoverOpen}
                <TimetableWeekRowPopover
                  openUpward={true}
                  onSave={async (input) => timetable.upsertWeekRow(input)}
                  onClose={() => (addRowPopoverOpen = false)}
                />
              {/if}
            </div>

            {#if hiddenRows.length > 0}
              <div
                data-testid="hidden-rows-bar"
                class="flex flex-wrap items-center gap-1.5 text-xs"
              >
                <span class="inline-flex items-center gap-1 text-[11px] font-semibold text-slate-500">
                  <EyeOff class="h-3 w-3 text-slate-400" aria-hidden="true" />
                  <span>Hidden ({hiddenRows.length}):</span>
                </span>
                {#each hiddenRows as hiddenRow (hiddenRow.id)}
                  {@const hiddenLabel = hiddenRow.defaultLabel
                    ? `${formatTimeRange(hiddenRow.startTime, hiddenRow.endTime)} · ${hiddenRow.defaultLabel}`
                    : formatTimeRange(hiddenRow.startTime, hiddenRow.endTime)}
                  <span
                    class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2 py-0.5 text-[11px] text-slate-600"
                  >
                    <span class="tabular-nums">{hiddenLabel}</span>
                    <button
                      type="button"
                      aria-label="Restore row {hiddenLabel}"
                      onclick={() => void timetable.restoreWeekRow(hiddenRow.id)}
                      class="inline-flex items-center gap-0.5 font-semibold text-emerald-700 transition hover:text-emerald-900"
                    >
                      <Eye class="h-3 w-3" aria-hidden="true" />
                      <span>Restore</span>
                    </button>
                  </span>
                {/each}
              </div>
            {/if}
          </div>
        </div>

        <!-- Per-week Unscheduled Tray -->
        <TimetableUnscheduledTray
          items={week.unscheduledItems}
          {themesById}
          {dnd}
          isPickerOpen={openPickerKey === 'unscheduled'}
          onOpenPicker={() => {
            closeAllPopovers();
            openPickerKey = 'unscheduled';
          }}
          onClosePicker={() => {
            if (openPickerKey === 'unscheduled') {
              openPickerKey = null;
            }
          }}
          onAddItem={async (itemKind, itemId) => {
            await timetable.addUnscheduledItem(itemKind, itemId);
          }}
          onRemoveItem={async (placementId) => {
            await timetable.removePlacement(placementId);
          }}
          onInspectItem={handleInspectItem}
          queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
        />
      {/if}
    </div>

    {#if timetable.libraryDrawerOpen && week && !showFirstRunSetup}
      <TimetableLibraryDrawer
        themes={vaultStore.themes}
        tags={vaultStore.tags}
        {themesById}
        {dnd}
        refreshKey={timetable.snapshotRevision}
        queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
        onAddToUnscheduledTray={async (itemKind, itemId) => {
          await timetable.addUnscheduledItem(itemKind, itemId);
        }}
        onClose={() => timetable.closeLibraryDrawer()}
      />
    {/if}
  </div>
</div>

{#if timetable.scheduleModalOpen && timetable.template}
  <ScheduleTemplateModal
    template={timetable.template}
    isSaving={timetable.isSavingTemplate}
    saveError={timetable.error}
    onSave={handleSaveSchedule}
    onClose={() => timetable.closeScheduleModal()}
  />
{/if}
