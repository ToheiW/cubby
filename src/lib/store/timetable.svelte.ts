import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type {
  SaveScheduleTemplateInput,
  ScheduleTemplate,
  TimetableItemKind,
  TimetableItemTarget,
  TimetableLibraryInput,
  TimetableSnapshot,
  TimetableWeek,
} from '$lib/types';
import {
  createKindergartenStarterSchedule,
  formatWeekDateRange,
  getCurrentWeekStartDate,
  shiftWeekStartDate,
} from '$lib/utils/timetableDate';

export interface TimetableStoreDeps {
  vault: VaultClient;
  syncSnapshot: () => Promise<void>;
  getVaultGeneration: () => number;
}

export class TimetableStore {
  private selectedWeekStart = $state<string | null>(null);
  snapshot = $state<TimetableSnapshot | null>(null);
  scheduleModalOpen = $state(false);
  isSavingTemplate = $state(false);
  isSavingWeekNote = $state(false);
  error = $state<string | null>(null);

  activeWeekStart = $derived.by(() => this.selectedWeekStart ?? getCurrentWeekStartDate());

  template = $derived<ScheduleTemplate | null>(this.snapshot?.template ?? null);

  week = $derived<TimetableWeek | null>(this.snapshot?.week ?? null);

  displayedWeekStart = $derived.by(() => this.week?.weekStartDate ?? this.activeWeekStart);

  hasTemplateRows = $derived((this.snapshot?.template.rows.length ?? 0) > 0);

  weekDateRangeLabel = $derived(formatWeekDateRange(this.displayedWeekStart));

  isCurrentWeek = $derived(this.displayedWeekStart === getCurrentWeekStartDate());

  constructor(private readonly deps: TimetableStoreDeps) {}

  getSnapshotInputWeekStart(): string {
    if (!this.selectedWeekStart) {
      this.selectedWeekStart = getCurrentWeekStartDate();
    }
    return this.selectedWeekStart;
  }

  applySnapshot(snapshot: TimetableSnapshot | null): void {
    this.snapshot = snapshot;
    if (snapshot) {
      this.selectedWeekStart = snapshot.week.weekStartDate;
    }
  }

  reset(): void {
    this.selectedWeekStart = null;
    this.snapshot = null;
    this.scheduleModalOpen = false;
    this.isSavingTemplate = false;
    this.isSavingWeekNote = false;
    this.error = null;
  }

  clearError(): void {
    this.error = null;
  }

  openScheduleModal(): void {
    this.error = null;
    this.scheduleModalOpen = true;
  }

  closeScheduleModal(): void {
    this.scheduleModalOpen = false;
  }

  async goToWeek(weekStartIso: string): Promise<void> {
    this.error = null;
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
    itemId: string
  ): Promise<boolean> {
    this.error = null;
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

  async removePlacement(placementId: string): Promise<boolean> {
    this.error = null;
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

  async queryLibraryItems(input: TimetableLibraryInput = {}): Promise<TimetableItemTarget[]> {
    const result = await this.deps.vault.query({
      op: 'getTimetableLibraryItems',
      input,
    });
    return result.items;
  }
}
