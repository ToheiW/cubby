import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import type { ClassroomCoordinator } from '$lib/store/classroomCoordinator.svelte';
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
  CommitEnrolmentFaceReferenceResult,
  CreateClassInput,
  CreateClassWithStudentsInput,
  CreateLearningDomainInput,
  CreateReportSectionInput,
  CreateSemesterInput,
  CreateStudentInput,
  DetectedLegacySources,
  EnrolmentImageInspection,
  ForgetFaceDataResult,
  LearningDomain,
  LegacyImportInput,
  LegacyImportPreview,
  LegacyImportResult,
  ManageClassTab,
  ReportSection,
  Semester,
  Student,
  StudentFaceReferenceCount,
  StudentInspectorDetail,
  StudentWindowCount,
  UpdateClassInput,
  UpdateLearningDomainInput,
  UpdateReportSectionInput,
  UpdateSemesterInput,
  UpdateStudentInput,
  UpsertClassPulseInput,
} from '$lib/types';
import { readPreferredSemesterId, writePreferredSemesterId } from '$lib/types/classroomCatalog';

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

export class ClassroomStore implements ClassroomCoordinator {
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

  // Vault-level Semesters (single owner shared by Photo Activities, Semester Photo Reports & Storage)
  semesters = $state<Semester[]>([]);
  activeSemester = $state<Semester | null>(null);
  preferredSemesterId = $state<string | null>(null);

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

  unarchivedSemesters = $derived(this.semesters.filter((s) => !s.archived));
  archivedSemesters = $derived(this.semesters.filter((s) => s.archived));
  hasMultipleSemesters = $derived(this.semesters.length > 1);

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

  readonly dailyLog: ClassroomDailyLogController;
  readonly reports: ClassroomReportsController;
  readonly photos: ClassroomPhotosStore;
  readonly semesterReports: SemesterPhotoReportsStore;
  readonly storage: ClassroomStorageStore;

  constructor(private readonly deps: ClassroomStoreDeps) {
    this.dailyLog = new ClassroomDailyLogController(this);
    this.reports = new ClassroomReportsController(this);
    this.photos = new ClassroomPhotosStore(this);
    this.semesterReports = new SemesterPhotoReportsStore(this);
    this.storage = new ClassroomStorageStore(this);
  }

  // ========================================================================
  // Coordinator Host Interface & Vault Binding
  // ========================================================================

  get vault(): VaultClient {
    return this.deps.vault;
  }

  get shell(): DesktopShellAdapter {
    return this.deps.shell;
  }

  getVaultPath(): string | null {
    return this.deps.getVaultPath();
  }

  getVaultGeneration(): number {
    return this.deps.getVaultGeneration();
  }

  ensureVaultBound(): void {
    const vaultPath = this.deps.getVaultPath();
    if (vaultPath !== this.boundVaultPath) {
      this.boundVaultPath = vaultPath;
      this.preferredClassId = readPreferredClassId(vaultPath);
      this.preferredSemesterId = readPreferredSemesterId(vaultPath);
      this.photos.resetAllTransientState();
      this.semesterReports.resetTransientState();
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

  private persistPreferredSemesterIfNeeded(activeSemesterId: string | null): void {
    const vaultPath = this.deps.getVaultPath();
    if (!vaultPath) {
      return;
    }
    if (this.unarchivedSemesters.length > 1 && activeSemesterId) {
      writePreferredSemesterId(vaultPath, activeSemesterId);
    } else {
      writePreferredSemesterId(vaultPath, null);
    }
  }

  setErrorMessage(message: string | null): void {
    this.errorMessage = message;
  }

  activateDailyLogTab(): void {
    this.activeTab = 'dailyLog';
  }

  // Top-level navigation guard read by VaultStore before leaving Classroom
  get isReportEditorDirty(): boolean {
    return this.reports.isReportEditorDirty;
  }

  async flushReportDraft(): Promise<boolean> {
    return this.reports.flushReportDraft();
  }

  // ========================================================================
  // Unified Semester State & Cross-Workflow Coordination
  // ========================================================================

  applySemesterOverview(semesters: Semester[], activeSemester: Semester | null): void {
    this.semesters = reconcileListByKey(this.semesters, semesters, (s) => s.id);
    if (!structuralEqual(this.activeSemester, activeSemester)) {
      this.activeSemester = activeSemester;
    }
    const resolvedSemId = activeSemester?.id ?? null;
    this.preferredSemesterId = resolvedSemId;
    this.persistPreferredSemesterIfNeeded(resolvedSemId);
  }

  async loadSemestersOnly(): Promise<void> {
    this.ensureVaultBound();
    const generation = this.deps.getVaultGeneration();
    try {
      const list = await this.deps.vault.query({
        op: 'listSemesters',
        includeArchived: true,
      });
      if (generation !== this.deps.getVaultGeneration()) {
        return;
      }
      this.semesters = reconcileListByKey(this.semesters, list, (s) => s.id);
      if (this.activeSemester) {
        const refreshed = this.semesters.find((s) => s.id === this.activeSemester?.id) ?? null;
        if (!structuralEqual(this.activeSemester, refreshed)) {
          this.activeSemester = refreshed;
        }
      }
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
    }
  }

  async notifySemestersChanged(options?: { skipStorageSummary?: boolean }): Promise<void> {
    const tasks: Promise<unknown>[] = [];
    if (this.photos.hasLoaded || this.activeTab === 'photoActivities') {
      tasks.push(this.photos.loadOverview());
    } else {
      tasks.push(this.loadSemestersOnly());
    }
    if (
      this.semesterReports.hasLoaded ||
      (this.activeTab === 'reports' && this.reportsSubTab === 'semesterPhoto')
    ) {
      tasks.push(this.semesterReports.loadOverview());
    }
    if (!options?.skipStorageSummary && this.storage.summary !== null) {
      tasks.push(this.storage.loadSummary());
    }
    if (tasks.length > 0) {
      await Promise.all(tasks);
    }
  }

  async notifyPhotoReportsChanged(): Promise<void> {
    if (this.semesterReports.hasLoaded) {
      await this.semesterReports.loadOverview();
    }
  }

  async notifyReportSelectionChanged(): Promise<void> {
    const tasks: Promise<void>[] = [];
    if (this.semesterReports.hasLoaded) {
      tasks.push(this.semesterReports.loadOverview());
    }
    if (this.photos.activeActivityId) {
      tasks.push(this.photos.loadActivityDetail(this.photos.activeActivityId));
    }
    if (tasks.length > 0) {
      await Promise.all(tasks);
    }
  }

  notifyFaceReferencesChanged(): void {
    void this.loadWorkspace();
  }

  async notifyPhotosPruned(): Promise<void> {
    const refreshedWorkspace = this.hasLoaded && this.activeClass !== null;
    const photosCovered =
      refreshedWorkspace && (this.activeTab === 'photoActivities' || this.photos.hasLoaded);
    const reportsCovered =
      refreshedWorkspace &&
      ((this.activeTab === 'reports' && this.reportsSubTab === 'semesterPhoto') ||
        this.semesterReports.hasLoaded);

    if (this.hasLoaded) {
      await this.loadWorkspace();
    }
    if (!photosCovered && this.photos.hasLoaded) {
      await this.photos.loadOverview();
    } else if (!photosCovered && this.photos.activeActivityId) {
      await this.photos.loadActivityDetail(this.photos.activeActivityId);
    }
    if (!reportsCovered && this.semesterReports.hasLoaded) {
      await this.semesterReports.loadOverview();
    }
  }

  async notifyFaceCacheCleared(): Promise<void> {
    if (this.photos.activeActivityId) {
      await this.photos.faceReview.loadActivityFaceState(this.photos.activeActivityId, {
        autoStart: false,
      });
    }
  }

  async selectSemester(semesterId: string): Promise<void> {
    this.ensureVaultBound();
    this.preferredSemesterId = semesterId;
    this.persistPreferredSemesterIfNeeded(semesterId);
    const matched = this.semesters.find((s) => s.id === semesterId);
    if (matched && !structuralEqual(this.activeSemester, matched)) {
      this.activeSemester = matched;
    }
    this.photos.closeActivity();
    this.photos.viewingUnassigned = false;
    this.semesterReports.closeStudentPicker();
    this.semesterReports.quickUndoDone = null;

    const tasks: Promise<void>[] = [];
    if (this.photos.hasLoaded || this.activeTab === 'photoActivities') {
      tasks.push(this.photos.loadOverview());
    }
    if (
      this.semesterReports.hasLoaded ||
      (this.activeTab === 'reports' && this.reportsSubTab === 'semesterPhoto')
    ) {
      tasks.push(this.semesterReports.loadOverview());
    }
    if (tasks.length > 0) {
      await Promise.all(tasks);
    }
  }

  async createSemester(input: CreateSemesterInput): Promise<Semester | null> {
    return this.runTrackedMutation(
      async () => {
        const created = await this.deps.vault.mutate({ op: 'createSemester', input });
        this.preferredSemesterId = created.id;
        return created;
      },
      () => this.notifySemestersChanged()
    );
  }

  async updateSemester(input: UpdateSemesterInput): Promise<Semester | null> {
    return this.runTrackedMutation(
      () => this.deps.vault.mutate({ op: 'updateSemester', input }),
      () => this.notifySemestersChanged()
    );
  }

  async setSemesterArchived(semesterId: string, archived: boolean): Promise<Semester | null> {
    return this.runTrackedMutation(
      () =>
        this.deps.vault.mutate({
          op: 'setSemesterArchived',
          semesterId,
          archived,
        }),
      () => this.notifySemestersChanged()
    );
  }

  async deleteSemester(semesterId: string): Promise<boolean> {
    const result = await this.runTrackedMutation(
      async () => {
        await this.deps.vault.mutate({ op: 'deleteSemester', semesterId });
        if (this.preferredSemesterId === semesterId) {
          this.preferredSemesterId = null;
        }
        return true;
      },
      () => this.notifySemestersChanged()
    );
    return result === true;
  }

  // ========================================================================
  // Navigation, Toasts & Media URLs
  // ========================================================================

  async setActiveTab(tab: ClassroomTab): Promise<void> {
    if (
      this.activeTab === 'reports' &&
      tab !== 'reports' &&
      this.reportsSubTab === 'monthlyNarrative' &&
      this.reports.isReportEditorDirty
    ) {
      if (!(await this.reports.flushReportDraft())) return;
    }
    this.activeTab = tab;
    if (tab !== 'students') {
      this.inspectedStudentId = null;
      this.inspectedStudentDetail = null;
    }
    if (tab !== 'dailyLog') {
      this.dailyLog.clearPeekOnTabLeave();
    } else if (this.activeClass) {
      void this.dailyLog.loadDailyLog();
    }
    if (tab === 'photoActivities' && this.activeClass) {
      void this.photos.loadOverview();
    }
    if (tab === 'reports' && this.activeClass) {
      if (this.reportsSubTab === 'semesterPhoto') {
        void this.semesterReports.loadOverview();
      } else {
        void this.reports.loadReportCycles();
      }
    }
  }

  async setReportsSubTab(subTab: ClassroomReportsSubTab): Promise<void> {
    if (this.reportsSubTab === subTab) {
      return;
    }
    if (this.reportsSubTab === 'monthlyNarrative' && this.reports.isReportEditorDirty) {
      if (!(await this.reports.flushReportDraft())) return;
    }
    this.reportsSubTab = subTab;
    if (this.activeClass) {
      if (subTab === 'semesterPhoto') {
        void this.semesterReports.loadOverview();
      } else {
        void this.reports.loadReportCycles();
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

  resolveMediaUrl(relativePath: string | null | undefined): string {
    const vaultRoot = this.deps.getVaultPath();
    if (!vaultRoot || !relativePath) {
      return '';
    }
    return this.deps.shell.resolveClassroomPhotoUrl(vaultRoot, relativePath);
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
        followUps.push(this.dailyLog.loadDailyLog());
      } else if (!workspace.activeClass) {
        this.dailyLog.clearForNoActiveClass();
      }

      if (workspace.activeClass && (this.activeTab === 'photoActivities' || this.photos.hasLoaded)) {
        followUps.push(this.photos.loadOverview());
      } else if (!workspace.activeClass) {
        this.photos.resetForClassSwitch();
      }

      if (workspace.activeClass && (this.activeTab === 'reports' || this.reports.hasLoadedReports)) {
        followUps.push(this.reports.loadReportCycles(options));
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
      if (!(await this.reports.flushReportDraft())) return;
    }
    this.preferredClassId = classId;
    this.resetPerClassTransientState();
    this.persistPreferredClassIfNeeded(classId);
    await this.loadWorkspace();
  }

  // ========================================================================
  // Cross-Tab Navigation Shortcuts
  // ========================================================================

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
    await Promise.all([this.dailyLog.loadDailyLog(), this.dailyLog.openStudentPeek(studentId)]);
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
    await this.dailyLog.loadDailyLog();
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

  async runTrackedMutation<T>(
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

  async runMutation<T>(fn: () => Promise<T>): Promise<T | null> {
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
    this.semesters = [];
    this.activeSemester = null;
    this.preferredSemesterId = null;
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
    this.studentFaceReferenceCounts = [];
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
