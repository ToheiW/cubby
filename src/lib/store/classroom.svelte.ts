import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { ClassroomPhotosStore } from '$lib/store/classroomPhotos.svelte';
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

  // Daily Log, Coverage Radar & Student Peek state
  radarWindow = $state<CoverageRadarWindow>('since_last_report');
  radarFilter = $state<CoverageRadarFilter>('all');
  coverageRadar = $state<OpenClassCoverageRadar | null>(null);
  observations = $state<Observation[]>([]);
  unsortedNotes = $state<UnsortedNote[]>([]);
  hasLoadedDailyLog = $state<boolean>(false);
  dailyLogError = $state<string | null>(null);
  pendingObservationFocus = $state<string | null>(null);
  isLoadingDailyLog = $state<boolean>(false);

  logSearchQuery = $state<string>('');
  logStudentId = $state<string | null>(null);
  logWholeClassOnly = $state<boolean>(false);
  logDomainId = $state<string | null>(null);
  logQuotesOnly = $state<boolean>(false);
  logMilestonesOnly = $state<boolean>(false);
  logStarredOnly = $state<boolean>(false);

  peekedStudentId = $state<string | null>(null);
  peekedStudentDetail = $state<StudentPeekDetail | null>(null);
  isLoadingPeek = $state<boolean>(false);

  inlineComposerPrefill = $state<{ text: string; seq: number } | null>(null);
  highlightedObservationId = $state<string | null>(null);
  pendingReportStudentId = $state<string | null>(null);
  captureToastMessage = $state<string | null>(null);

  // Report Studio state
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

  hasLoaded = $state<boolean>(false);
  isLoading = $state<boolean>(false);
  isLoadingInspector = $state<boolean>(false);
  private mutatingCount = $state<number>(0);
  isMutating = $derived(this.mutatingCount > 0);
  errorMessage = $state<string | null>(null);

  private loadSeq = 0;
  private inspectorSeq = 0;
  private dailyLogSeq = 0;
  private peekSeq = 0;
  private prefillSeq = 0;
  private reportsSeq = 0;
  private reportDetailSeq = 0;
  private toastTimer: ReturnType<typeof setTimeout> | null = null;
  private boundVaultPath: string | null = null;
  private suppressNextSnapshotReload = false;
  private reportDraftFlusher: (() => Promise<boolean>) | null = null;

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

  peekedStudent = $derived.by(() => {
    if (!this.peekedStudentId) {
      return null;
    }
    return this.students.find((s) => s.id === this.peekedStudentId) ?? null;
  });

  hasActiveLogFilters = $derived(
    this.logSearchQuery.trim().length > 0 ||
      this.logStudentId !== null ||
      this.logWholeClassOnly ||
      this.logDomainId !== null ||
      this.logQuotesOnly ||
      this.logMilestonesOnly ||
      this.logStarredOnly
  );

  radarNeedsNotesCount = $derived(
    this.coverageRadar ? this.coverageRadar.students.filter((s) => s.belowTarget).length : 0
  );

  radarNoQuoteCount = $derived(
    this.coverageRadar ? this.coverageRadar.students.filter((s) => s.quoteCount === 0).length : 0
  );

  filteredRadarStudents = $derived.by(() => {
    const entries = this.coverageRadar?.students ?? [];
    if (this.radarFilter === 'needs_notes') {
      return entries.filter((entry) => entry.belowTarget);
    }
    if (this.radarFilter === 'no_quote') {
      return entries.filter((entry) => entry.quoteCount === 0);
    }
    return entries;
  });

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

  readonly photos: ClassroomPhotosStore;
  readonly semesterReports: SemesterPhotoReportsStore;
  readonly storage: ClassroomStorageStore;

  constructor(private readonly deps: ClassroomStoreDeps) {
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
    this.reportDraftFlusher = flusher;
  }

  consumeInlineComposerPrefill(seq: number): void {
    if (this.inlineComposerPrefill?.seq === seq) {
      this.inlineComposerPrefill = null;
    }
  }

  private reportNavigation = 0;

  async flushReportDraft(): Promise<boolean> {
    const navigation = ++this.reportNavigation;
    const generation = this.getVaultGeneration();
    const saved = !this.isReportEditorDirty || await this.reportDraftFlusher?.();
    return Boolean(saved && navigation === this.reportNavigation &&
      generation === this.getVaultGeneration() && !this.isReportEditorDirty);
  }

  async setActiveTab(tab: ClassroomTab): Promise<void> {
    if (
      this.activeTab === 'reports' &&
      tab !== 'reports' &&
      this.reportsSubTab === 'monthlyNarrative' &&
      this.isReportEditorDirty
    ) {
      if (!(await this.flushReportDraft())) return;
    }
    this.activeTab = tab;
    if (tab !== 'students') {
      this.inspectedStudentId = null;
      this.inspectedStudentDetail = null;
    }
    if (tab !== 'dailyLog') {
      this.peekedStudentId = null;
      this.peekedStudentDetail = null;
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
    if (this.reportsSubTab === 'monthlyNarrative' && this.isReportEditorDirty) {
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
    this.dailyLogSeq++;
    this.dailyLogError = null;
    this.hasLoadedDailyLog = false;
    this.isLoadingDailyLog = false;
    this.inlineComposerPrefill = null;
    this.coverageRadar = null;
    this.observations = [];
    this.unsortedNotes = [];
    this.inspectedStudentId = null;
    this.inspectedStudentDetail = null;
    this.peekedStudentId = null;
    this.peekedStudentDetail = null;
    this.studentSearchQuery = '';
    this.radarFilter = 'all';
    this.logSearchQuery = '';
    this.logStudentId = null;
    this.logWholeClassOnly = false;
    this.logDomainId = null;
    this.logQuotesOnly = false;
    this.logMilestonesOnly = false;
    this.logStarredOnly = false;
    this.pendingObservationFocus = null;
    this.highlightedObservationId = null;
    this.selectedCycleKey = null;
    this.selectedReportId = null;
    this.activeReportDetail = null;
    this.isReportEditorDirty = false;
    this.hasExternalReportUpdate = false;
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

      if (this.peekedStudentId) {
        const stillExists = this.students.some((s) => s.id === this.peekedStudentId);
        if (!stillExists) {
          this.peekedStudentId = null;
          this.peekedStudentDetail = null;
        } else {
          followUps.push(this.refreshPeekedStudent(this.peekedStudentId));
        }
      }

      if (workspace.activeClass && (this.activeTab === 'dailyLog' || this.hasLoadedDailyLog)) {
        followUps.push(this.loadDailyLog());
      } else if (!workspace.activeClass) {
        this.coverageRadar = null;
        this.observations = [];
        this.unsortedNotes = [];
      }

      if (workspace.activeClass && (this.activeTab === 'photoActivities' || this.photos.hasLoaded)) {
        followUps.push(this.photos.loadOverview());
      } else if (!workspace.activeClass) {
        this.photos.resetForClassSwitch();
      }

      if (workspace.activeClass && (this.activeTab === 'reports' || this.hasLoadedReports)) {
        followUps.push(this.loadReportCycles(options));
      } else if (!workspace.activeClass) {
        this.reportCycles = [];
        this.suggestedReportStarts = [];
        this.selectedCycleKey = null;
        this.selectedReportId = null;
        this.activeReportDetail = null;
        this.isReportEditorDirty = false;
        this.hasExternalReportUpdate = false;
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
    if (this.activeTab === 'reports' && this.isReportEditorDirty) {
      if (!(await this.flushReportDraft())) return;
    }
    this.preferredClassId = classId;
    this.resetPerClassTransientState();
    this.persistPreferredClassIfNeeded(classId);
    await this.loadWorkspace();
  }

  async loadDailyLog(): Promise<void> {
    const activeClass = this.activeClass;
    if (!activeClass) {
      this.coverageRadar = null;
      this.observations = [];
      this.unsortedNotes = [];
      return;
    }

    const generation = this.deps.getVaultGeneration();
    const seq = ++this.dailyLogSeq;
    this.dailyLogError = null;
    this.isLoadingDailyLog = true;

    const classId = activeClass.id;
    const window = this.radarWindow;
    const searchQuery = this.logSearchQuery.trim();

    try {
      const [radar, obs, unsorted] = await Promise.all([
        this.deps.vault.query({
          op: 'getOpenCoverageRadar',
          input: {
            classId,
            window,
            includeInactive: false,
          },
        }),
        this.deps.vault.query({
          op: 'listObservations',
          filter: {
            classId,
            studentId: this.logWholeClassOnly ? null : this.logStudentId,
            wholeClassOnly: this.logWholeClassOnly,
            domainId: this.logDomainId,
            quotesOnly: this.logQuotesOnly,
            milestonesOnly: this.logMilestonesOnly,
            starredOnly: this.logStarredOnly,
            searchQuery: searchQuery.length > 0 ? searchQuery : null,
          },
        }),
        this.deps.vault.query({
          op: 'listUnsortedNotes',
          classId,
        }),
      ]);

      if (
        generation !== this.deps.getVaultGeneration() ||
        seq !== this.dailyLogSeq ||
        this.activeClass?.id !== classId
      ) {
        return;
      }

      if (!structuralEqual(this.coverageRadar, radar)) {
        this.coverageRadar = radar;
      }
      this.observations = reconcileListByKey(this.observations, obs, (o) => o.id);
      this.unsortedNotes = reconcileListByKey(this.unsortedNotes, unsorted, (n) => n.id);
      this.hasLoadedDailyLog = true;
    } catch (err) {
      if (generation !== this.deps.getVaultGeneration() || seq !== this.dailyLogSeq) {
        return;
      }
      this.dailyLogError = formatError(err);
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.dailyLogSeq) {
        this.isLoadingDailyLog = false;
      }
    }
  }

  setRadarWindow(window: CoverageRadarWindow): void {
    if (this.radarWindow === window) {
      return;
    }
    this.radarWindow = window;
    void this.loadDailyLog();
    if (this.peekedStudentId) {
      void this.refreshPeekedStudent(this.peekedStudentId);
    }
  }

  setRadarFilter(filter: CoverageRadarFilter): void {
    this.radarFilter = filter;
  }

  setLogSearchQuery(query: string): void {
    this.logSearchQuery = query;
    void this.loadDailyLog();
  }

  setLogStudentFilter(studentId: string | null, wholeClassOnly: boolean = false): void {
    this.logWholeClassOnly = wholeClassOnly;
    this.logStudentId = wholeClassOnly ? null : studentId;
    void this.loadDailyLog();
  }

  setLogDomainId(domainId: string | null): void {
    this.logDomainId = domainId;
    void this.loadDailyLog();
  }

  toggleLogQuotesOnly(): void {
    this.logQuotesOnly = !this.logQuotesOnly;
    void this.loadDailyLog();
  }

  toggleLogMilestonesOnly(): void {
    this.logMilestonesOnly = !this.logMilestonesOnly;
    void this.loadDailyLog();
  }

  toggleLogStarredOnly(): void {
    this.logStarredOnly = !this.logStarredOnly;
    void this.loadDailyLog();
  }

  clearLogFilters(): void {
    this.logSearchQuery = '';
    this.logStudentId = null;
    this.logWholeClassOnly = false;
    this.logDomainId = null;
    this.logQuotesOnly = false;
    this.logMilestonesOnly = false;
    this.logStarredOnly = false;
    this.pendingObservationFocus = null;
    this.highlightedObservationId = null;
    void this.loadDailyLog();
  }

  async openStudentPeek(studentId: string): Promise<void> {
    this.peekedStudentId = studentId;
    await this.refreshPeekedStudent(studentId);
  }

  closeStudentPeek(): void {
    this.peekedStudentId = null;
    this.peekedStudentDetail = null;
    this.peekSeq += 1;
  }

  async refreshPeekedStudent(studentId: string): Promise<void> {
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.peekSeq;
    const isSameStudent = this.peekedStudentDetail?.student.id === studentId;
    if (!isSameStudent) {
      this.isLoadingPeek = true;
    }

    try {
      const detail = await this.deps.vault.query({
        op: 'getStudentPeekDetail',
        input: {
          studentId,
          window: this.radarWindow,
        },
      });
      if (
        generation !== this.deps.getVaultGeneration() ||
        seq !== this.peekSeq ||
        this.peekedStudentId !== studentId
      ) {
        return;
      }
      if (!structuralEqual(this.peekedStudentDetail, detail)) {
        this.peekedStudentDetail = detail;
      }
    } catch (err) {
      if (generation !== this.deps.getVaultGeneration() || seq !== this.peekSeq) {
        return;
      }
      this.errorMessage = formatError(err);
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.peekSeq) {
        this.isLoadingPeek = false;
      }
    }
  }

  async prefillDailyLogForStudent(student: Student): Promise<void> {
    const generation = this.deps.getVaultGeneration();
    const classId = this.activeClass?.id ?? null;
    let prefillText = `@${student.shortName} `;
    if (classId) {
      const probe = `@"${student.shortName}`;
      const analysis = await this.analyzeQuickCapture(probe, probe.length);
      if (
        generation !== this.deps.getVaultGeneration() ||
        this.activeClass?.id !== classId
      ) {
        return;
      }
      const match = analysis?.autocompleteSuggestions.find(
        (s) => s.kind === 'student' && s.id === student.id
      );
      if (match) {
        prefillText = match.insertedText;
      }
    }
    this.activeTab = 'dailyLog';
    this.inlineComposerPrefill = {
      text: prefillText,
      seq: ++this.prefillSeq,
    };
  }

  openStudentMonthlyReport(studentId: string): void {
    this.pendingReportStudentId = studentId;
    this.closeStudentPeek();
    this.setActiveTab('reports');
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
    this.logSearchQuery = '';
    this.logStudentId = null;
    this.logWholeClassOnly = false;
    this.logDomainId = null;
    this.logQuotesOnly = false;
    this.logMilestonesOnly = false;
    this.logStarredOnly = false;
    this.pendingObservationFocus = observationId;
    this.highlightedObservationId = observationId;
    this.activeTab = 'dailyLog';
    await this.loadDailyLog();
  }

  async analyzeQuickCapture(
    rawText: string,
    cursorUtf16?: number
  ): Promise<QuickCaptureAnalysis | null> {
    if (!this.activeClass) {
      return null;
    }
    const generation = this.deps.getVaultGeneration();
    const classId = this.activeClass.id;
    try {
      return await this.deps.vault.query({
        op: 'analyzeQuickCapture',
        input: {
          classId,
          rawText,
          cursorUtf16: cursorUtf16 ?? rawText.length,
        },
      });
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
      return null;
    }
  }

  async createObservation(
    input: CreateObservationInput,
    options?: { toastLabel?: string }
  ): Promise<Observation | null> {
    const created = await this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'createObservation',
        input,
      })
    );
    if (created && options?.toastLabel) {
      this.showCaptureToast(options.toastLabel);
    }
    return created;
  }

  async updateObservation(input: UpdateObservationInput): Promise<Observation | null> {
    return this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'updateObservation',
        input,
      })
    );
  }

  async deleteObservation(observationId: string): Promise<boolean> {
    const result = await this.runMutation(async () => {
      await this.deps.vault.mutate({
        op: 'deleteObservation',
        observationId,
      });
      if (this.highlightedObservationId === observationId) {
        this.pendingObservationFocus = null;
        this.highlightedObservationId = null;
      }
      return true;
    });
    return result === true;
  }

  async createUnsortedNote(
    input: CreateUnsortedNoteInput,
    options?: { toastLabel?: string }
  ): Promise<UnsortedNote | null> {
    const created = await this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'createUnsortedNote',
        input,
      })
    );
    if (created && options?.toastLabel) {
      this.showCaptureToast(options.toastLabel);
    }
    return created;
  }

  async triageUnsortedNote(
    noteId: string,
    drafts: TriageObservationDraft[],
    options?: { toastLabel?: string }
  ): Promise<Observation[] | null> {
    const created = await this.runMutation(() =>
      this.deps.vault.mutate({
        op: 'triageUnsortedNote',
        noteId,
        drafts,
      })
    );
    if (created && options?.toastLabel) {
      this.showCaptureToast(options.toastLabel);
    }
    return created;
  }

  async dismissUnsortedNote(noteId: string): Promise<boolean> {
    const result = await this.runMutation(async () => {
      await this.deps.vault.mutate({
        op: 'dismissUnsortedNote',
        noteId,
      });
      return true;
    });
    return result === true;
  }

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

  private async runMutation<T>(fn: () => Promise<T>): Promise<T | null> {
    this.errorMessage = null;
    this.mutatingCount += 1;
    const generation = this.deps.getVaultGeneration();
    try {
      const result = await fn();
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      await this.loadWorkspace();
      this.suppressNextSnapshotReload = true;
      try {
        await this.deps.syncSnapshot();
      } finally {
        this.suppressNextSnapshotReload = false;
      }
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
  // Report Studio Queries, Navigation, Dirty-Safe Live Refresh & Mutations
  // ========================================================================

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
    const activeClass = this.activeClass;
    if (!activeClass) {
      this.reportCycles = [];
      this.suggestedReportStarts = [];
      this.selectedCycleKey = null;
      this.selectedReportId = null;
      this.activeReportDetail = null;
      return;
    }

    const generation = this.deps.getVaultGeneration();
    const seq = ++this.reportsSeq;
    const classId = activeClass.id;
    if (!this.hasLoadedReports) {
      this.isLoadingReports = true;
    }

    try {
      const response = await this.deps.vault.query({
        op: 'listReportCycles',
        classId,
      });
      if (
        generation !== this.deps.getVaultGeneration() ||
        seq !== this.reportsSeq ||
        this.activeClass?.id !== classId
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
      if (generation !== this.deps.getVaultGeneration() || seq !== this.reportsSeq) {
        return;
      }
      this.errorMessage = formatError(err);
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.reportsSeq) {
        this.isLoadingReports = false;
      }
    }
  }

  async loadReportDetail(
    reportId: string,
    options?: { external?: boolean; forceResetBuffer?: boolean }
  ): Promise<void> {
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.reportDetailSeq;
    const isSameReport = this.activeReportDetail?.report.id === reportId;
    if (!isSameReport) {
      this.isLoadingReportDetail = true;
    }

    try {
      const detail = await this.deps.vault.query({
        op: 'getMonthlyReportDetail',
        reportId,
      });
      if (
        generation !== this.deps.getVaultGeneration() ||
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
      if (generation !== this.deps.getVaultGeneration() || seq !== this.reportDetailSeq) {
        return;
      }
      this.errorMessage = formatError(err);
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.reportDetailSeq) {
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
    return this.runMutation(async () => {
      const generation = this.getVaultGeneration();
      const result = await this.deps.vault.mutate({
        op: 'startReportCycle',
        input,
      });
      if (generation !== this.getVaultGeneration() || this.activeClass?.id !== input.classId) return result;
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
    this.errorMessage = null;
    this.mutatingCount += 1;
    const generation = this.deps.getVaultGeneration();
    try {
      const result = await fn();
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      if (options?.refreshWorkspace) {
        await this.loadWorkspace();
        this.suppressNextSnapshotReload = true;
        try {
          await this.deps.syncSnapshot();
        } finally {
          this.suppressNextSnapshotReload = false;
        }
      } else {
        await this.loadReportCycles();
      }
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
        this.deps.vault.mutate({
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
      this.deps.vault.mutate({
        op: 'createCollationGroup',
        input,
      })
    );
  }

  async updateCollationGroup(input: UpdateCollationGroupInput): Promise<CollationGroup | null> {
    return this.runReportMutation(() =>
      this.deps.vault.mutate({
        op: 'updateCollationGroup',
        input,
      })
    );
  }

  async deleteCollationGroup(groupId: string): Promise<boolean> {
    const result = await this.runReportMutation(async () => {
      await this.deps.vault.mutate({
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
      await this.deps.vault.mutate({
        op: 'setCollationObservationOverride',
        monthlyReportId,
        observationId,
        unfolded,
      });
      return true;
    });
    return result === true;
  }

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
    this.dailyLogSeq += 1;
    this.peekSeq += 1;
    this.prefillSeq += 1;
    this.reportsSeq += 1;
    this.reportDetailSeq += 1;
    this.dismissCaptureToast();
    this.boundVaultPath = null;
    this.activeTab = 'dailyLog';
    this.reportsSubTab = 'monthlyNarrative';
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
    this.radarWindow = 'since_last_report';
    this.radarFilter = 'all';
    this.coverageRadar = null;
    this.observations = [];
    this.unsortedNotes = [];
    this.dailyLogError = null;
    this.hasLoadedDailyLog = false;
    this.isLoadingDailyLog = false;
    this.logSearchQuery = '';
    this.logStudentId = null;
    this.logWholeClassOnly = false;
    this.logDomainId = null;
    this.logQuotesOnly = false;
    this.logMilestonesOnly = false;
    this.logStarredOnly = false;
    this.peekedStudentId = null;
    this.peekedStudentDetail = null;
    this.isLoadingPeek = false;
    this.inlineComposerPrefill = null;
    this.pendingObservationFocus = null;
    this.highlightedObservationId = null;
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
    this.hasLoaded = false;
    this.isLoading = false;
    this.isLoadingInspector = false;
    this.mutatingCount = 0;
    this.suppressNextSnapshotReload = false;
    this.reportDraftFlusher = null;
    this.externalReportText = '';
    this.errorMessage = null;
  }
}
