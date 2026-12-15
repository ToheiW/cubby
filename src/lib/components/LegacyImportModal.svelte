<script lang="ts">
  import {
    AlertTriangle,
    ArrowLeft,
    ArrowRight,
    CheckCircle2,
    Database,
    FolderOpen,
    Loader2,
    ShieldCheck,
    Sparkles,
    Users,
    X,
  } from 'lucide-svelte';
  import { onMount, untrack } from 'svelte';
  import { useClassroomStore, useDesktopShell } from '$lib/context/appContext';
  import type {
    LegacyImportInput,
    LegacyImportPreview,
    LegacyImportResult,
    LegacyImportTargetClass,
    Student,
    StudentMappingOverride,
    StudentMappingTarget,
    StudentMatchPlanRow,
  } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { formatBytes } from '$lib/utils/format';
  import {
    applyStudentPairingChange,
    applyStudentTargetChange,
    findOverrideForRow,
    listPhotoCoverageStudentsFromRows,
    summarizeLegacyImportCounts,
  } from '$lib/utils/legacyImport';

  interface Props {
    initialTargetClassId?: string | null;
    onOpenClassroom: (targetClassId: string) => void;
    onClose: () => void;
  }

  let { initialTargetClassId = null, onOpenClassroom, onClose }: Props = $props();

  const classroom = useClassroomStore();
  const shell = useDesktopShell();

  type WizardStep = 'select' | 'review' | 'result';
  type TargetClassMode = 'createFromFieldNotes' | 'createNew' | 'existingClass';

  let step = $state<WizardStep>('select');

  // Step 1 — Source paths & target class
  let detectLoading = $state(true);
  let useFieldNotes = $state(false);
  let fieldnotesPath = $state('');
  let fieldnotesAutoDetected = $state(false);
  let fieldnotesPathTouched = false;

  let usePhotoCoverage = $state(false);
  let photoVaultPath = $state('');
  let photoVaultAutoDetected = $state(false);
  let photoVaultPathTouched = false;

  let targetMode = $state<TargetClassMode>('createFromFieldNotes');
  let newClassName = $state('');
  let newClassAcademicYear = $state('');
  let selectedExistingClassIdOverride = $state(untrack(() => initialTargetClassId ?? ''));

  // Step 2 — Dry-run preview & overrides
  let previewLoading = $state(false);
  let preview = $state<LegacyImportPreview | null>(null);
  let existingTargetStudents = $state<Student[]>([]);
  let studentMappings = $state<StudentMappingOverride[]>([]);
  let preserveFaceConsent = $state(true);
  let consentTouched = false;
  let importPhotovaultInbox = $state(false);

  // Step 3 — Execution
  let isImporting = $state(false);
  let importResult = $state<LegacyImportResult | null>(null);
  let errorMessage = $state<string | null>(null);

  let previewSeq = 0;

  const activeClasses = $derived(classroom.classes.filter((c) => !c.archived));
  const hasExistingClasses = $derived(activeClasses.length > 0);
  const selectedExistingClassId = $derived.by(() => {
    if (
      selectedExistingClassIdOverride &&
      activeClasses.some((c) => c.id === selectedExistingClassIdOverride)
    ) {
      return selectedExistingClassIdOverride;
    }
    if (classroom.activeClass && !classroom.activeClass.archived) {
      return classroom.activeClass.id;
    }
    return activeClasses[0]?.id ?? '';
  });

  function syncTargetModeForSources() {
    if (!useFieldNotes && targetMode === 'createFromFieldNotes') {
      targetMode = hasExistingClasses && selectedExistingClassId ? 'existingClass' : 'createNew';
    }
  }

  const canProceedToReview = $derived.by(() => {
    const fnOk = !useFieldNotes || fieldnotesPath.trim().length > 0;
    const pcOk = !usePhotoCoverage || photoVaultPath.trim().length > 0;
    const hasSource =
      (useFieldNotes && fieldnotesPath.trim().length > 0) ||
      (usePhotoCoverage && photoVaultPath.trim().length > 0);
    if (!hasSource || !fnOk || !pcOk) {
      return false;
    }
    if (targetMode === 'createFromFieldNotes') {
      return useFieldNotes;
    }
    if (targetMode === 'createNew') {
      return newClassName.trim().length > 0;
    }
    return selectedExistingClassId.trim().length > 0;
  });

  const previewSummary = $derived(
    preview ? summarizeLegacyImportCounts(preview.counts) : null
  );

  const resultSummary = $derived(
    importResult ? summarizeLegacyImportCounts(importResult.counts) : null
  );

  const photoCoverageOptions = $derived(
    preview ? listPhotoCoverageStudentsFromRows(preview.studentMatches) : []
  );

  onMount(() => {
    let disposed = false;
    const vaultGen = classroom.getVaultGeneration();

    void (async () => {
      try {
        if (!classroom.hasLoaded) {
          await classroom.loadWorkspace();
        }
        const detected = await classroom.detectDefaultLegacySources();
        if (disposed || vaultGen !== classroom.getVaultGeneration()) {
          return;
        }
        if (detected.fieldnotesDbPath && !fieldnotesPathTouched) {
          fieldnotesPath = detected.fieldnotesDbPath;
          useFieldNotes = true;
          fieldnotesAutoDetected = true;
        }
        if (detected.photoVaultDir && !photoVaultPathTouched) {
          photoVaultPath = detected.photoVaultDir;
          usePhotoCoverage = true;
          photoVaultAutoDetected = true;
        }
      } catch {
        // Auto-detection failure is non-fatal; user can still pick paths manually.
      } finally {
        if (!disposed) {
          syncTargetModeForSources();
          detectLoading = false;
        }
      }
    })();

    return () => {
      disposed = true;
    };
  });

  function buildTargetClass(): LegacyImportTargetClass {
    if (targetMode === 'createFromFieldNotes' && useFieldNotes) {
      return { kind: 'createFromFieldNotes' };
    }
    if (targetMode === 'existingClass') {
      return { kind: 'existingClass', classId: selectedExistingClassId };
    }
    return {
      kind: 'createNew',
      name: newClassName.trim(),
      academicYear: newClassAcademicYear.trim() || null,
    };
  }

  function buildInput(includeExplicitConsent: boolean): LegacyImportInput {
    return {
      fieldnotesDbPath: useFieldNotes ? fieldnotesPath.trim() || null : null,
      photoVaultDir: usePhotoCoverage ? photoVaultPath.trim() || null : null,
      targetClass: buildTargetClass(),
      studentMappings,
      preserveFaceConsent: includeExplicitConsent ? preserveFaceConsent : null,
      importPhotovaultInbox: usePhotoCoverage ? importPhotovaultInbox : false,
    };
  }

  async function pickFieldNotesFile() {
    errorMessage = null;
    const picked = await shell.pickLegacyDatabaseFile({
      title: 'Choose FieldNotes Database (fieldnotes.db)',
    });
    if (picked) {
      fieldnotesPathTouched = true;
      fieldnotesPath = picked;
      useFieldNotes = true;
      fieldnotesAutoDetected = false;
      resetReviewState();
    }
  }

  async function pickPhotoVaultFolder() {
    errorMessage = null;
    const picked = await shell.pickFolder({
      title: 'Choose PhotoVault Folder',
    });
    if (picked) {
      photoVaultPathTouched = true;
      photoVaultPath = picked;
      usePhotoCoverage = true;
      photoVaultAutoDetected = false;
      resetReviewState();
    }
  }

  function resetReviewState() {
    preview = null;
    existingTargetStudents = [];
    studentMappings = [];
    consentTouched = false;
    importPhotovaultInbox = false;
    importResult = null;
  }

  async function runPreview(options: { resetConsentToDefault?: boolean } = {}): Promise<boolean> {
    const resetConsent = options.resetConsentToDefault ?? false;
    if (resetConsent) {
      consentTouched = false;
      studentMappings = [];
    }
    errorMessage = null;
    previewLoading = true;
    const seq = ++previewSeq;
    const vaultGen = classroom.getVaultGeneration();

    try {
      const nextPreview = await classroom.previewLegacyImport(
        buildInput(consentTouched)
      );
      if (seq !== previewSeq || vaultGen !== classroom.getVaultGeneration()) {
        return false;
      }

      if (!consentTouched) {
        preserveFaceConsent = nextPreview.defaultPreserveFaceConsent;
      }

      let targetStudents: Student[] = [];
      if (!nextPreview.targetClassIsNew) {
        targetStudents = await classroom.loadExistingStudentsForClass(
          nextPreview.targetClassId
        );
      }
      if (seq !== previewSeq || vaultGen !== classroom.getVaultGeneration()) {
        return false;
      }

      preview = nextPreview;
      existingTargetStudents = targetStudents;
      return true;
    } catch (err) {
      if (seq === previewSeq) {
        errorMessage = err instanceof Error ? err.message : String(err);
      }
      return false;
    } finally {
      if (seq === previewSeq) {
        previewLoading = false;
      }
    }
  }

  async function handleNextToReview() {
    if (!canProceedToReview || previewLoading) {
      return;
    }
    const ok = await runPreview({ resetConsentToDefault: true });
    if (ok) {
      step = 'review';
    }
  }

  async function handleConsentToggle(checked: boolean) {
    consentTouched = true;
    preserveFaceConsent = checked;
    await runPreview();
  }

  async function handleInboxToggle(checked: boolean) {
    importPhotovaultInbox = checked;
    await runPreview();
  }

  async function handlePairingChange(fieldnotesStudentId: string, rawPcId: string) {
    if (!preview) {
      return;
    }
    const nextPcId = rawPcId.trim().length > 0 ? rawPcId : null;
    studentMappings = applyStudentPairingChange(
      studentMappings,
      preview.studentMatches,
      fieldnotesStudentId,
      nextPcId
    );
    await runPreview();
  }

  async function handleTargetChange(row: StudentMatchPlanRow, rawValue: string) {
    let nextTarget: StudentMappingTarget | null = null;
    if (rawValue === '__create_new__') {
      nextTarget = { kind: 'createNew' };
    } else if (rawValue.startsWith('existing:')) {
      nextTarget = {
        kind: 'existingStudent',
        studentId: rawValue.slice('existing:'.length),
      };
    }
    studentMappings = applyStudentTargetChange(studentMappings, row, nextTarget);
    await runPreview();
  }

  function currentTargetSelectValue(row: StudentMatchPlanRow): string {
    const override = findOverrideForRow(studentMappings, row);
    if (!override?.target) {
      return '__auto__';
    }
    if (override.target.kind === 'createNew') {
      return '__create_new__';
    }
    return `existing:${override.target.studentId}`;
  }

  async function handleExecuteImport() {
    if (isImporting || previewLoading) {
      return;
    }
    errorMessage = null;
    importResult = null;
    isImporting = true;
    step = 'result';
    const vaultGen = classroom.getVaultGeneration();

    try {
      const res = await classroom.executeLegacyImport(buildInput(true));
      if (vaultGen !== classroom.getVaultGeneration()) {
        return;
      }
      importResult = res;
    } catch (err) {
      errorMessage = err instanceof Error ? err.message : String(err);
    } finally {
      isImporting = false;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape' || event.defaultPrevented || isImporting) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    onClose();
  }

  function rowKey(row: StudentMatchPlanRow): string {
    return row.fieldnotesStudentId
      ? `fn:${row.fieldnotesStudentId}`
      : `pc:${row.photoCoverageStudentId ?? row.resolvedStudentId}`;
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-[60] flex items-center justify-center bg-slate-950/55 p-4 backdrop-blur-[2px]"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget && !isImporting) {
      onClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="legacy-import-modal-title"
    data-testid="legacy-import-modal"
    tabindex="-1"
    class="lv-modal-enter flex max-h-[88vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <header class="flex items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
      <div class="flex items-center gap-2.5">
        <span
          class="flex h-8 w-8 items-center justify-center rounded-xl bg-emerald-50 text-emerald-700"
        >
          <Database class="h-4 w-4" aria-hidden="true" />
        </span>
        <div>
          <h2 id="legacy-import-modal-title" class="text-base font-semibold text-slate-900">
            Legacy Migration Importer
          </h2>
          <p class="text-[11px] text-slate-500">
            Read-only WAL-safe migration from FieldNotes &amp; Photo Coverage
          </p>
        </div>
      </div>

      <div class="flex items-center gap-3">
        <!-- Step indicator -->
        <ol class="hidden items-center gap-1.5 text-[11px] font-medium sm:flex">
          <li class="flex items-center gap-1.5">
            <span
              class="rounded-full px-2.5 py-0.5 {step === 'select'
                ? 'bg-slate-900 text-white'
                : 'bg-slate-100 text-slate-500'}"
            >
              1. Sources
            </span>
            <span class="text-slate-300" aria-hidden="true">→</span>
          </li>
          <li class="flex items-center gap-1.5">
            <span
              class="rounded-full px-2.5 py-0.5 {step === 'review'
                ? 'bg-slate-900 text-white'
                : 'bg-slate-100 text-slate-500'}"
            >
              2. Review &amp; Match
            </span>
            <span class="text-slate-300" aria-hidden="true">→</span>
          </li>
          <li>
            <span
              class="rounded-full px-2.5 py-0.5 {step === 'result'
                ? 'bg-slate-900 text-white'
                : 'bg-slate-100 text-slate-500'}"
            >
              3. Summary
            </span>
          </li>
        </ol>

        <button
          type="button"
          aria-label="Close Legacy Migration Importer"
          disabled={isImporting}
          onclick={onClose}
          class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 disabled:opacity-40"
        >
          <X class="h-4 w-4" />
        </button>
      </div>
    </header>

    <!-- Body -->
    <div class="flex-1 overflow-y-auto p-5">
      {#if errorMessage}
        <div
          role="alert"
          data-testid="legacy-import-error"
          class="mb-4 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-800"
        >
          <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-rose-600" aria-hidden="true" />
          <span>{errorMessage}</span>
        </div>
      {/if}

      {#if step === 'select'}
        <div data-testid="legacy-import-step-select" class="space-y-5">
          <p class="text-xs leading-relaxed text-slate-600">
            Select standalone <strong>FieldNotes</strong>, standalone <strong>Photo Coverage</strong>,
            or <strong>both together</strong> to merge them into one unified Class. Your original files
            are copied into a private temp directory before reading and are never modified or locked.
          </p>

          {#if detectLoading}
            <div class="flex items-center gap-2 text-xs text-slate-500">
              <Loader2 class="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              <span>Checking standard macOS legacy folders…</span>
            </div>
          {/if}

          <!-- Source 1: FieldNotes -->
          <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-4">
            <label class="flex cursor-pointer items-center justify-between gap-2">
              <div class="flex items-center gap-2.5">
                <input
                  type="checkbox"
                  data-testid="legacy-import-enable-fieldnotes"
                  bind:checked={useFieldNotes}
                  onchange={() => {
                    errorMessage = null;
                    syncTargetModeForSources();
                    resetReviewState();
                  }}
                  class="h-4 w-4 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600"
                />
                <div>
                  <span class="text-sm font-semibold text-slate-900">FieldNotes</span>
                  <span class="ml-1.5 text-xs text-slate-500">(fieldnotes.db)</span>
                </div>
              </div>
              {#if fieldnotesAutoDetected && fieldnotesPath}
                <span
                  data-testid="legacy-import-fieldnotes-autodetected"
                  class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700"
                >
                  <Sparkles class="h-3 w-3" aria-hidden="true" />
                  Auto-detected
                </span>
              {/if}
            </label>

            <div class="mt-3 flex items-center gap-2">
              <input
                type="text"
                aria-label="FieldNotes database path"
                data-testid="legacy-import-fieldnotes-path"
                placeholder="~/Library/Application Support/FieldNotes/fieldnotes.db"
                value={fieldnotesPath}
                oninput={(e) => {
                  fieldnotesPathTouched = true;
                  fieldnotesAutoDetected = false;
                  fieldnotesPath = (e.currentTarget as HTMLInputElement).value;
                  if (fieldnotesPath.trim().length > 0) {
                    useFieldNotes = true;
                  }
                  resetReviewState();
                }}
                class="min-w-0 flex-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 font-mono text-xs text-slate-800 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
              />
              <button
                type="button"
                data-testid="legacy-import-pick-fieldnotes"
                onclick={() => void pickFieldNotesFile()}
                class="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
              >
                <FolderOpen class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <span>Choose…</span>
              </button>
            </div>
            <p class="mt-1.5 text-[11px] text-slate-500">
              Imports Classes, Students, Learning Domains, Observations, Unsorted Notes, Monthly Reports, and Collation Groups.
            </p>
          </div>

          <!-- Source 2: Photo Coverage -->
          <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-4">
            <label class="flex cursor-pointer items-center justify-between gap-2">
              <div class="flex items-center gap-2.5">
                <input
                  type="checkbox"
                  data-testid="legacy-import-enable-photocoverage"
                  bind:checked={usePhotoCoverage}
                  onchange={() => {
                    errorMessage = null;
                    syncTargetModeForSources();
                    resetReviewState();
                  }}
                  class="h-4 w-4 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600"
                />
                <div>
                  <span class="text-sm font-semibold text-slate-900">Photo Coverage</span>
                  <span class="ml-1.5 text-xs text-slate-500">(PhotoVault folder)</span>
                </div>
              </div>
              {#if photoVaultAutoDetected && photoVaultPath}
                <span
                  data-testid="legacy-import-photovault-autodetected"
                  class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700"
                >
                  <Sparkles class="h-3 w-3" aria-hidden="true" />
                  Auto-detected
                </span>
              {/if}
            </label>

            <div class="mt-3 flex items-center gap-2">
              <input
                type="text"
                aria-label="PhotoVault folder path"
                data-testid="legacy-import-photovault-path"
                placeholder="~/Documents/PhotoVault"
                value={photoVaultPath}
                oninput={(e) => {
                  photoVaultPathTouched = true;
                  photoVaultAutoDetected = false;
                  photoVaultPath = (e.currentTarget as HTMLInputElement).value;
                  if (photoVaultPath.trim().length > 0) {
                    usePhotoCoverage = true;
                  }
                  resetReviewState();
                }}
                class="min-w-0 flex-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 font-mono text-xs text-slate-800 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
              />
              <button
                type="button"
                data-testid="legacy-import-pick-photovault"
                onclick={() => void pickPhotoVaultFolder()}
                class="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
              >
                <FolderOpen class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <span>Choose…</span>
              </button>
            </div>
            <p class="mt-1.5 text-[11px] text-slate-500">
              Imports Semesters, Photo Activities, Activity Rosters, Classroom Photos, Avatars, Photo Tags, and Report Selections.
            </p>
          </div>

          <!-- Target Class -->
          <div class="rounded-xl border border-slate-200 bg-white p-4">
            <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
              Target Cubby Class
            </h3>

            <div class="mt-3 space-y-2.5">
              {#if useFieldNotes}
                <label class="flex cursor-pointer items-start gap-2.5 text-xs">
                  <input
                    type="radio"
                    name="legacy-target-class-mode"
                    value="createFromFieldNotes"
                    checked={targetMode === 'createFromFieldNotes'}
                    onchange={() => (targetMode = 'createFromFieldNotes')}
                    class="mt-0.5 h-3.5 w-3.5 border-slate-300 text-emerald-600 focus:ring-emerald-600"
                  />
                  <div>
                    <span class="font-semibold text-slate-900">Create from FieldNotes</span>
                    <p class="text-[11px] text-slate-500">
                      Imports all FieldNotes Classes with their original names and attaches Photo Coverage to the active FieldNotes Class.
                    </p>
                  </div>
                </label>
              {/if}

              <div class="space-y-2 text-xs">
                <label class="flex cursor-pointer items-center gap-2.5">
                  <input
                    type="radio"
                    name="legacy-target-class-mode"
                    value="createNew"
                    checked={targetMode === 'createNew'}
                    onchange={() => (targetMode = 'createNew')}
                    class="h-3.5 w-3.5 border-slate-300 text-emerald-600 focus:ring-emerald-600"
                  />
                  <span class="font-semibold text-slate-900">Create a new Class</span>
                </label>
                {#if targetMode === 'createNew'}
                  <div class="grid grid-cols-1 gap-2 pl-6 sm:grid-cols-3">
                    <input
                      type="text"
                      aria-label="New Target Class name"
                      data-testid="legacy-import-new-class-name"
                      placeholder="Class name (e.g. K2 Bears)"
                      bind:value={newClassName}
                      class="sm:col-span-2 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                    />
                    <input
                      type="text"
                      aria-label="New Target Class academic year"
                      placeholder="Academic year (optional)"
                      bind:value={newClassAcademicYear}
                      class="rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                    />
                  </div>
                {/if}
              </div>

              {#if hasExistingClasses}
                <div class="space-y-2 text-xs">
                  <label class="flex cursor-pointer items-center gap-2.5">
                    <input
                      type="radio"
                      name="legacy-target-class-mode"
                      value="existingClass"
                      checked={targetMode === 'existingClass'}
                      onchange={() => (targetMode = 'existingClass')}
                      class="h-3.5 w-3.5 border-slate-300 text-emerald-600 focus:ring-emerald-600"
                    />
                    <span class="font-semibold text-slate-900">Merge into an existing Class</span>
                  </label>
                  {#if targetMode === 'existingClass'}
                    <div class="pl-6">
                      <select
                        aria-label="Existing Target Class"
                        data-testid="legacy-import-existing-class-select"
                        value={selectedExistingClassId}
                        onchange={(e) => {
                          selectedExistingClassIdOverride = (e.currentTarget as HTMLSelectElement).value;
                          resetReviewState();
                        }}
                        class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                      >
                        {#each activeClasses as cls (cls.id)}
                          <option value={cls.id}>
                            {cls.name}{cls.academicYear ? ` (${cls.academicYear})` : ''}
                          </option>
                        {/each}
                      </select>
                    </div>
                  {/if}
                </div>
              {/if}
            </div>
          </div>
        </div>
      {:else if step === 'review' && preview && previewSummary}
        <div data-testid="legacy-import-step-review" class="space-y-5">
          <!-- Summary cards -->
          <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
            <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5">
              <div class="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                Target Class
              </div>
              <div class="mt-1 flex items-center gap-2">
                <span class="truncate text-sm font-semibold text-slate-900">
                  {preview.targetClassName}
                </span>
                <span
                  class="rounded-full px-2 py-0.5 text-[10px] font-semibold {preview.targetClassIsNew
                    ? 'bg-emerald-50 text-emerald-700'
                    : 'bg-sky-50 text-sky-700'}"
                >
                  {preview.targetClassIsNew ? 'New Class' : 'Existing Class'}
                </span>
              </div>
            </div>

            <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5">
              <div class="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                Records Preview
              </div>
              <div
                data-testid="legacy-import-preview-counts"
                class="mt-1 flex items-baseline gap-2 text-sm font-semibold tabular-nums"
              >
                <span class="text-emerald-700">{previewSummary.totalNew} new</span>
                <span class="text-slate-300">·</span>
                <span class="text-slate-600">
                  {previewSummary.totalSkipped} already imported (skipped)
                </span>
              </div>
            </div>

            <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5">
              <div class="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                Estimated Copied Media
              </div>
              <div
                data-testid="legacy-import-estimated-bytes"
                class="mt-1 text-sm font-semibold tabular-nums text-slate-900"
              >
                {formatBytes(preview.estimatedCopiedMediaBytes)}
              </div>
            </div>
          </div>

          <!-- Per-entity count breakdown -->
          {#if previewSummary.rows.length > 0}
            <div class="flex flex-wrap gap-1.5">
              {#each previewSummary.rows as item (item.key)}
                <span
                  data-testid="legacy-import-count-{item.key}"
                  class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] text-slate-700 tabular-nums"
                >
                  <span class="font-medium">{item.label}:</span>
                  <span class="font-semibold text-emerald-700">{item.newCount} new</span>
                  {#if item.skippedCount > 0}
                    <span class="text-slate-400">/ {item.skippedCount} skipped</span>
                  {/if}
                </span>
              {/each}
            </div>
          {/if}

          <!-- Warnings & gallery trims -->
          {#if preview.warnings.length > 0}
            <div
              data-testid="legacy-import-warnings"
              class="rounded-xl border border-amber-200 bg-amber-50/80 p-3.5 text-xs text-amber-950"
            >
              <div class="flex items-center gap-1.5 font-semibold text-amber-900">
                <AlertTriangle class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                <span>Preview Notices ({preview.warnings.length})</span>
              </div>
              <ul class="mt-1.5 list-disc space-y-1 pl-5 text-[11px] text-amber-900">
                {#each preview.warnings as warning, idx (idx)}
                  <li>{warning.message}</li>
                {/each}
              </ul>
            </div>
          {/if}

          {#if preview.galleryOverflowTrims.length > 0}
            <div
              data-testid="legacy-import-gallery-trims"
              class="rounded-xl border border-sky-200 bg-sky-50/70 p-3.5 text-xs text-sky-950"
            >
              <div class="font-semibold text-sky-900">
                Reference Gallery Cap (20 per Student)
              </div>
              <ul class="mt-1 space-y-0.5 text-[11px] text-sky-900">
                {#each preview.galleryOverflowTrims as trim (trim.studentId)}
                  <li>
                    <strong>{trim.studentName}</strong>: {trim.legacyReferenceCount} legacy
                    references trimmed cleanly to {trim.keptReferenceCount} ({trim.trimmedCount} oldest photo refs omitted; enrolment portraits prioritized).
                  </li>
                {/each}
              </ul>
            </div>
          {/if}

          <!-- Biometric consent & PhotoVault/inbox toggles -->
          {#if usePhotoCoverage}
            <div class="space-y-3 rounded-xl border border-slate-200 bg-slate-50/60 p-4">
              <label class="flex cursor-pointer items-start gap-2.5 text-xs">
                <input
                  type="checkbox"
                  data-testid="legacy-import-preserve-consent-checkbox"
                  checked={preserveFaceConsent}
                  disabled={previewLoading}
                  onchange={(e) =>
                    void handleConsentToggle((e.currentTarget as HTMLInputElement).checked)}
                  class="mt-0.5 h-4 w-4 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600"
                />
                <div>
                  <div class="flex items-center gap-1.5 font-semibold text-slate-900">
                    <ShieldCheck class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
                    <span>
                      Preserve Face Matching Consent &amp; Reference Galleries
                      ({preview.legacyFaceConsentStudentCount} opted-in {preview.legacyFaceConsentStudentCount === 1
                        ? 'student'
                        : 'students'})
                    </span>
                  </div>
                  <p class="mt-1 text-[11px] leading-relaxed text-slate-600">
                    Raw ONNX embedding vectors are <strong>never</strong> imported into Cubby; CoreML
                    rebuilds each device’s local face cache on demand, and galleries over 20 are
                    trimmed to 20. If unchecked, all photos and tags still import with consent off
                    and face-bound tags demoted to <em>was a face tag</em>.
                  </p>
                </div>
              </label>

              {#if preview.photovaultInboxImageCount > 0}
                <label class="flex cursor-pointer items-start gap-2.5 border-t border-slate-200/80 pt-3 text-xs">
                  <input
                    type="checkbox"
                    data-testid="legacy-import-inbox-checkbox"
                    checked={importPhotovaultInbox}
                    disabled={previewLoading}
                    onchange={(e) =>
                      void handleInboxToggle((e.currentTarget as HTMLInputElement).checked)}
                    class="mt-0.5 h-4 w-4 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600"
                  />
                  <div>
                    <span class="font-semibold text-slate-900">
                      Import {preview.photovaultInboxImageCount} image{preview.photovaultInboxImageCount === 1
                        ? ''
                        : 's'} from PhotoVault/inbox/ as Unassigned Photos ({formatBytes(
                        preview.photovaultInboxBytes
                      )})
                    </span>
                  </div>
                </label>
              {/if}
            </div>
          {/if}

          <!-- Student Match Review Table -->
          <div>
            <div class="mb-2 flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5">
                <Users class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-600">
                  Student Match Review ({preview.studentMatches.length})
                </h3>
              </div>
              {#if previewLoading}
                <span class="inline-flex items-center gap-1 text-[11px] text-slate-500">
                  <Loader2 class="h-3 w-3 animate-spin" aria-hidden="true" />
                  Updating preview…
                </span>
              {/if}
            </div>

            {#if preview.studentMatches.length === 0}
              <p class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-4 text-xs text-slate-500">
                No Students found in the selected legacy sources for the target Class.
              </p>
            {:else}
              <div class="overflow-x-auto rounded-xl border border-slate-200 bg-white">
                <table
                  data-testid="legacy-import-student-match-table"
                  class="w-full border-collapse text-left text-xs"
                >
                  <thead>
                    <tr class="border-b border-slate-200 bg-slate-50/80 text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                      <th class="px-3 py-2">FieldNotes</th>
                      <th class="px-3 py-2">Photo Coverage</th>
                      <th class="px-3 py-2">Cubby Target</th>
                      <th class="px-3 py-2">Merged Result</th>
                    </tr>
                  </thead>
                  <tbody class="divide-y divide-slate-100">
                    {#each preview.studentMatches as row (rowKey(row))}
                      <tr data-testid="student-match-row-{row.resolvedStudentId}">
                        <td class="px-3 py-2.5 align-top">
                          {#if row.fieldnotesStudentId}
                            <div class="font-medium text-slate-900">{row.fieldnotesFullName}</div>
                            <div class="text-[11px] text-slate-500">
                              @{row.fieldnotesShortName}
                              {#if row.fieldnotesPronouns}
                                · {row.fieldnotesPronouns}
                              {/if}
                            </div>
                          {:else}
                            <span class="text-slate-400">—</span>
                          {/if}
                        </td>

                        <td class="px-3 py-2.5 align-top">
                          {#if useFieldNotes && usePhotoCoverage && row.fieldnotesStudentId}
                            <select
                              aria-label="Pair Photo Coverage student for {row.fieldnotesFullName ?? row.resolvedFullName}"
                              value={row.photoCoverageStudentId ?? ''}
                              disabled={previewLoading}
                              onchange={(e) =>
                                void handlePairingChange(
                                  row.fieldnotesStudentId!,
                                  (e.currentTarget as HTMLSelectElement).value
                                )}
                              class="w-full max-w-[200px] rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-600 focus:outline-none"
                            >
                              <option value="">Unpaired</option>
                              {#each photoCoverageOptions as pcOpt (pcOpt.id)}
                                <option value={pcOpt.id}>{pcOpt.name}</option>
                              {/each}
                            </select>
                            {#if row.photoCoverageStudentId}
                              <div class="mt-1 flex flex-wrap gap-1 text-[10px] text-slate-500">
                                {#if row.photoCoverageHasAvatar}
                                  <span class="rounded bg-slate-100 px-1.5 py-0.5">Avatar</span>
                                {/if}
                                {#if row.photoCoverageFaceConsent}
                                  <span class="rounded bg-emerald-50 px-1.5 py-0.5 text-emerald-700">
                                    Legacy consent
                                  </span>
                                {/if}
                              </div>
                            {/if}
                          {:else if row.photoCoverageStudentId}
                            <div class="font-medium text-slate-900">{row.photoCoverageName}</div>
                            <div class="mt-0.5 flex flex-wrap gap-1 text-[10px] text-slate-500">
                              {#if row.photoCoverageHasAvatar}
                                <span class="rounded bg-slate-100 px-1.5 py-0.5">Avatar</span>
                              {/if}
                              {#if row.photoCoverageFaceConsent}
                                <span class="rounded bg-emerald-50 px-1.5 py-0.5 text-emerald-700">
                                  Legacy consent
                                </span>
                              {/if}
                            </div>
                          {:else}
                            <span class="text-slate-400">—</span>
                          {/if}
                        </td>

                        <td class="px-3 py-2.5 align-top">
                          <select
                            aria-label="Cubby target for {row.resolvedFullName}"
                            value={currentTargetSelectValue(row)}
                            disabled={previewLoading}
                            onchange={(e) =>
                              void handleTargetChange(
                                row,
                                (e.currentTarget as HTMLSelectElement).value
                              )}
                            class="w-full max-w-[210px] rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-600 focus:outline-none"
                          >
                            <option value="__auto__">
                              Auto ({row.resolution === 'alreadyImported'
                                ? 'Already imported'
                                : row.matchedExistingName
                                  ? `Match ${row.matchedExistingName}`
                                  : 'Create new'})
                            </option>
                            <option value="__create_new__">Create new Student</option>
                            {#each existingTargetStudents as existingStu (existingStu.id)}
                              <option value="existing:{existingStu.id}">
                                Merge → {existingStu.fullName} (@{existingStu.shortName})
                              </option>
                            {/each}
                          </select>
                        </td>

                        <td class="px-3 py-2.5 align-top">
                          <div class="flex flex-wrap items-center gap-1.5">
                            <span class="font-medium text-slate-900">{row.resolvedFullName}</span>
                            <span class="font-mono text-[11px] text-slate-500">
                              @{row.resolvedShortName}
                            </span>
                            {#if row.resolution === 'alreadyImported'}
                              <span
                                class="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-semibold text-slate-600"
                              >
                                Already imported
                              </span>
                            {:else if row.resolution === 'matchExisting'}
                              <span
                                class="rounded-full bg-sky-50 px-2 py-0.5 text-[10px] font-semibold text-sky-700"
                              >
                                Match existing
                              </span>
                            {:else}
                              <span
                                class="rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700"
                              >
                                New
                              </span>
                            {/if}
                            {#if !row.resolvedActive}
                              <span
                                data-testid="student-match-archived-badge"
                                class="rounded-full bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-700"
                              >
                                Archived
                              </span>
                            {/if}
                          </div>

                          <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[10px] text-slate-500">
                            {#if row.resolvedPronouns}
                              <span>{row.resolvedPronouns}</span>
                            {/if}
                            {#if usePhotoCoverage}
                              <span
                                class="rounded px-1.5 py-0.5 {row.resolvedFaceConsent
                                  ? 'bg-emerald-50 text-emerald-700'
                                  : 'bg-slate-100 text-slate-500'}"
                              >
                                {row.resolvedFaceConsent ? 'Face consent ON' : 'Face consent off'}
                              </span>
                            {/if}
                          </div>

                          {#if row.collisionWarning}
                            <div class="mt-1 text-[11px] font-medium text-amber-700">
                              {row.collisionWarning}
                            </div>
                          {/if}
                        </td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              </div>
            {/if}
          </div>
        </div>
      {:else if step === 'result'}
        <div data-testid="legacy-import-step-result" class="space-y-5">
          {#if isImporting}
            <div
              data-testid="legacy-import-progress"
              class="flex flex-col items-center justify-center py-12 text-center"
            >
              <Loader2 class="h-8 w-8 animate-spin text-emerald-600" aria-hidden="true" />
              <h3 class="mt-4 text-sm font-semibold text-slate-900">
                Migrating records &amp; verifying media…
              </h3>
              <p class="mt-1 text-xs text-slate-500">
                Running atomic SQLite transaction with SHA-256 blob verification. Live legacy files
                stay untouched.
              </p>
            </div>
          {:else if importResult && resultSummary}
            <div class="rounded-2xl border border-emerald-200 bg-emerald-50/70 p-4">
              <div class="flex items-start gap-3">
                <CheckCircle2
                  class="mt-0.5 h-5 w-5 shrink-0 text-emerald-600"
                  aria-hidden="true"
                />
                <div>
                  <h3 class="text-sm font-semibold text-emerald-950">
                    Import complete into {importResult.targetClassName}
                  </h3>
                  <p class="mt-0.5 text-xs text-emerald-900">
                    {resultSummary.totalNew} new records imported, {resultSummary.totalSkipped}
                    already-imported records skipped, {importResult.copiedMediaFiles} media files
                    copied ({formatBytes(importResult.copiedMediaBytes)}).
                  </p>
                </div>
              </div>
            </div>

            {#if resultSummary.rows.length > 0}
              <div class="flex flex-wrap gap-1.5">
                {#each resultSummary.rows as item (item.key)}
                  <span
                    data-testid="legacy-import-result-{item.key}"
                    class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] text-slate-700 tabular-nums"
                  >
                    <span class="font-medium">{item.label}:</span>
                    <span class="font-semibold text-emerald-700">{item.newCount} imported</span>
                    {#if item.skippedCount > 0}
                      <span class="text-slate-400">/ {item.skippedCount} skipped</span>
                    {/if}
                  </span>
                {/each}
              </div>
            {/if}

            {#if importResult.galleryOverflowTrims.length > 0}
              <div class="rounded-xl border border-sky-200 bg-sky-50/70 p-3.5 text-xs text-sky-950">
                <div class="font-semibold text-sky-900">
                  Reference Gallery Cap Applied (20 per Student)
                </div>
                <ul class="mt-1 space-y-0.5 text-[11px] text-sky-900">
                  {#each importResult.galleryOverflowTrims as trim (trim.studentId)}
                    <li>
                      <strong>{trim.studentName}</strong>: {trim.keptReferenceCount} kept ({trim.trimmedCount} trimmed).
                    </li>
                  {/each}
                </ul>
              </div>
            {/if}

            {#if importResult.warnings.length > 0}
              <div class="rounded-xl border border-amber-200 bg-amber-50/80 p-3.5 text-xs text-amber-950">
                <div class="font-semibold text-amber-900">
                  Import Warnings ({importResult.warnings.length})
                </div>
                <ul class="mt-1.5 list-disc space-y-1 pl-5 text-[11px] text-amber-900">
                  {#each importResult.warnings as warning, idx (idx)}
                    <li>{warning.message}</li>
                  {/each}
                </ul>
              </div>
            {/if}
          {/if}
        </div>
      {/if}
    </div>

    <!-- Footer -->
    <footer class="flex items-center justify-between gap-3 border-t border-slate-200 bg-slate-50/70 px-5 py-3">
      {#if step === 'select'}
        <button
          type="button"
          onclick={onClose}
          class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-200/60"
        >
          Cancel
        </button>
        <button
          type="button"
          data-testid="legacy-import-next-to-review"
          disabled={!canProceedToReview || previewLoading}
          onclick={() => void handleNextToReview()}
          class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:opacity-50"
        >
          {#if previewLoading}
            <Loader2 class="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            <span>Scanning…</span>
          {:else}
            <span>Review &amp; Match</span>
            <ArrowRight class="h-3.5 w-3.5" aria-hidden="true" />
          {/if}
        </button>
      {:else if step === 'review'}
        <button
          type="button"
          disabled={previewLoading}
          onclick={() => {
            errorMessage = null;
            step = 'select';
          }}
          class="inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-200/60 disabled:opacity-50"
        >
          <ArrowLeft class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Back</span>
        </button>
        <button
          type="button"
          data-testid="legacy-import-commit-button"
          disabled={previewLoading || !preview}
          onclick={() => void handleExecuteImport()}
          class="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-4 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-emerald-700 disabled:opacity-50"
        >
          <span>Import into Cubby</span>
          <ArrowRight class="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      {:else if isImporting}
        <div class="text-xs text-slate-500">Import in progress…</div>
        <div></div>
      {:else if importResult}
        <button
          type="button"
          onclick={onClose}
          class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-200/60"
        >
          Close
        </button>
        <button
          type="button"
          data-testid="legacy-import-open-classroom-button"
          onclick={() => onOpenClassroom(importResult!.targetClassId)}
          class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800"
        >
          <span>Open Classroom</span>
          <ArrowRight class="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      {:else}
        <button
          type="button"
          onclick={() => {
            errorMessage = null;
            step = 'review';
          }}
          class="inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-200/60"
        >
          <ArrowLeft class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Back to Review</span>
        </button>
        <button
          type="button"
          onclick={onClose}
          class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-200/60"
        >
          Close
        </button>
      {/if}
    </footer>
  </div>
</div>
