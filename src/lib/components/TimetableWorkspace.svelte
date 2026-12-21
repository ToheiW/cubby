<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import {
    CalendarCog,
    CalendarDays,
    RefreshCw,
    RotateCcw,
    Sparkles,
    X,
  } from 'lucide-svelte';
  import { useAssetInspector, useTimetableStore, useLessonEditor, useVaultStore } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import type { SaveScheduleTemplateInput, TimetableItemKind, TimetableItemTarget } from '$lib/types';
  import { createTimetablePrep } from '$lib/utils/timetablePrep.svelte';
  import { createTimetableDnd, getTargetId } from '$lib/utils/timetableDnd.svelte';
  import { formatTimeRange, getWeekdayMeta } from '$lib/utils/timetableDate';
  import ScheduleTemplateModal from './ScheduleTemplateModal.svelte';
  import TimetableExportBar from './TimetableExportBar.svelte';
  import type { TimetableSlotOption } from './TimetableItemChip.svelte';
  import TimetableLibraryDrawer from './TimetableLibraryDrawer.svelte';
  import TimetablePrepDrawer from './TimetablePrepDrawer.svelte';
  import { TimetablePopovers } from '$lib/utils/timetablePopovers.svelte';
  import TimetableWeekHeader from './TimetableWeekHeader.svelte';
  import TimetableGrid from './TimetableGrid.svelte';
  import TimetableDayView from './TimetableDayView.svelte';
  import TimetableTemplateBanner from './TimetableTemplateBanner.svelte';

  const vaultStore = useVaultStore();
  const lessonEditor = useLessonEditor();
  const inspector = useAssetInspector();
  const timetable = useTimetableStore();
  const shellModals = tryUseShellModals();

  interface UndoToastState {
    id: number;
    message: string;
    undo: () => Promise<void>;
  }

  let lastSyncedWeekStart = $state<string | null>(null);
  let lastSyncedDayContext = $state<string | null>(null);
  const popovers = new TimetablePopovers();

  let liveAnnouncement = $state('');
  let announceSeq = 0;
  let prepDrawerTriggerEl: HTMLElement | null = null;
  let prepDrawerRef = $state<{
    focusDrawer: () => void;
    dismissActiveSubmode: () => boolean;
  } | null>(null);

  function capturePrepDrawerTrigger(explicitEl?: HTMLElement | null) {
    const active =
      typeof document !== 'undefined' && document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    const candidate = explicitEl ?? active;
    if (!candidate) {
      return;
    }
    const drawerEl =
      typeof document !== 'undefined' ? document.getElementById('timetable-prep-drawer') : null;
    if (drawerEl && drawerEl.contains(candidate)) {
      return;
    }
    prepDrawerTriggerEl = candidate;
  }

  function openPrepDrawerWithFocus(
    options?: {
      scope?: 'all' | 'unscheduled' | number;
      statusFilter?: 'remaining' | 'all';
      focusAssetId?: string | null;
    },
    explicitTrigger?: HTMLElement | null
  ) {
    capturePrepDrawerTrigger(explicitTrigger);
    timetable.openPrepDrawer(options);
    void tick().then(() => {
      if (timetable.prepDrawerOpen) {
        prepDrawerRef?.focusDrawer();
      }
    });
  }

  function closePrepDrawerWithFocus(options?: { restoreFocus?: boolean }) {
    const shouldRestore = options?.restoreFocus ?? true;
    const triggerToRestore = prepDrawerTriggerEl;
    prepDrawerTriggerEl = null;
    timetable.closePrepDrawer();
    if (!shouldRestore) {
      return;
    }
    void tick().then(() => {
      if (
        timetable.prepDrawerOpen ||
        timetable.libraryDrawerOpen ||
        timetable.scheduleModalOpen
      ) {
        return;
      }
      if (typeof document !== 'undefined' && document.querySelector('[role="dialog"]') !== null) {
        return;
      }
      if (
        triggerToRestore &&
        triggerToRestore.isConnected &&
        triggerToRestore !== document.body &&
        triggerToRestore !== document.documentElement
      ) {
        triggerToRestore.focus({ preventScroll: true });
      }
    });
  }

  function togglePrepDrawerWithFocus(explicitTrigger?: HTMLElement | null) {
    if (timetable.prepDrawerOpen) {
      closePrepDrawerWithFocus({ restoreFocus: true });
    } else {
      capturePrepDrawerTrigger(explicitTrigger);
      timetable.togglePrepDrawer();
      void tick().then(() => {
        if (timetable.prepDrawerOpen) {
          prepDrawerRef?.focusDrawer();
        }
      });
    }
  }

  function announce(message: string) {
    const seq = ++announceSeq;
    liveAnnouncement = '';
    void tick().then(() => {
      if (seq === announceSeq) {
        liveAnnouncement = message;
      }
    });
  }

  let undoToast = $state<UndoToastState | null>(null);
  let undoInProgress = $state(false);
  let undoTimer: ReturnType<typeof setTimeout> | null = null;
  let nextUndoId = 1;

  let lastSeenExternalSync = $state(untrack(() => timetable.externalSyncCounter));
  let externalSyncToastVisible = $state(false);
  let externalSyncTimer: ReturnType<typeof setTimeout> | null = null;

  function clearUndoToast() {
    if (undoTimer) {
      clearTimeout(undoTimer);
      undoTimer = null;
    }
    undoToast = null;
  }

  function showUndoToast(message: string, undo: () => Promise<void>) {
    clearUndoToast();
    undoToast = { id: nextUndoId++, message, undo };
    undoTimer = setTimeout(() => {
      undoToast = null;
      undoTimer = null;
    }, 6000);
  }

  async function handleUndoClick() {
    if (!undoToast || undoInProgress) {
      return;
    }
    const action = undoToast.undo;
    clearUndoToast();
    undoInProgress = true;
    try {
      await action();
    } finally {
      undoInProgress = false;
    }
  }

  function clearExternalSyncToast() {
    if (externalSyncTimer) {
      clearTimeout(externalSyncTimer);
      externalSyncTimer = null;
    }
    externalSyncToastVisible = false;
  }

  onDestroy(() => {
    if (undoTimer) {
      clearTimeout(undoTimer);
      undoTimer = null;
    }
    if (externalSyncTimer) {
      clearTimeout(externalSyncTimer);
      externalSyncTimer = null;
    }
  });

  const prep = createTimetablePrep({
    timetable,
    getVaultGeneration: () => vaultStore.vaultGeneration,
    announce,
    showUndoToast,
  });

  const dnd = createTimetableDnd({
    onDropLibrary: async (itemKind, itemId, destination, targetIndex) => {
      popovers.close('picker');
      if (destination.kind === 'unscheduled') {
        const added = await timetable.addUnscheduledItem(itemKind, itemId, targetIndex);
        if (added) {
          announce('Added item to Unscheduled Tray');
        }
      } else {
        const added = await timetable.addSlotItem(
          destination.weekRowId,
          destination.weekday,
          itemKind,
          itemId,
          targetIndex
        );
        if (added) {
          announce('Added item to Slot');
        }
      }
    },
    onMovePlaced: async (placementId, destination, targetIndex) => {
      popovers.close('picker');
      const moved = await timetable.movePlacement(placementId, destination, targetIndex);
      if (moved) {
        announce(
          destination.kind === 'unscheduled'
            ? 'Moved item to Unscheduled Tray'
            : 'Moved item in Timetable'
        );
      }
    },
  });

  const week = $derived(timetable.week);
  const themesById = $derived(new Map(vaultStore.themes.map((t) => [t.id, t])));

  const visibleRows = $derived((week?.rows ?? []).filter((row) => !row.isHidden));
  const hiddenRows = $derived((week?.rows ?? []).filter((row) => row.isHidden));
  const availableSlots = $derived.by((): TimetableSlotOption[] => {
    if (!week) {
      return [];
    }
    const list: TimetableSlotOption[] = [];
    for (const day of week.days) {
      if (day.isDayOff) {
        continue;
      }
      const meta = getWeekdayMeta(day.weekday);
      for (const row of visibleRows) {
        const slot = row.slots.find((s) => s.weekday === day.weekday) ?? null;
        list.push({
          weekRowId: row.id,
          weekday: day.weekday,
          dayLabel: meta.shortLabel,
          dayLongLabel: meta.longLabel,
          timeLabel: formatTimeRange(row.startTime, row.endTime),
          slotLabel: slot?.effectiveLabel ?? row.defaultLabel ?? 'Open Slot',
        });
      }
    }
    return list;
  });
  const showFirstRunSetup = $derived(
    week !== null && !timetable.hasTemplateRows && visibleRows.length === 0 && hiddenRows.length === 0
  );
  const scheduledDaysByItemKey = $derived.by((): Map<string, string[]> => {
    const map = new Map<string, string[]>();
    if (!week) {
      return map;
    }
    const addLabel = (key: string, label: string) => {
      let list = map.get(key);
      if (!list) {
        list = [];
        map.set(key, list);
      }
      if (!list.includes(label)) {
        list.push(label);
      }
    };

    for (const day of week.days) {
      const shortLabel = getWeekdayMeta(day.weekday).shortLabel;
      for (const row of visibleRows) {
        const slot = row.slots.find((s) => s.weekday === day.weekday);
        if (!slot) {
          continue;
        }
        for (const placed of slot.items) {
          addLabel(`${placed.target.itemKind}:${getTargetId(placed.target)}`, shortLabel);
        }
      }
    }

    for (const placed of week.unscheduledItems) {
      addLabel(`${placed.target.itemKind}:${getTargetId(placed.target)}`, 'Tray');
    }

    return map;
  });

  $effect(() => {
    if (showFirstRunSetup && timetable.libraryDrawerOpen) {
      timetable.closeLibraryDrawer();
    }
    if (showFirstRunSetup && timetable.prepDrawerOpen) {
      closePrepDrawerWithFocus({ restoreFocus: false });
    }
  });

  $effect(() => {
    const weekStart = week?.weekStartDate ?? null;
    if (weekStart !== lastSyncedWeekStart) {
      lastSyncedWeekStart = weekStart;
      popovers.close();
      clearUndoToast();
    }
  });

  $effect(() => {
    const dayContext = `${timetable.viewMode}:${timetable.selectedDate}`;
    if (dayContext !== lastSyncedDayContext) {
      lastSyncedDayContext = dayContext;
      popovers.close();
    }
  });

  // Show a brief non-blocking status toast when an external MCP write updates this week
  $effect(() => {
    const counter = timetable.externalSyncCounter;
    if (counter > lastSeenExternalSync) {
      lastSeenExternalSync = counter;
      externalSyncToastVisible = true;
      if (externalSyncTimer) {
        clearTimeout(externalSyncTimer);
      }
      externalSyncTimer = setTimeout(() => {
        externalSyncToastVisible = false;
        externalSyncTimer = null;
      }, 4000);
    }
  });

  function handleInspectItem(target: TimetableItemTarget) {
    popovers.close();
    switch (target.itemKind) {
      case 'lesson':
        void lessonEditor.open(target.lesson.id);
        break;
      case 'asset':
        void inspector.open(target.asset);
        break;
      case 'assetGroup':
        void inspector.openGroup(target.group);
        break;
    }
  }

  function handleInspectPrepAsset(assetId: string) {
    popovers.close();
    void inspector.openById(assetId, { scrollTo: 'prep' });
  }

  function setPropsOpen(open: boolean) {
    if (open) popovers.active = { kind: 'props' };
    else popovers.close('props');
  }

  function isEditableKeyboardTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) {
      return false;
    }
    if (target.isContentEditable) {
      return true;
    }
    const tag = target.tagName;
    if (tag === 'TEXTAREA' || tag === 'SELECT') {
      return true;
    }
    if (tag === 'INPUT') {
      const inputType = (target as HTMLInputElement).type;
      return !['button', 'submit', 'reset', 'checkbox', 'radio'].includes(inputType);
    }
    return false;
  }

  function hasOpenDialogPopover(): boolean {
    return (
      popovers.active !== null ||
      (typeof document !== 'undefined' &&
        document.querySelector('[role="dialog"], [role="menu"]') !== null)
    );
  }

  function handleWorkspaceKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) {
      return;
    }
    if (timetable.scheduleModalOpen) {
      return;
    }
    if (hasOpenDialogPopover()) {
      return;
    }
    if (
      isEditableKeyboardTarget(event.target) ||
      isEditableKeyboardTarget(typeof document !== 'undefined' ? document.activeElement : null)
    ) {
      return;
    }

    if (
      event.key === 'Escape' &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.altKey &&
      !event.shiftKey
    ) {
      if (timetable.prepDrawerOpen) {
        event.preventDefault();
        if (prepDrawerRef?.dismissActiveSubmode()) {
          return;
        }
        closePrepDrawerWithFocus({ restoreFocus: true });
      }
      return;
    }

    const keyLower = event.key.toLowerCase();

    if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey) {
      if (keyLower === 'l') {
        if (week && !showFirstRunSetup) {
          event.preventDefault();
          timetable.toggleLibraryDrawer();
        }
        return;
      }
      if (keyLower === 'e') {
        if (timetable.hasExportableItems && !timetable.isExporting) {
          event.preventDefault();
          void timetable.exportWeekBundle();
        }
        return;
      }
    }

    if (event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        if (timetable.viewMode === 'day') {
          void timetable.goToPreviousDay();
        } else {
          void timetable.goToPreviousWeek();
        }
        return;
      }
      if (event.key === 'ArrowRight') {
        event.preventDefault();
        if (timetable.viewMode === 'day') {
          void timetable.goToNextDay();
        } else {
          void timetable.goToNextWeek();
        }
        return;
      }
    }

    if (event.metaKey || event.ctrlKey || event.altKey) {
      return;
    }

    if ((event.key === '[' || event.key === 'h') && !event.shiftKey) {
      event.preventDefault();
      if (timetable.viewMode === 'day') {
        void timetable.goToPreviousDay();
      } else {
        void timetable.goToPreviousWeek();
      }
    } else if ((event.key === ']' || event.key === 'l') && !event.shiftKey) {
      event.preventDefault();
      if (timetable.viewMode === 'day') {
        void timetable.goToNextDay();
      } else {
        void timetable.goToNextWeek();
      }
    } else if (event.key === 't' || event.key === 'T') {
      event.preventDefault();
      void timetable.goToToday();
    } else if (event.key === 'd' || event.key === 'D') {
      event.preventDefault();
      popovers.close();
      timetable.setViewMode('day');
    } else if (event.key === 'w' || event.key === 'W') {
      event.preventDefault();
      popovers.close();
      timetable.setViewMode('week');
    } else if (event.key === 'p' || event.key === 'P') {
      if (week && !showFirstRunSetup) {
        event.preventDefault();
        togglePrepDrawerWithFocus();
      }
    }
  }

  async function handleAddSlotItem(
    rowId: string,
    weekday: number,
    itemKind: TimetableItemKind,
    itemId: string
  ): Promise<boolean> {
    const added = await timetable.addSlotItem(rowId, weekday, itemKind, itemId);
    if (added) {
      const meta = getWeekdayMeta(weekday);
      announce(`Added item to ${meta.longLabel} Slot`);
    }
    return added;
  }

  async function handleAddUnscheduledItem(
    itemKind: TimetableItemKind,
    itemId: string
  ): Promise<boolean> {
    const added = await timetable.addUnscheduledItem(itemKind, itemId);
    if (added) {
      announce('Added item to Unscheduled Tray');
    }
    return added;
  }

  async function handleSaveSchedule(input: SaveScheduleTemplateInput): Promise<boolean> {
    const saved = await timetable.saveScheduleTemplate(input);
    if (saved) {
      timetable.closeScheduleModal();
    }
    return saved;
  }
</script>

<svelte:window onkeydown={handleWorkspaceKeydown} />

<div
  data-testid="timetable-workspace"
  data-snapshot-revision={timetable.snapshotRevision}
  class="@container/timetable flex min-h-0 min-w-0 flex-1 flex-col bg-[#f5f6f8]"
>
  <div
    class="sr-only"
    role="status"
    aria-live="polite"
    aria-atomic="true"
    data-testid="timetable-live-announcer"
  >
    {liveAnnouncement}
  </div>
  <TimetableWeekHeader
    {popovers}
    {announce}
    {showFirstRunSetup}
    {togglePrepDrawerWithFocus}
  />
  <TimetableTemplateBanner {popovers} />

  {#if timetable.error && !timetable.scheduleModalOpen && !timetable.prepDrawerOpen}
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

  {#if timetable.isLoadingWeek}
    <div
      data-testid="timetable-week-loading"
      role="progressbar"
      aria-label="Loading week"
      class="h-0.5 w-full shrink-0 overflow-hidden bg-emerald-100"
    >
      <div
        class="h-full w-1/3 bg-emerald-500"
      ></div>
    </div>
  {/if}

  <!-- Workspace body + collapsible Vault drawer -->
  <div class="relative flex min-h-0 flex-1 overflow-hidden">
    {#if week && !showFirstRunSetup && timetable.viewMode === 'day'}
      <div class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        <TimetableDayView
          {week}
          {visibleRows}
          {popovers}
          {themesById}
          {dnd}
          {availableSlots}
          {prep}
          {announce}
          {showUndoToast}
          {openPrepDrawerWithFocus}
          {handleInspectItem}
          {handleAddSlotItem}
        />
      </div>
    {:else}
      <div class="min-h-0 min-w-0 flex-1 overflow-auto p-4 lg:p-6">
        {#if !week}
          <div
            role="status"
            aria-label="Loading Timetable"
            data-testid="timetable-skeleton"
            class="min-w-[680px] rounded-2xl border border-slate-200 bg-white shadow-2xs"
          >
            <div
              class="grid rounded-t-2xl border-b border-slate-200 bg-slate-50/90"
              style:grid-template-columns="116px repeat(5, minmax(130px, 1fr))"
            >
              <div class="border-r border-slate-200 px-3.5 py-3">
                <div class="h-3 w-10 rounded bg-slate-200/80"></div>
              </div>
              {#each [0, 1, 2, 3, 4] as col (col)}
                <div class="space-y-1.5 border-r border-slate-200 px-3 py-2.5 last:border-r-0">
                  <div class="h-3.5 w-16 rounded bg-slate-200/80"></div>
                  <div class="h-2.5 w-12 rounded bg-slate-200/60"></div>
                </div>
              {/each}
            </div>
            <div class="divide-y divide-slate-200">
              {#each [0, 1, 2, 3] as rowIdx (rowIdx)}
                <div
                  class="grid"
                  style:grid-template-columns="116px repeat(5, minmax(130px, 1fr))"
                >
                  <div class="space-y-1.5 border-r border-slate-200 bg-slate-50/40 px-3 py-3">
                    <div class="h-3 w-16 rounded bg-slate-200/80"></div>
                    <div class="h-2.5 w-12 rounded bg-slate-200/60"></div>
                  </div>
                  {#each [0, 1, 2, 3, 4] as col (col)}
                    <div class="min-h-[92px] space-y-2 border-r border-slate-200 px-2.5 py-2.5 last:border-r-0">
                      <div class="h-3 w-20 rounded bg-slate-200/70"></div>
                      <div class="h-7 w-full rounded-lg bg-slate-100"></div>
                    </div>
                  {/each}
                </div>
              {/each}
            </div>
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

            <p
              data-testid="starter-schedule-preview"
              class="mt-3 rounded-lg bg-slate-50 px-3.5 py-2 text-xs leading-relaxed text-slate-600"
            >
              Mon–Fri · 6 rows: Circle Time, Morning Lesson, IB / P.E. / Music / Art, Lunch, Nap, Story
              &amp; Play
            </p>

            <div class="mt-6 flex flex-wrap items-center justify-center gap-3">
              <button
                type="button"
                disabled={timetable.isSavingTemplate}
                onclick={() => void timetable.applyStarterSchedule()}
                class="lv-press inline-flex items-center gap-2 rounded-xl bg-slate-900 px-4 py-2.5 text-xs font-semibold text-white shadow-xs hover:bg-slate-800 disabled:opacity-60"
              >
                <Sparkles class="h-3.5 w-3.5 text-emerald-400" />
                <span>Use Kindergarten Starter Schedule</span>
              </button>

              <button
                type="button"
                onclick={() => timetable.openScheduleModal()}
                class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
              >
                <CalendarCog class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <span>Edit Schedule Template</span>
              </button>
            </div>
          </div>
        {:else}
          <TimetableGrid
            {week}
            {visibleRows}
            {hiddenRows}
            {popovers}
            {themesById}
            {dnd}
            {availableSlots}
            {announce}
            {showUndoToast}
            {openPrepDrawerWithFocus}
            {handleInspectItem}
            {handleAddSlotItem}
            {handleAddUnscheduledItem}
          />
        {/if}
      </div>
    {/if}

    {#if timetable.prepDrawerOpen && week && timetable.prepChecklist && !showFirstRunSetup}
      <div
        data-testid="prep-drawer-backdrop"
        role="presentation"
        onclick={() => closePrepDrawerWithFocus({ restoreFocus: true })}
        class="lv-backdrop-enter absolute inset-0 z-20 bg-slate-950/15 @[1140px]/timetable:hidden"
      ></div>
      <TimetablePrepDrawer
        bind:this={prepDrawerRef}
        checklist={timetable.prepChecklist}
        weekDateRangeLabel={timetable.weekDateRangeLabel}
        scope={timetable.prepDrawerScope}
        statusFilter={timetable.prepDrawerStatusFilter}
        focusedAssetId={timetable.prepDrawerFocusedAssetId}
        errorMessage={timetable.error}
        onDismissError={() => timetable.clearError()}
        onChangeScope={(scope) => timetable.setPrepDrawerScope(scope)}
        onChangeStatusFilter={(filter) => timetable.setPrepDrawerStatusFilter(filter)}
        {prep}
        onInspectAsset={handleInspectPrepAsset}
        onPrintDay={(weekday) =>
          shellModals?.openPrintBatch({
            kind: 'timetableDay',
            weekStartDate: week.weekStartDate,
            weekday,
          })}
        onPrintUnscheduled={() =>
          shellModals?.openPrintBatch({
            kind: 'timetableUnscheduled',
            weekStartDate: week.weekStartDate,
          })}
        onPrintWeek={() =>
          shellModals?.openPrintBatch({
            kind: 'timetableWeek',
            weekStartDate: week.weekStartDate,
            includeUnscheduled: true,
          })}
        weeklyPropsCount={timetable.weeklyPropsSummary.totalPropCount}
        onOpenWeeklyProps={() => {
          setPropsOpen(true);
        }}
        onClose={() => closePrepDrawerWithFocus({ restoreFocus: true })}
      />
    {/if}

    {#if timetable.libraryDrawerOpen && week && !showFirstRunSetup}
      <TimetableLibraryDrawer
        themes={vaultStore.themes}
        tags={vaultStore.tags}
        {themesById}
        {dnd}
        {availableSlots}
        {scheduledDaysByItemKey}
        refreshKey={timetable.snapshotRevision}
        queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
        onInspectItem={handleInspectItem}
        onAddToUnscheduledTray={async (itemKind, itemId) => {
          await handleAddUnscheduledItem(itemKind, itemId);
        }}
        onAddToSlot={async (weekRowId, weekday, itemKind, itemId) => {
          await handleAddSlotItem(weekRowId, weekday, itemKind, itemId);
        }}
        onClose={() => timetable.closeLibraryDrawer()}
      />
    {/if}
    {#if undoToast || externalSyncToastVisible}
      <div
        class="pointer-events-none absolute bottom-4 left-1/2 z-40 flex -translate-x-1/2 flex-col items-center gap-2"
      >
        {#if externalSyncToastVisible}
          <div
            role="status"
            aria-live="polite"
            data-testid="timetable-external-sync-toast"
            class="lv-toast-enter pointer-events-auto flex items-center gap-2 rounded-xl border border-emerald-200 bg-emerald-950/95 px-3.5 py-2 text-xs font-medium text-emerald-50 shadow-lg"
          >
            <RefreshCw class="h-3.5 w-3.5 shrink-0 text-emerald-400" aria-hidden="true" />
            <span>Timetable updated externally</span>
            <button
              type="button"
              aria-label="Dismiss external update notice"
              onclick={clearExternalSyncToast}
              class="rounded-md p-0.5 text-emerald-300 transition hover:bg-white/10 hover:text-white"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
        {/if}

        {#if undoToast}
          <div
            role="status"
            aria-live="polite"
            data-testid="timetable-undo-toast"
            class="lv-toast-enter pointer-events-auto flex max-w-md items-center gap-3 rounded-xl border border-slate-700 bg-slate-900 px-3.5 py-2 text-xs font-medium text-white shadow-lg"
          >
            <span class="truncate">{undoToast.message}</span>
            <button
              type="button"
              disabled={undoInProgress}
              onclick={() => void handleUndoClick()}
              class="inline-flex shrink-0 items-center gap-1 rounded-md bg-white/15 px-2.5 py-1 text-xs font-semibold text-white transition hover:bg-white/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400 disabled:opacity-50"
            >
              <RotateCcw class="h-3 w-3" aria-hidden="true" />
              <span>Undo</span>
            </button>
            <button
              type="button"
              aria-label="Dismiss undo notice"
              onclick={clearUndoToast}
              class="shrink-0 rounded-md p-0.5 text-slate-300 transition hover:bg-white/10 hover:text-white"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </div>
        {/if}
      </div>
    {/if}
  </div>

  {#if week && !showFirstRunSetup}
    <TimetableExportBar section="banners" />
    <footer
      data-testid="timetable-prep-export-bar"
      aria-label="Weekly prep and Bundle export"
      class="flex shrink-0 items-center border-t border-slate-200 bg-white px-4 py-2.5 lg:px-6"
    >
      <TimetableExportBar section="controls" bind:propsPopoverOpen={() => popovers.active?.kind === 'props', setPropsOpen} />
    </footer>
  {/if}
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
