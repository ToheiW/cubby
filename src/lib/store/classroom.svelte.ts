import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { ClassroomDailyLogController } from '$lib/store/classroomDailyLog.svelte';
import { ClassroomPhotosStore } from '$lib/store/classroomPhotos.svelte';
import { ClassroomReportsController } from '$lib/store/classroomReports.svelte';
import { ClassroomStorageStore } from '$lib/store/classroomStorage.svelte';
import { SemesterPhotoReportsStore } from '$lib/store/semesterPhotoReports.svelte';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  Class,
  ClassPulse,
  ClassroomReportsSubTab,
  ClassroomTab,
  CollationGroup,
  CommitEnrolmentFaceReferenceResult,
  CoverageRadarFilter,
  CoverageRadarWindow,
  CreateClassInput,
  CreateClassWithStudentsInput,
  CreateCollationGroupInput,
  CreateLearningDomainInput,
  CreateObservationInput,
  CreateReportSectionInput,
  CreateStudentInput,
  CreateUnsortedNoteInput,
  DetectedLegacySources,
  EnrolmentImageInspection,
  ForgetFaceDataResult,
  LearningDomain,
  LegacyImportInput,
  LegacyImportPreview,
  LegacyImportResult,
  ManageClassTab,
  MonthlyReport,
  MonthlyReportDetail,
  Observation,
  OpenClassCoverageRadar,
  QuickCaptureAnalysis,
  ReportCycleSummary,
  ReportSection,
  StartReportCycleInput,
  StartReportCycleResult,
  Student,
  StudentFaceReferenceCount,
  StudentInspectorDetail,
  StudentPeekDetail,
  StudentSuggestedReportStart,
  StudentWindowCount,
  TriageObservationDraft,
  UnsortedNote,
  UpdateClassInput,
  UpdateCollationGroupInput,
  UpdateLearningDomainInput,
  UpdateMonthlyReportInput,
  UpdateObservationInput,
  UpdateReportSectionInput,
  UpdateStudentInput,
  UpsertClassPulseInput,
} from '$lib/types';

export interface ClassroomStoreDeps {
  vault: VaultClient;
  shell: DesktopShellAdapter;
  getVaultPath: () => string | null;
  getVaultGeneration: () => number;
  isClassroomNavActive: () => boolean;
  syncSnapshot: () => Promise<void>;
}

const ACTIVE_CLASS_STORAGE_PREFIX = 'cubby:classroom-active-class:';

function readPreferredClassId(vaultPath: string | null): string | null {
  if (!vaultPath || typeof localStorage === 'undefined') {
    return null;
  }
  try {
    const raw = localStorage.getItem(`${ACTIVE_CLASS_STORAGE_PREFIX}${vaultPath}`);
    return raw && raw.trim().length > 0 ? raw.trim() : null;
  } catch {
    return null;
  }
}

function writePreferredClassId(vaultPath: string | null, classId: string | null): void {
  if (!vaultPath || typeof localStorage === 'undefined') {
    return;
  }
  const key = `${ACTIVE_CLASS_STORAGE_PREFIX}${vaultPath}`;
  try {
    if (classId) {
      localStorage.setItem(key, classId);
    } else {
      localStorage.removeItem(key);
    }
  } catch {
    // Ignore storage quota / private mode failures
  }
}

export class ClassroomStore {
  activeTab = $state<ClassroomTab>('dailyLog');
  reportsSubTab = $state<ClassroomReportsSubTab>('monthlyNarrative');
  classes = $state<Class[]>([]);
  activeClass = $state<Class | null>(null);
  preferredClassId = $state<string | null>(null);
  students = $state<Student[]>([]);
  studentWindowCounts = $state<StudentWindowCount[]>([]);
  studentFaceReferenceCounts = $state<StudentFaceReferenceCount[]>([]);
  learningDomains = $state<LearningDomain[]>([]);
  reportSections = $state<ReportSection[]>([]);
  unsortedNotesCount = $state<number>(0);
  sidebarUnsortedNotesCount = $state<number>(0);
  classPulse = $state<ClassPulse | null>(null);

  showArchivedStudents = $state<boolean>(false);
  studentSearchQuery = $state<string>('');
  inspectedStudentId = $state<string | null>(null);
  inspectedStudentDetail = $state<StudentInspectorDetail | null>(null);
  manageClassTab = $state<ManageClassTab | null>(null);
  captureToastMessage = $state<string | null>(null);

  hasLoaded = $state<boolean>(false);
  isLoading = $state<boolean>(false);
  isLoadingInspector = $state<boolean>(false);
  private mutatingCount = $state<number>(0);
  isMutating = $derived(this.mutatingCount > 0);
  errorMessage = $state<string | null>(null);

  private loadSeq = 0;
  private inspectorSeq = 0;
  private toastTimer: ReturnType<typeof setTimeout> | null = null;
  private boundVaultPath: string | null = null;
  private suppressNextSnapshotReload = false;

  activeClasses = $derived(this.classes.filter((c) => !c.archived));
  archivedClasses = $derived(this.classes.filter((c) => c.archived));
  hasMultipleActiveClasses = $derived(this.activeClasses.length > 1);

  activeStudents = $derived(this.students.filter((s) => s.active));
  archivedStudents = $derived(this.students.filter((s) => !s.active));

  visibleStudents = $derived.by(() => {
    const base = this.showArchivedStudents ? this.students : this.activeStudents;
    const query = this.studentSearchQuery.trim().toLowerCase();
    if (!query) {
      return base;
    }
    return base.filter((student) => {
      if (student.fullName.toLowerCase().includes(query)) {
        return true;
      }
      if (student.shortName.toLowerCase().includes(query)) {
        return true;
      }
      if (student.pronouns && student.pronouns.toLowerCase().includes(query)) {
        return true;
      }
      return student.aliases.some((alias) => alias.toLowerCase().includes(query));
    });
  });

  windowCountByStudentId = $derived.by(() => {
    const map = new Map<string, StudentWindowCount>();
    for (const entry of this.studentWindowCounts) {
      map.set(entry.studentId, entry);
    }
    return map;
  });

  faceRefCountByStudentId = $derived.by(() => {
    const map = new Map<string, number>();
    for (const entry of this.studentFaceReferenceCounts) {
      map.set(entry.studentId, entry.referenceCount);
    }
    return map;
  });

  domainById = $derived.by(() => {
    const map = new Map<string, LearningDomain>();
    for (const domain of this.learningDomains) {
      map.set(domain.id, domain);
    }
    return map;
  });

  studentById = $derived.by(() => {
    const map = new Map<string, Student>();
    for (const student of this.students) {
      map.set(student.id, student);
    }
    return map;
  });

  inspectedStudent = $derived.by(() => {
    if (!this.inspectedStudentId) {
      return null;
    }
    return this.students.find((s) => s.id === this.inspectedStudentId) ?? null;
  });

  private readonly dailyLog: ClassroomDailyLogController;
  private readonly reports: ClassroomReportsController;
  readonly photos: ClassroomPhotosStore;
  readonly semesterReports: SemesterPhotoReportsStore;
  readonly storage: ClassroomStorageStore;

  constructor(private readonly deps: ClassroomStoreDeps) {
    this.dailyLog = new ClassroomDailyLogController({
      vault: this.deps.vault,
      getVaultGeneration: this.deps.getVaultGeneration,
      getActiveClass: () => this.activeClass,
      getStudents: () => this.students,
      setErrorMessage: (message) => {
        this.errorMessage = message;
      },
      showCaptureToast: (message) => this.showCaptureToast(message),
      activateDailyLogTab: () => {
        this.activeTab = 'dailyLog';
      },
      runMutation: (fn) => this.runMutation(fn),
    });
    this.reports = new ClassroomReportsController({
      vault: this.deps.vault,
      getVaultGeneration: this.deps.getVaultGeneration,
      getActiveClass: () => this.activeClass,
      setErrorMessage: (message) => {
        this.errorMessage = message;
      },
      runMutation: (fn) => this.runMutation(fn),
      runTrackedMutation: (fn, afterMutate) => this.runTrackedMutation(fn, afterMutate),
    });
    this.photos = new ClassroomPhotosStore({
      vault: this.deps.vault,
      shell: this.deps.shell,
      getVaultPath: this.deps.getVaultPath,
      getVaultGeneration: this.deps.getVaultGeneration,
      getActiveClassId: () => this.activeClass?.id ?? null,
      getStudentById: () => this.studentById,
      notifyToast: (message) => this.showCaptureToast(message),
      onFaceReferencesChanged: () => {
        void this.loadWorkspace();
      },
      onToggleReportPhoto: (studentId, photoId, isCurrentlySelected, options) =>
        this.semesterReports.toggleReportPhoto(studentId, photoId, isCurrentlySelected, options),
      onReportsMayHaveChanged: async () => {
        if (this.semesterReports.hasLoaded) {
          await this.semesterReports.loadOverview();
        }
      },
    });
    this.semesterReports = new SemesterPhotoReportsStore({
      vault: this.deps.vault,
      shell: this.deps.shell,
      getVaultPath: this.deps.getVaultPath,
      getVaultGeneration: this.deps.getVaultGeneration,
      getActiveClassId: () => this.activeClass?.id ?? null,
      getActiveActivityId: () => this.photos.activeActivityId,
      refreshActiveActivityDetail: (activityId) => this.photos.loadActivityDetail(activityId),
      refreshSemesters: async () => {
        if (this.photos.hasLoaded) {
          await this.photos.loadOverview();
        } else {
          await this.photos.loadSemestersOnly();
        }
      },
      notifyToast: (message) => this.showCaptureToast(message),
    });
    this.storage = new ClassroomStorageStore({
      vault: this.deps.vault,
      shell: this.deps.shell,
      getVaultGeneration: this.deps.getVaultGeneration,
      notifyToast: (message) => this.showCaptureToast(message),
      onSemestersChanged: async () => {
        if (this.photos.hasLoaded) {
          await this.photos.loadOverview();
        } else {
          await this.photos.loadSemestersOnly();
        }
        if (this.semesterReports.hasLoaded) {
          await this.semesterReports.loadOverview();
        }
      },
      onPhotosPruned: async () => {
        if (this.hasLoaded) {
          await this.loadWorkspace();
        }
        if (this.photos.hasLoaded) {
          await this.photos.loadOverview();
        }
        if (this.photos.activeActivityId) {
          await this.photos.loadActivityDetail(this.photos.activeActivityId);
        }
        if (this.semesterReports.hasLoaded) {
          await this.semesterReports.loadOverview();
        }
      },
      onFaceCacheCleared: async () => {
        if (this.photos.activeActivityId) {
          await this.photos.loadActivityFaceState(this.photos.activeActivityId, {
            autoStart: false,
          });
        }
      },
    });
  }

  // ========================================================================
  // Delegated Daily Log, Coverage Radar & Student Peek Reactive Properties
  // ========================================================================

  get radarWindow(): CoverageRadarWindow {
    return this.dailyLog.radarWindow;
  }
  set radarWindow(value: CoverageRadarWindow) {
    this.dailyLog.radarWindow = value;
  }

  get radarFilter(): CoverageRadarFilter {
    return this.dailyLog.radarFilter;
  }
  set radarFilter(value: CoverageRadarFilter) {
    this.dailyLog.radarFilter = value;
  }

  get coverageRadar(): OpenClassCoverageRadar | null {
    return this.dailyLog.coverageRadar;
  }
  set coverageRadar(value: OpenClassCoverageRadar | null) {
    this.dailyLog.coverageRadar = value;
  }

  get observations(): Observation[] {
    return this.dailyLog.observations;
  }
  set observations(value: Observation[]) {
    this.dailyLog.observations = value;
  }

  get unsortedNotes(): UnsortedNote[] {
    return this.dailyLog.unsortedNotes;
  }
  set unsortedNotes(value: UnsortedNote[]) {
    this.dailyLog.unsortedNotes = value;
  }

  get hasLoadedDailyLog(): boolean {
    return this.dailyLog.hasLoadedDailyLog;
  }
  set hasLoadedDailyLog(value: boolean) {
    this.dailyLog.hasLoadedDailyLog = value;
  }

  get dailyLogError(): string | null {
    return this.dailyLog.dailyLogError;
  }
  set dailyLogError(value: string | null) {
    this.dailyLog.dailyLogError = value;
  }

  get pendingObservationFocus(): string | null {
    return this.dailyLog.pendingObservationFocus;
  }
  set pendingObservationFocus(value: string | null) {
    this.dailyLog.pendingObservationFocus = value;
  }

  get isLoadingDailyLog(): boolean {
    return this.dailyLog.isLoadingDailyLog;
  }
  set isLoadingDailyLog(value: boolean) {
    this.dailyLog.isLoadingDailyLog = value;
  }

  get logSearchQuery(): string {
    return this.dailyLog.logSearchQuery;
  }
  set logSearchQuery(value: string) {
    this.dailyLog.logSearchQuery = value;
  }

  get logStudentId(): string | null {
    return this.dailyLog.logStudentId;
  }
  set logStudentId(value: string | null) {
    this.dailyLog.logStudentId = value;
  }

  get logWholeClassOnly(): boolean {
    return this.dailyLog.logWholeClassOnly;
  }
  set logWholeClassOnly(value: boolean) {
    this.dailyLog.logWholeClassOnly = value;
  }

  get logDomainId(): string | null {
    return this.dailyLog.logDomainId;
  }
  set logDomainId(value: string | null) {
    this.dailyLog.logDomainId = value;
  }

  get logQuotesOnly(): boolean {
    return this.dailyLog.logQuotesOnly;
  }
  set logQuotesOnly(value: boolean) {
    this.dailyLog.logQuotesOnly = value;
  }

  get logMilestonesOnly(): boolean {
    return this.dailyLog.logMilestonesOnly;
  }
  set logMilestonesOnly(value: boolean) {
    this.dailyLog.logMilestonesOnly = value;
  }

  get logStarredOnly(): boolean {
    return this.dailyLog.logStarredOnly;
  }
  set logStarredOnly(value: boolean) {
    this.dailyLog.logStarredOnly = value;
  }

  get peekedStudentId(): string | null {
    return this.dailyLog.peekedStudentId;
  }
  set peekedStudentId(value: string | null) {
    this.dailyLog.peekedStudentId = value;
  }

  get peekedStudentDetail(): StudentPeekDetail | null {
    return this.dailyLog.peekedStudentDetail;
  }
  set peekedStudentDetail(value: StudentPeekDetail | null) {
    this.dailyLog.peekedStudentDetail = value;
  }

  get isLoadingPeek(): boolean {
    return this.dailyLog.isLoadingPeek;
  }
  set isLoadingPeek(value: boolean) {
    this.dailyLog.isLoadingPeek = value;
  }

  get inlineComposerPrefill(): { text: string; seq: number } | null {
    return this.dailyLog.inlineComposerPrefill;
  }
  set inlineComposerPrefill(value: { text: string; seq: number } | null) {
    this.dailyLog.inlineComposerPrefill = value;
  }

  get highlightedObservationId(): string | null {
    return this.dailyLog.highlightedObservationId;
  }
  set highlightedObservationId(value: string | null) {
    this.dailyLog.highlightedObservationId = value;
  }

  get peekedStudent(): Student | null {
    return this.dailyLog.peekedStudent;
  }

  get hasActiveLogFilters(): boolean {
    return this.dailyLog.hasActiveLogFilters;
  }

  get radarNeedsNotesCount(): number {
    return this.dailyLog.radarNeedsNotesCount;
  }

  get radarNoQuoteCount(): number {
    return this.dailyLog.radarNoQuoteCount;
  }

  get filteredRadarStudents() {
    return this.dailyLog.filteredRadarStudents;
  }

  // ========================================================================
  // Delegated Report Studio Reactive Properties
  // ========================================================================

  get pendingReportStudentId(): string | null {
    return this.reports.pendingReportStudentId;
  }
  set pendingReportStudentId(value: string | null) {
    this.reports.pendingReportStudentId = value;
  }

  get reportCycles(): ReportCycleSummary[] {
    return this.reports.reportCycles;
  }
  set reportCycles(value: ReportCycleSummary[]) {
    this.reports.reportCycles = value;
  }

  get suggestedReportStarts(): StudentSuggestedReportStart[] {
    return this.reports.suggestedReportStarts;
  }
  set suggestedReportStarts(value: StudentSuggestedReportStart[]) {
    this.reports.suggestedReportStarts = value;
  }

  get selectedCycleKey(): string | null {
    return this.reports.selectedCycleKey;
  }
  set selectedCycleKey(value: string | null) {
    this.reports.selectedCycleKey = value;
  }

  get selectedReportId(): string | null {
    return this.reports.selectedReportId;
  }
  set selectedReportId(value: string | null) {
    this.reports.selectedReportId = value;
  }

  get activeReportDetail(): MonthlyReportDetail | null {
    return this.reports.activeReportDetail;
  }
  set activeReportDetail(value: MonthlyReportDetail | null) {
    this.reports.activeReportDetail = value;
  }

  get hasLoadedReports(): boolean {
    return this.reports.hasLoadedReports;
  }
  set hasLoadedReports(value: boolean) {
    this.reports.hasLoadedReports = value;
  }

  get isLoadingReports(): boolean {
    return this.reports.isLoadingReports;
  }
  set isLoadingReports(value: boolean) {
    this.reports.isLoadingReports = value;
  }

  get isLoadingReportDetail(): boolean {
    return this.reports.isLoadingReportDetail;
  }
  set isLoadingReportDetail(value: boolean) {
    this.reports.isLoadingReportDetail = value;
  }

  get isReportEditorDirty(): boolean {
    return this.reports.isReportEditorDirty;
  }
  set isReportEditorDirty(value: boolean) {
    this.reports.isReportEditorDirty = value;
  }

  get externalReportText(): string {
    return this.reports.externalReportText;
  }
  set externalReportText(value: string) {
    this.reports.externalReportText = value;
  }

  get hasExternalReportUpdate(): boolean {
    return this.reports.hasExternalReportUpdate;
  }
  set hasExternalReportUpdate(value: boolean) {
    this.reports.hasExternalReportUpdate = value;
  }

  get reportReloadSeq(): number {
    return this.reports.reportReloadSeq;
  }
  set reportReloadSeq(value: number) {
    this.reports.reportReloadSeq = value;
  }

  get selectedReportCycle(): ReportCycleSummary | null {
    return this.reports.selectedReportCycle;
  }

  get selectedCycleEntries() {
    return this.reports.selectedCycleEntries;
  }

  get selectedReportIndex(): number {
    return this.reports.selectedReportIndex;
  }

  private ensureVaultBound(): void {
    const vaultPath = this.deps.getVaultPath();
    if (vaultPath !== this.boundVaultPath) {
      this.boundVaultPath = vaultPath;
      this.preferredClassId = readPreferredClassId(vaultPath);
    }
  }

  private persistPreferredClassIfNeeded(activeClassId: string | null): void {
    const vaultPath = this.deps.getVaultPath();
    if (!vaultPath) {
      return;
    }
    if (this.activeClasses.length > 1 && activeClassId) {
      writePreferredClassId(vaultPath, activeClassId);
    } else {
      writePreferredClassId(vaultPath, null);
    }
  }

  getVaultGeneration(): number {
    return this.deps.getVaultGeneration();
  }

  registerReportDraftFlusher(flusher: (() => Promise<boolean>) | null): void {
    this.reports.registerReportDraftFlusher(flusher);
  }

  consumeInlineComposerPrefill(seq: number): void {
    this.dailyLog.consumeInlineComposerPrefill(seq);
  }

  async flushReportDraft(): Promise<boolean> {
    return this.reports.flushReportDraft();
  }

  async setActiveTab(tab: ClassroomTab): Promise<void> {
    if (
      this.activeTab === 'reports' &&
      tab !== 'reports' &&
      this.reportsSubTab === 'monthlyNarrative' &&
      this.reports.isReportEditorDirty
    ) {
      if (!(await this.flushReportDraft())) return;
    }
    this.activeTab = tab;
    if (tab !== 'students') {
      this.inspectedStudentId = null;
      this.inspectedStudentDetail = null;
    }
    if (tab !== 'dailyLog') {
      this.dailyLog.clearPeekOnTabLeave();
    } else if (this.activeClass) {
      void this.loadDailyLog();
    }
    if (tab === 'photoActivities' && this.activeClass) {
      void this.photos.loadOverview();
    }
    if (tab === 'reports' && this.activeClass) {
      if (this.reportsSubTab === 'semesterPhoto') {
        void this.semesterReports.loadOverview();
      } else {
        void this.loadReportCycles();
      }
    }
  }

  async setReportsSubTab(subTab: ClassroomReportsSubTab): Promise<void> {
    if (this.reportsSubTab === subTab) {
      return;
    }
    if (this.reportsSubTab === 'monthlyNarrative' && this.reports.isReportEditorDirty) {
      if (!(await this.flushReportDraft())) return;
    }
    this.reportsSubTab = subTab;
    if (this.activeClass) {
      if (subTab === 'semesterPhoto') {
        void this.semesterReports.loadOverview();
      } else {
        void this.loadReportCycles();
      }
    }
  }

  showCaptureToast(message: string): void {
    if (this.toastTimer !== null) {
      clearTimeout(this.toastTimer);
    }
    this.captureToastMessage = message;
    this.toastTimer = setTimeout(() => {
      this.toastTimer = null;
      this.captureToastMessage = null;
    }, 3200);
  }

  dismissCaptureToast(): void {
    if (this.toastTimer !== null) {
      clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    this.captureToastMessage = null;
  }

  setShowArchivedStudents(show: boolean): void {
    this.showArchivedStudents = show;
  }

  setStudentSearchQuery(query: string): void {
    this.studentSearchQuery = query;
  }

  clearError(): void {
    this.errorMessage = null;
  }

  openManageClass(tab: ManageClassTab = 'classSettings'): void {
    this.manageClassTab = tab;
    if (tab === 'semesters') {
      void this.photos.loadOverview();
    }
  }

  closeManageClass(): void {
    this.manageClassTab = null;
  }

  resolveStudentAvatarUrl(student: Student): string {
    const vaultRoot = this.deps.getVaultPath();
    if (!vaultRoot || !student.avatarRelativePath) {
      return '';
    }
    return this.deps.shell.resolveStudentAvatarUrl(vaultRoot, student.avatarRelativePath);
  }

  applyVaultSnapshot(
    unsortedNotesCount: number,
    options?: { external?: boolean }
  ): void {
    this.sidebarUnsortedNotesCount = unsortedNotesCount;
    this.ensureVaultBound();
    if (this.suppressNextSnapshotReload && !options?.external) {
      this.suppressNextSnapshotReload = false;
      return;
    }
    if (this.deps.isClassroomNavActive()) {
      void this.loadWorkspace(options);
    }
  }

  private resetPerClassTransientState(): void {
    this.dailyLog.resetForClassSwitch();
    this.inspectedStudentId = null;
    this.inspectedStudentDetail = null;
    this.studentSearchQuery = '';
    this.reports.resetForClassSwitch();
    this.photos.resetForClassSwitch();
    this.semesterReports.resetForClassSwitch();
  }

  async loadWorkspace(options?: { external?: boolean }): Promise<void> {
    this.ensureVaultBound();
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.loadSeq;
    const initialLoad = !this.hasLoaded;
    if (initialLoad) {
      this.isLoading = true;
    }

    try {
      if (options?.external) {
        await this.deps.vault.mutate({ op: 'reconcileFaceCache' }).catch(() => {});
        if (generation !== this.deps.getVaultGeneration() || seq !== this.loadSeq) {
          return;
        }
      }

      const workspace = await this.deps.vault.query({
        op: 'getClassroomWorkspace',
        input: {
          preferredClassId: this.preferredClassId,
        },
      });
      if (generation !== this.deps.getVaultGeneration() || seq !== this.loadSeq) {
        return;
      }

      const prevActiveClassId = this.activeClass?.id ?? null;
      const resolvedActiveId = workspace.activeClass?.id ?? null;

      this.classes = reconcileListByKey(this.classes, workspace.classes, (c) => c.id);
      if (!structuralEqual(this.activeClass, workspace.activeClass)) {
        this.activeClass = workspace.activeClass;
      }
      if (prevActiveClassId !== null && prevActiveClassId !== resolvedActiveId) {
        this.resetPerClassTransientState();
      }
      this.students = reconcileListByKey(this.students, workspace.students, (s) => s.id);
      this.studentWindowCounts = reconcileListByKey(
        this.studentWindowCounts,
        workspace.studentWindowCounts,
        (c) => c.studentId
      );
      this.studentFaceReferenceCounts = reconcileListByKey(
        this.studentFaceReferenceCounts,
        workspace.studentFaceReferenceCounts,
        (c) => c.studentId
      );
      this.learningDomains = reconcileListByKey(
        this.learningDomains,
        workspace.learningDomains,
        (d) => d.id
      );
      this.reportSections = reconcileListByKey(
        this.reportSections,
        workspace.reportSections,
        (s) => s.id
      );
      this.unsortedNotesCount = workspace.unsortedNotesCount;
      if (!structuralEqual(this.classPulse, workspace.classPulse)) {
        this.classPulse = workspace.classPulse;
      }
      this.hasLoaded = true;

      this.preferredClassId = resolvedActiveId;
      this.persistPreferredClassIfNeeded(resolvedActiveId);

      const followUps: Promise<void>[] = [];

      if (this.inspectedStudentId) {
        const stillExists = this.students.some((s) => s.id === this.inspectedStudentId);
        if (!stillExists) {
          this.inspectedStudentId = null;
          this.inspectedStudentDetail = null;
        } else {
          followUps.push(this.refreshInspectedStudent(this.inspectedStudentId));
        }
      }

      const peekFollowUp = this.dailyLog.syncPeekedStudentWithRoster(this.students);
      if (peekFollowUp) {
        followUps.push(peekFollowUp);
      }

      if (workspace.activeClass && (this.activeTab === 'dailyLog' || this.dailyLog.hasLoadedDailyLog)) {
        followUps.push(this.loadDailyLog());
      } else if (!workspace.activeClass) {
        this.dailyLog.clearForNoActiveClass();
      }

      if (workspace.activeClass && (this.activeTab === 'photoActivities' || this.photos.hasLoaded)) {
        followUps.push(this.photos.loadOverview());
      } else if (!workspace.activeClass) {
        this.photos.resetForClassSwitch();
      }

      if (workspace.activeClass && (this.activeTab === 'reports' || this.reports.hasLoadedReports)) {
        followUps.push(this.loadReportCycles(options));
      } else if (!workspace.activeClass) {
        this.reports.clearForNoActiveClass();
      }

      if (
        workspace.activeClass &&
        ((this.activeTab === 'reports' && this.reportsSubTab === 'semesterPhoto') ||
          this.semesterReports.hasLoaded)
      ) {
        followUps.push(this.semesterReports.loadOverview());
      } else if (!workspace.activeClass) {
        this.semesterReports.resetForClassSwitch();
      }

      if (followUps.length > 0) {
        await Promise.all(followUps);
        if (generation !== this.deps.getVaultGeneration() || seq !== this.loadSeq) {
          return;
        }
      }
    } catch (err) {
      if (generation !== this.deps.getVaultGeneration() || seq !== this.loadSeq) {
        return;
      }
      this.errorMessage = formatError(err);
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.loadSeq) {
        this.isLoading = false;
      }
    }
  }

  async selectActiveClass(classId: string): Promise<void> {
    if (this.activeTab === 'reports' && this.reports.isReportEditorDirty) {
      if (!(await this.flushReportDraft())) return;
    }
    this.preferredClassId = classId;
    this.resetPerClassTransientState();
    this.persistPreferredClassIfNeeded(classId);
    await this.loadWorkspace();
  }

  // ========================================================================
  // Delegated Daily Log, Coverage Radar, Student Peek & Quick Capture Methods
  // ========================================================================

  async loadDailyLog(): Promise<void> {
    return this.dailyLog.loadDailyLog();
  }

  setRadarWindow(window: CoverageRadarWindow): void {
    this.dailyLog.setRadarWindow(window);
  }

  setRadarFilter(filter: CoverageRadarFilter): void {
    this.dailyLog.setRadarFilter(filter);
  }

  setLogSearchQuery(query: string): void {
    this.dailyLog.setLogSearchQuery(query);
  }

  setLogStudentFilter(studentId: string | null, wholeClassOnly: boolean = false): void {
    this.dailyLog.setLogStudentFilter(studentId, wholeClassOnly);
  }

  setLogDomainId(domainId: string | null): void {
    this.dailyLog.setLogDomainId(domainId);
  }

  toggleLogQuotesOnly(): void {
    this.dailyLog.toggleLogQuotesOnly();
  }

  toggleLogMilestonesOnly(): void {
    this.dailyLog.toggleLogMilestonesOnly();
  }

  toggleLogStarredOnly(): void {
    this.dailyLog.toggleLogStarredOnly();
  }

  clearLogFilters(): void {
    this.dailyLog.clearLogFilters();
  }

  async openStudentPeek(studentId: string): Promise<void> {
    return this.dailyLog.openStudentPeek(studentId);
  }

  closeStudentPeek(): void {
    this.dailyLog.closeStudentPeek();
  }

  async refreshPeekedStudent(studentId: string): Promise<void> {
    return this.dailyLog.refreshPeekedStudent(studentId);
  }

  async prefillDailyLogForStudent(student: Student): Promise<void> {
    return this.dailyLog.prefillDailyLogForStudent(student);
  }

  openStudentMonthlyReport(studentId: string): void {
    this.reports.pendingReportStudentId = studentId;
    this.dailyLog.closeStudentPeek();
    void this.setActiveTab('reports');
  }

  async openStudentFromPalette(studentId: string, classId: string): Promise<void> {
    const generation = this.deps.getVaultGeneration();
    if (!this.hasLoaded || this.activeClass?.id !== classId) {
      this.preferredClassId = classId;
      this.persistPreferredClassIfNeeded(classId);
      await this.loadWorkspace();
      if (generation !== this.deps.getVaultGeneration()) {
        return;
      }
    }
    this.activeTab = 'dailyLog';
    await Promise.all([this.loadDailyLog(), this.openStudentPeek(studentId)]);
  }

  async openObservationFromPalette(observationId: string, classId: string): Promise<void> {
    const generation = this.deps.getVaultGeneration();
    if (!this.hasLoaded || this.activeClass?.id !== classId) {
      this.preferredClassId = classId;
      this.persistPreferredClassIfNeeded(classId);
      await this.loadWorkspace();
      if (generation !== this.deps.getVaultGeneration()) {
        return;
      }
    }
    this.dailyLog.prepareObservationFocusFromPalette(observationId);
    this.activeTab = 'dailyLog';
    await this.loadDailyLog();
  }

  async analyzeQuickCapture(
    rawText: string,
    cursorUtf16?: number
  ): Promise<QuickCaptureAnalysis | null> {
    return this.dailyLog.analyzeQuickCapture(rawText, cursorUtf16);
  }

  async createObservation(
    input: CreateObservationInput,
    options?: { toastLabel?: string }
  ): Promise<Observation | null> {
    return this.dailyLog.createObservation(input, options);
  }

  async updateObservation(input: UpdateObservationInput): Promise<Observation | null> {
    return this.dailyLog.updateObservation(input);
  }

  async deleteObservation(observationId: string): Promise<boolean> {
    return this.dailyLog.deleteObservation(observationId);
  }

  async createUnsortedNote(
    input: CreateUnsortedNoteInput,
    options?: { toastLabel?: string }
  ): Promise<UnsortedNote | null> {
    return this.dailyLog.createUnsortedNote(input, options);
  }

  async triageUnsortedNote(
    noteId: string,
    drafts: TriageObservationDraft[],
    options?: { toastLabel?: string }
  ): Promise<Observation[] | null> {
    return this.dailyLog.triageUnsortedNote(noteId, drafts, options);
  }

  async dismissUnsortedNote(noteId: string): Promise<boolean> {
    return this.dailyLog.dismissUnsortedNote(noteId);
  }

  // ========================================================================
  // Student Inspector & Core Workspace Mutations
  // ========================================================================

  async openStudentInspector(studentId: string): Promise<void> {
    this.inspectedStudentId = studentId;
    await this.refreshInspectedStudent(studentId);
  }

  closeStudentInspector(): void {
    this.inspectedStudentId = null;
    this.inspectedStudentDetail = null;
    this.inspectorSeq += 1;
  }

  async refreshInspectedStudent(studentId: string): Promise<void> {
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.inspectorSeq;
    const isSameStudent = this.inspectedStudentDetail?.student.id === studentId;
    if (!isSameStudent) {
      this.isLoadingInspector = true;
    }

    try {
      const detail = await this.deps.vault.query({
        op: 'getStudentInspectorDetail',
        studentId,
      });
      if (
        generation !== this.deps.getVaultGeneration() ||
        seq !== this.inspectorSeq ||
        this.inspectedStudentId !== studentId
      ) {
        return;
      }
      if (!structuralEqual(this.inspectedStudentDetail, detail)) {
        this.inspectedStudentDetail = detail;
      }
    } catch (err) {
      if (generation !== this.deps.getVaultGeneration() || seq !== this.inspectorSeq) {
        return;
      }
      this.errorMessage = formatError(err);
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.inspectorSeq) {
        this.isLoadingInspector = false;
      }
    }
  }

  private async runTrackedMutation<T>(
    fn: () => Promise<T>,
    afterMutate: () => Promise<void>
  ): Promise<T | null> {
    this.errorMessage = null;
    this.mutatingCount += 1;
    const generation = this.deps.getVaultGeneration();
    try {
      const result = await fn();
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      await afterMutate();
      return result;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      this.mutatingCount = Math.max(0, this.mutatingCount - 1);
    }
  }

  private async runMutation<T>(fn: () => Promise<T>): Promise<T | null> {
    return this.runTrackedMutation(fn, async () => {
      await this.loadWorkspace();
      this.suppressNextSnapshotReload = true;
      try {
        await this.deps.syncSnapshot();
      } finally {
        this.suppressNextSnapshotReload = false;
      }
    });
  }

  async createClassWithStudents(input: CreateClassWithStudentsInput): Promise<Class | null> {
    const result = await this.runMutation(async () => {
      const created = await this.deps.vault.mutate({
        op: 'createClassWithStudents',
        input,
      });
      this.preferredClassId = created.class.id;
      return created.class;
    });
    return result;
  }

  async createClass(input: CreateClassInput): Promise<Class | null> {
    return this.runMutation(async () => {
      const created = await this.deps.vault.mutate({
        op: 'createClass',
        input,
      });
      this.preferredClassId = created.id;
      return created;
    });
  }

  async updateClass(input: UpdateClassInput): Promise<Class | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'updateClass',
        input,
      })
    );
  }

  async setClassArchived(classId: string, archived: boolean): Promise<Class | null> {
    return this.runMutation(async () => {
      const updated = await this.deps.vault.mutate({
        op: 'setClassArchived',
        classId,
        archived,
      });
      if (!archived) {
        this.preferredClassId = updated.id;
      } else if (this.preferredClassId === classId) {
        this.preferredClassId = null;
      }
      return updated;
    });
  }

  async createStudent(input: CreateStudentInput): Promise<Student | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'createStudent',
        input,
      })
    );
  }

  async updateStudent(input: UpdateStudentInput): Promise<Student | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'updateStudent',
        input,
      })
    );
  }

  async setStudentActive(studentId: string, active: boolean): Promise<Student | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'setStudentActive',
        studentId,
        active,
      })
    );
  }

  async pickAndUploadStudentAvatar(studentId: string): Promise<Student | null> {
    const generation = this.deps.getVaultGeneration();
    const classId = this.activeClass?.id ?? null;
    const sourcePath = await this.deps.shell.pickImageFile({
      title: 'Choose Student Avatar Photo',
    });
    if (
      !sourcePath ||
      generation !== this.deps.getVaultGeneration() ||
      this.activeClass?.id !== classId ||
      !this.students.some((s) => s.id === studentId)
    ) {
      return null;
    }
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'setStudentAvatarFromFile',
        studentId,
        sourcePath,
      })
    );
  }

  async clearStudentAvatar(studentId: string): Promise<Student | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'clearStudentAvatar',
        studentId,
      })
    );
  }

  async deleteStudent(studentId: string): Promise<boolean> {
    const result = await this.runMutation(async () => {
      await this.deps.vault.mutate({
        op: 'deleteStudent',
        studentId,
      });
      if (this.inspectedStudentId === studentId) {
        this.closeStudentInspector();
      }
      return true;
    });
    return result === true;
  }

  // ── On-Device Face Matching Enrolment & Biometric Privacy ──

  async setStudentFaceConsent(studentId: string, faceConsent: boolean): Promise<Student | null> {
    return this.runMutation(async () => {
      const updated = await this.deps.vault.mutate({
        op: 'setStudentFaceConsent',
        studentId,
        faceConsent,
      });
      this.showCaptureToast(
        faceConsent
          ? `On-device face matching enabled for ${updated.shortName}.`
          : `Face matching disabled and biometric data forgotten for ${updated.shortName}.`
      );
      return updated;
    });
  }

  async pickAndInspectEnrolmentPhoto(): Promise<{
    inspection: EnrolmentImageInspection;
    previewUrl: string;
  } | null> {
    const sourcePath = await this.deps.shell.pickImageFile({
      title: 'Choose Student Enrolment Portrait',
    });
    if (!sourcePath) {
      return null;
    }
    this.errorMessage = null;
    const inspection = await this.deps.vault.query({
      op: 'inspectEnrolmentImage',
      sourcePath,
    });
    let previewUrl = '';
    try {
      previewUrl = await this.deps.shell.getLocalImagePreviewDataUrl(sourcePath);
    } catch {
      previewUrl = '';
    }
    return { inspection, previewUrl };
  }

  async commitEnrolmentFaceReference(
    studentId: string,
    sourcePath: string,
    faceIndex: number | null
  ): Promise<CommitEnrolmentFaceReferenceResult | null> {
    return this.runMutation(async () => {
      const committed = await this.deps.vault.mutate({
        op: 'addEnrolmentFaceReference',
        input: {
          studentId,
          sourcePath,
          faceIndex,
        },
      });
      this.showCaptureToast('Added enrolment portrait to Reference Gallery.');
      return committed;
    });
  }

  async deleteFaceReference(referenceId: string): Promise<boolean> {
    const result = await this.runMutation(async () => {
      await this.deps.vault.mutate({
        op: 'deleteFaceReference',
        referenceId,
      });
      this.showCaptureToast('Removed Reference Gallery photo.');
      return true;
    });
    return result === true;
  }

  async forgetStudentFaceData(studentId: string): Promise<ForgetFaceDataResult | null> {
    return this.runMutation(async () => {
      const result = await this.deps.vault.mutate({
        op: 'forgetStudentFaceData',
        studentId,
      });
      this.showCaptureToast('Forgot face data and permanently unlinked enrolment files.');
      return result;
    });
  }

  async loadFaceEnrolmentPreviewDataUrl(referenceId: string): Promise<string | null> {
    try {
      return await this.deps.shell.getFaceEnrolmentPreviewDataUrl(referenceId);
    } catch {
      return null;
    }
  }

  async createLearningDomain(input: CreateLearningDomainInput): Promise<LearningDomain | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'createLearningDomain',
        input,
      })
    );
  }

  async updateLearningDomain(input: UpdateLearningDomainInput): Promise<LearningDomain | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'updateLearningDomain',
        input,
      })
    );
  }

  async getClassPulse(classId?: string): Promise<ClassPulse | null> {
    this.ensureVaultBound();
    const targetClassId = classId ?? this.activeClass?.id ?? null;
    if (!targetClassId) {
      return null;
    }
    const generation = this.deps.getVaultGeneration();
    try {
      const pulse = await this.deps.vault.query({
        op: 'getClassPulse',
        classId: targetClassId,
      });
      if (
        generation === this.deps.getVaultGeneration() &&
        this.activeClass?.id === targetClassId &&
        !structuralEqual(this.classPulse, pulse)
      ) {
        this.classPulse = pulse;
      }
      return pulse;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
      return null;
    }
  }

  async upsertClassPulse(input: UpsertClassPulseInput): Promise<ClassPulse | null> {
    const generation = this.deps.getVaultGeneration();
    const updated = await this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'upsertClassPulse',
        input,
      })
    );
    if (
      updated &&
      generation === this.deps.getVaultGeneration() &&
      this.activeClass?.id === input.classId
    ) {
      this.classPulse = updated;
    }
    return updated;
  }

  async deleteLearningDomain(domainId: string): Promise<boolean> {
    const result = await this.runMutation(async () => {
      await this.deps.vault.mutate({
        op: 'deleteLearningDomain',
        domainId,
      });
      return true;
    });
    return result === true;
  }

  async createReportSection(input: CreateReportSectionInput): Promise<ReportSection | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'createReportSection',
        input,
      })
    );
  }

  async updateReportSection(input: UpdateReportSectionInput): Promise<ReportSection | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'updateReportSection',
        input,
      })
    );
  }

  async setReportSectionDomains(
    sectionId: string,
    domainIds: string[]
  ): Promise<ReportSection | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'setReportSectionDomains',
        sectionId,
        domainIds,
      })
    );
  }

  async reorderReportSections(
    classId: string,
    orderedSectionIds: string[]
  ): Promise<ReportSection[] | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'reorderReportSections',
        classId,
        orderedSectionIds,
      })
    );
  }

  async deleteReportSection(sectionId: string): Promise<boolean> {
    const result = await this.runMutation(async () => {
      await this.deps.vault.mutate({
        op: 'deleteReportSection',
        sectionId,
      });
      return true;
    });
    return result === true;
  }

  // ========================================================================
  // Delegated Report Studio Methods
  // ========================================================================

  setReportEditorDirty(dirty: boolean): void {
    this.reports.setReportEditorDirty(dirty);
  }

  dismissExternalReportUpdate(): void {
    this.reports.dismissExternalReportUpdate();
  }

  async loadReportCycles(options?: {
    external?: boolean;
    preferredCycleKey?: string | null;
    preferredReportId?: string | null;
  }): Promise<void> {
    return this.reports.loadReportCycles(options);
  }

  async loadReportDetail(
    reportId: string,
    options?: { external?: boolean; forceResetBuffer?: boolean }
  ): Promise<void> {
    return this.reports.loadReportDetail(reportId, options);
  }

  async reloadActiveReportFromExternal(): Promise<void> {
    return this.reports.reloadActiveReportFromExternal();
  }

  async selectReportCycle(cycleKey: string): Promise<void> {
    return this.reports.selectReportCycle(cycleKey);
  }

  async selectReport(reportId: string): Promise<void> {
    return this.reports.selectReport(reportId);
  }

  async stepReport(delta: -1 | 1): Promise<void> {
    return this.reports.stepReport(delta);
  }

  async startReportCycle(input: StartReportCycleInput): Promise<StartReportCycleResult | null> {
    return this.reports.startReportCycle(input);
  }

  async updateMonthlyReport(
    input: UpdateMonthlyReportInput,
    options?: { resetBuffer?: boolean }
  ): Promise<MonthlyReport | null> {
    return this.reports.updateMonthlyReport(input, options);
  }

  async toggleCiteObservation(
    reportId: string,
    observationId: string
  ): Promise<MonthlyReport | null> {
    return this.reports.toggleCiteObservation(reportId, observationId);
  }

  async createCollationGroup(input: CreateCollationGroupInput): Promise<CollationGroup | null> {
    return this.reports.createCollationGroup(input);
  }

  async updateCollationGroup(input: UpdateCollationGroupInput): Promise<CollationGroup | null> {
    return this.reports.updateCollationGroup(input);
  }

  async deleteCollationGroup(groupId: string): Promise<boolean> {
    return this.reports.deleteCollationGroup(groupId);
  }

  async setCollationObservationOverride(
    monthlyReportId: string,
    observationId: string,
    unfolded: boolean
  ): Promise<boolean> {
    return this.reports.setCollationObservationOverride(monthlyReportId, observationId, unfolded);
  }

  // ========================================================================
  // Legacy Import & Reset
  // ========================================================================

  async detectDefaultLegacySources(): Promise<DetectedLegacySources> {
    return await this.deps.vault.query({ op: 'detectDefaultLegacySources' });
  }

  async previewLegacyImport(input: LegacyImportInput): Promise<LegacyImportPreview> {
    return await this.deps.vault.query({ op: 'previewLegacyImport', input });
  }

  async loadExistingStudentsForClass(classId: string): Promise<Student[]> {
    if (this.hasLoaded && this.activeClass?.id === classId) {
      return this.students;
    }
    const workspace = await this.deps.vault.query({
      op: 'getClassroomWorkspace',
      input: { preferredClassId: classId },
    });
    return workspace.activeClass?.id === classId ? workspace.students : [];
  }

  async executeLegacyImport(input: LegacyImportInput): Promise<LegacyImportResult> {
    this.ensureVaultBound();
    const generation = this.deps.getVaultGeneration();
    this.mutatingCount += 1;
    this.errorMessage = null;
    try {
      const result = await this.deps.vault.mutate({
        op: 'executeLegacyImport',
        input,
      });
      if (generation === this.deps.getVaultGeneration()) {
        this.preferredClassId = result.targetClassId;
        this.persistPreferredClassIfNeeded(result.targetClassId);
        this.suppressNextSnapshotReload = true;
        await this.deps.syncSnapshot();
        if (generation === this.deps.getVaultGeneration()) {
          await this.loadWorkspace();
        }
      }
      return result;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.mutatingCount = Math.max(0, this.mutatingCount - 1);
      }
    }
  }

  reset(): void {
    this.loadSeq += 1;
    this.inspectorSeq += 1;
    this.dismissCaptureToast();
    this.boundVaultPath = null;
    this.activeTab = 'dailyLog';
    this.reportsSubTab = 'monthlyNarrative';
    this.dailyLog.reset();
    this.reports.reset();
    this.photos.reset();
    this.semesterReports.reset();
    this.storage.reset();
    this.classes = [];
    this.activeClass = null;
    this.preferredClassId = null;
    this.students = [];
    this.studentWindowCounts = [];
    this.learningDomains = [];
    this.reportSections = [];
    this.unsortedNotesCount = 0;
    this.sidebarUnsortedNotesCount = 0;
    this.classPulse = null;
    this.showArchivedStudents = false;
    this.studentSearchQuery = '';
    this.inspectedStudentId = null;
    this.inspectedStudentDetail = null;
    this.manageClassTab = null;
    this.hasLoaded = false;
    this.isLoading = false;
    this.isLoadingInspector = false;
    this.mutatingCount = 0;
    this.suppressNextSnapshotReload = false;
    this.errorMessage = null;
  }
}
