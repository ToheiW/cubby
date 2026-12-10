<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import {
    ArrowDown,
    ArrowUp,
    Calendar,
    CalendarCog,
    CalendarDays,
    CalendarOff,
    CalendarPlus,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ClipboardCheck,
    Copy,
    Eye,
    EyeOff,
    Library,
    MoreHorizontal,
    Pencil,
    Plus,
    Printer,
    RefreshCw,
    RotateCcw,
    Sparkles,
    StickyNote,
    X,
  } from 'lucide-svelte';
  import {
    useAssetInspector,
    useCalendarStore,
    useTimetableStore,
    useVaultStore,
  } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import type {
    CalendarEvent,
    PrepChecklistPlacedItemSummary,
    SaveScheduleTemplateInput,
    TimetableItemKind,
    TimetableItemTarget,
    TimetablePlacementDestination,
    TimetableSlot,
    TimetableWeekRow,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatEventDateSpan } from '$lib/utils/calendarDate';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import { formatDayPrepPill } from '$lib/utils/prepDisplay';
  import { createTimetableDnd } from '$lib/utils/timetableDnd.svelte';
  import {
    formatDayHeaderDate,
    formatTimeRange,
    getCurrentWeekStartDate,
    getTodayIsoDate,
    getWeekdayMeta,
    isoDateForWeekday,
    isWeekendIsoDate,
    shiftWeekStartDate,
  } from '$lib/utils/timetableDate';
  import ScheduleTemplateModal from './ScheduleTemplateModal.svelte';
  import TimetableDayOffPopover from './TimetableDayOffPopover.svelte';
  import TimetableExportBar from './TimetableExportBar.svelte';
  import TimetableExtraDayPopover from './TimetableExtraDayPopover.svelte';
  import type { TimetableSlotOption } from './TimetableItemChip.svelte';
  import TimetableLibraryDrawer from './TimetableLibraryDrawer.svelte';
  import TimetablePrepDrawer from './TimetablePrepDrawer.svelte';
  import TimetableSlotCard from './TimetableSlotCard.svelte';
  import TimetableUnscheduledTray from './TimetableUnscheduledTray.svelte';
  import TimetableWeekRowPopover from './TimetableWeekRowPopover.svelte';

  const vaultStore = useVaultStore();
  const inspector = useAssetInspector();
  const timetable = useTimetableStore();
  const calendar = useCalendarStore();
  const shellModals = tryUseShellModals();

  interface UndoToastState {
    id: number;
    message: string;
    undo: () => Promise<void>;
  }

  let noteDraft = $state('');
  let lastSyncedWeekStart = $state<string | null>(null);
  let isWeekNoteFocused = $state(false);
  let weekNoteDirty = $state(false);
  let openPickerKey = $state<string | null>(null);
  let openSlotOverrideKey = $state<string | null>(null);
  let openDayOffWeekday = $state<number | null>(null);
  let extraDayMenuOpen = $state(false);
  let openRowMenuId = $state<string | null>(null);
  let editingRowId = $state<string | null>(null);
  let addRowPopoverOpen = $state(false);
  let copyConfirmOpen = $state(false);
  let weekJumpOpen = $state(false);
  let propsPopoverOpen = $state(false);
  let liveAnnouncement = $state('');
  let announceSeq = 0;
  let dismissedTemplateBannerKeys = $state<Record<string, true>>({});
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

  const isEditingWeekNote = $derived(isWeekNoteFocused || weekNoteDirty);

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

  const dnd = createTimetableDnd({
    onDropLibrary: async (itemKind, itemId, destination, targetIndex) => {
      openPickerKey = null;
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
      openPickerKey = null;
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

  interface InactiveWeekendCalendarEvent {
    event: CalendarEvent;
    dayLabel: string;
  }

  function formatCalendarEventTooltip(event: CalendarEvent): string {
    const parts: string[] = [event.title, formatEventDateSpan(event.startDate, event.endDate)];
    if (event.startTime) {
      parts.push(formatTimeRange(event.startTime, event.endTime));
    }
    if (event.notes) {
      parts.push(event.notes);
    }
    return parts.join(' · ');
  }

  function formatCalendarEventAriaLabel(event: CalendarEvent, prefix?: string): string {
    const parts: string[] = [];
    if (prefix) {
      parts.push(prefix);
    }
    if (event.startTime) {
      parts.push(event.startTime);
    }
    parts.push(event.title);
    return `${parts.join(' ')} — Open in Calendar`;
  }

  function handleOpenCalendarEvent(eventId: string) {
    closeAllPopovers();
    calendar.setViewMode('month');
    void calendar.openEvent(eventId);
  }

  const calendarEventsByDayDate = $derived.by((): Map<string, CalendarEvent[]> => {
    const map = new Map<string, CalendarEvent[]>();
    if (!week || calendar.events.length === 0) {
      return map;
    }
    for (const day of week.days) {
      const overlapping = calendar.events.filter(
        (event) => event.startDate <= day.date && event.endDate >= day.date
      );
      if (overlapping.length > 0) {
        map.set(day.date, overlapping);
      }
    }
    return map;
  });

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
  const canManageExtraDays = $derived(
    week !== null &&
      !showFirstRunSetup &&
      (week.days.length < 7 || week.days.some((day) => day.isExtraDay))
  );
  const todayIso = $derived(getTodayIsoDate());
  const currentWeekStartIso = $derived(getCurrentWeekStartDate());
  const showWeekendNextWeekCue = $derived(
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

  const templateDiffSummary = $derived.by(() => {
    const template = timetable.template;
    if (!week || !template || !timetable.templateDiffers) {
      return null;
    }
    const templateRowsById = new Map(template.rows.map((r) => [r.id, r]));
    const weekTemplateRowIds = new Set(
      week.rows
        .map((r) => r.sourceTemplateRowId)
        .filter((id): id is string => id !== null)
    );
    const addedRows = template.rows.filter((r) => !weekTemplateRowIds.has(r.id)).length;
    const removedRowIds = new Set<string>();
    let updatedRows = 0;

    for (const row of week.rows) {
      if (row.sourceTemplateRowId === null) {
        continue;
      }
      const tplRow = templateRowsById.get(row.sourceTemplateRowId);
      if (!tplRow) {
        removedRowIds.add(row.id);
      } else {
        const rowMetaChanged =
          row.startTime !== tplRow.startTime ||
          (row.endTime ?? null) !== (tplRow.endTime ?? null) ||
          (row.defaultLabel ?? null) !== (tplRow.defaultLabel ?? null);
        if (rowMetaChanged) {
          updatedRows += 1;
        }
      }
    }

    const templateWeekdaySet = new Set(template.activeWeekdays);
    const weekWeekdaySet = new Set(week.days.map((d) => d.weekday));
    const removedWeekdays = new Set(
      week.days
        .filter((d) => !d.isExtraDay && !templateWeekdaySet.has(d.weekday))
        .map((d) => d.weekday)
    );
    const addedWeekdays = template.activeWeekdays.filter((wd) => !weekWeekdaySet.has(wd)).length;

    let movedItemsCount = 0;
    for (const row of week.rows) {
      const rowRemoved = removedRowIds.has(row.id);
      for (const slot of row.slots) {
        if (rowRemoved || removedWeekdays.has(slot.weekday)) {
          movedItemsCount += slot.items.length;
        }
      }
    }

    const parts: string[] = [];
    if (addedRows > 0) {
      parts.push(`${addedRows} ${addedRows === 1 ? 'row' : 'rows'} added`);
    }
    if (removedRowIds.size > 0) {
      parts.push(`${removedRowIds.size} ${removedRowIds.size === 1 ? 'row' : 'rows'} removed`);
    }
    if (updatedRows > 0) {
      parts.push(`${updatedRows} ${updatedRows === 1 ? 'row' : 'rows'} updated`);
    }
    if (addedWeekdays > 0) {
      parts.push(`${addedWeekdays} ${addedWeekdays === 1 ? 'day' : 'days'} added`);
    }
    if (removedWeekdays.size > 0) {
      parts.push(`${removedWeekdays.size} ${removedWeekdays.size === 1 ? 'day' : 'days'} removed`);
    }
    if (parts.length === 0) {
      parts.push('Slot defaults or row order updated');
    }
    if (movedItemsCount > 0) {
      parts.push(
        `${movedItemsCount} placed ${movedItemsCount === 1 ? 'item' : 'items'} will move safely to the Unscheduled Tray`
      );
    } else {
      parts.push('no placed items displaced');
    }

    return parts.join(' · ');
  });

  const templateBannerKey = $derived(
    week && timetable.templateDiffers
      ? `${week.weekStartDate}:${timetable.template?.updatedAt ?? ''}:${templateDiffSummary ?? ''}`
      : null
  );

  const showTemplateDiffersBanner = $derived(
    week !== null &&
      timetable.templateDiffers &&
      templateBannerKey !== null &&
      !dismissedTemplateBannerKeys[templateBannerKey]
  );

  $effect(() => {
    if (showFirstRunSetup && timetable.libraryDrawerOpen) {
      timetable.closeLibraryDrawer();
    }
    if (showFirstRunSetup && timetable.prepDrawerOpen) {
      closePrepDrawerWithFocus({ restoreFocus: false });
    }
  });

  // Reset popovers, undo toast, and week note draft only when switching to a different week
  $effect(() => {
    const weekStart = week?.weekStartDate ?? null;
    if (weekStart !== lastSyncedWeekStart) {
      lastSyncedWeekStart = weekStart;
      noteDraft = untrack(() => week?.note ?? '');
      weekNoteDirty = false;
      closeAllPopovers();
      clearUndoToast();
    }
  });

  // Sync week note from server updates only when the user is not actively editing it
  $effect(() => {
    const serverNote = week?.note ?? '';
    if (!isEditingWeekNote) {
      noteDraft = serverNote;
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

  async function commitWeekNote() {
    const currentWeek = timetable.week;
    if (!currentWeek) {
      return;
    }
    const nextTrimmed = noteDraft.trim();
    const currentTrimmed = (currentWeek.note ?? '').trim();
    if (nextTrimmed === currentTrimmed) {
      weekNoteDirty = false;
      return;
    }
    const saved = await timetable.setWeekNote(nextTrimmed.length > 0 ? nextTrimmed : null);
    if (saved) {
      weekNoteDirty = false;
    }
  }

  function handleNoteKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      (event.currentTarget as HTMLInputElement).blur();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      noteDraft = timetable.week?.note ?? '';
      weekNoteDirty = false;
      (event.currentTarget as HTMLInputElement).blur();
    }
  }

  function findSlotForDay(slots: TimetableSlot[], weekday: number): TimetableSlot | null {
    return slots.find((slot) => slot.weekday === weekday) ?? null;
  }

  function isCompactQuietRow(row: TimetableWeekRow): boolean {
    if (!week || week.days.length === 0) {
      return false;
    }
    const rowPrefix = `slot:${row.sourceTemplateRowId ?? row.id}:`;
    if (openPickerKey?.startsWith(rowPrefix) || openSlotOverrideKey?.startsWith(rowPrefix)) {
      return false;
    }
    return week.days.every((day) => {
      const slot = findSlotForDay(row.slots, day.weekday);
      if (!slot) {
        return false;
      }
      return (
        slot.effectiveNoPlanNeeded &&
        slot.items.length === 0 &&
        (slot.freeformNote ?? '').trim().length === 0
      );
    });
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

  function handleOpenPrepItem(summary: PrepChecklistPlacedItemSummary) {
    closeAllPopovers();
    const focusAssetId = !summary.isReady
      ? (summary.assetIds.find((id) => !timetable.prepAssetById.get(id)?.isReady) ??
          summary.assetIds[0] ??
          null)
      : (summary.assetIds[0] ?? null);
    openPrepDrawerWithFocus({
      scope: summary.weekday ?? 'unscheduled',
      statusFilter: summary.isReady ? 'all' : 'remaining',
      focusAssetId,
    });
  }

  function handleInspectPrepAsset(assetId: string) {
    closeAllPopovers();
    void inspector.openById(assetId, { scrollTo: 'prep' });
  }

  const PREP_BUILTIN_LABELS: Record<string, string> = {
    print: 'Print',
    laminate: 'Laminate',
    cut: 'Cut',
  };

  function formatPrepStepLabel(step: string): string {
    return PREP_BUILTIN_LABELS[step.toLocaleLowerCase()] ?? step;
  }

  async function handleTogglePrepStep(assetId: string, step: string): Promise<void> {
    const originWeekStart = week?.weekStartDate ?? null;
    if (!originWeekStart) {
      return;
    }
    const prevItem = timetable.prepAssetById.get(assetId);
    const prevReady = prevItem?.isReady ?? false;
    const title = prevItem?.title ?? 'Asset';
    const prevStep = prevItem?.steps.find(
      (s) => s.step.toLocaleLowerCase() === step.toLocaleLowerCase()
    );
    const stepLabel = prevStep?.label ?? formatPrepStepLabel(step);
    const wasCompleted = prevStep?.isCompleted ?? false;
    const wasRemainingFilter = timetable.prepDrawerStatusFilter === 'remaining';

    const updated = await timetable.toggleWeekAssetPrepStep(assetId, step, originWeekStart);
    if (!updated || timetable.week?.weekStartDate !== originWeekStart) {
      return;
    }

    const nextItem = updated.items.find((item) => item.assetId === assetId);
    const nextStep = nextItem?.steps.find(
      (s) => s.step.toLocaleLowerCase() === step.toLocaleLowerCase()
    );
    const isNowCompleted = nextStep ? nextStep.isCompleted : !wasCompleted;
    if (isNowCompleted) {
      const remainingCount = nextItem
        ? nextItem.steps.filter((s) => !s.isCompleted && !s.satisfiedByAlreadyMade).length
        : 0;
      if (nextItem?.isReady || remainingCount === 0) {
        announce(`Marked ${stepLabel} done for ${title} — Ready`);
      } else {
        const unit = remainingCount === 1 ? 'Prep Step' : 'Prep Steps';
        announce(`Marked ${stepLabel} done for ${title} — ${remainingCount} ${unit} remaining`);
      }
    } else {
      announce(`Unchecked ${stepLabel} for ${title}`);
    }

    if (!prevReady && nextItem?.isReady && wasRemainingFilter) {
      showUndoToast(`Prepped '${title}'`, async () => {
        if (timetable.week?.weekStartDate !== originWeekStart) return;
        const undone = await timetable.setWeekAssetPrepStep(assetId, step, false, originWeekStart);
        if (undone) {
          announce(`Undid marking ${stepLabel} done for ${title}`);
        }
      });
    }
  }

  async function handleMarkAllPrepStepsDone(assetId: string, steps: string[]): Promise<void> {
    const originWeekStart = week?.weekStartDate ?? null;
    if (!originWeekStart || steps.length === 0) {
      return;
    }
    const prevItem = timetable.prepAssetById.get(assetId);
    const title = prevItem?.title ?? 'Asset';
    const stepsToMark = Array.from(new Set(steps));

    const updated = await timetable.setWeekAssetPrepStepsBatch(
      stepsToMark.map((step) => ({ assetId, step, completed: true })),
      originWeekStart
    );
    if (!updated || timetable.week?.weekStartDate !== originWeekStart) {
      return;
    }

    announce(`Marked all Prep Steps done for ${title}`);

    showUndoToast(`Prepped '${title}'`, async () => {
      if (timetable.week?.weekStartDate !== originWeekStart) return;
      const undone = await timetable.setWeekAssetPrepStepsBatch(
        stepsToMark.map((step) => ({ assetId, step, completed: false })),
        originWeekStart
      );
      if (undone) {
        announce(`Undid marking all Prep Steps done for ${title}`);
      }
    });
  }

  async function handleUpdateWeekPrepSteps(
    assetId: string,
    options: { addSteps?: string[]; removeSteps?: string[] }
  ): Promise<{ ok: boolean; error?: string | null }> {
    const originWeekStart = week?.weekStartDate ?? null;
    if (!originWeekStart) {
      return { ok: false, error: 'No Timetable Week is loaded.' };
    }
    const prevItem = timetable.prepAssetById.get(assetId);
    const title = prevItem?.title ?? 'Asset';
    const addedStepKey =
      options.addSteps && options.addSteps.length === 1 ? options.addSteps[0] : null;
    const wasRemovedDefault =
      addedStepKey !== null &&
      (prevItem?.removedDefaultSteps ?? []).some(
        (s) => s.toLocaleLowerCase() === addedStepKey.toLocaleLowerCase()
      );
    const removedStepKey =
      options.removeSteps && options.removeSteps.length === 1 ? options.removeSteps[0] : null;
    const removedStepState = removedStepKey
      ? prevItem?.steps.find(
          (s) => s.step.toLocaleLowerCase() === removedStepKey.toLocaleLowerCase()
        )
      : undefined;

    const updated = await timetable.updateWeekAssetPrepSteps(
      assetId,
      options,
      originWeekStart
    );
    if (!updated) {
      return { ok: false, error: timetable.error };
    }

    if (timetable.week?.weekStartDate === originWeekStart) {
      if (addedStepKey) {
        const nextItem = updated.items.find((item) => item.assetId === assetId);
        const addedLabel =
          nextItem?.steps.find(
            (s) => s.step.toLocaleLowerCase() === addedStepKey.toLocaleLowerCase()
          )?.label ?? formatPrepStepLabel(addedStepKey);
        announce(
          wasRemovedDefault
            ? `Restored ${addedLabel} for ${title} this week`
            : `Added ${addedLabel} to ${title} for this week`
        );
      } else if (removedStepKey) {
        const stepLabel = removedStepState?.label ?? formatPrepStepLabel(removedStepKey);
        const wasCompleted = removedStepState?.isCompleted ?? false;
        const message = removedStepState?.isWeekOnly
          ? `Removed ${stepLabel} for ${title} this week`
          : `Skipped ${stepLabel} for ${title} this week`;
        announce(message);
        showUndoToast(message, async () => {
          if (timetable.week?.weekStartDate !== originWeekStart) return;
          const restored = await timetable.updateWeekAssetPrepSteps(
            assetId,
            { addSteps: [removedStepKey] },
            originWeekStart
          );
          if (restored) {
            if (wasCompleted) {
              await timetable.setWeekAssetPrepStep(assetId, removedStepKey, true, originWeekStart);
            }
            announce(
              removedStepState?.isWeekOnly
                ? `Undid removing ${stepLabel} for ${title} this week`
                : `Undid skipping ${stepLabel} for ${title} this week`
            );
          }
        });
      }
    }

    return { ok: true };
  }

  async function handleTogglePrepAlreadyMade(
    assetId: string,
    alreadyMade: boolean
  ): Promise<void> {
    const prevItem = timetable.prepAssetById.get(assetId);
    const title = prevItem?.title ?? 'Asset';
    const prevNoPrepNeeded = prevItem?.prepNoPrepNeeded ?? false;

    const updated = await timetable.setAssetAlreadyMade(assetId, alreadyMade);
    if (!updated) {
      return;
    }

    announce(
      alreadyMade
        ? `Marked ${title} as Already Made across all weeks`
        : `Cleared Already Made for ${title}`
    );

    const message = alreadyMade
      ? `Marked '${title}' as Already Made across all weeks`
      : `Cleared Already Made for '${title}'`;
    showUndoToast(message, async () => {
      const undone = await timetable.setAssetAlreadyMade(
        assetId,
        !alreadyMade,
        alreadyMade && prevNoPrepNeeded ? { prepNoPrepNeeded: true } : undefined
      );
      if (undone) {
        announce(
          alreadyMade
            ? `Undid marking ${title} as Already Made`
            : `Undid clearing Already Made for ${title}`
        );
      }
    });
  }

  function closeAllPopovers() {
    openPickerKey = null;
    openSlotOverrideKey = null;
    openDayOffWeekday = null;
    extraDayMenuOpen = false;
    openRowMenuId = null;
    editingRowId = null;
    addRowPopoverOpen = false;
    copyConfirmOpen = false;
    weekJumpOpen = false;
    propsPopoverOpen = false;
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
      weekJumpOpen ||
      openPickerKey !== null ||
      openSlotOverrideKey !== null ||
      openDayOffWeekday !== null ||
      extraDayMenuOpen ||
      openRowMenuId !== null ||
      editingRowId !== null ||
      addRowPopoverOpen ||
      copyConfirmOpen ||
      propsPopoverOpen ||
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
        void timetable.goToPreviousWeek();
        return;
      }
      if (event.key === 'ArrowRight') {
        event.preventDefault();
        void timetable.goToNextWeek();
        return;
      }
    }

    if (event.metaKey || event.ctrlKey || event.altKey) {
      return;
    }

    if (event.key === '[' && !event.shiftKey) {
      event.preventDefault();
      void timetable.goToPreviousWeek();
    } else if (event.key === ']' && !event.shiftKey) {
      event.preventDefault();
      void timetable.goToNextWeek();
    } else if (event.key === 't' || event.key === 'T') {
      event.preventDefault();
      void timetable.goToToday();
    } else if (event.key === 'p' || event.key === 'P') {
      if (week && !showFirstRunSetup) {
        event.preventDefault();
        togglePrepDrawerWithFocus();
      }
    }
  }

  function getTargetTitle(target: TimetableItemTarget): string {
    switch (target.itemKind) {
      case 'lesson':
        return target.lesson.title;
      case 'asset':
        return target.asset.title || target.asset.filename || 'Asset';
      case 'assetGroup':
        return target.group.title;
    }
  }

  function getTargetId(target: TimetableItemTarget): string {
    switch (target.itemKind) {
      case 'lesson':
        return target.lesson.id;
      case 'asset':
        return target.asset.id;
      case 'assetGroup':
        return target.group.id;
    }
  }

  async function handleRemoveSlotItem(
    rowId: string,
    weekday: number,
    slot: TimetableSlot | null,
    placementId: string
  ): Promise<void> {
    const originWeekStart = week?.weekStartDate ?? null;
    const items = slot?.items ?? [];
    const idx = items.findIndex((item) => item.id === placementId);
    const placement = idx >= 0 ? items[idx] : null;
    const removed = await timetable.removePlacement(placementId);
    if (
      removed &&
      placement &&
      originWeekStart !== null &&
      timetable.week?.weekStartDate === originWeekStart
    ) {
      const title = getTargetTitle(placement.target);
      const itemKind = placement.target.itemKind;
      const itemId = getTargetId(placement.target);
      announce(`Removed '${title}'`);
      showUndoToast(`Removed '${title}'`, async () => {
        if (timetable.week?.weekStartDate !== originWeekStart) return;
        await timetable.addSlotItem(rowId, weekday, itemKind, itemId, idx);
      });
    }
  }

  async function handleRemoveUnscheduledItem(placementId: string): Promise<void> {
    const originWeekStart = week?.weekStartDate ?? null;
    const items = week?.unscheduledItems ?? [];
    const idx = items.findIndex((item) => item.id === placementId);
    const placement = idx >= 0 ? items[idx] : null;
    const removed = await timetable.removePlacement(placementId);
    if (
      removed &&
      placement &&
      originWeekStart !== null &&
      timetable.week?.weekStartDate === originWeekStart
    ) {
      const title = getTargetTitle(placement.target);
      const itemKind = placement.target.itemKind;
      const itemId = getTargetId(placement.target);
      announce(`Removed '${title}'`);
      showUndoToast(`Removed '${title}'`, async () => {
        if (timetable.week?.weekStartDate !== originWeekStart) return;
        await timetable.addUnscheduledItem(itemKind, itemId, idx);
      });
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

  async function handleCopyFromPreviousWeek(): Promise<void> {
    const copied = await timetable.copyFromPreviousWeek();
    if (copied) {
      announce('Copied items from previous week');
    }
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

  async function handleRestoreRow(rowId: string, rowLabel: string): Promise<void> {
    const restored = await timetable.restoreWeekRow(rowId);
    if (restored) {
      announce(`Restored row ${rowLabel}`);
    }
  }

  async function handleHideRow(row: TimetableWeekRow, rowDisplayName: string): Promise<void> {
    const originWeekStart = week?.weekStartDate ?? null;
    const preservedCount = row.slots.reduce((sum, s) => sum + s.items.length, 0);
    const hidden = await timetable.hideWeekRow(row.id);
    if (
      hidden &&
      originWeekStart !== null &&
      timetable.week?.weekStartDate === originWeekStart
    ) {
      const suffix =
        preservedCount > 0
          ? ` (${preservedCount} ${preservedCount === 1 ? 'item' : 'items'} preserved)`
          : '';
      announce(`Hid ${rowDisplayName}`);
      showUndoToast(`Hid ${rowDisplayName}${suffix}`, async () => {
        if (timetable.week?.weekStartDate !== originWeekStart) return;
        await timetable.restoreWeekRow(row.id);
      });
    }
  }

  async function moveVisibleRow(rowIdx: number, delta: -1 | 1) {
    const targetIdx = rowIdx + delta;
    if (targetIdx < 0 || targetIdx >= visibleRows.length) {
      return;
    }
    const movedRow = visibleRows[rowIdx];
    const reordered = visibleRows.map((row) => row.id);
    const [moved] = reordered.splice(rowIdx, 1);
    reordered.splice(targetIdx, 0, moved);
    const saved = await timetable.reorderWeekRows(reordered);
    if (saved && movedRow) {
      const label = movedRow.defaultLabel || formatTimeRange(movedRow.startTime, movedRow.endTime);
      announce(`Moved row ${label} ${delta < 0 ? 'up' : 'down'}`);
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

<svelte:window onkeydown={handleWorkspaceKeydown} />

<div
  data-testid="timetable-workspace"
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
  <!-- Timetable header -->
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
        role="group"
        aria-label="Week navigation"
        class="inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-slate-50 p-0.5"
      >
        <button
          type="button"
          aria-label="Previous Week"
          title="Previous Week ([)"
          onclick={() => void timetable.goToPreviousWeek()}
          class="rounded-md p-1.5 text-slate-600 transition-colors hover:bg-white hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <ChevronLeft class="h-4 w-4" />
        </button>
        <button
          type="button"
          title="Today (T)"
          onclick={() => void timetable.goToToday()}
          class="rounded-md px-2 py-1 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 @[1080px]/timetable:px-2.5 {timetable.isCurrentWeek
            ? 'bg-white text-emerald-700 shadow-2xs'
            : 'text-slate-700 hover:bg-white hover:text-slate-900'}"
        >
          Today
        </button>
        <button
          type="button"
          aria-label="Next Week"
          title="Next Week (])"
          onclick={() => void timetable.goToNextWeek()}
          class="rounded-md p-1.5 text-slate-600 transition-colors hover:bg-white hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <ChevronRight class="h-4 w-4" />
        </button>
      </div>

      <div class="relative min-w-0">
        <button
          type="button"
          data-testid="timetable-week-range"
          aria-haspopup="dialog"
          aria-expanded={weekJumpOpen}
          data-popover-trigger="week-jump"
          title="Jump to any week"
          onclick={() => {
            const wasOpen = weekJumpOpen;
            closeAllPopovers();
            weekJumpOpen = !wasOpen;
          }}
          class="inline-flex max-w-full items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 @[1080px]/timetable:text-sm {weekJumpOpen
            ? 'bg-slate-100 text-slate-900'
            : ''}"
        >
          <span class="truncate">{timetable.weekDateRangeLabel}</span>
          <ChevronDown
            class="h-3.5 w-3.5 shrink-0 text-slate-500 transition-transform duration-150 ease-[var(--ease-out)] motion-reduce:transition-none {weekJumpOpen
              ? 'rotate-180'
              : ''}"
            aria-hidden="true"
          />
        </button>

        {#if weekJumpOpen}
          <div
            use:portalPopover={{ triggerKey: 'week-jump' }}
            use:popoverDismiss={{
              onClose: () => {
                weekJumpOpen = false;
              },
              triggerKey: 'week-jump',
            }}
            use:focusTrap={{ trap: false }}
            role="dialog"
            aria-label="Jump to week"
            data-testid="week-jump-popover"
            class="lv-popover-enter origin-top-left fixed z-50 w-64 rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
          >
            <div class="flex items-center justify-between gap-2 pb-2">
              <span class="text-xs font-semibold text-slate-900">Jump to week</span>
              <button
                type="button"
                aria-label="Close week picker"
                onclick={() => (weekJumpOpen = false)}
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
                value={timetable.displayedWeekStart}
                onchange={(event) => {
                  const picked = (event.currentTarget as HTMLInputElement).value;
                  if (picked) {
                    weekJumpOpen = false;
                    void timetable.goToWeek(picked);
                  }
                }}
                class="w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-800 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
              />
            </label>

            <div class="mt-2.5 grid grid-cols-2 gap-1.5 border-t border-slate-100 pt-2.5">
              {#each weekJumpPresets as preset (preset.label)}
                {@const isActivePreset = timetable.displayedWeekStart === preset.weekStart}
                <button
                  type="button"
                  onclick={() => {
                    weekJumpOpen = false;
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
      <div class="relative">
        <button
          type="button"
          aria-label={timetable.isCopyingPreviousWeek
            ? 'Copying from previous week'
            : 'Copy from previous week'}
          aria-haspopup={activeWeekHasContent ? 'dialog' : undefined}
          aria-expanded={activeWeekHasContent ? copyConfirmOpen : undefined}
          data-popover-trigger="copy-prev-week"
          disabled={!timetable.previousWeekHasContent || timetable.isCopyingPreviousWeek}
          title={timetable.previousWeekHasContent
            ? 'Copy scheduled items, Slot notes, and Unscheduled Tray items from the previous week'
            : 'Previous week has no scheduled items, Slot notes, or Unscheduled Tray items to copy'}
          onclick={() => {
            if (!activeWeekHasContent) {
              closeAllPopovers();
              void handleCopyFromPreviousWeek();
              return;
            }
            const wasOpen = copyConfirmOpen;
            closeAllPopovers();
            copyConfirmOpen = !wasOpen;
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

        {#if copyConfirmOpen}
          <div
            use:portalPopover={{ triggerKey: 'copy-prev-week', preferAlignRight: true }}
            use:popoverDismiss={{
              onClose: () => {
                copyConfirmOpen = false;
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
                onclick={() => (copyConfirmOpen = false)}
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
                onclick={() => (copyConfirmOpen = false)}
                class="rounded-lg px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={timetable.isCopyingPreviousWeek}
                onclick={() => {
                  copyConfirmOpen = false;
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

  <!-- Inline week title / note bar + week-level controls -->
  {#if week}
    <div
      class="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200/80 bg-white/80 px-4 py-2 lg:px-6"
    >
      <div class="flex min-w-0 flex-1 items-center gap-2.5">
        <StickyNote class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
        <input
          type="text"
          aria-label="Week title or note"
          placeholder="Add week title or note (e.g. Christmas Week, Parent Visit Thursday)…"
          bind:value={noteDraft}
          onfocus={() => (isWeekNoteFocused = true)}
          oninput={() => (weekNoteDirty = true)}
          onblur={() => {
            isWeekNoteFocused = false;
            void commitWeekNote();
          }}
          onkeydown={handleNoteKeydown}
          disabled={timetable.isSavingWeekNote}
          class="w-full max-w-xl rounded-md border border-transparent bg-transparent px-2 py-1 text-xs font-medium text-slate-800 placeholder:text-slate-500 transition hover:border-slate-200 hover:bg-slate-50/80 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
        />
        {#if timetable.isSavingWeekNote}
          <span class="text-[11px] text-slate-500">Saving…</span>
        {/if}
      </div>

      {#if canManageExtraDays}
        <div class="relative shrink-0">
          <button
            type="button"
            aria-haspopup="dialog"
            aria-expanded={extraDayMenuOpen}
            data-popover-trigger="extra-day"
            onclick={() => {
              const wasOpen = extraDayMenuOpen;
              closeAllPopovers();
              extraDayMenuOpen = !wasOpen;
            }}
            class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-sky-300 hover:bg-sky-50/70 hover:text-sky-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
          >
            <CalendarPlus class="h-3.5 w-3.5 text-sky-700" aria-hidden="true" />
            <span>Extra Day</span>
          </button>

          {#if extraDayMenuOpen}
            <TimetableExtraDayPopover
              weekStartDate={week.weekStartDate}
              days={week.days}
              onToggleExtraDay={(weekday, enabled) => timetable.toggleExtraDay(weekday, enabled)}
              onClose={() => (extraDayMenuOpen = false)}
            />
          {/if}
        </div>
      {/if}
    </div>
  {/if}

  {#if week && inactiveWeekendCalendarEvents.length > 0}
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

  {#if showTemplateDiffersBanner}
    <div
      role="status"
      data-testid="template-differs-banner"
      class="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-amber-200 bg-amber-50/90 px-4 py-2 text-xs text-amber-950 lg:px-6"
    >
      <div class="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
        <span class="font-semibold text-amber-900">Schedule Template changed</span>
        {#if templateDiffSummary}
          <span data-testid="template-diff-preview" class="text-amber-800">
            {templateDiffSummary}.
          </span>
        {:else}
          <span class="text-amber-800">
            This week uses an earlier Schedule Template snapshot. Applying updates matching rows and
            moves any removed-row items safely to the Unscheduled Tray.
          </span>
        {/if}
      </div>
      <div class="flex shrink-0 items-center gap-2">
        <button
          type="button"
          aria-label="Dismiss Schedule Template notice for this week"
          onclick={() => {
            if (templateBannerKey) {
              dismissedTemplateBannerKeys = {
                ...dismissedTemplateBannerKeys,
                [templateBannerKey]: true,
              };
            }
          }}
          class="inline-flex shrink-0 items-center rounded-lg px-2.5 py-1 text-xs font-medium text-amber-900 transition hover:bg-amber-100/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          Keep as is
        </button>
        <button
          type="button"
          disabled={timetable.isApplyingTemplate}
          onclick={() => {
            closeAllPopovers();
            void timetable.applyCurrentSchedule();
          }}
          class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-1 text-xs font-semibold text-amber-900 shadow-2xs transition hover:border-amber-400 hover:bg-amber-100/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-60"
        >
          <RefreshCw class="h-3.5 w-3.5 text-amber-700" aria-hidden="true" />
          <span>{timetable.isApplyingTemplate ? 'Applying…' : 'Apply Schedule Template'}</span>
        </button>
      </div>
    </div>
  {/if}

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
        <!-- Weekly grid -->
        <div
          data-testid="timetable-grid"
          class="min-w-[680px] rounded-2xl border border-slate-200 bg-white shadow-2xs transition-opacity duration-150 ease-[var(--ease-out)] {timetable.isLoadingWeek
            ? 'opacity-65'
            : 'opacity-100'}"
        >
          <div
            class="grid rounded-t-2xl border-b border-slate-200 bg-slate-50/90"
            style:grid-template-columns="116px repeat({week.days.length}, minmax(130px, 1fr))"
          >
            <div
              class="flex items-center rounded-tl-2xl border-r border-slate-200 px-3.5 py-2.5 text-[11px] font-semibold uppercase tracking-wider text-slate-500"
            >
              Time
            </div>
            {#each week.days as day, dayIdx (day.weekday)}
              {@const meta = getWeekdayMeta(day.weekday)}
              {@const isToday = day.date === todayIso}
              {@const dayPrep = timetable.prepDayByWeekday.get(day.weekday)}
              {@const dayCalendarEvents = calendarEventsByDayDate.get(day.date) ?? []}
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
                                weekStartDate: week.weekStartDate,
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
                                weekStartDate: week.weekStartDate,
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
                          const wasOpen = openDayOffWeekday === day.weekday;
                          closeAllPopovers();
                          openDayOffWeekday = wasOpen ? null : day.weekday;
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
                      const wasOpen = openDayOffWeekday === day.weekday;
                      closeAllPopovers();
                      openDayOffWeekday = wasOpen ? null : day.weekday;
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
                        closeAllPopovers();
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
                    alignRight={week.days.length > 1 && dayIdx >= week.days.length - 1}
                    onSave={(isDayOff, reason) => handleSetDayOff(day.weekday, isDayOff, reason)}
                    onRemoveExtraDay={day.isExtraDay
                      ? () => timetable.toggleExtraDay(day.weekday, false)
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
              <div class="px-6 py-10 text-center text-xs text-slate-500">
                All daily rows are hidden for this week. Restore a hidden row below or add a new row.
              </div>
            {/if}
            {#each visibleRows as row, rowIdx (row.sourceTemplateRowId ?? row.id)}
              {@const rowStableKey = row.sourceTemplateRowId ?? row.id}
              {@const compactRow = isCompactQuietRow(row)}
              {@const rowDisplayName = row.defaultLabel
                ? `${formatTimeRange(row.startTime, row.endTime)} ${row.defaultLabel}`
                : formatTimeRange(row.startTime, row.endTime)}
              <div
                data-testid="timetable-row"
                data-row-id={row.id}
                data-compact-row={compactRow ? 'true' : 'false'}
                class="grid"
                style:grid-template-columns="116px repeat({week.days.length}, minmax(130px, 1fr))"
              >
                <!-- Time rail -->
                <div
                  data-testid="timetable-row-rail"
                  class="group/row relative flex border-r border-slate-200 transition-colors {compactRow
                    ? 'flex-row items-center justify-between gap-1 bg-slate-50/80 px-3 py-1.5'
                    : 'flex-col justify-between gap-2 bg-slate-50/40 px-3 py-2.5'}"
                >
                  <div class="min-w-0">
                    <div
                      class="tabular-nums font-semibold {compactRow
                        ? 'text-[11px] leading-tight text-slate-600'
                        : 'text-xs text-slate-800'}"
                    >
                      {formatTimeRange(row.startTime, row.endTime)}
                    </div>
                    {#if row.defaultLabel}
                      <div
                        class="truncate {compactRow
                          ? 'text-[11px] leading-tight text-slate-600'
                          : 'mt-0.5 text-[11px] text-slate-600'}"
                        title={row.defaultLabel}
                      >
                        {row.defaultLabel}
                      </div>
                    {/if}
                    {#if row.sourceTemplateRowId === null}
                      <span
                        class="mt-1 inline-block rounded bg-slate-200/80 px-1.5 py-0.5 text-[11px] font-semibold uppercase tracking-wide text-slate-700"
                      >
                        Week only
                      </span>
                    {/if}
                  </div>

                  <div class="flex shrink-0 items-center">
                    <button
                      type="button"
                      aria-label="Row actions for {rowDisplayName}"
                      aria-haspopup="menu"
                      aria-expanded={openRowMenuId === row.id}
                      data-popover-trigger="row-menu:{row.id}"
                      title="Row actions"
                      onclick={() => {
                        const wasOpen = openRowMenuId === row.id;
                        const wasEditing = editingRowId === row.id;
                        closeAllPopovers();
                        if (!wasOpen && !wasEditing) {
                          openRowMenuId = row.id;
                        }
                      }}
                      class="flex h-6 w-6 items-center justify-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {openRowMenuId ===
                        row.id || editingRowId === row.id
                        ? 'bg-slate-200/80 text-slate-800 opacity-100'
                        : 'text-slate-500 opacity-70 hover:bg-slate-200/70 hover:text-slate-800 group-hover/row:opacity-100 group-focus-within/row:opacity-100 focus-visible:opacity-100'}"
                    >
                      <MoreHorizontal class="h-4 w-4" aria-hidden="true" />
                    </button>
                  </div>

                  {#if openRowMenuId === row.id}
                    <div
                      use:portalPopover={{ triggerKey: `row-menu:${row.id}` }}
                      use:popoverDismiss={{
                        onClose: () => {
                          if (openRowMenuId === row.id) {
                            openRowMenuId = null;
                          }
                        },
                        triggerKey: `row-menu:${row.id}`,
                      }}
                      use:focusTrap={{ trap: false }}
                      role="menu"
                      aria-label="Row actions for {rowDisplayName}"
                      data-testid="row-actions-menu"
                      class="lv-popover-enter origin-top-left fixed z-50 w-52 rounded-xl border border-slate-200 bg-white p-1.5 shadow-xl ring-1 ring-slate-900/5"
                    >
                      <button
                        type="button"
                        role="menuitem"
                        aria-label="Edit row {rowDisplayName}"
                        onclick={() => {
                          openRowMenuId = null;
                          editingRowId = row.id;
                        }}
                        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none"
                      >
                        <Pencil class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
                        <span>Edit row</span>
                      </button>
                      <button
                        type="button"
                        role="menuitem"
                        aria-label="Move row {rowDisplayName} up"
                        disabled={rowIdx === 0}
                        onclick={() => {
                          openRowMenuId = null;
                          void moveVisibleRow(rowIdx, -1);
                        }}
                        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-40"
                      >
                        <ArrowUp class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
                        <span>Move up</span>
                      </button>
                      <button
                        type="button"
                        role="menuitem"
                        aria-label="Move row {rowDisplayName} down"
                        disabled={rowIdx === visibleRows.length - 1}
                        onclick={() => {
                          openRowMenuId = null;
                          void moveVisibleRow(rowIdx, 1);
                        }}
                        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-40"
                      >
                        <ArrowDown class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
                        <span>Move down</span>
                      </button>
                      <div role="separator" class="my-1 border-t border-slate-100"></div>
                      <button
                        type="button"
                        role="menuitem"
                        aria-label="Hide row {rowDisplayName}"
                        onclick={() => {
                          openRowMenuId = null;
                          void handleHideRow(row, rowDisplayName);
                        }}
                        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none"
                      >
                        <EyeOff class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
                        <span>Hide row for this week</span>
                      </button>
                    </div>
                  {/if}

                  {#if editingRowId === row.id}
                    <TimetableWeekRowPopover
                      {row}
                      triggerKey="row-menu:{row.id}"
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
                  {@const slotKey = `slot:${rowStableKey}:${day.weekday}`}
                  <TimetableSlotCard
                    {row}
                    {day}
                    {slot}
                    themes={vaultStore.themes}
                    {themesById}
                    {dnd}
                    {availableSlots}
                    prepPlacedItemById={timetable.prepPlacedItemById}
                    prepAssetsById={timetable.prepAssetById}
                    onOpenPrepItem={handleOpenPrepItem}
                    isPickerOpen={openPickerKey === slotKey}
                    isOverrideOpen={openSlotOverrideKey === slotKey}
                    isCompactRow={compactRow}
                    alignPickerRight={week.days.length > 1 && dayIdx >= week.days.length - 1}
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
                    onAddItem={(itemKind, itemId) =>
                      handleAddSlotItem(row.id, day.weekday, itemKind, itemId)}
                    onRemoveItem={(placementId) =>
                      handleRemoveSlotItem(row.id, day.weekday, slot, placementId)}
                    onMoveItem={handleMovePlacement}
                    onInspectItem={handleInspectItem}
                    onSaveNote={(note) => timetable.setSlotFreeformNote(row.id, day.weekday, note)}
                    onSaveOverrides={async (overrides) => {
                      return timetable.updateSlotOverrides(row.id, day.weekday, overrides);
                    }}
                    queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
                  />
                {/each}
              </div>
            {/each}
          </div>

          <!-- Week-only row footer: Add Row & compact Hidden Rows restore controls -->
          <div
            class="flex flex-wrap items-center justify-between gap-2 rounded-b-2xl border-t border-slate-200 bg-slate-50/70 px-3.5 py-2"
          >
            <div class="relative">
              <button
                type="button"
                aria-haspopup="dialog"
                aria-expanded={addRowPopoverOpen}
                data-popover-trigger="week-row:new"
                onclick={() => {
                  const wasOpen = addRowPopoverOpen;
                  closeAllPopovers();
                  addRowPopoverOpen = !wasOpen;
                }}
                class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
              >
                <Plus class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <span>Add Row</span>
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
                <span class="inline-flex items-center gap-1 text-[11px] font-semibold text-slate-600">
                  <EyeOff class="h-3 w-3 text-slate-500" aria-hidden="true" />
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
                      onclick={() => void handleRestoreRow(hiddenRow.id, hiddenLabel)}
                      class="inline-flex items-center gap-0.5 rounded font-semibold text-emerald-700 transition hover:text-emerald-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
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
          themes={vaultStore.themes}
          {themesById}
          {dnd}
          {availableSlots}
          prepPlacedItemById={timetable.prepPlacedItemById}
          prepAssetsById={timetable.prepAssetById}
          remainingUnscheduledPrintCount={timetable.prepChecklist?.remainingUnscheduledPrintCount ?? 0}
          remainingUnscheduledOtherPrepCount={timetable.prepChecklist?.remainingUnscheduledOtherPrepCount ?? 0}
          remainingUnscheduledTotalCount={timetable.prepChecklist?.remainingUnscheduledTotalCount ?? 0}
          unscheduledTotalAssets={timetable.prepChecklist?.totalUnscheduledAssets ?? 0}
          onOpenPrepItem={handleOpenPrepItem}
          onOpenPrepUnscheduled={() => {
            closeAllPopovers();
            const isReady = (timetable.prepChecklist?.remainingUnscheduledTotalCount ?? 0) === 0;
            openPrepDrawerWithFocus({
              scope: 'unscheduled',
              statusFilter: isReady ? 'all' : 'remaining',
            });
          }}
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
          onAddItem={(itemKind, itemId) => handleAddUnscheduledItem(itemKind, itemId)}
          onRemoveItem={(placementId) => handleRemoveUnscheduledItem(placementId)}
          onMoveItem={handleMovePlacement}
          onInspectItem={handleInspectItem}
          queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
        />
      {/if}
    </div>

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
        onToggleStep={handleTogglePrepStep}
        onMarkAllStepsDone={handleMarkAllPrepStepsDone}
        onUpdateWeekSteps={handleUpdateWeekPrepSteps}
        onToggleAlreadyMade={handleTogglePrepAlreadyMade}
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
          closeAllPopovers();
          propsPopoverOpen = true;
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
      <TimetableExportBar section="controls" bind:propsPopoverOpen />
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
