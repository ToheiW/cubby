import {
  ClassroomMutationStore,
  type ClassroomCoordinator,
} from '$lib/store/classroomCoordinator.svelte';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  ExportSemesterPhotoReportsResult,
  PhotoReportExportScope,
  PhotoReportNotice,
  SemesterPhotoReportStatusFilter,
  SemesterPhotoReportStudentEntry,
  SemesterPhotoReportsOverview,
  StudentPhotoReportPickerDetail,
  UsedReportActivitySummary,
} from '$lib/types';

export interface PendingFourthPhotoConfirmation {
  studentId: string;
  studentName: string;
  photoId: string;
  activityId: string;
  activityName: string;
  currentCount: number;
  vaultGeneration: number;
}

export interface QuickUndoDoneState {
  studentId: string;
  studentName: string;
  semesterId: string;
  vaultGeneration: number;
}

export function matchesReportStatusFilter(
  entry: SemesterPhotoReportStudentEntry,
  filter: SemesterPhotoReportStatusFilter
): boolean {
  switch (filter) {
    case 'all':
      return true;
    case 'notReady':
      return !entry.report.isReady;
    case 'ready':
      return entry.report.isReady;
    case 'notDone':
      return !entry.report.isDone;
    case 'readyNotDone':
      return entry.report.isReady && !entry.report.isDone;
    case 'withOnePhoto':
      return entry.report.activities.some((group) => group.photoIds.length === 1);
    case 'done':
      return entry.report.isDone;
  }
}

export function resolveSmartDefaultExportScope(
  overview: SemesterPhotoReportsOverview | null
): PhotoReportExportScope {
  if (!overview) {
    return 'all';
  }
  if (overview.doneCount > 0) {
    return 'done';
  }
  if (overview.readyCount > 0) {
    return 'ready';
  }
  return 'all';
}

export class SemesterPhotoReportsStore extends ClassroomMutationStore {
  overview = $state<SemesterPhotoReportsOverview | null>(null);
  students = $state<SemesterPhotoReportStudentEntry[]>([]);
  usedActivities = $state<UsedReportActivitySummary[]>([]);
  notices = $state<PhotoReportNotice[]>([]);

  hasLoaded = $state<boolean>(false);
  isLoading = $state<boolean>(false);
  isLoadingPicker = $state<boolean>(false);

  statusFilter = $state<SemesterPhotoReportStatusFilter>('all');
  searchQuery = $state<string>('');
  usedActivitiesExpanded = $state<boolean>(false);

  // Class-Stepper Picker state
  selectedStudentId = $state<string | null>(null);
  pickerDetail = $state<StudentPhotoReportPickerDetail | null>(null);
  stepperStudentIds = $state<string[]>([]);
  quickUndoDone = $state<QuickUndoDoneState | null>(null);

  // 4th-photo confirmation modal (shared across Picker + Activity Lightbox / Grid)
  pendingFourthPhoto = $state<PendingFourthPhotoConfirmation | null>(null);
  inFlightPhotoIds = $state<Set<string>>(new Set());
  isTogglingDone = $state<boolean>(false);

  // Export Reports modal state
  exportModalOpen = $state<boolean>(false);
  exportScope = $state<PhotoReportExportScope>('done');
  exportConflict = $state<{ destinationDir: string; paths: string[] } | null>(null);
  exportResult = $state<ExportSemesterPhotoReportsResult | null>(null);
  isExporting = $state<boolean>(false);

  private overviewSeq = 0;
  private pickerSeq = 0;

  allWithSelectionsCount = $derived(
    this.students.filter((entry) => entry.report.activities.length > 0).length
  );

  filteredStudents = $derived.by(() => {
    const query = this.searchQuery.trim().toLowerCase();
    return this.students.filter((entry) => {
      if (!matchesReportStatusFilter(entry, this.statusFilter)) {
        return false;
      }
      if (!query) {
        return true;
      }
      if (entry.student.fullName.toLowerCase().includes(query)) {
        return true;
      }
      if (entry.student.shortName.toLowerCase().includes(query)) {
        return true;
      }
      return entry.student.aliases.some((alias) => alias.toLowerCase().includes(query));
    });
  });

  stepperStudents = $derived.by(() => {
    const byId = new Map(this.students.map((entry) => [entry.student.id, entry]));
    const ordered: SemesterPhotoReportStudentEntry[] = [];
    for (const id of this.stepperStudentIds) {
      const found = byId.get(id);
      if (found) {
        ordered.push(found);
      }
    }
    if (this.selectedStudentId && !ordered.some((e) => e.student.id === this.selectedStudentId)) {
      const current = byId.get(this.selectedStudentId);
      if (current) {
        ordered.unshift(current);
      }
    }
    return ordered.length > 0 ? ordered : this.students;
  });

  selectedStudentIndex = $derived.by(() => {
    if (!this.selectedStudentId) {
      return -1;
    }
    return this.stepperStudents.findIndex((entry) => entry.student.id === this.selectedStudentId);
  });

  constructor(host: ClassroomCoordinator) {
    super(host);
  }

  resetTransientState(): void {
    this.statusFilter = 'all';
    this.searchQuery = '';
    this.usedActivitiesExpanded = false;
    this.selectedStudentId = null;
    this.pickerDetail = null;
    this.stepperStudentIds = [];
    this.quickUndoDone = null;
    this.pendingFourthPhoto = null;
    this.inFlightPhotoIds = new Set();
    this.isTogglingDone = false;
    this.exportModalOpen = false;
    this.exportResult = null;
    this.exportConflict = null;
    this.isExporting = false;
    this.errorMessage = null;
  }

  resetForClassSwitch(): void {
    this.resetTransientState();
    this.overview = null;
    this.students = [];
    this.usedActivities = [];
    this.notices = [];
    this.hasLoaded = false;
  }

  reset(): void {
    this.overviewSeq += 1;
    this.pickerSeq += 1;
    this.resetForClassSwitch();
    this.isLoading = false;
    this.isLoadingPicker = false;
    this.resetMutationState();
  }

  async loadOverview(): Promise<void> {
    this.host.ensureVaultBound();
    const classId = this.host.activeClass?.id ?? null;
    if (!classId) {
      this.overview = null;
      this.students = [];
      this.usedActivities = [];
      this.notices = [];
      this.selectedStudentId = null;
      this.pickerDetail = null;
      return;
    }

    const generation = this.host.getVaultGeneration();
    const seq = ++this.overviewSeq;
    if (!this.hasLoaded) {
      this.isLoading = true;
    }

    try {
      const next = await this.host.vault.query({
        op: 'getSemesterPhotoReportsOverview',
        input: {
          classId,
          preferredSemesterId: this.host.preferredSemesterId,
        },
      });
      if (
        generation !== this.host.getVaultGeneration() ||
        seq !== this.overviewSeq ||
        this.host.activeClass?.id !== classId
      ) {
        return;
      }

      if (!structuralEqual(this.overview, next)) {
        this.overview = next;
      }
      this.host.applySemesterOverview(next.semesters, next.activeSemester);
      this.students = reconcileListByKey(this.students, next.students, (e) => e.student.id);
      this.usedActivities = reconcileListByKey(
        this.usedActivities,
        next.usedActivities,
        (u) => u.activityId
      );
      this.notices = reconcileListByKey(this.notices, next.notices, (n) => n.id);

      const resolvedSemId = next.activeSemester?.id ?? null;
      this.hasLoaded = true;

      if (this.selectedStudentId && resolvedSemId) {
        if (this.students.some((e) => e.student.id === this.selectedStudentId)) {
          await this.loadStudentPicker(this.selectedStudentId, resolvedSemId);
        } else {
          this.closeStudentPicker();
        }
      } else if (!resolvedSemId && this.selectedStudentId) {
        this.closeStudentPicker();
      }
    } catch (err) {
      if (generation === this.host.getVaultGeneration() && seq === this.overviewSeq) {
        this.errorMessage = formatError(err);
      }
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.overviewSeq) {
        this.isLoading = false;
      }
    }
  }

  async loadStudentPicker(studentId: string, semesterId: string): Promise<void> {
    const generation = this.host.getVaultGeneration();
    const seq = ++this.pickerSeq;
    const isSame =
      this.pickerDetail?.student.id === studentId &&
      this.pickerDetail?.semester.id === semesterId;
    if (!isSame) {
      this.pickerDetail = null;
      this.errorMessage = null;
      this.isLoadingPicker = true;
    }

    try {
      const detail = await this.host.vault.query({
        op: 'getStudentPhotoReportPicker',
        studentId,
        semesterId,
      });
      if (
        generation !== this.host.getVaultGeneration() ||
        seq !== this.pickerSeq ||
        this.selectedStudentId !== studentId ||
        this.host.activeSemester?.id !== semesterId
      ) {
        return;
      }
      if (!structuralEqual(this.pickerDetail, detail)) {
        this.pickerDetail = detail;
      }
    } catch (err) {
      if (generation === this.host.getVaultGeneration() && seq === this.pickerSeq) {
        this.errorMessage = formatError(err);
      }
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.pickerSeq) {
        this.isLoadingPicker = false;
      }
    }
  }

  setStatusFilter(filter: SemesterPhotoReportStatusFilter): void {
    this.statusFilter = filter;
    this.quickUndoDone = null;
  }

  setSearchQuery(query: string): void {
    this.searchQuery = query;
  }

  toggleUsedActivitiesExpanded(): void {
    this.usedActivitiesExpanded = !this.usedActivitiesExpanded;
  }

  async openStudentPicker(studentId: string): Promise<void> {
    const semId = this.host.activeSemester?.id;
    if (!semId) {
      return;
    }
    const visibleIds = this.filteredStudents.map((e) => e.student.id);
    this.stepperStudentIds = visibleIds.includes(studentId)
      ? visibleIds
      : [studentId, ...visibleIds];
    this.selectedStudentId = studentId;
    this.quickUndoDone = null;
    await this.loadStudentPicker(studentId, semId);
  }

  closeStudentPicker(): void {
    this.selectedStudentId = null;
    this.pickerDetail = null;
    this.stepperStudentIds = [];
    this.pickerSeq += 1;
  }

  async selectStepperStudent(studentId: string): Promise<void> {
    const semId = this.host.activeSemester?.id;
    if (!semId || this.selectedStudentId === studentId) {
      return;
    }
    this.selectedStudentId = studentId;
    this.quickUndoDone = null;
    await this.loadStudentPicker(studentId, semId);
  }

  async stepStudent(delta: -1 | 1): Promise<void> {
    const entries = this.stepperStudents;
    if (entries.length <= 1) {
      return;
    }
    const currentIdx = this.selectedStudentIndex;
    const baseIdx = currentIdx === -1 ? 0 : currentIdx;
    const nextIdx = (baseIdx + delta + entries.length) % entries.length;
    await this.selectStepperStudent(entries[nextIdx].student.id);
  }

  private static photoToggleKey(studentId: string, photoId: string): string {
    return `${studentId}:${photoId}`;
  }

  isPhotoToggleInFlight(studentId: string, photoId: string): boolean {
    return this.inFlightPhotoIds.has(SemesterPhotoReportsStore.photoToggleKey(studentId, photoId));
  }

  async selectPhoto(
    studentId: string,
    photoId: string,
    options?: {
      confirmFourthPhoto?: boolean;
      studentName?: string;
      activityName?: string;
    }
  ): Promise<boolean> {
    const res = await this.runMutation(async (generation) => {
      const outcome = await this.host.vault.mutate({
        op: 'selectPhotoForReport',
        input: {
          studentId,
          photoId,
          confirmFourthPhoto: options?.confirmFourthPhoto ?? false,
        },
      });
      if (generation !== this.host.getVaultGeneration()) {
        return false;
      }
      if (outcome.outcome === 'needsFourthPhotoConfirmation') {
        const activityGroup = outcome.report.activities.find(
          (g) => g.activityId === outcome.activityId
        );
        const studentName =
          options?.studentName ??
          this.students.find((e) => e.student.id === studentId)?.student.shortName ??
          'this student';
        this.pendingFourthPhoto = {
          studentId,
          studentName,
          photoId,
          activityId: outcome.activityId,
          activityName: options?.activityName ?? activityGroup?.activityName ?? 'this activity',
          currentCount: outcome.currentCount,
          vaultGeneration: generation,
        };
        return false;
      }

      if (outcome.outcome === 'selected') {
        this.quickUndoDone = null;
        await this.host.notifyReportSelectionChanged();
        if (generation !== this.host.getVaultGeneration()) {
          return false;
        }
        if (outcome.clearedDone) {
          this.host.showCaptureToast('Done sign-off cleared because selections changed.');
        }
      }
      return true;
    });
    return res === true;
  }

  async deselectPhoto(studentId: string, photoId: string): Promise<boolean> {
    const res = await this.runMutation(async (generation) => {
      const result = await this.host.vault.mutate({
        op: 'deselectPhotoForReport',
        studentId,
        photoId,
      });
      if (generation !== this.host.getVaultGeneration()) {
        return false;
      }
      if (result.removed) {
        this.quickUndoDone = null;
        await this.host.notifyReportSelectionChanged();
        if (generation !== this.host.getVaultGeneration()) {
          return false;
        }
        if (result.clearedDone) {
          this.host.showCaptureToast('Done sign-off cleared because selections changed.');
        }
      }
      return result.removed;
    });
    return res === true;
  }

  async toggleReportPhoto(
    studentId: string,
    photoId: string,
    isCurrentlySelected: boolean,
    options?: { studentName?: string; activityName?: string }
  ): Promise<boolean> {
    const key = SemesterPhotoReportsStore.photoToggleKey(studentId, photoId);
    if (this.inFlightPhotoIds.has(key)) {
      return false;
    }
    const generation = this.host.getVaultGeneration();
    const next = new Set(this.inFlightPhotoIds);
    next.add(key);
    this.inFlightPhotoIds = next;
    try {
      if (isCurrentlySelected) {
        return await this.deselectPhoto(studentId, photoId);
      }
      return await this.selectPhoto(studentId, photoId, options);
    } finally {
      if (generation === this.host.getVaultGeneration()) {
        const cleaned = new Set(this.inFlightPhotoIds);
        cleaned.delete(key);
        this.inFlightPhotoIds = cleaned;
      }
    }
  }

  async confirmFourthPhoto(): Promise<boolean> {
    const pending = this.pendingFourthPhoto;
    if (!pending) {
      return false;
    }
    this.pendingFourthPhoto = null;
    if (pending.vaultGeneration !== this.host.getVaultGeneration()) {
      return false;
    }
    return await this.selectPhoto(pending.studentId, pending.photoId, {
      confirmFourthPhoto: true,
      studentName: pending.studentName,
      activityName: pending.activityName,
    });
  }

  cancelFourthPhoto(): void {
    this.pendingFourthPhoto = null;
  }

  async setReportDone(
    studentId: string,
    semesterId: string,
    done: boolean,
    studentName?: string
  ): Promise<boolean> {
    const generation = this.host.getVaultGeneration();
    this.isTogglingDone = true;
    try {
      const res = await this.runMutation(async (mutGen) => {
        await this.host.vault.mutate({
          op: 'setPhotoReportDone',
          studentId,
          semesterId,
          done,
        });
        if (mutGen !== this.host.getVaultGeneration()) {
          return false;
        }
        await this.host.notifyReportSelectionChanged();
        if (mutGen !== this.host.getVaultGeneration()) {
          return false;
        }
        if (done) {
          const displayName =
            studentName ??
            this.students.find((e) => e.student.id === studentId)?.student.shortName ??
            'Student';
          this.quickUndoDone = {
            studentId,
            studentName: displayName,
            semesterId,
            vaultGeneration: mutGen,
          };
        } else if (this.quickUndoDone?.studentId === studentId) {
          this.quickUndoDone = null;
        }
        return true;
      });
      return res === true;
    } finally {
      if (generation === this.host.getVaultGeneration()) {
        this.isTogglingDone = false;
      }
    }
  }

  async undoQuickDone(): Promise<boolean> {
    const undo = this.quickUndoDone;
    if (!undo) {
      return false;
    }
    this.quickUndoDone = null;
    if (undo.vaultGeneration !== this.host.getVaultGeneration()) {
      return false;
    }
    return await this.setReportDone(undo.studentId, undo.semesterId, false, undo.studentName);
  }

  dismissQuickUndoBanner(): void {
    this.quickUndoDone = null;
  }

  async dismissNotice(noticeId: string): Promise<void> {
    await this.runMutation(async () => {
      await this.host.vault.mutate({
        op: 'dismissPhotoReportNotice',
        noticeId,
      });
      await this.loadOverview();
    });
  }

  async dismissAllNotices(): Promise<void> {
    await this.runMutation(async () => {
      await this.host.vault.mutate({
        op: 'dismissAllPhotoReportNotices',
      });
      await this.loadOverview();
    });
  }

  openExportModal(): void {
    this.exportScope = resolveSmartDefaultExportScope(this.overview);
    this.exportResult = null;
    this.exportConflict = null;
    this.errorMessage = null;
    this.exportModalOpen = true;
  }

  closeExportModal(): void {
    this.exportModalOpen = false;
  }

  setExportScope(scope: PhotoReportExportScope): void {
    this.exportScope = scope;
    this.exportResult = null;
    this.exportConflict = null;
  }

  async chooseFolderAndExport(replace = false): Promise<ExportSemesterPhotoReportsResult | null> {
    const generation = this.host.getVaultGeneration();
    const classId = this.host.activeClass?.id ?? null;
    const semesterId = this.host.activeSemester?.id;
    const scope = this.exportScope;
    const approved = replace ? this.exportConflict : null;
    if (!classId || !semesterId || this.isExporting || (replace && !approved)) {
      return null;
    }
    const isCurrent = () =>
      generation === this.host.getVaultGeneration() &&
      this.exportModalOpen &&
      classId === (this.host.activeClass?.id ?? null) &&
      semesterId === this.host.activeSemester?.id &&
      scope === this.exportScope;

    this.isExporting = true;
    try {
      const result = await this.runMutation(async () => {
        const destinationDir = approved?.destinationDir ?? await this.host.shell.pickFolder({
          title: 'Export Semester Photo Reports',
        });
        if (!destinationDir || !isCurrent()) return null;

        const exported = await this.host.vault.mutate({
          op: 'exportSemesterPhotoReports',
          input: {
            classId,
            semesterId,
            scope,
            destinationDir,
            approvedReplacements: approved?.paths ?? [],
          },
        });
        if (!isCurrent()) return null;
        if (exported.conflicts.length) {
          this.exportConflict = {
            destinationDir: exported.destinationDir,
            paths: exported.conflicts,
          };
          return null;
        }
        this.exportConflict = null;
        this.exportResult = exported;
        return exported;
      });
      return result;
    } finally {
      if (generation === this.host.getVaultGeneration()) {
        this.isExporting = false;
      }
    }
  }

  async revealExportInFinder(): Promise<void> {
    const result = this.exportResult;
    if (!result) {
      return;
    }
    const targetPath = result.firstCopiedPath ?? result.destinationDir;
    try {
      await this.host.shell.revealPathInFinder(targetPath);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }
}
