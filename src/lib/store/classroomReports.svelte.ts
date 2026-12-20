import type { ClassroomCoordinator } from '$lib/store/classroomCoordinator.svelte';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  CollationGroup,
  CreateCollationGroupInput,
  MonthlyReport,
  MonthlyReportDetail,
  MonthlyReportStatus,
  ReportCycleSummary,
  StartReportCycleInput,
  StartReportCycleResult,
  StudentSuggestedReportStart,
  UpdateCollationGroupInput,
  UpdateMonthlyReportInput,
} from '$lib/types';
import {
  parseReportDraftMarkdown,
  serializeReportDraftMarkdown,
  type ReportMarkdownSectionDef,
} from '$lib/utils/reportMarkdown';

export type ReportEditorViewMode = 'sections' | 'markdown';

export type ToggleDoneResult = 'updated' | 'needsEmptyConfirm' | 'noop';

function computeSectionsSignature(sections: readonly ReportMarkdownSectionDef[]): string {
  return sections.map((section) => `${section.id}:${section.name}`).join('\0');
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

  // Authoritative draft editor state (single owner across Report Studio & navigation guards)
  viewMode = $state<ReportEditorViewMode>('sections');
  sectionBodies = $state<Record<string, string>>({});
  unsectionedText = $state<string>('');
  fullMarkdown = $state<string>('');
  hasUnsavedEdits = $state<boolean>(false);
  isSavingDraft = $state<boolean>(false);
  saveFailed = $state<boolean>(false);
  recovered = $state<{ id: string; text: string } | null>(null);
  externalReportText = $state('');
  hasExternalReportUpdate = $state<boolean>(false);
  isReloadingExternal = $state<boolean>(false);

  private reportsSeq = 0;
  private reportDetailSeq = 0;
  private reportNavigation = 0;
  private draftVisit = 0;
  private pendingSave: Promise<boolean> | null = null;
  private sectionsSignature = '';

  get isReportEditorDirty(): boolean {
    return this.hasUnsavedEdits;
  }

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

  activeDetail = $derived(
    this.activeReportDetail?.report.id === this.selectedReportId ? this.activeReportDetail : null
  );

  activeReport = $derived(this.activeDetail?.report ?? null);

  activeStudent = $derived(this.activeDetail?.student ?? null);

  sectionDefs = $derived.by<ReportMarkdownSectionDef[]>(() =>
    (this.activeDetail?.sections ?? []).map((entry) => ({
      id: entry.section.id,
      name: entry.section.name,
    }))
  );

  currentDraftMarkdown = $derived.by(() => {
    if (this.viewMode === 'markdown') {
      return this.fullMarkdown;
    }
    return serializeReportDraftMarkdown(
      {
        sectionBodies: this.sectionBodies,
        unsectionedText: this.unsectionedText,
      },
      this.sectionDefs
    );
  });

  constructor(private readonly host: ClassroomCoordinator) {}

  private hydrateBuffer(
    draftText: string,
    sections: readonly ReportMarkdownSectionDef[],
    options: { resetVisit: boolean; clearRecovered: boolean }
  ): void {
    if (options.resetVisit) {
      this.draftVisit += 1;
    }
    const parsed = parseReportDraftMarkdown(draftText, sections);
    this.sectionBodies = parsed.sectionBodies;
    this.unsectionedText = parsed.unsectionedText;
    this.fullMarkdown = draftText;
    this.sectionsSignature = computeSectionsSignature(sections);
    this.hasUnsavedEdits = false;
    this.hasExternalReportUpdate = false;
    this.saveFailed = false;
    if (options.clearRecovered) {
      this.recovered = null;
    }
  }

  private clearBuffer(options?: { resetVisit?: boolean }): void {
    if (options?.resetVisit !== false) {
      this.draftVisit += 1;
    }
    this.sectionBodies = {};
    this.unsectionedText = '';
    this.fullMarkdown = '';
    this.sectionsSignature = '';
    this.hasUnsavedEdits = false;
    this.hasExternalReportUpdate = false;
    this.externalReportText = '';
    this.saveFailed = false;
    this.recovered = null;
  }

  private markDirty(): void {
    if (!this.activeReport) {
      return;
    }
    this.hasUnsavedEdits = true;
  }

  setSectionBody(sectionId: string, value: string): void {
    if (!this.activeReport) {
      return;
    }
    this.sectionBodies = {
      ...this.sectionBodies,
      [sectionId]: value,
    };
    this.markDirty();
  }

  setUnsectionedText(value: string): void {
    if (!this.activeReport) {
      return;
    }
    this.unsectionedText = value;
    this.markDirty();
  }

  setFullMarkdown(value: string): void {
    if (!this.activeReport) {
      return;
    }
    this.fullMarkdown = value;
    this.markDirty();
  }

  switchViewMode(nextMode: ReportEditorViewMode): void {
    if (this.viewMode === nextMode) {
      return;
    }
    if (nextMode === 'markdown') {
      this.fullMarkdown = serializeReportDraftMarkdown(
        {
          sectionBodies: this.sectionBodies,
          unsectionedText: this.unsectionedText,
        },
        this.sectionDefs
      );
    } else {
      const parsed = parseReportDraftMarkdown(this.fullMarkdown, this.sectionDefs);
      this.sectionBodies = parsed.sectionBodies;
      this.unsectionedText = parsed.unsectionedText;
    }
    this.viewMode = nextMode;
  }

  saveDraft(explicitStatus?: MonthlyReportStatus): Promise<boolean> {
    if (!this.pendingSave) {
      const save: Promise<boolean> = this.persistDraft(explicitStatus).finally(() => {
        if (this.pendingSave === save) {
          this.pendingSave = null;
        }
      });
      this.pendingSave = save;
      return save;
    }
    if (explicitStatus === undefined) {
      return this.pendingSave;
    }
    const previousSave = this.pendingSave;
    const reportId = this.activeReport?.id;
    const visit = this.draftVisit;
    const vaultGeneration = this.host.getVaultGeneration();
    const followUp: Promise<boolean> = previousSave
      .then((firstOk) => {
        const failed = !firstOk && this.saveFailed;
        if (
          failed ||
          reportId === undefined ||
          this.activeReport?.id !== reportId ||
          this.draftVisit !== visit ||
          this.host.getVaultGeneration() !== vaultGeneration ||
          this.activeReport?.status === explicitStatus
        ) {
          return firstOk;
        }
        return this.persistDraft(explicitStatus);
      })
      .finally(() => {
        if (this.pendingSave === followUp) {
          this.pendingSave = null;
        }
      });
    this.pendingSave = followUp;
    return followUp;
  }

  private async persistDraft(explicitStatus?: MonthlyReportStatus): Promise<boolean> {
    const currentVisit = this.draftVisit;
    this.saveFailed = false;
    const report = this.activeReport;
    if (!report) {
      return false;
    }
    const savedReportId = report.id;
    const vaultGeneration = this.host.getVaultGeneration();
    const nextDraft = this.currentDraftMarkdown;
    const nextStatus: MonthlyReportStatus =
      explicitStatus ??
      (report.status === 'todo' && nextDraft.trim().length > 0 ? 'draft' : report.status);

    this.isSavingDraft = true;
    try {
      const updated = await this.updateMonthlyReport({
        id: savedReportId,
        draftText: nextDraft,
        teacherEdited: true,
        status: nextStatus,
      });
      if (
        currentVisit === this.draftVisit &&
        updated &&
        this.host.getVaultGeneration() === vaultGeneration &&
        this.activeReport?.id === savedReportId
      ) {
        if (this.currentDraftMarkdown === nextDraft) {
          this.hasUnsavedEdits = false;
          this.hasExternalReportUpdate = false;
        }
        return !this.hasUnsavedEdits;
      }
      if (currentVisit === this.draftVisit && this.host.getVaultGeneration() === vaultGeneration) {
        this.saveFailed = true;
      }
      return false;
    } finally {
      if (currentVisit === this.draftVisit && this.host.getVaultGeneration() === vaultGeneration) {
        this.isSavingDraft = false;
      }
    }
  }

  async flushReportDraft(): Promise<boolean> {
    const navigation = ++this.reportNavigation;
    const generation = this.host.getVaultGeneration();
    const saved = !this.hasUnsavedEdits || (await this.saveDraft());
    return Boolean(
      saved &&
        navigation === this.reportNavigation &&
        generation === this.host.getVaultGeneration() &&
        !this.hasUnsavedEdits
    );
  }

  async toggleDoneStatus(options?: { confirmEmpty?: boolean }): Promise<ToggleDoneResult> {
    const report = this.activeReport;
    if (!report) {
      return 'noop';
    }
    if (report.status === 'done') {
      const reopenedStatus: MonthlyReportStatus =
        this.currentDraftMarkdown.trim().length > 0 ? 'draft' : 'todo';
      if (this.hasUnsavedEdits) {
        const ok = await this.saveDraft(reopenedStatus);
        return ok ? 'updated' : 'noop';
      }
      const updated = await this.updateMonthlyReport({
        id: report.id,
        status: reopenedStatus,
      });
      return updated ? 'updated' : 'noop';
    }

    if (!this.currentDraftMarkdown.trim() && !options?.confirmEmpty) {
      return 'needsEmptyConfirm';
    }
    if (this.hasUnsavedEdits) {
      const ok = await this.saveDraft('done');
      return ok ? 'updated' : 'noop';
    }
    const updated = await this.updateMonthlyReport({
      id: report.id,
      status: 'done',
    });
    return updated ? 'updated' : 'noop';
  }

  resetForClassSwitch(): void {
    this.selectedCycleKey = null;
    this.selectedReportId = null;
    this.activeReportDetail = null;
    this.clearBuffer();
  }

  clearForNoActiveClass(): void {
    this.reportCycles = [];
    this.suggestedReportStarts = [];
    this.selectedCycleKey = null;
    this.selectedReportId = null;
    this.activeReportDetail = null;
    this.clearBuffer();
  }

  dismissExternalReportUpdate(): void {
    this.hasExternalReportUpdate = false;
  }

  dismissRecoveredDraft(): void {
    this.recovered = null;
  }

  async reloadExternal(): Promise<void> {
    const report = this.activeReport;
    if (!report) {
      return;
    }
    const recoverySnapshot = { id: report.id, text: this.currentDraftMarkdown };
    this.isReloadingExternal = true;
    try {
      const loaded = await this.loadReportDetail(report.id, {
        forceResetBuffer: true,
        clearRecovered: false,
      });
      if (loaded && this.activeReport?.id === report.id) {
        this.recovered = recoverySnapshot;
      }
    } finally {
      this.isReloadingExternal = false;
    }
  }

  restoreDraft(): void {
    const current = this.recovered;
    const report = this.activeReport;
    if (!current || !report || current.id !== report.id) {
      return;
    }
    const displaced = this.hasUnsavedEdits
      ? { id: current.id, text: this.currentDraftMarkdown }
      : null;
    this.hydrateBuffer(current.text, this.sectionDefs, {
      resetVisit: false,
      clearRecovered: false,
    });
    this.markDirty();
    this.recovered = displaced;
  }

  async loadReportCycles(options?: {
    external?: boolean;
    preferredCycleKey?: string | null;
    preferredReportId?: string | null;
  }): Promise<void> {
    const activeClass = this.host.activeClass;
    if (!activeClass) {
      this.clearForNoActiveClass();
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
        this.host.activeClass?.id !== classId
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
        this.clearBuffer();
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
    options?: { external?: boolean; forceResetBuffer?: boolean; clearRecovered?: boolean }
  ): Promise<boolean> {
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
        return false;
      }

      // Dirty-safe external refresh: never clobber unsaved keystrokes while dirty!
      if (
        options?.external &&
        !options.forceResetBuffer &&
        isSameReport &&
        this.hasUnsavedEdits
      ) {
        if (!structuralEqual(this.activeReportDetail, detail)) {
          this.externalReportText = detail.report.draftText;
          this.hasExternalReportUpdate = true;
        }
        return true;
      }

      const prevDetail = this.activeReportDetail;
      const prevDraftText = prevDetail?.report.draftText ?? null;
      const nextSectionDefs = detail.sections.map((entry) => ({
        id: entry.section.id,
        name: entry.section.name,
      }));
      const serverDraftChanged = prevDraftText !== detail.report.draftText;
      const sectionsChanged = computeSectionsSignature(nextSectionDefs) !== this.sectionsSignature;

      if (!structuralEqual(this.activeReportDetail, detail)) {
        this.activeReportDetail = detail;
      }

      if (options?.forceResetBuffer || !isSameReport) {
        this.hydrateBuffer(detail.report.draftText, nextSectionDefs, {
          resetVisit: !isSameReport || Boolean(options?.forceResetBuffer),
          clearRecovered: options?.clearRecovered ?? !isSameReport,
        });
      } else if (!this.hasUnsavedEdits && (serverDraftChanged || sectionsChanged)) {
        this.hydrateBuffer(detail.report.draftText, nextSectionDefs, {
          resetVisit: false,
          clearRecovered: false,
        });
      } else if (options?.external && !structuralEqual(prevDetail, detail)) {
        this.hasExternalReportUpdate = false;
      }
      return true;
    } catch (err) {
      if (generation !== this.host.getVaultGeneration() || seq !== this.reportDetailSeq) {
        return false;
      }
      this.host.setErrorMessage(formatError(err));
      return false;
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.reportDetailSeq) {
        this.isLoadingReportDetail = false;
      }
    }
  }

  async selectReportCycle(cycleKey: string): Promise<boolean> {
    const cycle = this.reportCycles.find((item) => item.cycleKey === cycleKey);
    if (!cycle) {
      return false;
    }
    if (
      cycle.cycleKey === this.selectedCycleKey &&
      this.selectedReportId !== null &&
      this.activeReportDetail?.report.id === this.selectedReportId
    ) {
      return true;
    }
    if (this.hasUnsavedEdits && !(await this.flushReportDraft())) {
      return false;
    }
    this.selectedCycleKey = cycle.cycleKey;
    const firstEntry = cycle.entries[0] ?? null;
    this.selectedReportId = firstEntry?.reportId ?? null;
    this.clearBuffer();
    if (firstEntry) {
      return this.loadReportDetail(firstEntry.reportId, {
        forceResetBuffer: true,
        clearRecovered: true,
      });
    }
    this.activeReportDetail = null;
    return true;
  }

  async selectReport(reportId: string): Promise<boolean> {
    if (this.selectedReportId === reportId && this.activeReportDetail?.report.id === reportId) {
      return true;
    }
    if (this.hasUnsavedEdits && !(await this.flushReportDraft())) {
      return false;
    }
    this.selectedReportId = reportId;
    this.clearBuffer();
    return this.loadReportDetail(reportId, {
      forceResetBuffer: true,
      clearRecovered: true,
    });
  }

  async stepReport(delta: -1 | 1): Promise<boolean> {
    const entries = this.selectedCycleEntries;
    if (entries.length <= 1) {
      return false;
    }
    const current = this.selectedReportIndex;
    const baseIndex = current === -1 ? 0 : current;
    const nextIndex = (baseIndex + delta + entries.length) % entries.length;
    return this.selectReport(entries[nextIndex].reportId);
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
        this.host.activeClass?.id !== input.classId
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
      this.activeReportDetail = null;
      this.clearBuffer();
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

  async updateMonthlyReport(input: UpdateMonthlyReportInput): Promise<MonthlyReport | null> {
    const affectsWindowCounts =
      input.periodStart !== undefined ||
      input.periodEnd !== undefined ||
      input.status !== undefined;
    return this.runReportMutation(
      () =>
        this.host.vault.mutate({
          op: 'updateMonthlyReport',
          input,
        }),
      { refreshWorkspace: affectsWindowCounts }
    );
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
    this.reportNavigation += 1;
    this.pendingSave = null;
    this.pendingReportStudentId = null;
    this.reportCycles = [];
    this.suggestedReportStarts = [];
    this.selectedCycleKey = null;
    this.selectedReportId = null;
    this.activeReportDetail = null;
    this.hasLoadedReports = false;
    this.isLoadingReports = false;
    this.isLoadingReportDetail = false;
    this.isSavingDraft = false;
    this.isReloadingExternal = false;
    this.viewMode = 'sections';
    this.clearBuffer();
  }
}
