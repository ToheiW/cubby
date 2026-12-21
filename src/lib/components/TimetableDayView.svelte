<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { ArrowRight, CalendarDays, CalendarOff, StickyNote, X } from 'lucide-svelte';
  import {
    useAssetInspector,
    useCalendarStore,
    useTimetableStore,
    useVaultStore,
  } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import { appendCacheBustVersion } from '$lib/office/officeThumbnailCache.svelte';
  import type {
    Asset,
    LessonSummary,
    Theme,
    TimetableItemKind,
    TimetableItemTarget,
    TimetablePlacementDestination,
    TimetableSlot,
    TimetableWeek,
    TimetableWeekRow,
  } from '$lib/types';
  import { getWeekdayMeta } from '$lib/utils/timetableDate';
  import { getTargetTitle } from '$lib/utils/timetableDayDisplay';
  import { getTargetId, type TimetableDndController } from '$lib/utils/timetableDnd.svelte';
  import type { TimetablePopovers } from '$lib/utils/timetablePopovers.svelte';
  import type { OpenPrepDrawer, TimetablePrep } from '$lib/utils/timetablePrep.svelte';
  import LessonReflectionModal from './LessonReflectionModal.svelte';
  import type { TimetableSlotOption } from './TimetableItemChip.svelte';
  import TimetableDayRail from './TimetableDayRail.svelte';
  import TimetableDaySlotRow from './TimetableDaySlotRow.svelte';
  import TimetableDayStrip from './TimetableDayStrip.svelte';

  interface Props {
    popovers: TimetablePopovers;
    announce: (message: string) => void;
    showUndoToast: (message: string, undo: () => Promise<void>) => void;
    openPrepDrawerWithFocus: OpenPrepDrawer;
    prep: TimetablePrep;
    week: TimetableWeek;
    visibleRows: TimetableWeekRow[];
    themesById: Map<string, Theme>;
    dnd: TimetableDndController;
    availableSlots: TimetableSlotOption[];
    handleInspectItem: (target: TimetableItemTarget) => void;
    handleAddSlotItem: (
      rowId: string,
      weekday: number,
      kind: TimetableItemKind,
      id: string
    ) => Promise<boolean>;
  }

  let {
    popovers,
    announce,
    showUndoToast,
    openPrepDrawerWithFocus,
    prep,
    week,
    visibleRows,
    themesById,
    dnd,
    availableSlots,
    handleInspectItem,
    handleAddSlotItem,
  }: Props = $props();

  const vaultStore = useVaultStore();
  const timetable = useTimetableStore();
  const calendar = useCalendarStore();
  const inspector = useAssetInspector();
  const shellModals = tryUseShellModals();

  let compactQuietSlots = $state(true);
  let showWeekNoteBanner = $state(true);
  let expandedLessonOverrides = $state<Map<string, boolean>>(new Map());
  let reflectTarget = $state<{
    lesson: LessonSummary;
    taughtOn: string;
    triggerEl: HTMLElement | null;
  } | null>(null);

  // Visit token guarded on both Vault generation and week changes
  let visitToken = 0;
  let lastVisitWeekStart = $state(untrack(() => week.weekStartDate));
  let lastVisitVaultGen = $state(untrack(() => vaultStore.vaultGeneration));

  $effect(() => {
    const currentWeekStart = week.weekStartDate;
    const currentGen = vaultStore.vaultGeneration;
    if (currentWeekStart !== lastVisitWeekStart || currentGen !== lastVisitVaultGen) {
      lastVisitWeekStart = currentWeekStart;
      lastVisitVaultGen = currentGen;
      visitToken += 1;
      showWeekNoteBanner = true;
      expandedLessonOverrides = new Map();
      reflectTarget = null;
    }
  });

  // Single active audio player (stops on day change, Vault change, or unmount)
  let audioEl: HTMLAudioElement | null = $state(null);
  let playingAssetId = $state<string | null>(null);
  let lastAudioDate = $state(untrack(() => timetable.selectedDate));
  let lastAudioVaultGen = $state(untrack(() => vaultStore.vaultGeneration));

  function stopAudio() {
    if (audioEl) {
      audioEl.pause();
      audioEl.currentTime = 0;
    }
    playingAssetId = null;
  }

  function handleToggleAudio(asset: Asset) {
    if (playingAssetId === asset.id) {
      stopAudio();
      return;
    }
    if (!asset.relativePath) {
      announce('Audio file path is unavailable.');
      return;
    }
    const rawUrl = vaultStore.resolveAssetUrl(asset.relativePath);
    const url = rawUrl
      ? appendCacheBustVersion(rawUrl, vaultStore.getAssetFileRevision(asset.id))
      : '';
    if (!url) {
      announce('Unable to load audio file.');
      return;
    }
    playingAssetId = asset.id;
    if (audioEl) {
      audioEl.src = url;
      const playPromise = audioEl.play();
      if (playPromise && typeof playPromise.catch === 'function') {
        playPromise.catch(() => {
          playingAssetId = null;
        });
      }
    }
  }

  $effect(() => {
    const currentDate = timetable.selectedDate;
    const currentGen = vaultStore.vaultGeneration;
    if (currentDate !== lastAudioDate || currentGen !== lastAudioVaultGen) {
      lastAudioDate = currentDate;
      lastAudioVaultGen = currentGen;
      stopAudio();
    }
  });

  onDestroy(() => {
    stopAudio();
  });

  const selectedDate = $derived(timetable.selectedDate);
  const selectedDay = $derived(timetable.selectedDay);
  const isInactiveWeekendDay = $derived(timetable.isInactiveWeekendDay);
  const nextMondayDate = $derived(timetable.nextMondayDate);
  const openPickerKey = $derived(popovers.active?.kind === 'picker' ? popovers.active.slotKey : null);
  const openOverrideKey = $derived(
    popovers.active?.kind === 'override' ? popovers.active.slotKey : null
  );

  const dayCalendarEvents = $derived(calendar.getEventsForDate(selectedDate));
  const dayTodosDue = $derived(calendar.getTodosDueOnDate(selectedDate));

  const nextTeachingDay = $derived.by(() => {
    if (!selectedDay) return null;
    return week.days.find((d) => !d.isDayOff && d.date !== selectedDay.date) ?? null;
  });

  function findSlotForDay(slots: TimetableSlot[], weekday: number): TimetableSlot | null {
    return slots.find((s) => s.weekday === weekday) ?? null;
  }

  function handleToggleLessonExpanded(placementId: string) {
    const next = new Map(expandedLessonOverrides);
    const current = next.get(placementId) ?? true;
    next.set(placementId, !current);
    expandedLessonOverrides = next;
  }

  function handleQuickLook(asset: Asset) {
    void vaultStore.openAssetQuickLook(asset.id, 'open');
  }

  function handleInspectAsset(asset: Asset) {
    popovers.close();
    void inspector.open(asset);
  }

  async function handleRemoveSlotItem(
    rowId: string,
    weekday: number,
    slot: TimetableSlot | null,
    placementId: string
  ): Promise<void> {
    const originWeekStart = week.weekStartDate;
    const originVaultGen = vaultStore.vaultGeneration;
    const originVisit = visitToken;
    const items = slot?.items ?? [];
    const idx = items.findIndex((item) => item.id === placementId);
    const placement = idx >= 0 ? items[idx] : null;
    const removed = await timetable.removePlacement(placementId);
    if (
      removed &&
      placement &&
      vaultStore.vaultGeneration === originVaultGen &&
      visitToken === originVisit &&
      timetable.week?.weekStartDate === originWeekStart
    ) {
      const title = getTargetTitle(placement.target);
      const itemKind = placement.target.itemKind;
      const itemId = getTargetId(placement.target);
      announce(`Removed '${title}'`);
      showUndoToast(`Removed '${title}'`, async () => {
        if (
          vaultStore.vaultGeneration !== originVaultGen ||
          visitToken !== originVisit ||
          timetable.week?.weekStartDate !== originWeekStart
        ) {
          return;
        }
        await timetable.addSlotItem(rowId, weekday, itemKind, itemId, idx);
      });
    }
  }

  async function handleMovePlacement(
    placementId: string,
    destination: TimetablePlacementDestination,
    targetIndex?: number
  ): Promise<void> {
    const moved = await timetable.movePlacement(placementId, destination, targetIndex);
    if (moved) {
      if (destination.kind === 'unscheduled') {
        announce('Moved item to Unscheduled Tray');
      } else {
        const meta = getWeekdayMeta(destination.weekday);
        announce(`Moved item to ${meta.longLabel} Slot`);
      }
    }
  }

  async function handlePlaceUnscheduledItem(placementId: string): Promise<void> {
    if (!selectedDay) {
      announce('Select a teaching day to place this item.');
      return;
    }
    if (selectedDay.isDayOff) {
      announce('Clear Day Off first to schedule items.');
      return;
    }
    const targetRow =
      visibleRows.find((row) => {
        const slot = findSlotForDay(row.slots, selectedDay.weekday);
        return !slot?.effectiveNoPlanNeeded && (slot?.items.length ?? 0) === 0;
      }) ??
      visibleRows.find((row) => {
        const slot = findSlotForDay(row.slots, selectedDay.weekday);
        return !slot?.effectiveNoPlanNeeded;
      }) ??
      visibleRows[0];

    if (!targetRow) {
      announce('No Slots available on this day.');
      return;
    }
    const moved = await timetable.movePlacement(placementId, {
      kind: 'slot',
      weekRowId: targetRow.id,
      weekday: selectedDay.weekday,
    });
    if (moved) {
      const slot = findSlotForDay(targetRow.slots, selectedDay.weekday);
      announce(`Placed item in ${slot?.effectiveLabel ?? targetRow.defaultLabel ?? 'Slot'}`);
    }
  }

  async function handleClearDayOff() {
    if (!selectedDay) return;
    const saved = await timetable.setDayOff(selectedDay.weekday, false, null);
    if (saved) {
      const meta = getWeekdayMeta(selectedDay.weekday);
      announce(`Cleared Day Off for ${meta.longLabel}`);
    }
  }

  function handlePrintDayRemaining() {
    if (!selectedDay) return;
    shellModals?.openPrintBatch({
      kind: 'timetableDay',
      weekStartDate: week.weekStartDate,
      weekday: selectedDay.weekday,
    });
  }

  function handleOpenFullPrepDrawer() {
    popovers.close();
    openPrepDrawerWithFocus({
      scope: selectedDay?.weekday ?? 'all',
      statusFilter: 'remaining',
    });
  }

  function closeReflectModal() {
    const trigger = reflectTarget?.triggerEl ?? null;
    reflectTarget = null;
    void tick().then(() => {
      if (trigger && trigger.isConnected) {
        trigger.focus({ preventScroll: true });
      }
    });
  }
</script>

<!-- Hidden single audio element for inline playback -->
<audio
  bind:this={audioEl}
  class="hidden"
  onended={() => (playingAssetId = null)}
  onerror={() => (playingAssetId = null)}
></audio>

<div data-testid="timetable-day-view" class="flex h-full min-h-0 flex-col">
  <TimetableDayStrip
    {week}
    {visibleRows}
    {selectedDate}
    {isInactiveWeekendDay}
    prepDayByWeekday={timetable.prepDayByWeekday}
    {compactQuietSlots}
    onSelectDate={(isoDate) => void timetable.selectDate(isoDate)}
    onToggleCompactQuiet={() => (compactQuietSlots = !compactQuietSlots)}
  />

  <div class="min-h-0 flex-1 overflow-auto">
    <div class="flex flex-col gap-4 p-4 md:flex-row md:items-start lg:gap-5 lg:p-6">
      <!-- Left Column: Chronological Slots -->
      <section class="min-w-0 flex-1 space-y-3">
        {#if showWeekNoteBanner && week.note && week.note.trim().length > 0}
          <div
            class="flex items-start justify-between gap-3 rounded-xl border border-slate-200/90 bg-white px-3.5 py-2.5 text-xs text-slate-600"
          >
            <div class="flex min-w-0 items-start gap-2">
              <StickyNote class="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-600" aria-hidden="true" />
              <div class="leading-relaxed">
                <span class="font-semibold text-slate-800">Week Note:</span>
                {week.note}
              </div>
            </div>
            <button
              type="button"
              aria-label="Hide week note"
              onclick={() => (showWeekNoteBanner = false)}
              class="shrink-0 rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
            >
              <X class="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          </div>
        {/if}

        {#if isInactiveWeekendDay}
          <div
            data-testid="day-view-weekend-banner"
            class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-slate-200 bg-white p-6 shadow-2xs"
          >
            <div class="flex items-start gap-3">
              <span
                class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-slate-100 text-slate-600"
              >
                <CalendarDays class="h-5 w-5" aria-hidden="true" />
              </span>
              <div>
                <h2 class="text-sm font-semibold text-slate-900">Weekend — Preview Monday</h2>
                <p class="mt-0.5 text-xs text-slate-500">
                  Calendar Events and Todos due today still appear on the right rail.
                </p>
              </div>
            </div>
            <button
              type="button"
              data-testid="preview-monday-btn"
              onclick={() => void timetable.selectDate(nextMondayDate)}
              class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
            >
              <span>Preview Monday</span>
              <ArrowRight class="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          </div>
        {:else if selectedDay}
          {#if selectedDay.isDayOff}
            <div
              data-testid="day-view-day-off-banner"
              class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-amber-200 bg-amber-50/90 p-5"
            >
              <div class="flex items-start gap-3">
                <span
                  class="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-amber-100 text-amber-800"
                >
                  <CalendarOff class="h-5 w-5" aria-hidden="true" />
                </span>
                <div>
                  <h2 class="text-sm font-semibold text-amber-950">
                    {getWeekdayMeta(selectedDay.weekday).longLabel} is marked Day Off
                  </h2>
                  <p class="mt-0.5 text-xs text-amber-900/80">
                    {selectedDay.dayOffReason || 'No teaching Slots scheduled for this day.'}
                  </p>
                </div>
              </div>
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  onclick={() => void handleClearDayOff()}
                  class="rounded-lg border border-amber-300 bg-white px-3 py-1.5 text-xs font-semibold text-amber-900 transition hover:bg-amber-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                >
                  Clear Day Off
                </button>
                {#if nextTeachingDay}
                  <button
                    type="button"
                    onclick={() => void timetable.selectDate(nextTeachingDay.date)}
                    class="rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                  >
                    Jump to {getWeekdayMeta(nextTeachingDay.weekday).longLabel}
                  </button>
                {/if}
              </div>
            </div>
          {/if}

          <div
            data-testid="day-view-slots"
            class="divide-y divide-slate-200 rounded-2xl border border-slate-200 bg-white shadow-2xs {selectedDay.isDayOff
              ? 'opacity-60'
              : ''}"
          >
            {#if visibleRows.length === 0}
              <div class="px-6 py-10 text-center text-xs text-slate-500">
                All daily rows are hidden for this Timetable Week. Switch to Week View to restore a
                row.
              </div>
            {:else}
              {#each visibleRows as row (row.sourceTemplateRowId ?? row.id)}
                {@const rowStableKey = row.sourceTemplateRowId ?? row.id}
                {@const slot = findSlotForDay(row.slots, selectedDay.weekday)}
                {@const slotKey = `slot:${rowStableKey}:${selectedDay.weekday}`}
                <TimetableDaySlotRow
                  {row}
                  day={selectedDay}
                  {slot}
                  themes={vaultStore.themes}
                  {themesById}
                  {dnd}
                  {prep}
                  prepAssetsById={timetable.prepAssetById}
                  lessonDetailsById={timetable.dayLessonDetailsById}
                  latestReflectionByLessonId={timetable.dayLessonLatestReflectionById}
                  {availableSlots}
                  {compactQuietSlots}
                  isPickerOpen={openPickerKey === slotKey}
                  isOverrideOpen={openOverrideKey === slotKey}
                  expandedLessonIds={expandedLessonOverrides}
                  {playingAssetId}
                  onToggleLessonExpanded={handleToggleLessonExpanded}
                  onOpenPicker={() => {
                    popovers.active = { kind: 'picker', slotKey };
                  }}
                  onClosePicker={() => {
                    if (openPickerKey === slotKey) popovers.close('picker');
                  }}
                  onOpenOverride={() => {
                    popovers.active = { kind: 'override', slotKey };
                  }}
                  onCloseOverride={() => {
                    if (openOverrideKey === slotKey) popovers.close('override');
                  }}
                  onAddItem={(itemKind, itemId) =>
                    handleAddSlotItem(row.id, selectedDay.weekday, itemKind, itemId)}
                  onRemoveItem={(placementId) =>
                    handleRemoveSlotItem(row.id, selectedDay.weekday, slot, placementId)}
                  onMoveItem={handleMovePlacement}
                  onInspectItem={handleInspectItem}
                  onInspectAsset={handleInspectAsset}
                  onReflectLesson={(lesson, triggerEl) => {
                    popovers.close();
                    reflectTarget = { lesson, taughtOn: selectedDay.date, triggerEl };
                  }}
                  onSaveNote={(note) => timetable.setSlotFreeformNote(row.id, selectedDay.weekday, note)}
                  onSaveOverrides={(overrides) =>
                    timetable.updateSlotOverrides(row.id, selectedDay.weekday, overrides)}
                  onToggleAudio={handleToggleAudio}
                  onQuickLook={handleQuickLook}
                  queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
                />
              {/each}
            {/if}
          </div>
        {/if}
      </section>

      <!-- Right Context Rail -->
      <TimetableDayRail
        {selectedDate}
        {selectedDay}
        {visibleRows}
        prepAssetsById={timetable.prepAssetById}
        {prep}
        lessonDetailsById={timetable.dayLessonDetailsById}
        calendarEvents={dayCalendarEvents}
        todosDue={dayTodosDue}
        unscheduledItems={week.unscheduledItems}
        {themesById}
        {dnd}
        onPrintDayRemaining={handlePrintDayRemaining}
        onOpenFullPrepDrawer={handleOpenFullPrepDrawer}
        onInspectCalendarEvent={(eventId) => void calendar.openEvent(eventId)}
        onToggleTodo={(todoId, completed) => void calendar.setTodoCompleted(todoId, completed)}
        onInspectPrepAsset={(assetId) => {
          popovers.close();
          void inspector.openById(assetId, { scrollTo: 'prep' });
        }}
        onInspectItem={handleInspectItem}
        onPlaceUnscheduledItem={(placementId) => void handlePlaceUnscheduledItem(placementId)}
      />
    </div>
  </div>
</div>

{#if reflectTarget}
  <LessonReflectionModal
    lesson={reflectTarget.lesson}
    taughtOn={reflectTarget.taughtOn}
    onSaved={(lessonTitle) => {
      announce(`Saved Lesson Reflection for ${lessonTitle}`);
      closeReflectModal();
    }}
    onClose={closeReflectModal}
  />
{/if}
