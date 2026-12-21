import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, structuralEqual } from '$lib/store/storeUtils';
import type {
  Asset,
  BundleExportResult,
  BundleSizeEstimate,
  BundleSizeTier,
  LessonDetail,
  LessonReflectionSummary,
  PrepChecklistAssetItem,
  PrepChecklistDaySummary,
  PrepChecklistPlacedItemSummary,
  SaveScheduleTemplateInput,
  ScheduleTemplate,
  TimetableItemKind,
  TimetableItemTarget,
  TimetableLibraryInput,
  TimetablePlacedItem,
  TimetablePlacementDestination,
  TimetableSnapshot,
  TimetableWeek,
  TimetableWeekDay,
  TimetableWeekPrepChecklist,
  WeekAssetPrepStepUpdate,
} from '$lib/types';
import { emptyBundleEstimate, getBundleSizeTier } from '$lib/utils/bundleTier';
import {
  createKindergartenStarterSchedule,
  formatDayFullHeaderDate,
  formatWeekDateRange,
  getCurrentWeekStartDate,
  getIsoWeekday,
  getNextMondayIsoDate,
  getTodayIsoDate,
  isoDateForWeekday,
  isValidIsoDate,
  isWeekendIsoDate,
  normalizeToWeekStartDate,
  shiftWeekStartDate,
} from '$lib/utils/timetableDate';

export type TimetableViewMode = 'day' | 'week';

export interface TimetableStoreDeps {
  vault: VaultClient;
  shell: DesktopShellAdapter;
  syncSnapshot: () => Promise<void>;
  getVaultGeneration: () => number;
}

function renumberItems(items: TimetablePlacedItem[]): TimetablePlacedItem[] {
  return items.map((item, idx) =>
    item.sortOrder === idx ? item : { ...item, sortOrder: idx }
  );
}

function applyOptimisticPlacementMove(
  snapshot: TimetableSnapshot,
  placementId: string,
  destination: TimetablePlacementDestination,
  targetIndex?: number
): TimetableSnapshot | null {
  let movedItem: TimetablePlacedItem | null = null;
  let nextUnscheduled = [...snapshot.week.unscheduledItems];

  const unscheduledIdx = nextUnscheduled.findIndex((item) => item.id === placementId);
  if (unscheduledIdx >= 0) {
    [movedItem] = nextUnscheduled.splice(unscheduledIdx, 1);
  }

  const nextRows = snapshot.week.rows.map((row) => {
    let rowChanged = false;
    const nextSlots = row.slots.map((slot) => {
      const idx = slot.items.findIndex((item) => item.id === placementId);
      if (idx < 0) {
        return slot;
      }
      rowChanged = true;
      const clonedItems = [...slot.items];
      const [removed] = clonedItems.splice(idx, 1);
      movedItem = removed;
      return {
        ...slot,
        items: renumberItems(clonedItems),
      };
    });
    return rowChanged ? { ...row, slots: nextSlots } : row;
  });

  if (!movedItem) {
    return null;
  }

  if (destination.kind === 'unscheduled') {
    const insertAt =
      targetIndex === undefined
        ? nextUnscheduled.length
        : Math.max(0, Math.min(targetIndex, nextUnscheduled.length));
    nextUnscheduled.splice(insertAt, 0, movedItem);
    nextUnscheduled = renumberItems(nextUnscheduled);
    return {
      ...snapshot,
      week: {
        ...snapshot.week,
        rows: nextRows,
        unscheduledItems: nextUnscheduled,
      },
    };
  }

  let inserted = false;
  const finalRows = nextRows.map((row) => {
    const matchesRow =
      row.id === destination.weekRowId ||
      row.sourceTemplateRowId === destination.weekRowId;
    if (!matchesRow) {
      return row;
    }
    const nextSlots = row.slots.map((slot) => {
      if (slot.weekday !== destination.weekday) {
        return slot;
      }
      inserted = true;
      const clonedItems = [...slot.items];
      const insertAt =
        targetIndex === undefined
          ? clonedItems.length
          : Math.max(0, Math.min(targetIndex, clonedItems.length));
      clonedItems.splice(insertAt, 0, movedItem!);
      return {
        ...slot,
        items: renumberItems(clonedItems),
      };
    });
    return { ...row, slots: nextSlots };
  });

  if (!inserted) {
    return null;
  }

  return {
    ...snapshot,
    week: {
      ...snapshot.week,
      rows: finalRows,
      unscheduledItems: renumberItems(nextUnscheduled),
    },
  };
}

export class TimetableStore {
  private selectedWeekStart = $state<string | null>(null);
  private selectedDateOverride = $state<string | null>(null);
  private lastViewedWeekdayByWeek = new Map<string, number>();
  private exportSeq = 0;
  private weekLoadSeq = 0;
  private dayNavSeq = 0;
  private dayAuxLoadSeq = 0;
  viewMode = $state<TimetableViewMode>('day');
  snapshot = $state<TimetableSnapshot | null>(null);
  snapshotRevision = $state(0);
  externalSyncCounter = $state(0);
  dayLessonDetailsById = $state<ReadonlyMap<string, LessonDetail>>(new Map());
  dayLessonLatestReflectionById = $state<ReadonlyMap<string, LessonReflectionSummary>>(new Map());
  isLoadingDayDetails = $state(false);
  scheduleModalOpen = $state(false);
  libraryDrawerOpen = $state(false);
  prepDrawerOpen = $state(false);
  prepDrawerScope = $state<'all' | 'unscheduled' | number>('all');
  prepDrawerStatusFilter = $state<'remaining' | 'all'>('remaining');
  prepDrawerFocusedAssetId = $state<string | null>(null);
  isLoadingWeek = $state(false);
  isSavingTemplate = $state(false);
  isSavingWeekNote = $state(false);
  isApplyingTemplate = $state(false);
  isCopyingPreviousWeek = $state(false);
  isExporting = $state(false);
  lastExport = $state<BundleExportResult | null>(null);
  lastExportRevealed = $state(false);
  exportError = $state<string | null>(null);
  error = $state<string | null>(null);

  activeWeekStart = $derived.by(() => this.selectedWeekStart ?? getCurrentWeekStartDate());

  template = $derived<ScheduleTemplate | null>(this.snapshot?.template ?? null);

  week = $derived<TimetableWeek | null>(this.snapshot?.week ?? null);

  templateDiffers = $derived(this.snapshot?.templateDiffers ?? false);

  previousWeekHasContent = $derived(this.snapshot?.previousWeekHasContent ?? false);

  displayedWeekStart = $derived.by(() => this.week?.weekStartDate ?? this.activeWeekStart);

  hasTemplateRows = $derived((this.snapshot?.template.rows.length ?? 0) > 0);

  weekDateRangeLabel = $derived.by(() => {
    const days = this.week?.days;
    if (days && days.length > 0) {
      return formatWeekDateRange(days[0].date, days[days.length - 1].date);
    }
    return formatWeekDateRange(this.displayedWeekStart);
  });

  isCurrentWeek = $derived(this.displayedWeekStart === getCurrentWeekStartDate());

  selectedDate = $derived.by(() => this.selectedDateOverride ?? getTodayIsoDate());

  selectedWeekday = $derived.by(() => getIsoWeekday(this.selectedDate));

  selectedDay = $derived.by((): TimetableWeekDay | null => {
    const currentWeek = this.week;
    if (!currentWeek) {
      return null;
    }
    return currentWeek.days.find((day) => day.date === this.selectedDate) ?? null;
  });

  isSelectedDateToday = $derived(this.selectedDate === getTodayIsoDate());

  isInactiveWeekendDay = $derived(
    this.week !== null && isWeekendIsoDate(this.selectedDate) && this.selectedDay === null
  );

  nextMondayDate = $derived.by(() => getNextMondayIsoDate(this.selectedDate));

  selectedDateLabel = $derived.by(() => formatDayFullHeaderDate(this.selectedDate));

  private dayPlacedLessons = $derived.by(
    (): Array<{ id: string; reflectionCount: number }> => {
      const currentWeek = this.week;
      const day = this.selectedDay;
      if (!currentWeek || !day) {
        return [];
      }
      const seen = new Set<string>();
      const lessons: Array<{ id: string; reflectionCount: number }> = [];
      for (const row of currentWeek.rows) {
        if (row.isHidden) {
          continue;
        }
        const slot = row.slots.find((s) => s.weekday === day.weekday);
        if (!slot) {
          continue;
        }
        for (const placed of slot.items) {
          if (placed.target.itemKind !== 'lesson') {
            continue;
          }
          const lesson = placed.target.lesson;
          if (!seen.has(lesson.id)) {
            seen.add(lesson.id);
            lessons.push({ id: lesson.id, reflectionCount: lesson.reflectionCount });
          }
        }
      }
      return lessons;
    }
  );

  bundleEstimate = $derived<BundleSizeEstimate>(
    this.snapshot?.bundleEstimate ?? emptyBundleEstimate()
  );

  excludedInactiveItemCount = $derived<number>(this.snapshot?.excludedInactiveItemCount ?? 0);

  prepChecklist = $derived<TimetableWeekPrepChecklist | null>(
    this.snapshot?.prepChecklist ?? null
  );

  prepDayByWeekday = $derived.by((): Map<number, PrepChecklistDaySummary> => {
    const map = new Map<number, PrepChecklistDaySummary>();
    for (const day of this.prepChecklist?.days ?? []) {
      map.set(day.weekday, day);
    }
    return map;
  });

  prepPlacedItemById = $derived.by((): Map<string, PrepChecklistPlacedItemSummary> => {
    const map = new Map<string, PrepChecklistPlacedItemSummary>();
    for (const item of this.prepChecklist?.placedItems ?? []) {
      map.set(item.placementId, item);
    }
    return map;
  });

  prepAssetById = $derived.by((): Map<string, PrepChecklistAssetItem> => {
    const map = new Map<string, PrepChecklistAssetItem>();
    for (const item of this.prepChecklist?.items ?? []) {
      map.set(item.assetId, item);
    }
    return map;
  });

  bundleSizeTier = $derived<BundleSizeTier>(getBundleSizeTier(this.bundleEstimate.totalBytes));

  hasExportableItems = $derived.by(() => {
    const currentWeek = this.week;
    if (!currentWeek) {
      return false;
    }
    if (currentWeek.unscheduledItems.length > 0) {
      return true;
    }
    const dayOffWeekdays = new Set(
      currentWeek.days.filter((day) => day.isDayOff).map((day) => day.weekday)
    );
    for (const row of currentWeek.rows) {
      if (row.isHidden) {
        continue;
      }
      for (const slot of row.slots) {
        if (!dayOffWeekdays.has(slot.weekday) && slot.items.length > 0) {
          return true;
        }
      }
    }
    return false;
  });

  slotReadiness = $derived.by((): { planned: number; total: number } => {
    const currentWeek = this.week;
    if (!currentWeek) {
      return { planned: 0, total: 0 };
    }
    const activeWeekdays = new Set(
      currentWeek.days.filter((day) => !day.isDayOff).map((day) => day.weekday)
    );
    let total = 0;
    let planned = 0;
    for (const row of currentWeek.rows) {
      if (row.isHidden) {
        continue;
      }
      for (const slot of row.slots) {
        if (!activeWeekdays.has(slot.weekday) || slot.effectiveNoPlanNeeded) {
          continue;
        }
        total += 1;
        if (slot.items.length > 0 || (slot.freeformNote ?? '').trim().length > 0) {
          planned += 1;
        }
      }
    }
    return { planned, total };
  });

  weeklyPropsSummary = $derived.by(
    (): {
      groups: Array<{
        lessonId: string;
        lessonTitle: string;
        props: string[];
        inUnscheduledTray: boolean;
      }>;
      totalPropCount: number;
    } => {
      const currentWeek = this.week;
      if (!currentWeek) {
        return { groups: [], totalPropCount: 0 };
      }
      const activeWeekdays = new Set(
        currentWeek.days.filter((day) => !day.isDayOff).map((day) => day.weekday)
      );
      const groupsByLessonId = new Map<
        string,
        { lessonId: string; lessonTitle: string; props: string[]; inUnscheduledTray: boolean }
      >();

      const collectLesson = (target: TimetableItemTarget, inUnscheduledTray: boolean) => {
        if (target.itemKind !== 'lesson') {
          return;
        }
        const labels = target.propLabels
          .map((label) => label.trim())
          .filter((label) => label.length > 0);
        if (labels.length === 0) {
          return;
        }
        const existing = groupsByLessonId.get(target.lesson.id);
        if (existing) {
          if (!inUnscheduledTray) {
            existing.inUnscheduledTray = false;
          }
          return;
        }
        groupsByLessonId.set(target.lesson.id, {
          lessonId: target.lesson.id,
          lessonTitle: target.lesson.title,
          props: labels,
          inUnscheduledTray,
        });
      };

      for (const row of currentWeek.rows) {
        if (row.isHidden) {
          continue;
        }
        for (const day of currentWeek.days) {
          if (!activeWeekdays.has(day.weekday)) {
            continue;
          }
          const slot = row.slots.find((s) => s.weekday === day.weekday);
          if (!slot) {
            continue;
          }
          for (const placed of slot.items) {
            collectLesson(placed.target, false);
          }
        }
      }

      for (const placed of currentWeek.unscheduledItems) {
        collectLesson(placed.target, true);
      }

      const groups = Array.from(groupsByLessonId.values());
      const uniqueProps = new Set<string>();
      for (const group of groups) {
        for (const prop of group.props) {
          uniqueProps.add(prop.toLocaleLowerCase());
        }
      }

      return {
        groups,
        totalPropCount: uniqueProps.size,
      };
    }
  );

  constructor(private readonly deps: TimetableStoreDeps) {}

  getSnapshotInputWeekStart(): string {
    if (!this.selectedWeekStart) {
      this.selectedWeekStart = getCurrentWeekStartDate();
    }
    return this.selectedWeekStart;
  }

  private pickDefaultDateForWeek(weekStart: string): string {
    const today = getTodayIsoDate();
    if (normalizeToWeekStartDate(today) === weekStart) {
      return today;
    }
    const remembered = this.lastViewedWeekdayByWeek.get(weekStart);
    const weekDays = this.week?.weekStartDate === weekStart ? this.week.days : null;
    if (remembered !== undefined) {
      const match = weekDays?.find((d) => d.weekday === remembered);
      if (match) {
        return match.date;
      }
      if (!weekDays) {
        return isoDateForWeekday(weekStart, remembered);
      }
    }
    if (weekDays && weekDays.length > 0) {
      return weekDays[0].date;
    }
    return weekStart;
  }

  applySnapshot(snapshot: TimetableSnapshot | null, options?: { external?: boolean }): void {
    const previous = this.snapshot;
    if (
      options?.external &&
      previous !== null &&
      snapshot !== null &&
      previous.week.weekStartDate === snapshot.week.weekStartDate &&
      (!structuralEqual(previous.week, snapshot.week) ||
        !structuralEqual(previous.prepChecklist, snapshot.prepChecklist) ||
        previous.templateDiffers !== snapshot.templateDiffers)
    ) {
      this.externalSyncCounter += 1;
    }
    this.snapshot = snapshot;
    this.snapshotRevision += 1;
    if (snapshot) {
      this.selectedWeekStart = snapshot.week.weekStartDate;
      if (
        this.viewMode === 'day' &&
        this.selectedDateOverride !== null &&
        normalizeToWeekStartDate(this.selectedDateOverride) !== snapshot.week.weekStartDate
      ) {
        this.selectedDateOverride = this.pickDefaultDateForWeek(snapshot.week.weekStartDate);
      }
      if (this.viewMode === 'day') {
        void this.refreshDayLessonData();
      }
    } else {
      this.dayAuxLoadSeq += 1;
      if (this.dayLessonDetailsById.size > 0) {
        this.dayLessonDetailsById = new Map();
      }
      if (this.dayLessonLatestReflectionById.size > 0) {
        this.dayLessonLatestReflectionById = new Map();
      }
      this.isLoadingDayDetails = false;
    }
  }

  async refreshDayLessonData(): Promise<void> {
    const seq = ++this.dayAuxLoadSeq;
    const generation = this.deps.getVaultGeneration();
    const placed = this.dayPlacedLessons;

    if (placed.length === 0) {
      if (this.dayLessonDetailsById.size > 0) {
        this.dayLessonDetailsById = new Map();
      }
      if (this.dayLessonLatestReflectionById.size > 0) {
        this.dayLessonLatestReflectionById = new Map();
      }
      this.isLoadingDayDetails = false;
      return;
    }

    const lessonIds = placed.map((entry) => entry.id);
    const reflectionLessonIds = placed
      .filter((entry) => entry.reflectionCount > 0)
      .map((entry) => entry.id);

    this.isLoadingDayDetails = true;
    try {
      const [details, reflectionResults] = await Promise.all([
        this.deps.vault
          .query({ op: 'getLessonDetails', lessonIds })
          .catch(() => [] as LessonDetail[]),
        Promise.all(
          reflectionLessonIds.map((lessonId) =>
            this.deps.vault
              .query({
                op: 'getLessonRecentReflections',
                input: { lessonId, limit: 1 },
              })
              .catch(() => null)
          )
        ),
      ]);

      if (generation !== this.deps.getVaultGeneration() || seq !== this.dayAuxLoadSeq) {
        return;
      }

      const nextDetails = new Map<string, LessonDetail>();
      for (const detail of details) {
        nextDetails.set(detail.id, detail);
      }

      const nextReflections = new Map<string, LessonReflectionSummary>();
      for (const result of reflectionResults) {
        if (result && result.recentReflections.length > 0) {
          nextReflections.set(result.lessonId, result.recentReflections[0]);
        }
      }

      this.dayLessonDetailsById = nextDetails;
      this.dayLessonLatestReflectionById = nextReflections;
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.dayAuxLoadSeq) {
        this.isLoadingDayDetails = false;
      }
    }
  }

  private clearLastExport(): void {
    this.lastExport = null;
    this.lastExportRevealed = false;
  }

  private async attemptReveal(
    zipPath: string
  ): Promise<{ revealed: true } | { revealed: false; error: string }> {
    try {
      await this.deps.shell.revealPathInFinder(zipPath);
      return { revealed: true };
    } catch (err) {
      return { revealed: false, error: formatError(err) };
    }
  }

  reset(): void {
    this.selectedWeekStart = null;
    this.selectedDateOverride = null;
    this.lastViewedWeekdayByWeek.clear();
    this.viewMode = 'day';
    this.exportSeq += 1;
    this.weekLoadSeq += 1;
    this.dayNavSeq += 1;
    this.dayAuxLoadSeq += 1;
    this.snapshot = null;
    this.snapshotRevision = 0;
    this.externalSyncCounter = 0;
    this.dayLessonDetailsById = new Map();
    this.dayLessonLatestReflectionById = new Map();
    this.isLoadingDayDetails = false;
    this.scheduleModalOpen = false;
    this.libraryDrawerOpen = false;
    this.prepDrawerOpen = false;
    this.prepDrawerScope = 'all';
    this.prepDrawerStatusFilter = 'remaining';
    this.prepDrawerFocusedAssetId = null;
    this.isLoadingWeek = false;
    this.isSavingTemplate = false;
    this.isSavingWeekNote = false;
    this.isApplyingTemplate = false;
    this.isCopyingPreviousWeek = false;
    this.isExporting = false;
    this.clearLastExport();
    this.exportError = null;
    this.error = null;
  }

  clearError(): void {
    this.error = null;
  }

  dismissExportResult(): void {
    this.clearLastExport();
  }

  clearExportError(): void {
    this.exportError = null;
  }

  openScheduleModal(): void {
    this.error = null;
    this.scheduleModalOpen = true;
  }

  closeScheduleModal(): void {
    this.scheduleModalOpen = false;
    this.error = null;
  }

  toggleLibraryDrawer(): void {
    const next = !this.libraryDrawerOpen;
    this.libraryDrawerOpen = next;
    if (next) {
      this.prepDrawerOpen = false;
    }
  }

  closeLibraryDrawer(): void {
    this.libraryDrawerOpen = false;
  }

  togglePrepDrawer(): void {
    const next = !this.prepDrawerOpen;
    this.prepDrawerOpen = next;
    if (next) {
      this.libraryDrawerOpen = false;
      this.prepDrawerFocusedAssetId = null;
    }
  }

  openPrepDrawer(options?: {
    scope?: 'all' | 'unscheduled' | number;
    statusFilter?: 'remaining' | 'all';
    focusAssetId?: string | null;
  }): void {
    this.libraryDrawerOpen = false;
    this.prepDrawerOpen = true;
    if (options?.scope !== undefined) {
      this.prepDrawerScope = options.scope;
    }
    if (options?.statusFilter !== undefined) {
      this.prepDrawerStatusFilter = options.statusFilter;
    }
    this.prepDrawerFocusedAssetId = options?.focusAssetId ?? null;
  }

  closePrepDrawer(): void {
    this.prepDrawerOpen = false;
    this.prepDrawerFocusedAssetId = null;
  }

  setPrepDrawerScope(scope: 'all' | 'unscheduled' | number): void {
    this.prepDrawerScope = scope;
    this.prepDrawerFocusedAssetId = null;
  }

  setPrepDrawerStatusFilter(filter: 'remaining' | 'all'): void {
    this.prepDrawerStatusFilter = filter;
    this.prepDrawerFocusedAssetId = null;
  }

  private applyReturnedPrepChecklist(checklist: TimetableWeekPrepChecklist): void {
    if (this.snapshot && this.snapshot.week.weekStartDate === checklist.weekStartDate) {
      this.snapshot = {
        ...this.snapshot,
        prepChecklist: checklist,
      };
      this.snapshotRevision += 1;
    }
  }

  async setWeekAssetPrepStep(
    assetId: string,
    step: string,
    completed: boolean,
    weekStartDate?: string
  ): Promise<TimetableWeekPrepChecklist | null> {
    this.error = null;
    const generation = this.deps.getVaultGeneration();
    const targetWeek = weekStartDate ?? this.getSnapshotInputWeekStart();
    try {
      const checklist = await this.deps.vault.mutate({
        op: 'setWeekAssetPrepStep',
        input: {
          weekStartDate: targetWeek,
          assetId,
          step,
          completed,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return checklist;
      }
      this.applyReturnedPrepChecklist(checklist);
      await this.deps.syncSnapshot();
      return checklist;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return null;
    }
  }

  async setWeekAssetPrepStepsBatch(
    updates: WeekAssetPrepStepUpdate[],
    weekStartDate?: string
  ): Promise<TimetableWeekPrepChecklist | null> {
    if (updates.length === 0) {
      return this.prepChecklist;
    }
    this.error = null;
    const generation = this.deps.getVaultGeneration();
    const targetWeek = weekStartDate ?? this.getSnapshotInputWeekStart();
    try {
      const checklist = await this.deps.vault.mutate({
        op: 'setWeekAssetPrepStepsBatch',
        input: {
          weekStartDate: targetWeek,
          updates,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return checklist;
      }
      this.applyReturnedPrepChecklist(checklist);
      await this.deps.syncSnapshot();
      return checklist;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return null;
    }
  }

  async toggleWeekAssetPrepStep(
    assetId: string,
    step: string,
    weekStartDate?: string
  ): Promise<TimetableWeekPrepChecklist | null> {
    this.error = null;
    const generation = this.deps.getVaultGeneration();
    const targetWeek = weekStartDate ?? this.getSnapshotInputWeekStart();
    try {
      const checklist = await this.deps.vault.mutate({
        op: 'toggleWeekAssetPrepStep',
        input: {
          weekStartDate: targetWeek,
          assetId,
          step,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return checklist;
      }
      this.applyReturnedPrepChecklist(checklist);
      await this.deps.syncSnapshot();
      return checklist;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return null;
    }
  }

  async updateWeekAssetPrepSteps(
    assetId: string,
    options: { addSteps?: string[]; removeSteps?: string[] },
    weekStartDate?: string
  ): Promise<TimetableWeekPrepChecklist | null> {
    this.error = null;
    const generation = this.deps.getVaultGeneration();
    const targetWeek = weekStartDate ?? this.getSnapshotInputWeekStart();
    try {
      const checklist = await this.deps.vault.mutate({
        op: 'updateWeekAssetPrepSteps',
        input: {
          weekStartDate: targetWeek,
          assetId,
          ...(options.addSteps ? { addSteps: options.addSteps } : {}),
          ...(options.removeSteps ? { removeSteps: options.removeSteps } : {}),
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return checklist;
      }
      this.applyReturnedPrepChecklist(checklist);
      await this.deps.syncSnapshot();
      return checklist;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return null;
    }
  }

  async markWeekAssetsPrinted(
    assetIds: string[],
    weekStartDate?: string
  ): Promise<TimetableWeekPrepChecklist | null> {
    if (assetIds.length === 0) {
      return this.prepChecklist;
    }
    this.error = null;
    const generation = this.deps.getVaultGeneration();
    const targetWeek = weekStartDate ?? this.getSnapshotInputWeekStart();
    try {
      const checklist = await this.deps.vault.mutate({
        op: 'markWeekAssetsPrinted',
        input: {
          weekStartDate: targetWeek,
          assetIds,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return checklist;
      }
      this.applyReturnedPrepChecklist(checklist);
      await this.deps.syncSnapshot();
      return checklist;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return null;
    }
  }

  async setAssetAlreadyMade(
    assetId: string,
    alreadyMade: boolean,
    options?: { prepNoPrepNeeded?: boolean }
  ): Promise<Asset | null> {
    this.error = null;
    const generation = this.deps.getVaultGeneration();
    try {
      const updated = await this.deps.vault.mutate({
        op: 'updateAssetPrepConfig',
        input: {
          assetId,
          alreadyMade,
          ...(options?.prepNoPrepNeeded !== undefined
            ? { prepNoPrepNeeded: options.prepNoPrepNeeded }
            : alreadyMade
              ? { prepNoPrepNeeded: false }
              : {}),
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return updated;
      }
      await this.deps.syncSnapshot();
      return updated;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return null;
    }
  }

  setViewMode(mode: TimetableViewMode): void {
    if (this.viewMode === mode) {
      return;
    }
    this.dayNavSeq += 1;
    this.viewMode = mode;
    if (mode === 'day') {
      const targetDate = this.pickDefaultDateForWeek(this.displayedWeekStart);
      this.selectedDateOverride = targetDate;
      const weekStart = normalizeToWeekStartDate(targetDate);
      if (weekStart && this.week?.days.some((d) => d.date === targetDate)) {
        this.lastViewedWeekdayByWeek.set(weekStart, getIsoWeekday(targetDate));
      }
      void this.refreshDayLessonData();
    }
  }

  async selectDate(isoDate: string): Promise<void> {
    if (!isValidIsoDate(isoDate)) {
      return;
    }
    const trimmed = isoDate.trim();
    const targetWeekStart = normalizeToWeekStartDate(trimmed);
    if (!targetWeekStart) {
      return;
    }
    this.dayNavSeq += 1;
    this.selectedDateOverride = trimmed;
    this.lastViewedWeekdayByWeek.set(targetWeekStart, getIsoWeekday(trimmed));
    if (
      this.week === null ||
      this.displayedWeekStart !== targetWeekStart ||
      this.selectedWeekStart !== targetWeekStart
    ) {
      await this.goToWeek(targetWeekStart, { preserveDayNavSeq: true });
    } else if (this.viewMode === 'day') {
      await this.refreshDayLessonData();
    }
  }

  async openDay(isoDate: string): Promise<void> {
    this.viewMode = 'day';
    await this.selectDate(isoDate);
  }

  async selectWeekday(weekday: number): Promise<void> {
    if (weekday < 1 || weekday > 7) {
      return;
    }
    await this.selectDate(isoDateForWeekday(this.displayedWeekStart, weekday));
  }

  private async stepActiveDay(direction: -1 | 1): Promise<void> {
    const currentDate = this.selectedDate;
    const currentWeek = this.week;
    if (currentWeek && currentWeek.days.length > 0) {
      const candidates =
        direction < 0
          ? currentWeek.days.filter((day) => day.date < currentDate)
          : currentWeek.days.filter((day) => day.date > currentDate);
      if (candidates.length > 0) {
        const target = direction < 0 ? candidates[candidates.length - 1] : candidates[0];
        await this.selectDate(target.date);
        return;
      }
    }

    const navSeq = ++this.dayNavSeq;
    const targetWeekStart = shiftWeekStartDate(this.displayedWeekStart, direction);
    const generation = this.deps.getVaultGeneration();
    const activeWeekdays = this.template?.activeWeekdays ?? [];
    const provisionalWeekday =
      activeWeekdays.length > 0
        ? direction < 0
          ? activeWeekdays[activeWeekdays.length - 1]
          : activeWeekdays[0]
        : direction < 0
          ? 5
          : 1;
    this.selectedDateOverride = isoDateForWeekday(targetWeekStart, provisionalWeekday);
    await this.goToWeek(targetWeekStart, { preserveDayNavSeq: true });
    if (
      generation !== this.deps.getVaultGeneration() ||
      navSeq !== this.dayNavSeq ||
      this.displayedWeekStart !== targetWeekStart
    ) {
      return;
    }
    const loadedDays = this.week?.days ?? [];
    const targetDate =
      loadedDays.length > 0
        ? (direction < 0 ? loadedDays[loadedDays.length - 1] : loadedDays[0]).date
        : isoDateForWeekday(targetWeekStart, provisionalWeekday);
    this.selectedDateOverride = targetDate;
    this.lastViewedWeekdayByWeek.set(targetWeekStart, getIsoWeekday(targetDate));
    await this.refreshDayLessonData();
  }

  async goToPreviousDay(): Promise<void> {
    await this.stepActiveDay(-1);
  }

  async goToNextDay(): Promise<void> {
    await this.stepActiveDay(1);
  }

  async goToWeek(isoDate: string, options?: { preserveDayNavSeq?: boolean }): Promise<void> {
    const normalized = normalizeToWeekStartDate(isoDate);
    if (!normalized) {
      return;
    }
    if (!options?.preserveDayNavSeq) {
      this.dayNavSeq += 1;
    }
    this.exportSeq += 1;
    this.error = null;
    this.exportError = null;
    this.clearLastExport();
    this.prepDrawerFocusedAssetId = null;
    this.prepDrawerScope = 'all';
    this.selectedWeekStart = normalized;
    if (
      this.viewMode === 'day' &&
      (this.selectedDateOverride === null ||
        normalizeToWeekStartDate(this.selectedDateOverride) !== normalized)
    ) {
      this.selectedDateOverride = this.pickDefaultDateForWeek(normalized);
    }
    const generation = this.deps.getVaultGeneration();
    const loadSeq = ++this.weekLoadSeq;
    this.isLoadingWeek = true;
    try {
      await this.deps.syncSnapshot();
    } finally {
      if (generation === this.deps.getVaultGeneration() && loadSeq === this.weekLoadSeq) {
        this.isLoadingWeek = false;
      }
    }
  }

  async goToPreviousWeek(): Promise<void> {
    await this.goToWeek(shiftWeekStartDate(this.activeWeekStart, -1));
  }

  async goToNextWeek(): Promise<void> {
    await this.goToWeek(shiftWeekStartDate(this.activeWeekStart, 1));
  }

  async goToToday(): Promise<void> {
    const today = getTodayIsoDate();
    const todayWeekStart = getCurrentWeekStartDate();
    this.dayNavSeq += 1;
    this.selectedDateOverride = today;
    this.lastViewedWeekdayByWeek.set(todayWeekStart, getIsoWeekday(today));
    if (this.viewMode === 'day') {
      if (
        this.week === null ||
        this.displayedWeekStart !== todayWeekStart ||
        this.selectedWeekStart !== todayWeekStart
      ) {
        await this.goToWeek(todayWeekStart, { preserveDayNavSeq: true });
      } else {
        await this.refreshDayLessonData();
      }
      return;
    }
    await this.goToWeek(todayWeekStart, { preserveDayNavSeq: true });
  }

  async saveScheduleTemplate(input: SaveScheduleTemplateInput): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    this.isSavingTemplate = true;
    const generation = this.deps.getVaultGeneration();
    try {
      await this.deps.vault.mutate({
        op: 'saveScheduleTemplate',
        input,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isSavingTemplate = false;
      }
    }
  }

  async applyStarterSchedule(): Promise<boolean> {
    return this.saveScheduleTemplate(createKindergartenStarterSchedule());
  }

  async setWeekNote(note: string | null): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    this.isSavingWeekNote = true;
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'setTimetableWeekNote',
        input: {
          weekStartDate,
          note,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isSavingWeekNote = false;
      }
    }
  }

  async addSlotItem(
    weekRowId: string,
    weekday: number,
    itemKind: TimetableItemKind,
    itemId: string,
    targetIndex?: number
  ): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'addTimetableSlotItem',
        input: {
          weekStartDate,
          weekRowId,
          weekday,
          itemKind,
          itemId,
          ...(targetIndex !== undefined ? { targetIndex } : {}),
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async addUnscheduledItem(
    itemKind: TimetableItemKind,
    itemId: string,
    targetIndex?: number
  ): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'addTimetableUnscheduledItem',
        input: {
          weekStartDate,
          itemKind,
          itemId,
          ...(targetIndex !== undefined ? { targetIndex } : {}),
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async movePlacement(
    placementId: string,
    destination: TimetablePlacementDestination,
    targetIndex?: number
  ): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const previousSnapshot = this.snapshot;

    if (previousSnapshot) {
      const optimistic = applyOptimisticPlacementMove(
        previousSnapshot,
        placementId,
        destination,
        targetIndex
      );
      if (optimistic) {
        this.snapshot = optimistic;
      }
    }

    try {
      await this.deps.vault.mutate({
        op: 'moveTimetableItem',
        input: {
          placementId,
          destination,
          ...(targetIndex !== undefined ? { targetIndex } : {}),
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        const stillOnSameWeek =
          !previousSnapshot || this.selectedWeekStart === previousSnapshot.week.weekStartDate;
        if (stillOnSameWeek) {
          this.error = formatError(err);
          if (previousSnapshot) {
            this.snapshot = previousSnapshot;
          }
        }
        await this.deps.syncSnapshot();
      }
      return false;
    }
  }

  async removePlacement(placementId: string): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    try {
      await this.deps.vault.mutate({
        op: 'removeTimetableItem',
        placementId,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async setSlotFreeformNote(
    weekRowId: string,
    weekday: number,
    note: string | null
  ): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'updateTimetableSlot',
        input: {
          weekStartDate,
          weekRowId,
          weekday,
          freeformNote: note ?? '',
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async updateSlotOverrides(
    weekRowId: string,
    weekday: number,
    overrides: {
      labelOverride?: string | null;
      timeOverride?: string | null;
      noPlanNeededOverride?: boolean | null;
      clearNoPlanNeededOverride?: boolean;
    }
  ): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'updateTimetableSlot',
        input: {
          weekStartDate,
          weekRowId,
          weekday,
          ...(overrides.labelOverride !== undefined
            ? { labelOverride: overrides.labelOverride ?? '' }
            : {}),
          ...(overrides.timeOverride !== undefined
            ? { timeOverride: overrides.timeOverride ?? '' }
            : {}),
          ...(overrides.noPlanNeededOverride !== undefined &&
          overrides.noPlanNeededOverride !== null
            ? { noPlanNeededOverride: overrides.noPlanNeededOverride }
            : {}),
          ...(overrides.clearNoPlanNeededOverride
            ? { clearNoPlanNeededOverride: true }
            : {}),
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async setDayOff(
    weekday: number,
    isDayOff: boolean,
    reason?: string | null
  ): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'setTimetableDayOff',
        input: {
          weekStartDate,
          weekday,
          isDayOff,
          reason: isDayOff ? (reason ?? null) : null,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async toggleExtraDay(weekday: number, enabled: boolean): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'toggleTimetableExtraDay',
        input: {
          weekStartDate,
          weekday,
          enabled,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async upsertWeekRow(input: {
    rowId?: string | null;
    startTime: string;
    endTime?: string | null;
    defaultLabel?: string | null;
  }): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'upsertTimetableWeekRow',
        input: {
          weekStartDate,
          ...(input.rowId ? { rowId: input.rowId } : {}),
          startTime: input.startTime,
          endTime: input.endTime ?? null,
          defaultLabel: input.defaultLabel ?? null,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async hideWeekRow(rowId: string): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'hideTimetableWeekRow',
        input: {
          weekStartDate,
          rowId,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async restoreWeekRow(rowId: string): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'restoreTimetableWeekRow',
        input: {
          weekStartDate,
          rowId,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async reorderWeekRows(orderedRowIds: string[]): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'reorderTimetableWeekRows',
        input: {
          weekStartDate,
          orderedRowIds,
        },
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    }
  }

  async applyCurrentSchedule(): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    this.isApplyingTemplate = true;
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'applyScheduleTemplateToWeek',
        weekStartDate,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isApplyingTemplate = false;
      }
    }
  }

  async copyFromPreviousWeek(): Promise<boolean> {
    this.error = null;
    this.clearLastExport();
    this.isCopyingPreviousWeek = true;
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    try {
      await this.deps.vault.mutate({
        op: 'copyPreviousTimetableWeek',
        weekStartDate,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return false;
      }
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.error = formatError(err);
      }
      return false;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isCopyingPreviousWeek = false;
      }
    }
  }

  async exportWeekBundle(): Promise<BundleExportResult | null> {
    if (!this.week || !this.hasExportableItems || this.isExporting) {
      return null;
    }
    const generation = this.deps.getVaultGeneration();
    const weekStartDate = this.getSnapshotInputWeekStart();
    const seq = ++this.exportSeq;
    this.exportError = null;
    this.clearLastExport();
    this.isExporting = true;
    try {
      const result = await this.deps.vault.mutate({
        op: 'exportTimetableWeekBundle',
        weekStartDate,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      const revealOutcome = await this.attemptReveal(result.zipPath);
      if (
        generation === this.deps.getVaultGeneration() &&
        this.selectedWeekStart === weekStartDate &&
        seq === this.exportSeq
      ) {
        this.lastExport = result;
        this.lastExportRevealed = revealOutcome.revealed;
        if (!revealOutcome.revealed) {
          this.exportError = `Exported ${result.zipFilename}, but could not reveal it in Finder: ${revealOutcome.error}`;
        }
      }
      return result;
    } catch (err) {
      if (
        generation === this.deps.getVaultGeneration() &&
        this.selectedWeekStart === weekStartDate &&
        seq === this.exportSeq
      ) {
        this.exportError = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isExporting = false;
      }
    }
  }

  async revealLastExport(): Promise<void> {
    const target = this.lastExport;
    if (!target) {
      return;
    }
    const generation = this.deps.getVaultGeneration();
    this.exportError = null;
    const revealOutcome = await this.attemptReveal(target.zipPath);
    if (
      generation !== this.deps.getVaultGeneration() ||
      this.lastExport?.zipPath !== target.zipPath
    ) {
      return;
    }
    if (revealOutcome.revealed) {
      this.lastExportRevealed = true;
    } else {
      this.exportError = `Could not reveal ${target.zipFilename} in Finder: ${revealOutcome.error}`;
    }
  }

  async queryLibraryItems(input: TimetableLibraryInput = {}): Promise<TimetableItemTarget[]> {
    const result = await this.deps.vault.query({
      op: 'getTimetableLibraryItems',
      input,
    });
    return result.items;
  }
}
