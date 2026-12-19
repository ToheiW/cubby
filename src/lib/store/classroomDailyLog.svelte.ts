import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reconcileListByKey, structuralEqual } from '$lib/store/storeUtils';
import type {
  Class,
  CoverageRadarFilter,
  CoverageRadarWindow,
  CreateObservationInput,
  CreateUnsortedNoteInput,
  Observation,
  OpenClassCoverageRadar,
  QuickCaptureAnalysis,
  Student,
  StudentPeekDetail,
  TriageObservationDraft,
  UnsortedNote,
  UpdateObservationInput,
} from '$lib/types';

export interface ClassroomDailyLogHost {
  vault: VaultClient;
  getVaultGeneration: () => number;
  getActiveClass: () => Class | null;
  getStudents: () => Student[];
  setErrorMessage: (message: string | null) => void;
  showCaptureToast: (message: string) => void;
  activateDailyLogTab: () => void;
  runMutation: <T>(fn: () => Promise<T>) => Promise<T | null>;
}

export class ClassroomDailyLogController {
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

  private dailyLogSeq = 0;
  private peekSeq = 0;
  private prefillSeq = 0;

  peekedStudent = $derived.by(() => {
    if (!this.peekedStudentId) {
      return null;
    }
    return this.host.getStudents().find((s) => s.id === this.peekedStudentId) ?? null;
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

  constructor(private readonly host: ClassroomDailyLogHost) {}

  consumeInlineComposerPrefill(seq: number): void {
    if (this.inlineComposerPrefill?.seq === seq) {
      this.inlineComposerPrefill = null;
    }
  }

  clearPeekOnTabLeave(): void {
    this.peekedStudentId = null;
    this.peekedStudentDetail = null;
  }

  clearForNoActiveClass(): void {
    this.coverageRadar = null;
    this.observations = [];
    this.unsortedNotes = [];
  }

  syncPeekedStudentWithRoster(students: Student[]): Promise<void> | null {
    if (!this.peekedStudentId) {
      return null;
    }
    const stillExists = students.some((s) => s.id === this.peekedStudentId);
    if (!stillExists) {
      this.peekedStudentId = null;
      this.peekedStudentDetail = null;
      return null;
    }
    return this.refreshPeekedStudent(this.peekedStudentId);
  }

  prepareObservationFocusFromPalette(observationId: string): void {
    this.logSearchQuery = '';
    this.logStudentId = null;
    this.logWholeClassOnly = false;
    this.logDomainId = null;
    this.logQuotesOnly = false;
    this.logMilestonesOnly = false;
    this.logStarredOnly = false;
    this.pendingObservationFocus = observationId;
    this.highlightedObservationId = observationId;
  }

  resetForClassSwitch(): void {
    this.dailyLogSeq++;
    this.dailyLogError = null;
    this.hasLoadedDailyLog = false;
    this.isLoadingDailyLog = false;
    this.inlineComposerPrefill = null;
    this.coverageRadar = null;
    this.observations = [];
    this.unsortedNotes = [];
    this.peekedStudentId = null;
    this.peekedStudentDetail = null;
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
  }

  async loadDailyLog(): Promise<void> {
    const activeClass = this.host.getActiveClass();
    if (!activeClass) {
      this.coverageRadar = null;
      this.observations = [];
      this.unsortedNotes = [];
      return;
    }

    const generation = this.host.getVaultGeneration();
    const seq = ++this.dailyLogSeq;
    this.dailyLogError = null;
    this.isLoadingDailyLog = true;

    const classId = activeClass.id;
    const window = this.radarWindow;
    const searchQuery = this.logSearchQuery.trim();

    try {
      const [radar, obs, unsorted] = await Promise.all([
        this.host.vault.query({
          op: 'getOpenCoverageRadar',
          input: {
            classId,
            window,
            includeInactive: false,
          },
        }),
        this.host.vault.query({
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
        this.host.vault.query({
          op: 'listUnsortedNotes',
          classId,
        }),
      ]);

      if (
        generation !== this.host.getVaultGeneration() ||
        seq !== this.dailyLogSeq ||
        this.host.getActiveClass()?.id !== classId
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
      if (generation !== this.host.getVaultGeneration() || seq !== this.dailyLogSeq) {
        return;
      }
      this.dailyLogError = formatError(err);
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.dailyLogSeq) {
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
    const generation = this.host.getVaultGeneration();
    const seq = ++this.peekSeq;
    const isSameStudent = this.peekedStudentDetail?.student.id === studentId;
    if (!isSameStudent) {
      this.isLoadingPeek = true;
    }

    try {
      const detail = await this.host.vault.query({
        op: 'getStudentPeekDetail',
        input: {
          studentId,
          window: this.radarWindow,
        },
      });
      if (
        generation !== this.host.getVaultGeneration() ||
        seq !== this.peekSeq ||
        this.peekedStudentId !== studentId
      ) {
        return;
      }
      if (!structuralEqual(this.peekedStudentDetail, detail)) {
        this.peekedStudentDetail = detail;
      }
    } catch (err) {
      if (generation !== this.host.getVaultGeneration() || seq !== this.peekSeq) {
        return;
      }
      this.host.setErrorMessage(formatError(err));
    } finally {
      if (generation === this.host.getVaultGeneration() && seq === this.peekSeq) {
        this.isLoadingPeek = false;
      }
    }
  }

  async prefillDailyLogForStudent(student: Student): Promise<void> {
    const generation = this.host.getVaultGeneration();
    const classId = this.host.getActiveClass()?.id ?? null;
    let prefillText = `@${student.shortName} `;
    if (classId) {
      const probe = `@"${student.shortName}`;
      const analysis = await this.analyzeQuickCapture(probe, probe.length);
      if (
        generation !== this.host.getVaultGeneration() ||
        this.host.getActiveClass()?.id !== classId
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
    this.host.activateDailyLogTab();
    this.inlineComposerPrefill = {
      text: prefillText,
      seq: ++this.prefillSeq,
    };
  }

  async analyzeQuickCapture(
    rawText: string,
    cursorUtf16?: number
  ): Promise<QuickCaptureAnalysis | null> {
    const activeClass = this.host.getActiveClass();
    if (!activeClass) {
      return null;
    }
    const generation = this.host.getVaultGeneration();
    const classId = activeClass.id;
    try {
      return await this.host.vault.query({
        op: 'analyzeQuickCapture',
        input: {
          classId,
          rawText,
          cursorUtf16: cursorUtf16 ?? rawText.length,
        },
      });
    } catch (err) {
      if (generation === this.host.getVaultGeneration()) {
        this.host.setErrorMessage(formatError(err));
      }
      return null;
    }
  }

  async createObservation(
    input: CreateObservationInput,
    options?: { toastLabel?: string }
  ): Promise<Observation | null> {
    const created = await this.host.runMutation(() =>
      this.host.vault.mutate({
        op: 'createObservation',
        input,
      })
    );
    if (created && options?.toastLabel) {
      this.host.showCaptureToast(options.toastLabel);
    }
    return created;
  }

  async updateObservation(input: UpdateObservationInput): Promise<Observation | null> {
    return this.host.runMutation(() =>
      this.host.vault.mutate({
        op: 'updateObservation',
        input,
      })
    );
  }

  async deleteObservation(observationId: string): Promise<boolean> {
    const result = await this.host.runMutation(async () => {
      await this.host.vault.mutate({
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
    const created = await this.host.runMutation(() =>
      this.host.vault.mutate({
        op: 'createUnsortedNote',
        input,
      })
    );
    if (created && options?.toastLabel) {
      this.host.showCaptureToast(options.toastLabel);
    }
    return created;
  }

  async triageUnsortedNote(
    noteId: string,
    drafts: TriageObservationDraft[],
    options?: { toastLabel?: string }
  ): Promise<Observation[] | null> {
    const created = await this.host.runMutation(() =>
      this.host.vault.mutate({
        op: 'triageUnsortedNote',
        noteId,
        drafts,
      })
    );
    if (created && options?.toastLabel) {
      this.host.showCaptureToast(options.toastLabel);
    }
    return created;
  }

  async dismissUnsortedNote(noteId: string): Promise<boolean> {
    const result = await this.host.runMutation(async () => {
      await this.host.vault.mutate({
        op: 'dismissUnsortedNote',
        noteId,
      });
      return true;
    });
    return result === true;
  }

  reset(): void {
    this.dailyLogSeq += 1;
    this.peekSeq += 1;
    this.prefillSeq += 1;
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
  }
}
