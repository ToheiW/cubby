<script lang="ts">
  import {
    BookOpenText,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Copy,
    FileText,
    LayoutList,
    Plus,
    RefreshCw,
    RotateCcw,
    Save,
    SlidersHorizontal,
  } from 'lucide-svelte';
  import { tick } from 'svelte';
  import { hasBlockingModalOpen } from '$lib/commands/shortcuts';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { CollationGroupType, MonthlyReportStatus } from '$lib/types';
  import { getClassroomColorOption } from '$lib/types/classroomCatalog';
  import { formatShortWindowRange } from '$lib/utils/dailyLogFormat';
  import {
    markdownToPlainText,
    parseReportDraftMarkdown,
    serializeReportDraftMarkdown,
    type ReportMarkdownSectionDef,
  } from '$lib/utils/reportMarkdown';
  import ReportEvidenceColumn from './ReportEvidenceColumn.svelte';
  import StartReportCycleModal from './StartReportCycleModal.svelte';
  import StudentAvatar from './StudentAvatar.svelte';

  const classroom = useClassroomStore();

  type EditorViewMode = 'sections' | 'markdown';
  type StudioOverlay =
    | { kind: 'none' }
    | { kind: 'studentMenu' }
    | { kind: 'startCycleModal' };

  let viewMode = $state<EditorViewMode>('sections');
  let activeOverlay = $state<StudioOverlay>({ kind: 'none' });
  let stepperContainerEl = $state<HTMLDivElement | null>(null);
  let studentMenuTriggerEl = $state<HTMLButtonElement | null>(null);
  let studentMenuOptionEls = $state<Record<string, HTMLButtonElement | null>>({});
  let copyFeedback = $state<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  // Local editor state owned by the Report Studio view (hydration sentinels are plain non-reactive vars)
  let hydratedReportId: string | null = null;
  let hydratedReloadSeq = -1;
  let hydratedDraftSnapshot = '';
  let hydratedSectionsSignature = '';
  let localSectionBodies = $state<Record<string, string>>({});
  let localUnsectionedText = $state<string>('');
  let localFullMarkdown = $state<string>('');
  let hasUnsavedEdits = $state<boolean>(false);
  let isSavingDraft = $state<boolean>(false);

  const activeDetail = $derived(classroom.activeReportDetail);
  const activeReport = $derived(activeDetail?.report ?? null);
  const activeStudent = $derived(activeDetail?.student ?? null);
  const selectedCycle = $derived(classroom.selectedReportCycle);
  const cycleEntries = $derived(classroom.selectedCycleEntries);
  const currentIndex = $derived(classroom.selectedReportIndex);

  const sectionDefs = $derived.by<ReportMarkdownSectionDef[]>(() =>
    (activeDetail?.sections ?? []).map((entry) => ({
      id: entry.section.id,
      name: entry.section.name,
    }))
  );

  const currentDraftMarkdown = $derived.by(() => {
    if (viewMode === 'markdown') {
      return localFullMarkdown;
    }
    return serializeReportDraftMarkdown(
      {
        sectionBodies: localSectionBodies,
        unsectionedText: localUnsectionedText,
      },
      sectionDefs
    );
  });

  const showUnmappedRow = $derived.by(() => {
    if (!activeDetail) {
      return false;
    }
    return (
      activeDetail.unmappedObservations.length > 0 ||
      localUnsectionedText.trim().length > 0 ||
      activeDetail.sections.length === 0
    );
  });

  function hydrateEditorFromDetail(draftText: string, sections: readonly ReportMarkdownSectionDef[]) {
    const parsed = parseReportDraftMarkdown(draftText, sections);
    localSectionBodies = parsed.sectionBodies;
    localUnsectionedText = parsed.unsectionedText;
    localFullMarkdown = draftText;
    hydratedDraftSnapshot = draftText;
    hydratedSectionsSignature = sections.map((s) => `${s.id}:${s.name}`).join('\0');
    hasUnsavedEdits = false;
    classroom.setReportEditorDirty(false);
  }

  // Ensure report cycles are loaded when entering Reports tab
  $effect(() => {
    const activeClassId = classroom.activeClass?.id ?? null;
    if (activeClassId && !classroom.hasLoadedReports && !classroom.isLoadingReports) {
      void classroom.loadReportCycles();
    }
  });

  // Close student stepper menu on outside pointerdown
  $effect(() => {
    if (activeOverlay.kind !== 'studentMenu') {
      return;
    }
    const handlePointerDown = (event: PointerEvent) => {
      if (
        stepperContainerEl &&
        event.target instanceof Node &&
        !stepperContainerEl.contains(event.target)
      ) {
        activeOverlay = { kind: 'none' };
      }
    };
    window.addEventListener('pointerdown', handlePointerDown, true);
    return () => {
      window.removeEventListener('pointerdown', handlePointerDown, true);
    };
  });

  // Synchronize local editor buffer cleanly on report switch, explicit Reload, or clean external refresh
  $effect(() => {
    const detail = activeDetail;
    const reloadSeq = classroom.reportReloadSeq;
    const sections = sectionDefs;

    if (!detail) {
      hydratedReportId = null;
      hydratedDraftSnapshot = '';
      hydratedSectionsSignature = '';
      localSectionBodies = {};
      localUnsectionedText = '';
      localFullMarkdown = '';
      hasUnsavedEdits = false;
      classroom.setReportEditorDirty(false);
      return;
    }

    const reportId = detail.report.id;
    const serverDraft = detail.report.draftText;
    const sectionsSignature = sections.map((s) => `${s.id}:${s.name}`).join('\0');
    const isNewReport = reportId !== hydratedReportId;
    const isForcedReload = reloadSeq !== hydratedReloadSeq;
    const isCleanServerUpdate = !hasUnsavedEdits && serverDraft !== hydratedDraftSnapshot;
    const isCleanSectionsChange = !hasUnsavedEdits && sectionsSignature !== hydratedSectionsSignature;

    if (isNewReport || isForcedReload || isCleanServerUpdate || isCleanSectionsChange) {
      hydratedReportId = reportId;
      hydratedReloadSeq = reloadSeq;
      hydrateEditorFromDetail(serverDraft, sections);
    }
  });

  // Register dirty-draft flusher and flush on unmount so switching Classroom tabs or nav never drops edits
  $effect(() => {
    classroom.registerReportDraftFlusher(() =>
      hasUnsavedEdits ? saveDraft() : Promise.resolve(true)
    );
    return () => {
      classroom.registerReportDraftFlusher(null);
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      if (hasUnsavedEdits && activeReport) {
        const nextDraft = currentDraftMarkdown;
        const nextStatus: MonthlyReportStatus =
          activeReport.status === 'todo' && nextDraft.trim().length > 0
            ? 'draft'
            : activeReport.status;
        void classroom.updateMonthlyReport({
          id: activeReport.id,
          draftText: nextDraft,
          teacherEdited: true,
          status: nextStatus,
        });
      }
      classroom.setReportEditorDirty(false);
    };
  });

  function markDirty() {
    hasUnsavedEdits = true;
    classroom.setReportEditorDirty(true);
  }

  function handleSectionBodyInput(sectionId: string, value: string) {
    localSectionBodies = {
      ...localSectionBodies,
      [sectionId]: value,
    };
    markDirty();
  }

  function handleUnsectionedInput(value: string) {
    localUnsectionedText = value;
    markDirty();
  }

  function handleFullMarkdownInput(value: string) {
    localFullMarkdown = value;
    markDirty();
  }

  function switchViewMode(nextMode: EditorViewMode) {
    if (viewMode === nextMode) {
      return;
    }
    if (nextMode === 'markdown') {
      localFullMarkdown = serializeReportDraftMarkdown(
        {
          sectionBodies: localSectionBodies,
          unsectionedText: localUnsectionedText,
        },
        sectionDefs
      );
    } else {
      const parsed = parseReportDraftMarkdown(localFullMarkdown, sectionDefs);
      localSectionBodies = parsed.sectionBodies;
      localUnsectionedText = parsed.unsectionedText;
    }
    viewMode = nextMode;
  }

  async function saveDraft(explicitStatus?: MonthlyReportStatus): Promise<boolean> {
    if (!activeReport) {
      return false;
    }
    const savedReportId = activeReport.id;
    const vaultGeneration = classroom.getVaultGeneration();
    const nextDraft = currentDraftMarkdown;
    const nextStatus: MonthlyReportStatus =
      explicitStatus ??
      (activeReport.status === 'todo' && nextDraft.trim().length > 0
        ? 'draft'
        : activeReport.status);

    isSavingDraft = true;
    try {
      const updated = await classroom.updateMonthlyReport({
        id: savedReportId,
        draftText: nextDraft,
        teacherEdited: true,
        status: nextStatus,
      });
      if (
        updated &&
        classroom.getVaultGeneration() === vaultGeneration &&
        activeReport?.id === savedReportId
      ) {
        hydratedDraftSnapshot = updated.draftText;
        if (currentDraftMarkdown === nextDraft) {
          hasUnsavedEdits = false;
          classroom.setReportEditorDirty(false);
        }
        return true;
      }
      return Boolean(updated);
    } finally {
      isSavingDraft = false;
    }
  }

  async function toggleDoneStatus() {
    if (!activeReport) {
      return;
    }
    if (activeReport.status === 'done') {
      const reopenedStatus: MonthlyReportStatus =
        currentDraftMarkdown.trim().length > 0 ? 'draft' : 'todo';
      if (hasUnsavedEdits) {
        await saveDraft(reopenedStatus);
      } else {
        await classroom.updateMonthlyReport({
          id: activeReport.id,
          status: reopenedStatus,
        });
      }
      return;
    }

    // Mark Done ✓ (also persists any unsaved edits with teacherEdited: true)
    if (hasUnsavedEdits) {
      await saveDraft('done');
    } else {
      await classroom.updateMonthlyReport({
        id: activeReport.id,
        status: 'done',
      });
    }
  }

  async function handleWindowChange(
    field: 'periodStart' | 'periodEnd',
    inputEl: HTMLInputElement
  ) {
    if (!activeReport) {
      return;
    }
    const value = inputEl.value.trim();
    if (!value) {
      inputEl.value = activeReport[field];
      return;
    }
    const nextStart = field === 'periodStart' ? value : activeReport.periodStart;
    const nextEnd = field === 'periodEnd' ? value : activeReport.periodEnd;
    if (nextEnd < nextStart) {
      inputEl.value = activeReport[field];
      return;
    }
    const updated = await classroom.updateMonthlyReport({
      id: activeReport.id,
      periodStart: nextStart,
      periodEnd: nextEnd,
    });
    if (!updated) {
      inputEl.value = activeReport[field];
    }
  }

  function openStudentMenu() {
    activeOverlay = { kind: 'studentMenu' };
    const focusId = classroom.selectedReportId ?? cycleEntries[0]?.reportId;
    if (focusId) {
      void tick().then(() => {
        studentMenuOptionEls[focusId]?.focus();
      });
    }
  }

  function closeStudentMenu(restoreFocus: boolean = false) {
    activeOverlay = { kind: 'none' };
    if (restoreFocus) {
      void tick().then(() => {
        studentMenuTriggerEl?.focus();
      });
    }
  }

  function handleStudentMenuKeydown(event: KeyboardEvent) {
    if (cycleEntries.length === 0) {
      return;
    }
    const activeEl = document.activeElement;
    const focusedIdx = cycleEntries.findIndex(
      (entry) => studentMenuOptionEls[entry.reportId] === activeEl
    );
    const currentIdx = focusedIdx === -1 ? Math.max(0, currentIndex) : focusedIdx;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = cycleEntries[(currentIdx + 1) % cycleEntries.length];
      studentMenuOptionEls[next.reportId]?.focus();
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      const prev = cycleEntries[(currentIdx - 1 + cycleEntries.length) % cycleEntries.length];
      studentMenuOptionEls[prev.reportId]?.focus();
    } else if (event.key === 'Home') {
      event.preventDefault();
      studentMenuOptionEls[cycleEntries[0].reportId]?.focus();
    } else if (event.key === 'End') {
      event.preventDefault();
      studentMenuOptionEls[cycleEntries[cycleEntries.length - 1].reportId]?.focus();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      closeStudentMenu(true);
    }
  }

  async function handleSelectStudentReport(reportId: string) {
    closeStudentMenu(true);
    if (reportId === classroom.selectedReportId) {
      return;
    }
    if (hasUnsavedEdits) {
      const saved = await saveDraft();
      if (!saved) {
        return;
      }
    }
    await classroom.selectReport(reportId);
  }

  async function handleStepStudent(delta: -1 | 1) {
    activeOverlay = { kind: 'none' };
    if (hasUnsavedEdits) {
      const saved = await saveDraft();
      if (!saved) {
        return;
      }
    }
    await classroom.stepReport(delta);
  }

  async function handleSelectCycle(cycleKey: string) {
    activeOverlay = { kind: 'none' };
    if (hasUnsavedEdits) {
      const saved = await saveDraft();
      if (!saved) {
        return;
      }
    }
    await classroom.selectReportCycle(cycleKey);
  }

  async function copyText(text: string, label: string) {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      }
      copyFeedback = label;
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      copyTimer = setTimeout(() => {
        copyTimer = null;
        copyFeedback = null;
      }, 2200);
    } catch {
      copyFeedback = 'Clipboard unavailable';
    }
  }

  async function handleCreateGroup(
    groupType: CollationGroupType,
    observationIds: string[],
    summaryText?: string
  ): Promise<boolean> {
    if (!activeReport) {
      return false;
    }
    const created = await classroom.createCollationGroup({
      monthlyReportId: activeReport.id,
      groupType,
      summaryText,
      teacherEdited: true,
      observationIds,
    });
    return Boolean(created);
  }

  async function handleUpdateGroupSummary(groupId: string, summaryText: string): Promise<boolean> {
    const trimmed = summaryText.trim();
    const updated = await classroom.updateCollationGroup({
      id: groupId,
      summaryText: trimmed || undefined,
      clearSummaryText: trimmed.length === 0,
      teacherEdited: true,
    });
    return Boolean(updated);
  }

  async function handleDeleteGroup(groupId: string) {
    await classroom.deleteCollationGroup(groupId);
  }

  async function handleSetUnfolded(observationId: string, unfolded: boolean) {
    if (!activeReport) {
      return;
    }
    await classroom.setCollationObservationOverride(activeReport.id, observationId, unfolded);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) {
      return;
    }
    if (event.key === 'Escape' && activeOverlay.kind === 'studentMenu') {
      event.preventDefault();
      event.stopPropagation();
      closeStudentMenu(true);
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
      if (hasBlockingModalOpen() || activeOverlay.kind === 'startCycleModal') {
        return;
      }
      if (activeReport && hasUnsavedEdits && !isSavingDraft) {
        event.preventDefault();
        void saveDraft();
      }
    }
  }

  function statusBadgeClasses(status: MonthlyReportStatus): string {
    switch (status) {
      case 'done':
        return 'bg-emerald-100 text-emerald-800';
      case 'draft':
        return 'bg-amber-100 text-amber-800';
      case 'todo':
        return 'bg-slate-100 text-slate-600';
    }
  }

  function formatCycleOptionLabel(cycle: NonNullable<typeof selectedCycle>): string {
    const base = cycle.periodLabel?.trim() || formatShortWindowRange(cycle.earliestPeriodStart, cycle.latestPeriodEnd);
    const total = cycle.entries.length;
    return `${base} · ${cycle.doneCount}/${total} done`;
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  data-testid="classroom-report-studio-view"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
>
  <!-- Top Studio Navigation Bar: Class Stepper + Cycle/History selector + Actions -->
  <div
    data-testid="report-studio-topbar"
    class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 bg-white px-5 py-2.5"
  >
    <div class="flex flex-wrap items-center gap-2.5">
      {#if selectedCycle && cycleEntries.length > 0 && activeStudent && activeReport}
        <!-- Class Stepper: ← Student (i of N) → -->
        <div
          bind:this={stepperContainerEl}
          data-testid="report-class-stepper"
          class="relative inline-flex items-center rounded-xl border border-slate-200 bg-slate-50/70 p-0.5"
        >
          <button
            type="button"
            aria-label="Previous student"
            disabled={cycleEntries.length <= 1 || isSavingDraft}
            onclick={() => void handleStepStudent(-1)}
            class="rounded-lg p-1.5 text-slate-600 transition hover:bg-white hover:text-slate-900 disabled:opacity-40"
          >
            <ChevronLeft class="h-4 w-4" aria-hidden="true" />
          </button>

          <button
            bind:this={studentMenuTriggerEl}
            type="button"
            data-testid="report-student-stepper-trigger"
            aria-haspopup="listbox"
            aria-expanded={activeOverlay.kind === 'studentMenu'}
            onclick={() =>
              activeOverlay.kind === 'studentMenu' ? closeStudentMenu(false) : openStudentMenu()}
            class="inline-flex items-center gap-2 rounded-lg px-2.5 py-1 text-xs font-semibold text-slate-900 transition hover:bg-white"
          >
            <span>{activeStudent.fullName}</span>
            <span class="font-normal tabular-nums text-slate-500">
              ({currentIndex + 1} of {cycleEntries.length})
            </span>
            <span
              class="rounded-full px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide {statusBadgeClasses(
                activeReport.status
              )}"
            >
              {activeReport.status}
            </span>
            <ChevronDown class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
          </button>

          <button
            type="button"
            aria-label="Next student"
            disabled={cycleEntries.length <= 1 || isSavingDraft}
            onclick={() => void handleStepStudent(1)}
            class="rounded-lg p-1.5 text-slate-600 transition hover:bg-white hover:text-slate-900 disabled:opacity-40"
          >
            <ChevronRight class="h-4 w-4" aria-hidden="true" />
          </button>

          {#if activeOverlay.kind === 'studentMenu'}
            <div
              data-testid="report-student-stepper-menu"
              role="listbox"
              aria-label="Students in report cycle"
              tabindex="-1"
              onkeydown={handleStudentMenuKeydown}
              class="absolute left-0 top-full z-30 mt-1.5 w-64 overflow-hidden rounded-xl border border-slate-200 bg-white py-1 shadow-lg"
            >
              {#each cycleEntries as entry, idx (entry.reportId)}
                {@const isCurrent = entry.reportId === classroom.selectedReportId}
                <button
                  bind:this={studentMenuOptionEls[entry.reportId]}
                  type="button"
                  role="option"
                  aria-selected={isCurrent}
                  onclick={() => void handleSelectStudentReport(entry.reportId)}
                  class="flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-xs transition {isCurrent
                    ? 'bg-emerald-50/70 font-semibold text-slate-900'
                    : 'text-slate-700 hover:bg-slate-50'}"
                >
                  <span class="truncate">
                    {idx + 1}. {entry.studentFullName}
                  </span>
                  <span
                    class="shrink-0 rounded-full px-1.5 py-0.5 text-[10px] font-semibold uppercase {statusBadgeClasses(
                      entry.status
                    )}"
                  >
                    {entry.status}
                  </span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}

      {#if classroom.reportCycles.length > 0 && selectedCycle}
        <label class="inline-flex items-center gap-1.5 text-xs text-slate-600">
          <span class="sr-only">Report cycle</span>
          <select
            aria-label="Report cycle"
            value={selectedCycle.cycleKey}
            onchange={(event) => void handleSelectCycle(event.currentTarget.value)}
            class="rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 focus:border-emerald-500 focus:outline-none"
          >
            {#each classroom.reportCycles as cycle (cycle.cycleKey)}
              <option value={cycle.cycleKey}>{formatCycleOptionLabel(cycle)}</option>
            {/each}
          </select>
        </label>
      {/if}
    </div>

    <div class="flex flex-wrap items-center gap-2">
      <button
        type="button"
        data-testid="configure-sections-button"
        onclick={() => classroom.openManageClass('reportSections')}
        class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
      >
        <SlidersHorizontal class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
        <span>Configure Sections</span>
      </button>

      <button
        type="button"
        data-testid="start-report-cycle-button"
        onclick={() => (activeOverlay = { kind: 'startCycleModal' })}
        class="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-700"
      >
        <Plus class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Start Report Cycle</span>
      </button>
    </div>
  </div>

  <!-- Non-intrusive External Update Banner (shown only when dirty editor sees external vault.db update) -->
  {#if classroom.hasExternalReportUpdate}
    <div
      data-testid="report-external-update-banner"
      role="status"
      class="mx-5 mt-3 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-300 bg-amber-50 px-4 py-2.5 text-xs text-amber-900"
    >
      <div class="flex items-center gap-2">
        <RefreshCw class="h-3.5 w-3.5 text-amber-600" aria-hidden="true" />
        <span class="font-medium">
          External update available — your unsaved edits have been preserved.
        </span>
      </div>
      <div class="flex items-center gap-2">
        <button
          type="button"
          onclick={() => void classroom.reloadActiveReportFromExternal()}
          class="rounded-lg bg-amber-600 px-2.5 py-1 text-xs font-semibold text-white transition hover:bg-amber-700"
        >
          Reload
        </button>
        <button
          type="button"
          onclick={() => classroom.dismissExternalReportUpdate()}
          class="rounded-lg px-2 py-1 text-xs font-medium text-amber-800 hover:bg-amber-100"
        >
          Dismiss
        </button>
      </div>
    </div>
  {/if}

  {#if classroom.isLoadingReports && !classroom.hasLoadedReports}
    <div class="flex flex-1 items-center justify-center text-sm text-slate-500">
      Loading Report Studio…
    </div>
  {:else if classroom.reportCycles.length === 0}
    <div
      data-testid="report-studio-empty-state"
      class="flex flex-1 items-center justify-center p-6"
    >
      <div class="max-w-md rounded-2xl border border-slate-200 bg-white p-6 text-center shadow-xs">
        <div
          class="mx-auto flex h-11 w-11 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600"
        >
          <BookOpenText class="h-5 w-5" aria-hidden="true" />
        </div>
        <h2 class="mt-3 text-base font-semibold text-slate-900">Monthly Report Studio</h2>
        <p class="mt-1 text-sm text-slate-600">
          {classroom.reportSections.length} Report
          {classroom.reportSections.length === 1 ? 'Section' : 'Sections'} ready. Start a Report
          Cycle to collate each Student’s observations side-by-side with section-synced narrative
          blocks.
        </p>
        <div class="mt-5 flex flex-wrap justify-center gap-2">
          <button
            type="button"
            onclick={() => (activeOverlay = { kind: 'startCycleModal' })}
            class="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-4 py-2 text-xs font-semibold text-white transition hover:bg-emerald-700"
          >
            <Plus class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Start First Report Cycle</span>
          </button>
        </div>
      </div>
    </div>
  {:else if activeDetail && activeReport && activeStudent}
    <!-- Active Report Sub-header: Student + Editable Window + View Toggle + Export + Save/Done -->
    <div
      data-testid="report-active-toolbar"
      class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/80 bg-slate-50/70 px-5 py-2.5"
    >
      <div class="flex flex-wrap items-center gap-3">
        <StudentAvatar student={activeStudent} size="sm" />
        <div>
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="text-sm font-semibold text-slate-900">{activeStudent.fullName}</h2>
            {#if activeStudent.pronouns}
              <span class="text-xs text-slate-500">({activeStudent.pronouns})</span>
            {/if}
            {#if activeReport.teacherEdited}
              <span
                data-testid="report-teacher-edited-badge"
                class="rounded-full bg-indigo-50 px-2 py-0.5 text-[10px] font-semibold text-indigo-700"
              >
                Teacher edited
              </span>
            {/if}
          </div>
          <div class="mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
            <span>Window:</span>
            <input
              type="date"
              aria-label="Report period start"
              value={activeReport.periodStart}
              onchange={(event) => void handleWindowChange('periodStart', event.currentTarget)}
              class="rounded-md border border-slate-200 bg-white px-1.5 py-0.5 text-[11px] text-slate-700 focus:border-emerald-500 focus:outline-none"
            />
            <span>–</span>
            <input
              type="date"
              aria-label="Report period end"
              value={activeReport.periodEnd}
              onchange={(event) => void handleWindowChange('periodEnd', event.currentTarget)}
              class="rounded-md border border-slate-200 bg-white px-1.5 py-0.5 text-[11px] text-slate-700 focus:border-emerald-500 focus:outline-none"
            />
            <span class="ml-1 tabular-nums text-slate-400">
              · {activeDetail.allObservations.length}
              {activeDetail.allObservations.length === 1 ? 'observation' : 'observations'}
            </span>
          </div>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <!-- 1-click Section View | Full Markdown toggle -->
        <div
          role="group"
          aria-label="Report Studio view mode"
          class="inline-flex items-center rounded-lg bg-slate-200/70 p-0.5"
        >
          <button
            type="button"
            data-testid="toggle-section-view-btn"
            aria-pressed={viewMode === 'sections'}
            onclick={() => switchViewMode('sections')}
            class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs font-semibold transition {viewMode ===
            'sections'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            <LayoutList class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Section View</span>
          </button>
          <button
            type="button"
            data-testid="toggle-full-markdown-btn"
            aria-pressed={viewMode === 'markdown'}
            onclick={() => switchViewMode('markdown')}
            class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs font-semibold transition {viewMode ===
            'markdown'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            <FileText class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Full Markdown</span>
          </button>
        </div>

        <button
          type="button"
          data-testid="copy-markdown-btn"
          onclick={() => void copyText(currentDraftMarkdown, 'Copied Markdown')}
          class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
        >
          <Copy class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
          <span>Copy Markdown</span>
        </button>

        <button
          type="button"
          data-testid="copy-plain-text-btn"
          onclick={() =>
            void copyText(markdownToPlainText(currentDraftMarkdown), 'Copied Plain Text')}
          class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
        >
          <Copy class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
          <span>Copy Plain Text</span>
        </button>

        {#if copyFeedback}
          <span
            role="status"
            data-testid="copy-feedback-pill"
            class="inline-flex items-center gap-1 rounded-full bg-emerald-100 px-2 py-0.5 text-[11px] font-semibold text-emerald-800"
          >
            <Check class="h-3 w-3" aria-hidden="true" />
            <span>{copyFeedback}</span>
          </span>
        {/if}

        <button
          type="button"
          data-testid="save-report-draft-btn"
          disabled={!hasUnsavedEdits || isSavingDraft}
          onclick={() => void saveDraft()}
          class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-semibold transition disabled:opacity-50 {hasUnsavedEdits
            ? 'border-slate-900 bg-slate-900 text-white hover:bg-slate-800'
            : 'border-slate-200 bg-white text-slate-500'}"
        >
          <Save class="h-3.5 w-3.5" aria-hidden="true" />
          <span>{isSavingDraft ? 'Saving…' : hasUnsavedEdits ? 'Save Draft' : 'Saved'}</span>
        </button>

        <button
          type="button"
          data-testid="toggle-report-done-btn"
          disabled={isSavingDraft || classroom.isMutating}
          onclick={() => void toggleDoneStatus()}
          class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold transition disabled:opacity-60 {activeReport.status ===
          'done'
            ? 'border border-emerald-300 bg-emerald-50 text-emerald-800 hover:bg-emerald-100'
            : 'bg-emerald-600 text-white hover:bg-emerald-700'}"
        >
          {#if activeReport.status === 'done'}
            <RotateCcw class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Done ✓ · Reopen</span>
          {:else}
            <CheckCircle2 class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Mark Done ✓</span>
          {/if}
        </button>
      </div>
    </div>

    <!-- Main Zen Workspace -->
    <div class="min-h-0 flex-1 overflow-y-auto px-5 py-5">
      {#if viewMode === 'sections'}
        <div data-testid="report-section-view" class="mx-auto max-w-6xl space-y-5">
          {#each activeDetail.sections as sectionEntry (`${activeReport.id}:${sectionEntry.section.id}`)}
            {@const sec = sectionEntry.section}
            <section
              data-testid={`report-section-row-${sec.id}`}
              class="grid grid-cols-1 gap-4 rounded-2xl border border-slate-200 bg-white p-4 shadow-2xs lg:grid-cols-12"
            >
              <!-- Left: Collated Evidence for this Report Section -->
              <div class="min-w-0 space-y-3 lg:col-span-5">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <h3 class="text-sm font-semibold text-slate-900">{sec.name}</h3>
                  <span class="text-[11px] font-medium tabular-nums text-slate-500">
                    {sectionEntry.observations.length}
                    {sectionEntry.observations.length === 1 ? 'note' : 'notes'}
                  </span>
                </div>

                {#if sec.domainIds.length > 0}
                  <div class="flex flex-wrap items-center gap-1">
                    {#each sec.domainIds as domainId (domainId)}
                      {@const domain = classroom.domainById.get(domainId)}
                      {#if domain}
                        {@const palette = getClassroomColorOption(domain.colorToken)}
                        <span
                          class="rounded-full px-2 py-0.5 text-[10px] font-semibold {palette.badgeBgClass} {palette.badgeTextClass}"
                        >
                          #{domain.name}
                        </span>
                      {/if}
                    {/each}
                  </div>
                {/if}

                <ReportEvidenceColumn
                  reportId={activeReport.id}
                  sectionKey={sec.id}
                  observations={sectionEntry.observations}
                  collationGroups={sectionEntry.collationGroups}
                  domainById={classroom.domainById}
                  isMutating={classroom.isMutating}
                  onToggleCite={(obsId) =>
                    void classroom.toggleCiteObservation(activeReport.id, obsId)}
                  onCreateGroup={handleCreateGroup}
                  onUpdateGroupSummary={handleUpdateGroupSummary}
                  onDeleteGroup={handleDeleteGroup}
                  onSetUnfolded={handleSetUnfolded}
                />
              </div>

              <!-- Right: Synced Narrative Editor Block for `### <Section Name>` -->
              <div class="flex min-w-0 flex-col lg:col-span-7">
                <div class="mb-2 flex items-center justify-between">
                  <label
                    for={`section-editor-${sec.id}`}
                    class="text-xs font-semibold text-slate-600"
                  >
                    ### {sec.name}
                  </label>
                  <span class="text-[11px] tabular-nums text-slate-400">
                    {(localSectionBodies[sec.id] ?? '').trim()
                      ? `${(localSectionBodies[sec.id] ?? '').trim().split(/\s+/).length} words`
                      : 'Empty'}
                  </span>
                </div>
                <textarea
                  id={`section-editor-${sec.id}`}
                  data-testid={`section-editor-${sec.id}`}
                  aria-label={`${sec.name} narrative`}
                  rows={7}
                  placeholder={`Write ${activeStudent.shortName}’s ${sec.name} narrative…`}
                  value={localSectionBodies[sec.id] ?? ''}
                  oninput={(event) =>
                    handleSectionBodyInput(sec.id, event.currentTarget.value)}
                  class="min-h-[168px] w-full flex-1 resize-y rounded-xl border border-slate-200 bg-slate-50/40 px-3.5 py-3 text-sm leading-relaxed text-slate-900 placeholder:text-slate-400 focus:border-emerald-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-500/15"
                ></textarea>
              </div>
            </section>
          {/each}

          {#if showUnmappedRow}
            <section
              data-testid="report-unmapped-section-row"
              class="grid grid-cols-1 gap-4 rounded-2xl border border-dashed border-slate-300 bg-white/90 p-4 shadow-2xs lg:grid-cols-12"
            >
              <!-- Left: Unmapped / General observations -->
              <div class="min-w-0 space-y-3 lg:col-span-5">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <h3 class="text-sm font-semibold text-slate-800">Unmapped / General</h3>
                  <span class="text-[11px] font-medium tabular-nums text-slate-500">
                    {activeDetail.unmappedObservations.length}
                    {activeDetail.unmappedObservations.length === 1 ? 'note' : 'notes'}
                  </span>
                </div>
                <p class="text-xs text-slate-500">
                  Observations without a domain mapped to a Report Section stay visible here so
                  nothing is missed.
                </p>

                {#key activeReport.id}
                  <ReportEvidenceColumn
                    reportId={activeReport.id}
                    sectionKey="unmapped"
                    observations={activeDetail.unmappedObservations}
                    collationGroups={activeDetail.unmappedCollationGroups}
                    domainById={classroom.domainById}
                    isMutating={classroom.isMutating}
                    onToggleCite={(obsId) =>
                      void classroom.toggleCiteObservation(activeReport.id, obsId)}
                    onCreateGroup={handleCreateGroup}
                    onUpdateGroupSummary={handleUpdateGroupSummary}
                    onDeleteGroup={handleDeleteGroup}
                    onSetUnfolded={handleSetUnfolded}
                  />
                {/key}
              </div>

              <!-- Right: Preserved Unsectioned Prose -->
              <div class="flex min-w-0 flex-col lg:col-span-7">
                <div class="mb-2 flex items-center justify-between">
                  <label
                    for="section-editor-unsectioned"
                    class="text-xs font-semibold text-slate-600"
                  >
                    Unsectioned / Additional Notes
                  </label>
                  <span class="text-[11px] text-slate-400">
                    Preserved outside known ### headings
                  </span>
                </div>
                <textarea
                  id="section-editor-unsectioned"
                  data-testid="section-editor-unsectioned"
                  aria-label="Unsectioned narrative notes"
                  rows={5}
                  placeholder="Optional intro greeting or prose outside configured ### section headings…"
                  value={localUnsectionedText}
                  oninput={(event) => handleUnsectionedInput(event.currentTarget.value)}
                  class="min-h-[128px] w-full flex-1 resize-y rounded-xl border border-slate-200 bg-slate-50/40 px-3.5 py-3 text-sm leading-relaxed text-slate-900 placeholder:text-slate-400 focus:border-emerald-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-500/15"
                ></textarea>
              </div>
            </section>
          {/if}
        </div>
      {:else}
        <!-- Full Markdown View -->
        <div data-testid="report-full-markdown-view" class="mx-auto max-w-3xl">
          <div class="rounded-2xl border border-slate-200 bg-white p-5 shadow-2xs">
            <div class="mb-2.5 flex items-center justify-between">
              <label
                for="full-markdown-editor"
                class="text-xs font-semibold uppercase tracking-wide text-slate-500"
              >
                Full Report Markdown (### Section Headings)
              </label>
              <span class="text-xs tabular-nums text-slate-400">
                {localFullMarkdown.trim()
                  ? `${localFullMarkdown.trim().split(/\s+/).length} words`
                  : 'Empty'}
              </span>
            </div>
            <textarea
              id="full-markdown-editor"
              data-testid="full-markdown-editor"
              aria-label="Full Markdown report draft"
              rows={20}
              placeholder="### Overview&#10;&#10;Write the monthly report narrative in Markdown…"
              value={localFullMarkdown}
              oninput={(event) => handleFullMarkdownInput(event.currentTarget.value)}
              class="min-h-[420px] w-full resize-y rounded-xl border border-slate-200 bg-slate-50/40 px-4 py-3.5 font-mono text-sm leading-relaxed text-slate-900 placeholder:text-slate-400 focus:border-emerald-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-500/15"
            ></textarea>
          </div>
        </div>
      {/if}
    </div>
  {:else}
    <div class="flex flex-1 items-center justify-center text-sm text-slate-500">
      Loading Student report…
    </div>
  {/if}

  {#if activeOverlay.kind === 'startCycleModal'}
    <StartReportCycleModal onClose={() => (activeOverlay = { kind: 'none' })} />
  {/if}
</div>
