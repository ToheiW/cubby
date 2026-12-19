import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  Class,
  CollationGroup,
  CreateCollationGroupInput,
  MonthlyReport,
  MonthlyReportDetail,
  ReportCycleSummary,
  StartReportCycleInput,
  StartReportCycleResult,
  StudentSuggestedReportStart,
  UpdateCollationGroupInput,
  UpdateMonthlyReportInput,
} from '$lib/types';

export interface ClassroomReportsHost {
  vault: VaultClient;
  getVaultGeneration: () => number;
  getActiveClass: () => Class | null;
  setErrorMessage: (message: string | null) => void;
  runMutation: <T>(fn: () => Promise<T>) => Promise<T | null>;
  runTrackedMutation: <T>(
    fn: () => Promise<T>,
    afterMutate: () => Promise<void>
  ) => Promise<T | null>;
}

export class ClassroomReportsController {
  pendingReportStudentId = $state<string | null>(null);

  reportCycles = $state<ReportCycleSummary[]>([]);
  suggestedReportStarts = $state<StudentSuggestedReportStart[]>([]);
  selectedCycleKey = $state<string | null>(null);
  selectedReportId = $state<string | null>(null);
  activeReportDetail = $state<MonthlyReportDetail | null>(null);
  hasLoadedReports = $state<boolean>(false);
  isLoadingReports = $state<boolean>(false);
  isLoadingReportDetail = $state<boolean>(false);
  isReportEditorDirty = $state<boolean>(false);
  externalReportText = $state('');
  hasExternalReportUpdate = $state<boolean>(false);
  reportReloadSeq = $state<number>(0);

  private reportsSeq = 0;
  private reportDetailSeq = 0;
  private reportDraftFlusher: (() => Promise<boolean>) | null = null;
  private reportNavigation = 0;

  selectedReportCycle = $derived.by(() => {
    if (this.reportCycles.length === 0) {
      return null;
    }
    if (this.selectedCycleKey) {
      const found = this.reportCycles.find((cycle) => cycle.cycleKey === this.selectedCycleKey);
      if (found) {
        return found;
      }
    }
    return this.reportCycles[0];
  });

  selectedCycleEntries = $derived(this.selectedReportCycle?.entries ?? []);

  selectedReportIndex = $derived.by(() => {
    if (!this.selectedReportId) {
      return -1;
    }
    return this.selectedCycleEntries.findIndex((entry) => entry.reportId === this.selectedReportId);
  });

  constructor(private readonly host: ClassroomReportsHost) {}

  registerReportDraftFlusher(flusher: (() => Promise<boolean>) | null): void {
    this.reportDraftFlusher = flusher;
  }

  async flushReportDraft(): Promise<boolean> {
    const navigation = ++this.reportNavigation;
    const generation = this.host.getVaultGeneration();
    const saved = !this.isReportEditorDirty || (await this.reportDraftFlusher?.());
    return Boolean(
      saved &&
        navigation === this.reportNavigation &&
        generation === this.host.getVaultGeneration() &&
        !this.isReportEditorDirty
    );
  }

  resetForClassSwitch(): void {
    this.selectedCycleKey = null;
    this.selectedReportId = null;
    this.activeReportDetail = null;
    this.isReportEditorDirty = false;
    this.hasExternalReportUpdate = false;
  }

  clearForNoActiveClass(): void {
    this.reportCycles = [];
    this.suggestedReportStarts = [];
    this.selectedCycleKey = null;
    this.selectedReportId = null;
    this.activeReportDetail = null;
    this.isReportEditorDirty = false;
    this.hasExternalReportUpdate = false;
  }

  setReportEditorDirty(dirty: boolean): void {
    this.isReportEditorDirty = dirty;
    if (!dirty) {
      this.hasExternalReportUpdate = false;
    }
  }

  dismissExternalReportUpdate(): void {
    this.hasExternalReportUpdate = false;
  }

  async loadReportCycles(options?: {
    external?: boolean;
    preferredCycleKey?: string | null;
    preferredReportId?: string | null;
  }): Promise<void> {
    const activeClass = this.host.getActiveClass();
    if (!activeClass) {
      this.reportCycles = [];
      this.suggestedReportStarts = [];
      this.selectedCycleKey = null;
      this.selectedReportId = null;
      this.activeReportDetail = null;
      return;
    }

    const generation = this.host.getVaultGeneration();
    const seq = ++this.reportsSeq;
    const classId = activeClass.id;
    if (!this.hasLoadedReports) {
      this.isLoadingReports = true;
    }

    try {
      const response = await this.host.vault.query({
        op: 'listReportCycles',
        classId,
      });
      if (
        generation !== this.host.getVaultGeneration() ||
        seq !== this.reportsSeq ||
        this.host.getActiveClass()?.id !== classId
      ) {
        return;
      }

      this.reportCycles = reconcileListByKey(
        this.reportCycles,
        response.cycles,
        (cycle) => cycle.cycleKey
      );
      this.suggestedReportStarts = reconcileListByKey(
        this.suggestedReportStarts,
        response.suggestedStudentStarts,
        (entry) => entry.studentId
      );
      this.hasLoadedReports = true;

      // Resolve selected cycle + report (honoring pendingReportStudentId from Student Peek)
      let nextCycleKey = options?.preferredCycleKey ?? this.selectedCycleKey;
      let nextReportId = options?.preferredReportId ?? this.selectedReportId;

      if (this.pendingReportStudentId) {
        const targetStudentId = this.pendingReportStudentId;
        this.pendingReportStudentId = null;
        for (const cycle of this.reportCycles) {
          const match = cycle.entries.find((e) => e.studentId === targetStudentId);
          if (match) {
            nextCycleKey = cycle.cycleKey;
            nextReportId = match.reportId;
            break;
          }
        }
      }

      const resolvedCycle =
        this.reportCycles.find((cycle) => cycle.cycleKey === nextCycleKey) ??
        this.reportCycles[0] ??
        null;
      this.selectedCycleKey = resolvedCycle?.cycleKey ?? null;

      if (!resolvedCycle || resolvedCycle.entries.length === 0) {
        this.selectedReportId = null;
        this.activeReportDetail = null;
        this.isReportEditorDirty = false;
        this.hasExternalReportUpdate = false;
      } else {
        const matchedEntry =
          resolvedCycle.entries.find((entry) => entry.reportId === nextReportId) ??
          resolvedCycle.entries[0];
        this.selectedReportId = matchedEntry.reportId;
        await this.loadReportDetail(matchedEntry.reportId, {
          external: options?.external,
        });
      }
    } catch (err) {
      if (generation !== this.host.getVaultGeneration() || seq !== this.reportsSeq) {
        return;
      }
      this.host.setErrorMessage(formatError(err));
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.reportsSeq) {
        this.isLoadingReports = false;
      }
    }
  }

  async loadReportDetail(
    reportId: string,
    options?: { external?: boolean; forceResetBuffer?: boolean }
  ): Promise<void> {
    const generation = this.host.getVaultGeneration();
    const seq = ++this.reportDetailSeq;
    const isSameReport = this.activeReportDetail?.report.id === reportId;
    if (!isSameReport) {
      this.isLoadingReportDetail = true;
    }

    try {
      const detail = await this.host.vault.query({
        op: 'getMonthlyReportDetail',
        reportId,
      });
      if (
        generation !== this.host.getVaultGeneration() ||
        seq !== this.reportDetailSeq ||
        this.selectedReportId !== reportId
      ) {
        return;
      }

      // Dirty-safe external refresh: never clobber unsaved keystrokes while dirty!
      if (
        options?.external &&
        !options.forceResetBuffer &&
        isSameReport &&
        this.isReportEditorDirty
      ) {
        if (!structuralEqual(this.activeReportDetail, detail)) {
          this.externalReportText = detail.report.draftText;
          this.hasExternalReportUpdate = true;
        }
        return;
      }

      const prevDetail = this.activeReportDetail;
      if (!structuralEqual(this.activeReportDetail, detail)) {
        this.activeReportDetail = detail;
      }
      if (options?.forceResetBuffer) {
        this.isReportEditorDirty = false;
        this.hasExternalReportUpdate = false;
        this.reportReloadSeq += 1;
      } else if (!isSameReport) {
        this.isReportEditorDirty = false;
        this.hasExternalReportUpdate = false;
      } else if (options?.external && !structuralEqual(prevDetail, detail)) {
        this.hasExternalReportUpdate = false;
      }
    } catch (err) {
      if (generation !== this.host.getVaultGeneration() || seq !== this.reportDetailSeq) {
        return;
      }
      this.host.setErrorMessage(formatError(err));
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.reportDetailSeq) {
        this.isLoadingReportDetail = false;
      }
    }
  }

  async reloadActiveReportFromExternal(): Promise<void> {
    if (!this.selectedReportId) {
      return;
    }
    await this.loadReportDetail(this.selectedReportId, { forceResetBuffer: true });
  }

  async selectReportCycle(cycleKey: string): Promise<void> {
    const cycle = this.reportCycles.find((item) => item.cycleKey === cycleKey);
    if (!cycle) {
      return;
    }
    this.selectedCycleKey = cycle.cycleKey;
    const firstEntry = cycle.entries[0] ?? null;
    this.selectedReportId = firstEntry?.reportId ?? null;
    this.isReportEditorDirty = false;
    this.hasExternalReportUpdate = false;
    if (firstEntry) {
      await this.loadReportDetail(firstEntry.reportId, { forceResetBuffer: true });
    } else {
      this.activeReportDetail = null;
    }
  }

  async selectReport(reportId: string): Promise<void> {
    if (this.selectedReportId === reportId && this.activeReportDetail?.report.id === reportId) {
      return;
    }
    this.selectedReportId = reportId;
    this.isReportEditorDirty = false;
    this.hasExternalReportUpdate = false;
    await this.loadReportDetail(reportId, { forceResetBuffer: true });
  }

  async stepReport(delta: -1 | 1): Promise<void> {
    const entries = this.selectedCycleEntries;
    if (entries.length === 0) {
      return;
    }
    const current = this.selectedReportIndex;
    const baseIndex = current === -1 ? 0 : current;
    const nextIndex = (baseIndex + delta + entries.length) % entries.length;
    await this.selectReport(entries[nextIndex].reportId);
  }

  async startReportCycle(input: StartReportCycleInput): Promise<StartReportCycleResult | null> {
    return this.host.runMutation(async () => {
      const generation = this.host.getVaultGeneration();
      const result = await this.host.vault.mutate({
        op: 'startReportCycle',
        input,
      });
      if (
        generation !== this.host.getVaultGeneration() ||
        this.host.getActiveClass()?.id !== input.classId
      ) {
        return result;
      }
      this.selectedCycleKey = result.cycleKey;
      const preferredReport =
        result.reports.find(
          (r) =>
            (r.periodLabel && `label:${r.periodLabel.trim().toLowerCase()}` === result.cycleKey) ||
            `end:${r.periodEnd}` === result.cycleKey
        ) ?? result.reports[0];
      this.selectedReportId = preferredReport?.id ?? null;
      this.isReportEditorDirty = false;
      this.hasExternalReportUpdate = false;
      this.reportReloadSeq += 1;
      return result;
    });
  }

  private async runReportMutation<T>(
    fn: () => Promise<T>,
    options?: { refreshWorkspace?: boolean }
  ): Promise<T | null> {
    if (options?.refreshWorkspace) {
      return this.host.runMutation(fn);
    }
    return this.host.runTrackedMutation(fn, () => this.loadReportCycles());
  }

  async updateMonthlyReport(
    input: UpdateMonthlyReportInput,
    options?: { resetBuffer?: boolean }
  ): Promise<MonthlyReport | null> {
    const affectsWindowCounts =
      input.periodStart !== undefined ||
      input.periodEnd !== undefined ||
      input.status !== undefined;
    const updated = await this.runReportMutation(
      () =>
        this.host.vault.mutate({
          op: 'updateMonthlyReport',
          input,
        }),
      { refreshWorkspace: affectsWindowCounts }
    );
    if (updated && options?.resetBuffer) {
      this.isReportEditorDirty = false;
      this.hasExternalReportUpdate = false;
      this.reportReloadSeq += 1;
    }
    return updated;
  }

  async toggleCiteObservation(
    reportId: string,
    observationId: string
  ): Promise<MonthlyReport | null> {
    const currentDetail = this.activeReportDetail;
    if (!currentDetail || currentDetail.report.id !== reportId) {
      return null;
    }
    const existing = currentDetail.report.usedObservationIds;
    const nextUsed = existing.includes(observationId)
      ? existing.filter((id) => id !== observationId)
      : [...existing, observationId];
    return this.updateMonthlyReport({
      id: reportId,
      usedObservationIds: nextUsed,
    });
  }

  async createCollationGroup(input: CreateCollationGroupInput): Promise<CollationGroup | null> {
    return this.runReportMutation(() =>
      this.host.vault.mutate({
        op: 'createCollationGroup',
        input,
      })
    );
  }

  async updateCollationGroup(input: UpdateCollationGroupInput): Promise<CollationGroup | null> {
    return this.runReportMutation(() =>
      this.host.vault.mutate({
        op: 'updateCollationGroup',
        input,
      })
    );
  }

  async deleteCollationGroup(groupId: string): Promise<boolean> {
    const result = await this.runReportMutation(async () => {
      await this.host.vault.mutate({
        op: 'deleteCollationGroup',
        groupId,
      });
      return true;
    });
    return result === true;
  }

  async setCollationObservationOverride(
    monthlyReportId: string,
    observationId: string,
    unfolded: boolean
  ): Promise<boolean> {
    const result = await this.runReportMutation(async () => {
      await this.host.vault.mutate({
        op: 'setCollationObservationOverride',
        monthlyReportId,
        observationId,
        unfolded,
      });
      return true;
    });
    return result === true;
  }

  reset(): void {
    this.reportsSeq += 1;
    this.reportDetailSeq += 1;
    this.pendingReportStudentId = null;
    this.reportCycles = [];
    this.suggestedReportStarts = [];
    this.selectedCycleKey = null;
    this.selectedReportId = null;
    this.activeReportDetail = null;
    this.hasLoadedReports = false;
    this.isLoadingReports = false;
    this.isLoadingReportDetail = false;
    this.isReportEditorDirty = false;
    this.hasExternalReportUpdate = false;
    this.reportReloadSeq = 0;
    this.reportDraftFlusher = null;
    this.externalReportText = '';
  }
}
