<script lang="ts">
  import { AlertTriangle, CheckCircle2, FolderOpen, X } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { PhotoReportExportScope } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';

  const classroom = useClassroomStore();
  const reports = classroom.semesterReports;

  const overview = $derived(reports.overview);
  const result = $derived(reports.exportResult);

  const conflict = $derived(reports.exportConflict);
  let outcome = $state<HTMLDivElement>();
  $effect(() => {
    if (result || conflict) outcome?.focus();
  });

  const scopeCounts = $derived.by(() => ({
    done: overview?.doneCount ?? 0,
    ready: overview?.readyCount ?? 0,
    all: reports.allWithSelectionsCount,
  }));

  const selectedScopeCount = $derived(scopeCounts[reports.exportScope]);

  const SCOPE_OPTIONS: readonly {
    id: PhotoReportExportScope;
    label: string;
    description: string;
  }[] = [
    {
      id: 'done',
      label: 'Done',
      description: 'Only reports manually signed off as Done ✓.',
    },
    {
      id: 'ready',
      label: 'Ready',
      description: 'All reports with 2 distinct categories × 2–3 photos (including Done).',
    },
    {
      id: 'all',
      label: 'All with selections',
      description: 'Every active student who has at least one report photo selected.',
    },
  ];

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !reports.isExporting) {
      event.preventDefault();
      event.stopPropagation();
      reports.closeExportModal();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="export-semester-reports-title"
    data-testid="export-semester-reports-modal"
    tabindex="-1"
    class="lv-modal-enter flex max-h-[88vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <div class="flex items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
      <div>
        <h2 id="export-semester-reports-title" class="text-base font-semibold text-slate-900">
          Export Semester Photo Reports
        </h2>
        {#if classroom.activeSemester}
          <p class="line-clamp-2 text-xs text-slate-500 [overflow-wrap:anywhere]">
            {classroom.activeSemester.name}
          </p>
        {/if}
      </div>
      <button
        type="button"
        aria-label="Close export modal"
        disabled={reports.isExporting}
        onclick={() => reports.closeExportModal()}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 disabled:opacity-50"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <div class="flex-1 space-y-4 overflow-y-auto p-5 [overflow-wrap:anywhere]">
      {#if reports.errorMessage}
        <div
          role="alert"
          class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-800"
        >
          {reports.errorMessage}
        </div>
      {/if}

      {#if conflict}
        <div
          bind:this={outcome}
          tabindex="-1"
          role="alert"
          class="space-y-3 text-sm text-slate-700"
        >
          <h3 class="font-semibold text-slate-900">
            Replace {conflict.paths.length} existing {conflict.paths.length === 1
              ? 'file'
              : 'files'}?
          </h3>
          <p>
            No photos have been copied. Choose another folder to keep the existing files in {conflict.destinationDir}.
          </p>
          <ul class="divide-y divide-slate-200 text-xs">
            {#each conflict.paths as path (path)}
              <li class="py-2">{path.slice(conflict.destinationDir.length + 1)}</li>
            {/each}
          </ul>
        </div>
      {:else if !result}
        <fieldset class="space-y-2">
          <legend class="text-xs font-semibold text-slate-800"
            >Which student reports to export</legend
          >
          <div class="grid gap-2">
            {#each SCOPE_OPTIONS as opt (opt.id)}
              {@const count = scopeCounts[opt.id]}
              {@const checked = reports.exportScope === opt.id}
              <label
                data-testid="export-scope-option-{opt.id}"
                class="flex cursor-pointer items-start justify-between gap-3 rounded-xl border px-3.5 py-2.5 transition {checked
                  ? 'border-emerald-500 bg-emerald-50/60'
                  : 'border-slate-200 bg-white hover:border-slate-300'}"
              >
                <div class="flex items-start gap-2.5">
                  <input
                    type="radio"
                    name="export-report-scope"
                    value={opt.id}
                    {checked}
                    disabled={reports.isExporting}
                    onchange={() => reports.setExportScope(opt.id)}
                    class="mt-0.5 accent-emerald-600"
                  />
                  <div>
                    <div class="text-xs font-semibold text-slate-900">{opt.label}</div>
                    <div class="text-[11px] text-slate-500">{opt.description}</div>
                  </div>
                </div>
                <span
                  class="shrink-0 rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-semibold tabular-nums text-slate-700"
                >
                  {count}
                </span>
              </label>
            {/each}
          </div>
        </fieldset>

        <div
          class="rounded-xl border border-slate-200 bg-slate-50/80 px-3.5 py-2.5 text-[11px] text-slate-600"
        >
          <p>
            Each student gets a folder with photos named by student, activity and number. You’ll
            review matching files before replacing them. Missing photos are listed after export.
          </p>
        </div>
      {:else}
        <div
          bind:this={outcome}
          tabindex="-1"
          role="region"
          aria-label="Export results"
          data-testid="export-reports-summary"
          class="space-y-3 rounded-xl border {result.totalMissingCount > 0
            ? 'border-amber-200 bg-amber-50/50'
            : 'border-emerald-200 bg-emerald-50/50'} p-3.5"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2 text-xs font-semibold text-slate-900">
              {#if result.totalMissingCount > 0}
                <AlertTriangle class="h-4 w-4 text-amber-600" aria-hidden="true" />
              {:else}
                <CheckCircle2 class="h-4 w-4 text-emerald-600" aria-hidden="true" />
              {/if}
              <span>
                {result.exportedStudentCount} report{result.exportedStudentCount === 1 ? '' : 's'} ·
                {result.totalCopiedCount} photo{result.totalCopiedCount === 1 ? '' : 's'} copied
                {#if result.totalMissingCount > 0}
                  · {result.totalMissingCount} missing
                {/if}
              </span>
            </div>

            <button
              type="button"
              data-testid="reveal-semester-reports-export-button"
              onclick={() => void reports.revealExportInFinder()}
              class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-slate-900 px-3 py-2 text-xs font-semibold text-white transition hover:bg-slate-700"
            >
              <FolderOpen class="h-3.5 w-3.5 text-white" aria-hidden="true" />
              <span>Reveal in Finder</span>
            </button>
          </div>

          {#if result.totalMissingCount > 0}
            <p class="text-xs leading-5 text-amber-900">
              For each missing or archived photo, open the student’s report, select a replacement
              and remove the unavailable photo. Sign off again before exporting the corrected
              reports.
            </p>
          {/if}
          <ul
            data-testid="export-reports-student-list"
            class="divide-y divide-slate-200/80 rounded-lg border border-slate-200 bg-white"
          >
            {#each result.studentSummaries as summary (summary.studentId)}
              {@const hasWarnings =
                summary.warnings.length > 0 || summary.missingFilenames.length > 0}
              <li
                data-testid="export-student-summary-{summary.studentId}"
                data-has-warnings={hasWarnings ? 'true' : 'false'}
                class="px-3 py-2 text-xs {hasWarnings ? 'bg-amber-50/70' : ''}"
              >
                <div class="flex items-center justify-between gap-2">
                  <div class="min-w-0">
                    <span class="font-semibold text-slate-900">{summary.studentName}</span>
                    <span class="ml-1.5 font-mono text-[11px] text-slate-500">
                      {summary.folderName}/
                    </span>
                  </div>
                  <span
                    class="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold tabular-nums {hasWarnings
                      ? 'bg-amber-100 text-amber-900'
                      : 'bg-emerald-100 text-emerald-800'}"
                  >
                    {summary.copiedCount} copied{#if summary.missingFilenames.length > 0}
                      · {summary.missingFilenames.length} missing{/if}
                  </span>
                </div>
                {#if hasWarnings}
                  <ul class="mt-1 space-y-0.5 text-[11px] text-amber-900">
                    {#each summary.warnings as warning, idx (idx)}
                      <li>• {warning}</li>
                    {/each}
                  </ul>
                {/if}
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </div>

    <div
      class="flex items-center justify-end gap-2 border-t border-slate-200 bg-slate-50/70 px-5 py-3"
    >
      <button
        type="button"
        disabled={reports.isExporting}
        onclick={() => reports.closeExportModal()}
        class="rounded-xl px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-200/60 disabled:opacity-50"
      >
        {result ? 'Close' : 'Cancel'}
      </button>
      {#if result}
        <button
          type="button"
          class="rounded-lg border border-slate-300 px-3 py-2 text-xs font-semibold hover:bg-white"
          onclick={() => reports.setExportScope(reports.exportScope)}>Export again…</button
        >
      {:else}
        <button
          type="button"
          data-testid="export-reports-choose-folder-button"
          disabled={reports.isExporting || selectedScopeCount === 0}
          onclick={() => void reports.chooseFolderAndExport()}
          class="rounded-lg px-3 py-2 text-xs font-semibold disabled:opacity-50 {conflict
            ? 'border border-slate-300 hover:bg-white'
            : 'bg-slate-900 text-white hover:bg-slate-700'}"
        >
          {reports.isExporting
            ? 'Exporting…'
            : conflict
              ? 'Choose another folder…'
              : `Choose folder & export (${selectedScopeCount})…`}
        </button>
        {#if conflict}
          <button
            type="button"
            disabled={reports.isExporting}
            class="rounded-lg bg-rose-700 px-3 py-2 text-xs font-semibold text-white hover:bg-rose-800 disabled:opacity-50"
            onclick={() => void reports.chooseFolderAndExport(true)}>Replace matching files</button
          >
        {/if}
      {/if}
    </div>
  </div>
</div>
