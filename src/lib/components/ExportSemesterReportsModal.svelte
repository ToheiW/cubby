<script lang="ts">
  import { AlertTriangle, CheckCircle2, FolderOpen, X } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { PhotoReportExportScope } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';

  const classroom = useClassroomStore();
  const reports = classroom.semesterReports;

  const overview = $derived(reports.overview);
  const result = $derived(reports.exportResult);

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
        {#if reports.activeSemester}
          <p class="text-xs text-slate-500">{reports.activeSemester.name}</p>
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

    <div class="flex-1 space-y-4 overflow-y-auto p-5">
      {#if reports.errorMessage}
        <div
          role="alert"
          class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-800"
        >
          {reports.errorMessage}
        </div>
      {/if}

      <fieldset class="space-y-2">
        <legend class="text-xs font-semibold text-slate-800">Which student reports to export</legend>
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

      <div class="rounded-xl border border-slate-200 bg-slate-50/80 px-3.5 py-2.5 text-[11px] text-slate-600">
        <div class="font-semibold text-slate-800">Folder &amp; filename layout</div>
        <p class="mt-0.5 font-mono text-[11px] text-slate-700">
          &lt;ChosenFolder&gt;/&lt;Safe Student Name&gt;/&lt;Safe Student Name&gt; &lt;Safe Activity
          Name&gt; 1.&lt;ext&gt;
        </p>
        <p class="mt-1 text-slate-500">
          Merges existing student folders, overwrites matching filenames, and skips missing source
          files with warnings.
        </p>
      </div>

      {#if result}
        <div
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
                Exported {result.exportedStudentCount} student{result.exportedStudentCount === 1
                  ? ''
                  : 's'} · {result.totalCopiedCount} photo{result.totalCopiedCount === 1 ? '' : 's'}
                {#if result.totalMissingCount > 0}
                  · {result.totalMissingCount} missing
                {/if}
              </span>
            </div>

            <button
              type="button"
              data-testid="reveal-semester-reports-export-button"
              onclick={() => void reports.revealExportInFinder()}
              class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 shadow-2xs transition hover:bg-slate-50"
            >
              <FolderOpen class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
              <span>Reveal in Finder</span>
            </button>
          </div>

          <ul
            data-testid="export-reports-student-list"
            class="max-h-56 divide-y divide-slate-200/80 overflow-y-auto rounded-lg border border-slate-200 bg-white"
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
                    {summary.copiedCount} copied{#if summary.missingFilenames.length > 0} · {summary.missingFilenames.length} missing{/if}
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

    <div class="flex items-center justify-end gap-2 border-t border-slate-200 bg-slate-50/70 px-5 py-3">
      <button
        type="button"
        disabled={reports.isExporting}
        onclick={() => reports.closeExportModal()}
        class="rounded-xl px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-200/60 disabled:opacity-50"
      >
        {result ? 'Close' : 'Cancel'}
      </button>
      <button
        type="button"
        data-testid="export-reports-choose-folder-button"
        disabled={reports.isExporting || selectedScopeCount === 0}
        onclick={() => void reports.chooseFolderAndExport()}
        class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:opacity-50"
      >
        <FolderOpen class="h-3.5 w-3.5" aria-hidden="true" />
        <span>
          {reports.isExporting
            ? 'Exporting…'
            : result
              ? 'Export Again to Folder…'
              : `Choose Folder & Export (${selectedScopeCount})…`}
        </span>
      </button>
    </div>
  </div>
</div>
