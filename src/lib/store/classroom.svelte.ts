import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  Class,
  ClassroomTab,
  CreateClassInput,
  CreateClassWithStudentsInput,
  CreateLearningDomainInput,
  CreateReportSectionInput,
  CreateStudentInput,
  LearningDomain,
  ManageClassTab,
  ReportSection,
  Student,
  StudentInspectorDetail,
  StudentWindowCount,
  UpdateClassInput,
  UpdateLearningDomainInput,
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

  hasLoaded = $state<boolean>(false);
  isLoading = $state<boolean>(false);
  isLoadingInspector = $state<boolean>(false);
  isMutating = $state<boolean>(false);
  errorMessage = $state<string | null>(null);
  externalSyncCounter = $state<number>(0);

  private loadSeq = 0;
  private inspectorSeq = 0;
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

  inspectedStudent = $derived.by(() => {
    if (!this.inspectedStudentId) {
      return null;
    }
    return this.students.find((s) => s.id === this.inspectedStudentId) ?? null;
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

      if (this.inspectedStudentId) {
        const stillExists = this.students.some((s) => s.id === this.inspectedStudentId);
        if (!stillExists) {
          this.inspectedStudentId = null;
          this.inspectedStudentDetail = null;
        } else {
          void this.refreshInspectedStudent(this.inspectedStudentId);
        }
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
    this.persistPreferredClassIfNeeded(classId);
    await this.loadWorkspace();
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
    this.hasLoaded = false;
    this.isLoading = false;
    this.isLoadingInspector = false;
    this.isMutating = false;
    this.errorMessage = null;
  }
}
