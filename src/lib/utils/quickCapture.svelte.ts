import type { ClassroomStore } from '$lib/store/classroom.svelte';
import type {
  Observation,
  QuickCaptureAnalysis,
  QuickCaptureAutocompleteSuggestion,
  TriageObservationDraft,
  UnsortedNote,
} from '$lib/types';
import { buildObservedAtValue } from '$lib/utils/dailyLogFormat';

export type QuickCaptureMode = 'observation' | 'unsorted';

export type QuickCaptureSubmitResult =
  | { kind: 'observation'; observation: Observation }
  | { kind: 'unsorted'; note: UnsortedNote };

export interface QuickCaptureControllerOptions {
  classroom: ClassroomStore;
  initialText?: string;
  initialMode?: QuickCaptureMode;
  toastOnSave?: boolean;
}

/**
 * Shared Svelte 5 reactive controller for all three Quick Capture entry points
 * (`⌘K` leading `@`, global `⌘J` modal, and Daily Log inline composer).
 * Delegates 100% of `@Student`/`#domain` parsing, autocomplete, and token replacement
 * to Phase 1's pure-Rust parser via `classroom.dailyLog.analyzeQuickCapture`.
 */
export class QuickCaptureController {
  rawText = $state<string>('');
  cursorUtf16 = $state<number>(0);
  mode = $state<QuickCaptureMode>('observation');

  isQuote = $state<boolean>(false);
  isMilestone = $state<boolean>(false);
  starred = $state<boolean>(false);
  contextText = $state<string>('');
  observedDate = $state<string>('');
  observedTime = $state<string>('');

  analysis = $state<QuickCaptureAnalysis | null>(null);
  lastAnalyzedText = $state<string>('');
  isAnalyzing = $state<boolean>(false);
  isSaving = $state<boolean>(false);
  isCreatingDomain = $state<string | null>(null);
  errorMessage = $state<string | null>(null);

  autocompleteDismissed = $state<boolean>(false);
  activeSuggestionIndex = $state<number>(0);

  private analyzeSeq = 0;
  private readonly classroom: ClassroomStore;
  private readonly toastOnSave: boolean;

  constructor(options: QuickCaptureControllerOptions) {
    this.classroom = options.classroom;
    this.toastOnSave = options.toastOnSave ?? false;
    this.mode = options.initialMode ?? 'observation';
    if (options.initialText) {
      this.rawText = options.initialText;
      this.cursorUtf16 = options.initialText.length;
    }
  }

  suggestions = $derived.by((): QuickCaptureAutocompleteSuggestion[] => {
    if (this.mode !== 'observation' || this.autocompleteDismissed || !this.analysis) {
      return [];
    }
    if (!this.analysis.autocompleteTrigger) {
      return [];
    }
    return this.analysis.autocompleteSuggestions;
  });

  clampedSuggestionIndex = $derived(
    this.suggestions.length === 0
      ? -1
      : Math.min(Math.max(0, this.activeSuggestionIndex), this.suggestions.length - 1)
  );

  ambiguousItems = $derived(this.mode === 'observation' ? (this.analysis?.ambiguousItems ?? []) : []);
  unmatchedMentions = $derived(
    this.mode === 'observation' ? (this.analysis?.unmatchedMentions ?? []) : []
  );
  unknownDomains = $derived(this.mode === 'observation' ? (this.analysis?.unknownDomains ?? []) : []);
  resolvedDomains = $derived(
    this.mode === 'observation' ? (this.analysis?.resolvedDomains ?? []) : []
  );

  resolvedStudents = $derived.by(() => {
    if (this.mode !== 'observation' || !this.analysis) {
      return [];
    }
    return this.analysis.parse.studentIds
      .map((id) => this.classroom.studentById.get(id))
      .filter((s): s is NonNullable<typeof s> => Boolean(s));
  });

  cleanProsePreview = $derived(this.analysis?.parse.body ?? '');

  hasBlockingIssues = $derived(
    this.mode === 'observation' &&
      (this.ambiguousItems.length > 0 ||
        this.unmatchedMentions.length > 0 ||
        this.unknownDomains.length > 0)
  );

  isWholeClass = $derived(
    this.mode === 'observation' &&
      this.rawText.trim().length > 0 &&
      !this.hasBlockingIssues &&
      (this.analysis?.parse.studentIds.length ?? 0) === 0
  );

  canSubmit = $derived.by(() => {
    if (!this.classroom.activeClass || this.isSaving) {
      return false;
    }
    const trimmed = this.rawText.trim();
    if (!trimmed) {
      return false;
    }
    if (this.mode === 'unsorted') {
      return true;
    }
    if (this.hasBlockingIssues) {
      return false;
    }
    if (this.analysis && this.lastAnalyzedText === this.rawText) {
      return this.analysis.parse.body.trim().length > 0;
    }
    return true;
  });

  setMode(nextMode: QuickCaptureMode): void {
    this.mode = nextMode;
    this.errorMessage = null;
    if (nextMode === 'observation' && this.rawText.trim().length > 0) {
      void this.analyzeNow();
    }
  }

  updateInput(nextText: string, nextCursorUtf16: number = nextText.length): void {
    this.rawText = nextText;
    this.cursorUtf16 = nextCursorUtf16;
    this.autocompleteDismissed = false;
    this.activeSuggestionIndex = 0;
    this.errorMessage = null;

    if (this.mode !== 'observation' || nextText.length === 0) {
      this.analyzeSeq += 1;
      this.analysis = null;
      this.lastAnalyzedText = nextText;
      this.isAnalyzing = false;
      return;
    }

    void this.analyzeNow();
  }

  updateCursor(nextCursorUtf16: number): void {
    if (this.cursorUtf16 === nextCursorUtf16) {
      return;
    }
    this.cursorUtf16 = nextCursorUtf16;
    this.autocompleteDismissed = false;
    if (this.mode === 'observation' && this.rawText.length > 0) {
      void this.analyzeNow();
    }
  }

  dismissAutocomplete(): void {
    this.autocompleteDismissed = true;
  }

  moveSuggestion(delta: number): void {
    const count = this.suggestions.length;
    if (count === 0) {
      return;
    }
    const base = this.clampedSuggestionIndex < 0 ? 0 : this.clampedSuggestionIndex;
    this.activeSuggestionIndex = (base + delta + count) % count;
  }

  applySuggestion(index: number = this.clampedSuggestionIndex): {
    text: string;
    cursorUtf16: number;
  } | null {
    const suggestion = this.suggestions[index];
    if (!suggestion) {
      return null;
    }
    this.rawText = suggestion.insertedText;
    this.cursorUtf16 = suggestion.insertedCursorUtf16;
    this.autocompleteDismissed = false;
    this.activeSuggestionIndex = 0;
    this.errorMessage = null;
    void this.analyzeNow();
    return {
      text: suggestion.insertedText,
      cursorUtf16: suggestion.insertedCursorUtf16,
    };
  }

  applyResolvedText(nextText: string): { text: string; cursorUtf16: number } {
    this.rawText = nextText;
    this.cursorUtf16 = nextText.length;
    this.autocompleteDismissed = true;
    this.activeSuggestionIndex = 0;
    this.errorMessage = null;
    void this.analyzeNow();
    return {
      text: nextText,
      cursorUtf16: nextText.length,
    };
  }

  async createUnknownDomain(name: string): Promise<boolean> {
    if (this.isCreatingDomain) {
      return false;
    }
    this.isCreatingDomain = name;
    this.errorMessage = null;
    try {
      const created = await this.classroom.createLearningDomain({ name });
      if (!created) {
        if (this.classroom.errorMessage) {
          this.errorMessage = this.classroom.errorMessage;
          this.classroom.clearError();
        }
        return false;
      }
      await this.analyzeNow();
      return true;
    } finally {
      this.isCreatingDomain = null;
    }
  }

  async analyzeNow(): Promise<QuickCaptureAnalysis | null> {
    const activeClass = this.classroom.activeClass;
    if (!activeClass || this.mode !== 'observation') {
      return null;
    }
    const classId = activeClass.id;
    const vaultGeneration = this.classroom.getVaultGeneration();
    const targetText = this.rawText;
    const targetCursor = this.cursorUtf16;
    if (targetText.length === 0) {
      this.analyzeSeq += 1;
      this.analysis = null;
      this.lastAnalyzedText = '';
      this.isAnalyzing = false;
      return null;
    }

    const seq = ++this.analyzeSeq;
    this.isAnalyzing = true;
    try {
      const result = await this.classroom.dailyLog.analyzeQuickCapture(targetText, targetCursor);
      if (
        seq !== this.analyzeSeq ||
        vaultGeneration !== this.classroom.getVaultGeneration() ||
        this.classroom.activeClass?.id !== classId ||
        this.rawText !== targetText
      ) {
        return null;
      }
      this.analysis = result;
      this.lastAnalyzedText = targetText;
      if (this.activeSuggestionIndex >= (result?.autocompleteSuggestions.length ?? 0)) {
        this.activeSuggestionIndex = 0;
      }
      return result;
    } finally {
      if (seq === this.analyzeSeq) {
        this.isAnalyzing = false;
      }
    }
  }

  /**
   * Validates the current observation draft against the Rust parser and returns
   * a structured draft payload (shared by direct Observation capture and Unsorted triage).
   */
  async resolveValidatedObservationDraft(): Promise<{
    draft: TriageObservationDraft;
    studentNames: string[];
  } | null> {
    const activeClass = this.classroom.activeClass;
    if (!activeClass) {
      return null;
    }

    const trimmedRaw = this.rawText.trim();
    if (!trimmedRaw) {
      this.errorMessage = 'Type an observation before saving.';
      return null;
    }

    // Ensure Rust analysis is strictly up-to-date with current rawText before saving
    let currentAnalysis = this.analysis;
    if (!currentAnalysis || this.lastAnalyzedText !== this.rawText) {
      currentAnalysis = await this.analyzeNow();
    }
    if (!currentAnalysis) {
      this.errorMessage = 'Could not parse observation.';
      return null;
    }

    if (currentAnalysis.ambiguousItems.length > 0) {
      this.errorMessage = 'Resolve ambiguous @mentions or keep them as plain text before saving.';
      return null;
    }
    if (currentAnalysis.unmatchedMentions.length > 0) {
      this.errorMessage = 'Resolve unknown @mentions or keep them as plain text before saving.';
      return null;
    }
    if (currentAnalysis.unknownDomains.length > 0) {
      this.errorMessage = 'Create or keep unknown #domains as plain text before saving.';
      return null;
    }

    const body = currentAnalysis.parse.body.trim();
    if (!body) {
      this.errorMessage = 'Add a note about what you observed.';
      return null;
    }

    const studentNames = currentAnalysis.parse.studentIds
      .map((id) => this.classroom.studentById.get(id)?.shortName)
      .filter((name): name is string => Boolean(name));

    return {
      draft: {
        rawText: body,
        studentIds: currentAnalysis.parse.studentIds,
        domainIds: currentAnalysis.resolvedDomainIds,
        isQuote: this.isQuote,
        isMilestone: this.isMilestone,
        starred: this.starred,
        contextText: this.contextText.trim() || null,
        observedAt: buildObservedAtValue(this.observedDate, this.observedTime),
      },
      studentNames,
    };
  }

  async submit(): Promise<QuickCaptureSubmitResult | null> {
    const activeClass = this.classroom.activeClass;
    if (!activeClass || this.isSaving) {
      return null;
    }

    const targetText = this.rawText;
    const trimmedRaw = targetText.trim();
    if (!trimmedRaw) {
      this.errorMessage = 'Type an observation before saving.';
      return null;
    }

    const classId = activeClass.id;
    const vaultGeneration = this.classroom.getVaultGeneration();
    const observedAt = buildObservedAtValue(this.observedDate, this.observedTime);

    this.errorMessage = null;
    this.isSaving = true;
    try {
      if (this.mode === 'unsorted') {
        const note = await this.classroom.dailyLog.createUnsortedNote(
          {
            classId,
            rawText: trimmedRaw,
            source: 'quick_capture',
            capturedAt: observedAt,
          },
          this.toastOnSave ? { toastLabel: 'Saved to Unsorted Notes' } : undefined
        );
        if (
          vaultGeneration !== this.classroom.getVaultGeneration() ||
          this.classroom.activeClass?.id !== classId
        ) {
          return note ? { kind: 'unsorted', note } : null;
        }
        if (!note) {
          if (this.classroom.errorMessage) {
            this.errorMessage = this.classroom.errorMessage;
            this.classroom.clearError();
          }
          return null;
        }
        if (this.rawText === targetText) {
          this.reset();
        }
        return { kind: 'unsorted', note };
      }

      const resolved = await this.resolveValidatedObservationDraft();
      if (
        !resolved ||
        vaultGeneration !== this.classroom.getVaultGeneration() ||
        this.classroom.activeClass?.id !== classId ||
        this.rawText !== targetText
      ) {
        return null;
      }

      const { draft, studentNames } = resolved;
      const toastLabel =
        studentNames.length > 0
          ? `Logged observation for ${studentNames.join(', ')}`
          : 'Logged whole-Class observation';

      const observation = await this.classroom.dailyLog.createObservation(
        {
          classId,
          rawText: draft.rawText,
          studentIds: draft.studentIds,
          domainIds: draft.domainIds,
          isQuote: draft.isQuote,
          isMilestone: draft.isMilestone,
          starred: draft.starred,
          contextText: draft.contextText,
          observedAt: draft.observedAt,
        },
        this.toastOnSave ? { toastLabel } : undefined
      );
      if (
        vaultGeneration !== this.classroom.getVaultGeneration() ||
        this.classroom.activeClass?.id !== classId
      ) {
        return observation ? { kind: 'observation', observation } : null;
      }
      if (!observation) {
        if (this.classroom.errorMessage) {
          this.errorMessage = this.classroom.errorMessage;
          this.classroom.clearError();
        }
        return null;
      }
      if (this.rawText === targetText) {
        this.reset();
      }
      return { kind: 'observation', observation };
    } finally {
      this.isSaving = false;
    }
  }

  reset(initialText: string = '', initialMode: QuickCaptureMode = 'observation'): void {
    this.analyzeSeq += 1;
    this.rawText = initialText;
    this.cursorUtf16 = initialText.length;
    this.mode = initialMode;
    this.isQuote = false;
    this.isMilestone = false;
    this.starred = false;
    this.contextText = '';
    this.observedDate = '';
    this.observedTime = '';
    this.analysis = null;
    this.lastAnalyzedText = '';
    this.isAnalyzing = false;
    this.errorMessage = null;
    this.autocompleteDismissed = false;
    this.activeSuggestionIndex = 0;
    if (initialText && initialMode === 'observation') {
      void this.analyzeNow();
    }
  }
}
