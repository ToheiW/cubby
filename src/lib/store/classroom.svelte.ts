import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  Class,
  ClassroomTab,
  CoverageRadarFilter,
  CoverageRadarWindow,
  CreateClassInput,
  CreateClassWithStudentsInput,
  CreateLearningDomainInput,
  CreateObservationInput,
  CreateReportSectionInput,
  CreateStudentInput,
  CreateUnsortedNoteInput,
  LearningDomain,
  ManageClassTab,
  Observation,
  OpenClassCoverageRadar,
  QuickCaptureAnalysis,
  ReportSection,
  Student,
  StudentInspectorDetail,
  StudentPeekDetail,
  StudentWindowCount,
  TriageObservationDraft,
  UnsortedNote,
  UpdateClassInput,
  UpdateLearningDomainInput,
  UpdateObservationInput,
  UpdateReportSectionInput,
  UpdateStudentInput,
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
  classes = $state<Class[]>([]);
  activeClass = $state<Class | null>(null);
  preferredClassId = $state<string | null>(null);
  students = $state<Student[]>([]);
  studentWindowCounts = $state<StudentWindowCount[]>([]);
  learningDomains = $state<LearningDomain[]>([]);
  reportSections = $state<ReportSection[]>([]);
  unsortedNotesCount = $state<number>(0);
  sidebarUnsortedNotesCount = $state<number>(0);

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

  hasLoaded = $state<boolean>(false);
  isLoading = $state<boolean>(false);
  isLoadingInspector = $state<boolean>(false);
  isMutating = $state<boolean>(false);
  errorMessage = $state<string | null>(null);
  externalSyncCounter = $state<number>(0);

  private loadSeq = 0;
  private inspectorSeq = 0;
  private dailyLogSeq = 0;
  private peekSeq = 0;
  private prefillSeq = 0;
  private toastTimer: ReturnType<typeof setTimeout> | null = null;
  private boundVaultPath: string | null = null;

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

  constructor(private readonly deps: ClassroomStoreDeps) {}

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

  setActiveTab(tab: ClassroomTab): void {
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
    if (this.deps.isClassroomNavActive()) {
      void this.loadWorkspace(options);
    }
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
      const workspace = await this.deps.vault.query({
        op: 'getClassroomWorkspace',
        input: {
          preferredClassId: this.preferredClassId,
        },
      });
      if (generation !== this.deps.getVaultGeneration() || seq !== this.loadSeq) {
        return;
      }

      const prevStudents = this.students;
      const prevClasses = this.classes;
      const prevSections = this.reportSections;
      const prevDomains = this.learningDomains;

      this.classes = reconcileListByKey(this.classes, workspace.classes, (c) => c.id);
      if (!structuralEqual(this.activeClass, workspace.activeClass)) {
        this.activeClass = workspace.activeClass;
      }
      this.students = reconcileListByKey(this.students, workspace.students, (s) => s.id);
      this.studentWindowCounts = reconcileListByKey(
        this.studentWindowCounts,
        workspace.studentWindowCounts,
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
      this.hasLoaded = true;

      const resolvedActiveId = workspace.activeClass?.id ?? null;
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
        followUps.push(this.loadDailyLog(options));
      } else if (!workspace.activeClass) {
        this.coverageRadar = null;
        this.observations = [];
        this.unsortedNotes = [];
      }

      if (followUps.length > 0) {
        await Promise.all(followUps);
      }

      if (
        options?.external &&
        (!structuralEqual(prevStudents, this.students) ||
          !structuralEqual(prevClasses, this.classes) ||
          !structuralEqual(prevSections, this.reportSections) ||
          !structuralEqual(prevDomains, this.learningDomains))
      ) {
        this.externalSyncCounter += 1;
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
    this.preferredClassId = classId;
    this.inspectedStudentId = null;
    this.inspectedStudentDetail = null;
    this.peekedStudentId = null;
    this.peekedStudentDetail = null;
    this.logStudentId = null;
    this.logWholeClassOnly = false;
    this.highlightedObservationId = null;
    this.persistPreferredClassIfNeeded(classId);
    await this.loadWorkspace();
  }

  async loadDailyLog(options?: { external?: boolean }): Promise<void> {
    const activeClass = this.activeClass;
    if (!activeClass) {
      this.coverageRadar = null;
      this.observations = [];
      this.unsortedNotes = [];
      return;
    }

    const generation = this.deps.getVaultGeneration();
    const seq = ++this.dailyLogSeq;
    if (!this.hasLoadedDailyLog) {
      this.isLoadingDailyLog = true;
    }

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

      const prevRadar = this.coverageRadar;
      const prevObs = this.observations;
      const prevUnsorted = this.unsortedNotes;

      if (!structuralEqual(this.coverageRadar, radar)) {
        this.coverageRadar = radar;
      }
      this.observations = reconcileListByKey(this.observations, obs, (o) => o.id);
      this.unsortedNotes = reconcileListByKey(this.unsortedNotes, unsorted, (n) => n.id);
      this.hasLoadedDailyLog = true;

      if (
        options?.external &&
        (!structuralEqual(prevRadar, this.coverageRadar) ||
          !structuralEqual(prevObs, this.observations) ||
          !structuralEqual(prevUnsorted, this.unsortedNotes))
      ) {
        this.externalSyncCounter += 1;
      }
    } catch (err) {
      if (generation !== this.deps.getVaultGeneration() || seq !== this.dailyLogSeq) {
        return;
      }
      this.errorMessage = formatError(err);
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
    let prefillText = `@${student.shortName} `;
    if (this.activeClass) {
      const probe = `@"${student.shortName}`;
      const analysis = await this.analyzeQuickCapture(probe, probe.length);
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
    if (!this.hasLoaded || this.activeClass?.id !== classId) {
      this.preferredClassId = classId;
      this.persistPreferredClassIfNeeded(classId);
      await this.loadWorkspace();
    }
    this.activeTab = 'dailyLog';
    await Promise.all([this.loadDailyLog(), this.openStudentPeek(studentId)]);
  }

  async openObservationFromPalette(observationId: string, classId: string): Promise<void> {
    if (!this.hasLoaded || this.activeClass?.id !== classId) {
      this.preferredClassId = classId;
      this.persistPreferredClassIfNeeded(classId);
      await this.loadWorkspace();
    }
    this.logSearchQuery = '';
    this.logStudentId = null;
    this.logWholeClassOnly = false;
    this.logDomainId = null;
    this.logQuotesOnly = false;
    this.logMilestonesOnly = false;
    this.logStarredOnly = false;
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
      this.errorMessage = formatError(err);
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
    this.isMutating = true;
    const generation = this.deps.getVaultGeneration();
    try {
      const result = await fn();
      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      await this.loadWorkspace();
      await this.deps.syncSnapshot();
      return result;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isMutating = false;
      }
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
    const sourcePath = await this.deps.shell.pickImageFile({
      title: 'Choose Student Avatar Photo',
    });
    if (!sourcePath) {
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

  reset(): void {
    this.loadSeq += 1;
    this.inspectorSeq += 1;
    this.dailyLogSeq += 1;
    this.peekSeq += 1;
    this.prefillSeq += 1;
    this.dismissCaptureToast();
    this.boundVaultPath = null;
    this.activeTab = 'dailyLog';
    this.classes = [];
    this.activeClass = null;
    this.preferredClassId = null;
    this.students = [];
    this.studentWindowCounts = [];
    this.learningDomains = [];
    this.reportSections = [];
    this.unsortedNotesCount = 0;
    this.sidebarUnsortedNotesCount = 0;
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
    this.highlightedObservationId = null;
    this.pendingReportStudentId = null;
    this.hasLoaded = false;
    this.isLoading = false;
    this.isLoadingInspector = false;
    this.isMutating = false;
    this.errorMessage = null;
  }
}
