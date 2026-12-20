<script lang="ts">
  import {
    BookOpenText,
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
  import { tick, untrack } from 'svelte';
  import { hasBlockingModalOpen } from '$lib/commands/shortcuts';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { CollationGroupType, MonthlyReportStatus } from '$lib/types';
  import { getClassroomColorOption } from '$lib/types/classroomCatalog';
  import { autoResizeTextarea } from '$lib/utils/autoResizeTextarea';
  import { formatShortWindowRange } from '$lib/utils/dailyLogFormat';
  import { markdownToPlainText, reportWordCount } from '$lib/utils/reportMarkdown';
  import ReportEvidenceColumn from './ReportEvidenceColumn.svelte';
  import StartReportCycleModal from './StartReportCycleModal.svelte';


  const classroom = useClassroomStore();
  const reports = classroom.reports;

  type StudioOverlay =
    | { kind: 'none' }
    | { kind: 'studentMenu' }
    | { kind: 'settings' | 'copy' | 'dates' | 'compare' | 'empty' }
    | { kind: 'startCycleModal' };

  let activeOverlay = $state<StudioOverlay>({ kind: 'none' });
  let stepperContainerEl = $state<HTMLDivElement | null>(null);
  let studentMenuTriggerEl = $state<HTMLButtonElement | null>(null);
  let studentMenuOptionEls = $state<Record<string, HTMLButtonElement | null>>({});
  let copyFeedback = $state<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;
  let manualCopy = $state<string | null>(null);
  let copyRequest = 0;
  let dateError = $state('');
  let scrollArea = $state<HTMLDivElement>();
  let menuTrigger: HTMLButtonElement | null = null;
  let lastViewReportId: string | null = null;

  const activeDetail = $derived(reports.activeDetail);
  const activeReport = $derived(reports.activeReport);
  const activeStudent = $derived(reports.activeStudent);
  const selectedCycle = $derived(reports.selectedReportCycle);
  const cycleEntries = $derived(reports.selectedCycleEntries);
  const currentIndex = $derived(reports.selectedReportIndex);
  const nextUnfinished = $derived(
    [...cycleEntries.slice(currentIndex + 1), ...cycleEntries.slice(0, currentIndex)]
      .find((entry) => entry.status !== 'done')
  );

  function invalidateCopyFeedback() {
    manualCopy = null;
    copyFeedback = null;
    copyRequest++;
  }

  function toggleMenu(kind: 'settings' | 'copy' | 'dates', trigger: HTMLButtonElement) {
    menuTrigger = trigger;
    activeOverlay = activeOverlay.kind === kind ? { kind: 'none' } : { kind };
  }

  function closeMenu() {
    activeOverlay = { kind: 'none' };
    menuTrigger?.focus();
  }

  function jumpTo(id: string) {
    const editor = document.getElementById('section-editor-' + id);
    editor?.closest('section')?.scrollIntoView?.({ block: 'start' });
    editor?.focus({ preventScroll: true });
  }

  async function reloadExternal() {
    activeOverlay = { kind: 'none' };
    await reports.reloadExternal();
  }

  function restoreDraft() {
    invalidateCopyFeedback();
    reports.restoreDraft();
  }

  const showUnmappedRow = $derived.by(() => {
    if (!activeDetail) {
      return false;
    }
    return (
      activeDetail.unmappedObservations.length > 0 ||
      reports.unsectionedText.trim().length > 0 ||
      activeDetail.sections.length === 0
    );
  });

  const rows = $derived(activeDetail ? [
    ...activeDetail.sections.map((row) => ({
      key: row.section.id, name: row.section.name, domains: row.section.domainIds,
      observations: row.observations, groups: row.collationGroups, general: false,
    })),
    ...(showUnmappedRow ? [{
      key: 'unsectioned', name: 'Unmapped / General', domains: [],
      observations: activeDetail.unmappedObservations, groups: activeDetail.unmappedCollationGroups, general: true,
    }] : []),
  ] : []);

  const firstEvidence = $derived(rows.find((row) => row.observations.length > 0));

  // Ensure report cycles are loaded when entering Reports tab
  $effect(() => {
    const activeClassId = classroom.activeClass?.id ?? null;
    if (activeClassId && !reports.hasLoadedReports && !reports.isLoadingReports) {
      void reports.loadReportCycles();
    }
  });

  // Close student stepper menu on outside pointerdown
  $effect(() => {
    if (!['studentMenu', 'settings', 'copy', 'dates'].includes(activeOverlay.kind)) {
      return;
    }
    const handlePointerDown = (event: PointerEvent) => {
      if (
        event.target instanceof Node &&
        !(activeOverlay.kind === 'studentMenu' ? stepperContainerEl : menuTrigger?.parentElement)?.contains(event.target)
      ) {
        activeOverlay = { kind: 'none' };
      }
    };
    window.addEventListener('pointerdown', handlePointerDown, true);
    return () => {
      window.removeEventListener('pointerdown', handlePointerDown, true);
    };
  });

  // Reset view-local DOM state (scroll, copy feedback, menus) when switching reports
  $effect(() => {
    const reportId = activeReport?.id ?? null;
    if (reportId !== lastViewReportId) {
      lastViewReportId = reportId;
      invalidateCopyFeedback();
      dateError = '';
      if (scrollArea) scrollArea.scrollTop = 0;
      untrack(() => {
        if (activeOverlay.kind !== 'startCycleModal' && activeOverlay.kind !== 'settings') {
          activeOverlay = { kind: 'none' };
        }
      });
    }
  });

  // Clean up transient clipboard timer on unmount
  $effect(() => {
    return () => {
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      copyRequest++;
    };
  });

  function handleSectionBodyInput(sectionId: string, value: string) {
    invalidateCopyFeedback();
    reports.setSectionBody(sectionId, value);
  }

  function handleUnsectionedInput(value: string) {
    invalidateCopyFeedback();
    reports.setUnsectionedText(value);
  }

  function handleFullMarkdownInput(value: string) {
    invalidateCopyFeedback();
    reports.setFullMarkdown(value);
  }

  async function toggleDoneStatus(confirmEmpty = false) {
    const result = await reports.toggleDoneStatus({ confirmEmpty });
    if (result === 'needsEmptyConfirm') {
      activeOverlay = { kind: 'empty' };
    } else if (result === 'updated') {
      activeOverlay = { kind: 'none' };
    }
  }

  async function handleWindowChange(
    field: 'periodStart' | 'periodEnd',
    inputEl: HTMLInputElement
  ) {
    if (!activeReport) {
      return;
    }
    dateError = '';
    const value = inputEl.value.trim();
    if (!value) {
      dateError = 'Enter both dates for this report.';
      inputEl.value = activeReport[field];
      return;
    }
    const nextStart = field === 'periodStart' ? value : activeReport.periodStart;
    const nextEnd = field === 'periodEnd' ? value : activeReport.periodEnd;
    if (nextEnd < nextStart) {
      dateError = 'The end date must be on or after the start date.';
      inputEl.value = activeReport[field];
      return;
    }
    const updated = await reports.updateMonthlyReport({
      id: activeReport.id,
      periodStart: nextStart,
      periodEnd: nextEnd,
    });
    if (!updated && inputEl.isConnected) {
      dateError = 'Date change failed. Try again.';
      inputEl.value = activeReport[field];
    }
  }

  function openStudentMenu() {
    activeOverlay = { kind: 'studentMenu' };
    const focusId = reports.selectedReportId ?? cycleEntries[0]?.reportId;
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
    await reports.selectReport(reportId);
  }

  async function handleStepStudent(delta: -1 | 1) {
    activeOverlay = { kind: 'none' };
    await reports.stepReport(delta);
  }

  async function handleSelectCycle(cycleKey: string) {
    activeOverlay = { kind: 'none' };
    await reports.selectReportCycle(cycleKey);
  }

  async function copyText(text: string, label: string) {
    closeMenu();
    const request = ++copyRequest;
    copyFeedback = null;
    manualCopy = null;
    if (copyTimer) clearTimeout(copyTimer);
    try {
      await navigator.clipboard.writeText(text);
      if (request !== copyRequest) return;
      copyFeedback = label;
      copyTimer = setTimeout(() => { copyFeedback = null; }, 2200);
    } catch {
      if (request !== copyRequest) return;
      manualCopy = text;
      await tick();
      if (request === copyRequest) document.querySelector<HTMLTextAreaElement>('#manual-copy')?.select();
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
    const created = await reports.createCollationGroup({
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
    const updated = await reports.updateCollationGroup({
      id: groupId,
      summaryText: trimmed || undefined,
      clearSummaryText: trimmed.length === 0,
      teacherEdited: true,
    });
    return Boolean(updated);
  }

  async function handleDeleteGroup(groupId: string) {
    return reports.deleteCollationGroup(groupId);
  }

  async function handleSetUnfolded(observationId: string, unfolded: boolean) {
    if (!activeReport) {
      return;
    }
    await reports.setCollationObservationOverride(activeReport.id, observationId, unfolded);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) {
      return;
    }
    if (reports.isReloadingExternal || hasBlockingModalOpen() || activeOverlay.kind === 'startCycleModal') return;
    if (event.key === 'Escape' && activeOverlay.kind !== 'none' && activeOverlay.kind !== 'studentMenu') {
      event.preventDefault();
      closeMenu();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.key === 'ArrowRight'
        && activeOverlay.kind === 'none' && activeReport && nextUnfinished && !reports.isSavingDraft && !(event.target instanceof HTMLTextAreaElement)
        && !(event.target instanceof HTMLInputElement)) {
      event.preventDefault();
      void handleSelectStudentReport(nextUnfinished.reportId);
      return;
    }
    if (event.key === 'Escape' && activeOverlay.kind === 'studentMenu') {
      event.preventDefault();
      event.stopPropagation();
      closeStudentMenu(true);
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {

      if (activeReport && reports.hasUnsavedEdits && !reports.isSavingDraft) {
        event.preventDefault();
        void reports.saveDraft();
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
  inert={reports.isReloadingExternal}
  aria-busy={reports.isReloadingExternal}
  class="studio flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-white"
>
  <!-- Top Studio Navigation Bar: Class Stepper + Cycle/History selector + Actions -->
  <div
    data-testid="report-studio-topbar"
    class="flex flex-wrap items-center justify-between gap-2 bg-white px-4 pt-3 pb-2"
  >
    <div class="flex min-w-0 flex-1 items-center gap-2">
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
            disabled={cycleEntries.length <= 1 || reports.isSavingDraft}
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
            disabled={reports.isSavingDraft}
            aria-expanded={activeOverlay.kind === 'studentMenu'}
            onclick={() =>
              activeOverlay.kind === 'studentMenu' ? closeStudentMenu(false) : openStudentMenu()}
            class="inline-flex items-center gap-2 rounded-lg px-2.5 py-1 text-xs font-semibold text-slate-900 transition hover:bg-white"
          >
            <span class="max-w-[11vw] truncate lg:max-w-[16vw] text-sm" title={activeStudent.fullName}>{activeStudent.fullName}</span>
            {#if activeStudent.pronouns}
              <span class="hidden max-w-24 truncate font-normal text-slate-600 lg:inline">{activeStudent.pronouns}</span>
            {/if}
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
            <ChevronDown class="h-3.5 w-3.5 text-slate-600" aria-hidden="true" />
          </button>

          <button
            type="button"
            aria-label="Next student"
            disabled={cycleEntries.length <= 1 || reports.isSavingDraft}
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
              class="absolute left-0 top-full z-30 mt-1.5 max-h-[55vh] w-64 overflow-y-auto rounded-xl border border-slate-200 bg-white py-1 shadow-lg"
            >
              {#each cycleEntries as entry, idx (entry.reportId)}
                {@const isCurrent = entry.reportId === reports.selectedReportId}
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

      {#if nextUnfinished && activeReport}
        <button class="control whitespace-nowrap" disabled={reports.isSavingDraft}
          aria-keyshortcuts="Meta+Shift+ArrowRight" title="Next unfinished student (⌘⇧→ outside text fields)"
          onclick={() => void handleSelectStudentReport(nextUnfinished.reportId)}>
          Next unfinished <ChevronRight size={14} />
        </button>
      {/if}
      <div class="ml-auto"></div>
      {#if reports.reportCycles.length > 0 && selectedCycle}
        <label class="inline-flex items-center gap-1.5 text-xs text-slate-600">
          <span class="sr-only">Report cycle</span>
          <select
            aria-label="Report cycle"
            value={selectedCycle.cycleKey}
            onchange={(event) => {
              const key = event.currentTarget.value;
              event.currentTarget.value = selectedCycle.cycleKey;
              void handleSelectCycle(key);
            }}
            class="max-w-[20vw] truncate rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs font-medium text-slate-700" disabled={reports.isSavingDraft}
          >
            {#each reports.reportCycles as cycle (cycle.cycleKey)}
              <option value={cycle.cycleKey}>{formatCycleOptionLabel(cycle)}</option>
            {/each}
          </select>
        </label>
      {/if}
    </div>

    <div class="relative">
      <button class="control" aria-label="Cycle settings" title="Cycle settings"
        aria-expanded={activeOverlay.kind === 'settings'} onclick={e => toggleMenu('settings', e.currentTarget)}>
        <SlidersHorizontal size={16} />
      </button>
      {#if activeOverlay.kind === 'settings'}
        <div class="popup">
          <button class="control" data-testid="start-report-cycle-button"
            onclick={() => (activeOverlay = { kind: 'startCycleModal' })}>
            <Plus size={15} /> Start Report Cycle
          </button>
          <button class="control" data-testid="configure-sections-button"
            onclick={() => { closeMenu(); classroom.openManageClass('reportSections'); }}>
            <SlidersHorizontal size={15} /> Configure Sections
          </button>
        </div>
      {/if}
    </div>
  </div>

  <!-- Non-intrusive External Update Banner (shown only when dirty editor sees external vault.db update) -->
  {#if reports.hasExternalReportUpdate}
    <div
      data-testid="report-external-update-banner"
      role="status"
      class="mx-5 mt-3 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-300 bg-amber-50 px-4 py-2.5 text-xs text-amber-900"
    >
      <div class="flex items-center gap-2">
        <RefreshCw class="h-3.5 w-3.5 text-amber-600" aria-hidden="true" />
        <span class="font-medium">
          External update available. Reload replaces your draft and keeps a recovery copy here.
        </span>
      </div>
      <div class="flex gap-2">
        <button class="control" onclick={() => activeOverlay = { kind: activeOverlay.kind === 'compare' ? 'none' : 'compare' }}>
          {activeOverlay.kind === 'compare' ? 'Hide comparison' : 'Compare'}
        </button>
        <button class="control" disabled={reports.isSavingDraft || reports.isLoadingReportDetail} onclick={() => void reloadExternal()}>Reload</button>
        <button class="control" onclick={() => { reports.dismissExternalReportUpdate(); activeOverlay = {kind:'none'}; }}>Keep mine</button>
      </div>
      {#if activeOverlay.kind === 'compare'}
        <div class="grid w-full grid-cols-2 gap-3">
          <label>My draft<textarea class="block h-24 w-full bg-white p-2" readonly value={reports.currentDraftMarkdown}></textarea></label>
          <label>Incoming draft<textarea class="block h-24 w-full bg-white p-2" readonly value={reports.externalReportText}></textarea></label>
        </div>
      {/if}
    </div>
  {:else if reports.recovered && reports.recovered.id === activeReport?.id}
    <div role="status" class="bg-amber-50 px-4 py-2 text-xs text-amber-950">
      Previous draft available until you leave this report.
      <button class="font-semibold underline" onclick={restoreDraft}>Restore my draft</button>
      <button class="ml-3 underline" onclick={() => reports.dismissRecoveredDraft()}>Dismiss</button>
    </div>
  {/if}
  {#if reports.saveFailed}
    <p role="alert" class="bg-rose-50 px-4 py-2 text-xs text-rose-800">
      Draft could not be saved. Your edits are still here.
      <button class="font-semibold underline" onclick={() => void reports.saveDraft()}>Retry save</button>
    </p>
  {/if}

  {#if reports.isLoadingReports && !reports.hasLoadedReports}
    <div class="flex flex-1 items-center justify-center text-sm text-slate-500">
      Loading Report Studio…
    </div>
  {:else if reports.reportCycles.length === 0}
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
          Cycle to write each student’s report alongside their observations.
        </p>
        <div class="mt-5 flex flex-wrap justify-center gap-2">
          <button class="control" onclick={() => classroom.openManageClass('reportSections')}>
            <SlidersHorizontal size={15} /> Configure Sections
          </button>
          <button
            type="button"
            onclick={() => (activeOverlay = { kind: 'startCycleModal' })}
            class="inline-flex items-center gap-1.5 rounded-xl bg-emerald-700 px-4 py-2 text-xs font-semibold text-white transition hover:bg-emerald-700"
          >
            <Plus class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Start First Report Cycle</span>
          </button>
        </div>
      </div>
    </div>
  {:else if activeDetail && activeReport && activeStudent}
    <div data-testid="report-active-toolbar" class="flex flex-wrap items-center gap-2 border-b border-slate-200 px-4 pb-2">
      {#if reports.viewMode === 'sections'}
        <select class="control w-24" aria-label="Jump to section"
          onchange={event => { jumpTo(event.currentTarget.value); event.currentTarget.value = ''; }}>
          <option value="">Sections</option>
          {#each rows as row (row.key)}
            <option value={row.key}>{row.name} · {row.observations.length}</option>
          {/each}
        </select>
      {/if}
      <div class="relative">
        <button class="control" aria-label="Report dates and observations" aria-expanded={activeOverlay.kind === 'dates'}
          onclick={e => toggleMenu('dates', e.currentTarget)}>
          <span class="hidden min-[1100px]:inline">{formatShortWindowRange(activeReport.periodStart, activeReport.periodEnd)} · </span>
          {activeDetail.allObservations.length} {activeDetail.allObservations.length === 1 ? 'observation' : 'observations'}
          <ChevronDown size={13} />
        </button>
        {#if activeOverlay.kind === 'dates'}
          <div class="popup left-0 right-auto! w-max">
            <div class="flex items-center gap-2 p-2 text-xs">
              <input
                type="date"
                aria-label="Report period start" max={activeReport.periodEnd}
                value={activeReport.periodStart}
                onchange={(event) => void handleWindowChange('periodStart', event.currentTarget)}
                class="rounded-md border border-slate-200 bg-white px-1.5 py-0.5 text-[11px] text-slate-700 focus:border-emerald-500 focus:outline-none"
              />
              <span>–</span>
              <input
                type="date"
                aria-label="Report period end" min={activeReport.periodStart}
                value={activeReport.periodEnd}
                onchange={(event) => void handleWindowChange('periodEnd', event.currentTarget)}
                class="rounded-md border border-slate-200 bg-white px-1.5 py-0.5 text-[11px] text-slate-700 focus:border-emerald-500 focus:outline-none"
              />
            </div>
            {#if dateError}<p class="p-2 text-xs text-rose-800" role="alert">{dateError}</p>{/if}
          </div>
        {/if}
      </div>
      <div class="ml-auto flex items-center gap-1.5">
        <!-- 1-click Section View | Full Markdown toggle -->
        <div
          role="group"
          aria-label="Report Studio view mode"
          class="inline-flex items-center rounded-lg bg-slate-200/70 p-0.5"
        >
          <button
            type="button"
            data-testid="toggle-section-view-btn"
            aria-pressed={reports.viewMode === 'sections'}
            onclick={() => reports.switchViewMode('sections')}
            class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-semibold transition {reports.viewMode ===
            'sections'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            <LayoutList class="hidden h-3.5 w-3.5 lg:block" aria-hidden="true" />
            <span>Draft</span>
          </button>
          <button
            type="button"
            data-testid="toggle-full-markdown-btn"
            aria-pressed={reports.viewMode === 'markdown'}
            onclick={() => reports.switchViewMode('markdown')}
            class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-semibold transition {reports.viewMode ===
            'markdown'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            <FileText class="hidden h-3.5 w-3.5 lg:block" aria-hidden="true" />
            <span>Markdown</span>
          </button>
        </div>

        <div class="relative">
          <button class="control" aria-expanded={activeOverlay.kind === 'copy'} onclick={e => toggleMenu('copy', e.currentTarget)}>
            <Copy size={14} /> Copy <ChevronDown size={13} />
          </button>
          {#if activeOverlay.kind === 'copy'}
            <div class="popup">
              <button class="control" data-testid="copy-plain-text-btn"
                onclick={() => void copyText(markdownToPlainText(reports.currentDraftMarkdown), 'Copied plain text')}>Copy Plain Text</button>
              <button class="control" data-testid="copy-markdown-btn"
                onclick={() => void copyText(reports.currentDraftMarkdown, 'Copied Markdown')}>Copy Markdown</button>
            </div>
          {/if}
          {#if copyFeedback}
            <span role="status" data-testid="copy-feedback-pill" class="absolute top-full right-0 z-20 whitespace-nowrap rounded-lg bg-emerald-800 px-3 py-2 text-xs text-white">{copyFeedback}</span>
          {/if}
        </div>
        {#if activeReport.teacherEdited}
          <span data-testid="report-teacher-edited-badge" class="hidden text-xs text-slate-600 min-[1320px]:inline">Teacher edited</span>
        {/if}
        <button
          type="button"
          data-testid="save-report-draft-btn"
          disabled={!reports.hasUnsavedEdits || reports.isSavingDraft}
          onclick={() => void reports.saveDraft()}
          class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-semibold transition disabled:opacity-90 {reports.hasUnsavedEdits
            ? 'border-slate-900 bg-slate-900 text-white hover:bg-slate-800'
            : 'border-slate-200 bg-white text-slate-500'}"
        >
          <Save class="h-3.5 w-3.5" aria-hidden="true" />
          <span>{reports.isSavingDraft ? 'Saving…' : reports.hasUnsavedEdits ? 'Save' : 'Saved'}</span>
        </button>

        <button
          type="button"
          data-testid="toggle-report-done-btn"
          disabled={reports.isSavingDraft || classroom.isMutating}
          onclick={(e) => { menuTrigger = e.currentTarget; void toggleDoneStatus(false); }}
          class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold transition disabled:opacity-60 {activeReport.status ===
          'done'
            ? 'border border-emerald-300 bg-emerald-50 text-emerald-800 hover:bg-emerald-100'
            : 'bg-emerald-700 text-white hover:bg-emerald-700'}"
        >
          {#if activeReport.status === 'done'}
            <RotateCcw class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Reopen</span>
          {:else}
            <CheckCircle2 class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Mark Done</span>
          {/if}
        </button>
      </div>
    </div>

    {#if activeOverlay.kind === 'empty'}
      <div role="alert" class="flex items-center gap-3 bg-amber-50 px-4 py-2 text-xs text-amber-950">
        This report is empty. Mark it done anyway?
        <button class="control" onclick={closeMenu}>Cancel</button>
        <button class="control" onclick={() => void toggleDoneStatus(true)}>Finish empty report</button>
      </div>
    {/if}
    {#if manualCopy !== null}
      <div class="bg-rose-50 px-4 py-2 text-xs text-rose-900">
        <p role="alert">Clipboard unavailable. Select the report below and press ⌘C.</p>
        <textarea id="manual-copy" aria-label="Report to copy manually" class="my-1 w-full bg-white p-2" readonly value={manualCopy}></textarea>
        <button class="underline" onclick={() => manualCopy = null}>Dismiss</button>
      </div>
    {/if}
    <div bind:this={scrollArea} class="min-h-0 flex-1 overflow-y-auto px-5">
      {#if reports.viewMode === 'sections'}
        <div data-testid="report-section-view" class="mx-auto max-w-6xl divide-y divide-slate-200">
          {#each rows as row (`${activeReport.id}:${row.key}`)}
            {@const count = row.observations.length}
            {@const body = row.general ? reports.unsectionedText : reports.sectionBodies[row.key] ?? ''}
            <section data-testid={row.general ? 'report-unmapped-section-row' : `report-section-row-${row.key}`}
              class="py-4">
              <div class="mb-2 flex flex-wrap items-center gap-2">
                <h3 class="text-[15px] font-semibold text-slate-900">{row.name}</h3>
                {#each row.domains as id (id)}
                  {@const domain = classroom.domainById.get(id)}
                  {#if domain}
                    <span class="rounded-full px-2 py-0.5 text-[11px] font-medium {getClassroomColorOption(domain.colorToken).badgeBgClass} {getClassroomColorOption(domain.colorToken).badgeTextClass}">{domain.name}</span>
                  {/if}
                {/each}
              </div>
              <div class="grid grid-cols-[minmax(0,5fr)_minmax(0,7fr)] items-start gap-5">
                <div class="min-w-0">
                  {#if count}
                    <div class="mb-2 flex flex-wrap items-center gap-x-2 text-xs text-slate-600">
                      <span class="font-medium">{count} {count === 1 ? 'observation' : 'observations'}</span>
                      <span title="Cite records use without inserting text.">Cite tracks use only.</span>
                    </div>
                  {/if}
                  {#if row.general}
                    <p class="mb-2 text-xs text-slate-600">Observations without a matching section appear here.</p>
                  {/if}
                  <div class="max-h-[48vh] overflow-y-auto pr-1">
                    <ReportEvidenceColumn
                      reportId={activeReport.id}
                      sectionKey={row.general ? 'unmapped' : row.key}
                      sectionName={row.name}
                      observations={row.observations}
                      collationGroups={row.groups}
                      domainById={classroom.domainById}
                      isMutating={classroom.isMutating}
                      onToggleCite={(id) => void reports.toggleCiteObservation(activeReport.id, id)}
                      onCreateGroup={handleCreateGroup}
                      onUpdateGroupSummary={handleUpdateGroupSummary}
                      onDeleteGroup={handleDeleteGroup}
                      onSetUnfolded={handleSetUnfolded}
                    />
                  </div>
                  {#if !count && row === rows[0] && firstEvidence}
                    {@const target = firstEvidence}
                    <button class="mt-2 text-left text-xs font-medium text-emerald-800 underline underline-offset-2"
                      onclick={() => jumpTo(target.key)}>
                      Go to {target.name} · {target.observations.length}
                      {target.observations.length === 1 ? 'observation' : 'observations'}
                    </button>
                  {/if}
                </div>
                <div class="sticky top-2 min-w-0">
                  <div class="mb-2 flex justify-between text-xs text-slate-600">
                    <label class="font-medium" for={`section-editor-${row.key}`}>{row.general ? 'Additional text' : 'Draft'}</label>
                    <span class="tabular-nums">{reportWordCount(body)}</span>
                  </div>
                  <textarea id={`section-editor-${row.key}`} data-testid={`section-editor-${row.key}`}
                    aria-label={row.general ? 'Unsectioned narrative notes' : `${row.name} narrative`}
                    rows={count ? 7 : 2}
                    placeholder={row.general ? 'Optional introduction or text outside the sections…' : `Write ${activeStudent.shortName}’s ${row.name} narrative…`}
                    value={body}
                    use:autoResizeTextarea={{ value: body, resetKey: `${activeReport.id}:${row.key}` }}
                    oninput={e => row.general ? handleUnsectionedInput(e.currentTarget.value) : handleSectionBodyInput(row.key, e.currentTarget.value)}
                    class="writing block w-full resize-y overflow-y-auto rounded-xl border border-slate-200 bg-slate-50/50 px-3 py-2 text-sm leading-relaxed text-slate-900 placeholder:text-slate-600 focus:border-emerald-700 focus:bg-white"
                  ></textarea>
                </div>
              </div>
            </section>
          {/each}
        </div>
      {:else}
        <!-- Full Markdown View -->
        <div data-testid="report-full-markdown-view" class="mx-auto max-w-3xl">
          <div class="py-4">
            <div class="mb-2.5 flex items-center justify-between">
              <label
                for="full-markdown-editor"
                class="text-xs font-semibold uppercase tracking-wide text-slate-500"
              >
                Full Report Markdown (### Section Headings)
              </label>
              <span class="text-xs tabular-nums text-slate-600">
                {reportWordCount(reports.fullMarkdown)}
              </span>
            </div>
            <textarea
              id="full-markdown-editor"
              data-testid="full-markdown-editor"
              aria-label="Full Markdown report draft"
              rows={20}
              placeholder="### Overview&#10;&#10;Write the monthly report narrative in Markdown…"
              value={reports.fullMarkdown}
              use:autoResizeTextarea={{ value: reports.fullMarkdown, resetKey: activeReport.id }}
              oninput={(event) => handleFullMarkdownInput(event.currentTarget.value)}
              class="min-h-[420px] w-full resize-y overflow-y-auto rounded-xl border border-slate-200 bg-slate-50/40 px-4 py-3.5 font-mono text-sm leading-relaxed text-slate-900 placeholder:text-slate-600 focus:border-emerald-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-500/15"
            ></textarea>
          </div>
        </div>
      {/if}
    </div>
  {:else}
    <div class="flex flex-1 items-center justify-center gap-2 text-sm text-slate-600" role="status">
      {#if reports.selectedReportId && !reports.isLoadingReportDetail}
        Could not load {cycleEntries[currentIndex]?.studentFullName ?? 'this report'}.
        <button class="control" onclick={() => reports.selectedReportId && void reports.selectReport(reports.selectedReportId)}>Retry</button>
      {:else}
        Loading {cycleEntries[currentIndex]?.studentFullName ?? 'report'}…
      {/if}
    </div>
  {/if}

  {#if activeOverlay.kind === 'startCycleModal'}
    <StartReportCycleModal onClose={closeMenu} />
  {/if}
</div>

<style>
  .studio :is(button, select, textarea, input):focus-visible {
    outline: 2px solid var(--color-emerald-700);
    outline-offset: 1px;
  }
  .studio select {
    appearance: none;
    background-color: var(--color-slate-100);
    background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 12 12' fill='none' stroke='%23475569' stroke-width='1.5'%3E%3Cpath d='M2 4l4 4 4-4'/%3E%3C/svg%3E");
    background-position: right 0.5rem center;
    background-repeat: no-repeat;
    background-size: 0.75rem;
    padding-right: 1.5rem;
  }
  .control {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    padding: 0.375rem 0.5rem;
    border-radius: 0.5rem;
    font-size: 0.75rem;
    font-weight: 500;
    line-height: 1.125rem;
    color: var(--color-slate-700);
  }
  .control:hover, .control[aria-expanded='true'] { background: var(--color-slate-100); }
  .popup {
    position: absolute;
    z-index: 30;
    top: calc(100% + 0.375rem);
    right: 0;
    min-width: 10rem;
    padding: 0.25rem;
    border-radius: 0.75rem;
    background: white;
    box-shadow: 0 4px 18px #0f172a24, 0 1px 3px #0f172a14;
  }
  .popup .control { width: 100%; white-space: nowrap; }
  .writing { min-height: 4.25rem; caret-color: var(--color-emerald-800); }
  .writing[rows='7'] { min-height: 10rem; }
</style>
