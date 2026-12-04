<script lang="ts">
  import {
    CalendarDays,
    ChevronLeft,
    ChevronRight,
    Library,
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
  import TimetableLibraryDrawer from './TimetableLibraryDrawer.svelte';
  import TimetableSlotCard from './TimetableSlotCard.svelte';
  import TimetableUnscheduledTray from './TimetableUnscheduledTray.svelte';

  const vaultStore = useVaultStore();
  const inspector = useAssetInspector();
  const timetable = useTimetableStore();

  let noteDraft = $state('');
  let lastSyncedWeekKey = $state<string | null>(null);
  let openPickerKey = $state<string | null>(null);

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
  const showFirstRunSetup = $derived(
    week !== null && !timetable.hasTemplateRows && visibleRows.length === 0
  );
  const todayIso = $derived(getTodayIsoDate());

  $effect(() => {
    const weekStart = week?.weekStartDate ?? null;
    const serverNote = week?.note ?? '';
    const syncKey = `${weekStart ?? ''}::${serverNote}`;
    if (syncKey !== lastSyncedWeekKey) {
      noteDraft = serverNote;
      lastSyncedWeekKey = syncKey;
      openPickerKey = null;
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
    openPickerKey = null;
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

  <!-- Inline week title / note bar -->
  {#if week}
    <div
      class="flex shrink-0 items-center gap-2.5 border-b border-slate-200/80 bg-white/80 px-6 py-2"
    >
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
  {/if}

  {#if timetable.error}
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
            class="grid overflow-hidden rounded-t-2xl border-b border-slate-200 bg-slate-50/90"
            style:grid-template-columns="116px repeat({week.days.length}, minmax(130px, 1fr))"
          >
            <div
              class="flex items-center border-r border-slate-200 px-3.5 py-2.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400"
            >
              Time
            </div>
            {#each week.days as day (day.weekday)}
              {@const meta = getWeekdayMeta(day.weekday)}
              {@const isToday = day.date === todayIso}
              <div
                data-testid="timetable-day-header"
                data-weekday={day.weekday}
                data-date={day.date}
                class="flex items-center justify-between gap-2 border-r border-slate-200 px-3.5 py-2.5 last:border-r-0 {isToday
                  ? 'bg-emerald-50/60'
                  : ''}"
              >
                <div class="min-w-0">
                  <div
                    class="text-xs font-semibold {isToday ? 'text-emerald-800' : 'text-slate-900'}"
                  >
                    {meta.longLabel}
                  </div>
                  <div
                    class="text-[11px] {isToday
                      ? 'font-medium text-emerald-600'
                      : 'text-slate-500'}"
                  >
                    {formatDayHeaderDate(day.date)}
                  </div>
                </div>
                {#if isToday}
                  <span
                    class="rounded-full bg-emerald-600 px-2 py-0.5 text-[10px] font-semibold text-white"
                  >
                    Today
                  </span>
                {/if}
              </div>
            {/each}
          </div>

          <div class="divide-y divide-slate-200">
            {#each visibleRows as row (row.id)}
              <div
                data-testid="timetable-row"
                data-row-id={row.id}
                class="grid"
                style:grid-template-columns="116px repeat({week.days.length}, minmax(130px, 1fr))"
              >
                <!-- Time rail -->
                <div
                  class="flex flex-col justify-start border-r border-slate-200 bg-slate-50/40 px-3.5 py-3"
                >
                  <div class="text-xs font-semibold tabular-nums text-slate-800">
                    {formatTimeRange(row.startTime, row.endTime)}
                  </div>
                  {#if row.defaultLabel}
                    <div class="mt-0.5 truncate text-[11px] text-slate-400" title={row.defaultLabel}>
                      {row.defaultLabel}
                    </div>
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
                    alignPickerRight={week.days.length > 2 && dayIdx >= week.days.length - 1}
                    onOpenPicker={() => (openPickerKey = slotKey)}
                    onClosePicker={() => {
                      if (openPickerKey === slotKey) {
                        openPickerKey = null;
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
                    queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
                  />
                {/each}
              </div>
            {/each}
          </div>
        </div>

        <!-- Per-week Unscheduled Tray -->
        <TimetableUnscheduledTray
          items={week.unscheduledItems}
          {themesById}
          {dnd}
          isPickerOpen={openPickerKey === 'unscheduled'}
          onOpenPicker={() => (openPickerKey = 'unscheduled')}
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

    {#if timetable.libraryDrawerOpen}
      <TimetableLibraryDrawer
        themes={vaultStore.themes}
        tags={vaultStore.tags}
        {themesById}
        {dnd}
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
    onSave={handleSaveSchedule}
    onClose={() => timetable.closeScheduleModal()}
  />
{/if}
