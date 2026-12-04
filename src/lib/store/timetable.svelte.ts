import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type {
  BundleExportResult,
  BundleSizeEstimate,
  BundleSizeTier,
  SaveScheduleTemplateInput,
  ScheduleTemplate,
  TimetableItemKind,
  TimetableItemTarget,
  TimetableLibraryInput,
  TimetablePlacedItem,
  TimetablePlacementDestination,
  TimetableSnapshot,
  TimetableWeek,
} from '$lib/types';
import { emptyBundleEstimate, getBundleSizeTier } from '$lib/utils/bundleTier';
import {
  createKindergartenStarterSchedule,
  formatWeekDateRange,
  getCurrentWeekStartDate,
  shiftWeekStartDate,
} from '$lib/utils/timetableDate';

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
  private exportSeq = 0;
  snapshot = $state<TimetableSnapshot | null>(null);
  snapshotRevision = $state(0);
  scheduleModalOpen = $state(false);
  libraryDrawerOpen = $state(false);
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

  weekDateRangeLabel = $derived(formatWeekDateRange(this.displayedWeekStart));

  isCurrentWeek = $derived(this.displayedWeekStart === getCurrentWeekStartDate());

  bundleEstimate = $derived<BundleSizeEstimate>(
    this.snapshot?.bundleEstimate ?? emptyBundleEstimate()
  );

  excludedInactiveItemCount = $derived<number>(this.snapshot?.excludedInactiveItemCount ?? 0);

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

  constructor(private readonly deps: TimetableStoreDeps) {}

  getSnapshotInputWeekStart(): string {
    if (!this.selectedWeekStart) {
      this.selectedWeekStart = getCurrentWeekStartDate();
    }
    return this.selectedWeekStart;
  }

  applySnapshot(snapshot: TimetableSnapshot | null): void {
    this.snapshot = snapshot;
    this.snapshotRevision += 1;
    if (snapshot) {
      this.selectedWeekStart = snapshot.week.weekStartDate;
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
    this.exportSeq += 1;
    this.snapshot = null;
    this.snapshotRevision = 0;
    this.scheduleModalOpen = false;
    this.libraryDrawerOpen = false;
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
    this.libraryDrawerOpen = !this.libraryDrawerOpen;
  }

  closeLibraryDrawer(): void {
    this.libraryDrawerOpen = false;
  }

  async goToWeek(weekStartIso: string): Promise<void> {
    this.exportSeq += 1;
    this.error = null;
    this.exportError = null;
    this.clearLastExport();
    this.selectedWeekStart = weekStartIso;
    await this.deps.syncSnapshot();
  }

  async goToPreviousWeek(): Promise<void> {
    await this.goToWeek(shiftWeekStartDate(this.activeWeekStart, -1));
  }

  async goToNextWeek(): Promise<void> {
    await this.goToWeek(shiftWeekStartDate(this.activeWeekStart, 1));
  }

  async goToToday(): Promise<void> {
    await this.goToWeek(getCurrentWeekStartDate());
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
