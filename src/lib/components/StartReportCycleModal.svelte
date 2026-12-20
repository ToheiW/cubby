<script lang="ts">
  import { CalendarRange, X } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { StudentReportWindowOverride } from '$lib/types';
  import { getLocalTodayIsoDate } from '$lib/utils/dailyLogFormat';
  import { focusTrap } from '$lib/utils/focusTrap';

  interface Props {
    onClose: () => void;
  }

  let { onClose }: Props = $props();
  const classroom = useClassroomStore();

  function defaultFirstStartForCutoff(cutoffIso: string): string {
    const match = cutoffIso.match(/^(\d{4})-(\d{2})-\d{2}$/);
    if (match) {
      return `${match[1]}-${match[2]}-01`;
    }
    return cutoffIso;
  }

  function defaultPeriodLabelForCutoff(cutoffIso: string): string {
    const [y, m] = cutoffIso.split('-').map(Number);
    if (!y || !m) {
      return '';
    }
    return new Date(y, m - 1, 1).toLocaleDateString('en-US', {
      month: 'long',
      year: 'numeric',
    });
  }

  const initialCutoff = getLocalTodayIsoDate();

  let periodEnd = $state(initialCutoff);
  let labelOverride = $state<string>();
  let firstStartOverride = $state<string>();
  const periodLabel = $derived(labelOverride ?? defaultPeriodLabelForCutoff(periodEnd));
  const defaultFirstPeriodStart = $derived(firstStartOverride ?? defaultFirstStartForCutoff(periodEnd));
  let perStudentStartOverrides = $state<Record<string, string>>({});
  let perStudentEndOverrides = $state<Record<string, string>>({});
  let formError = $state<string | null>(null);
  let isSubmitting = $state(false);

  const studentRows = $derived.by(() => {
    const suggestionsById = new Map(
      classroom.reports.suggestedReportStarts.map((item) => [item.studentId, item])
    );
    return classroom.activeStudents.map((student) => {
      const suggestion = suggestionsById.get(student.id);
      const autoStart = suggestion?.suggestedPeriodStart ?? defaultFirstPeriodStart;
      const effectiveStart = perStudentStartOverrides[student.id] ?? autoStart;
      const effectiveEnd = perStudentEndOverrides[student.id] ?? periodEnd;
      const isStartOverridden = Object.prototype.hasOwnProperty.call(
        perStudentStartOverrides,
        student.id
      );
      const isEndOverridden = Object.prototype.hasOwnProperty.call(
        perStudentEndOverrides,
        student.id
      );
      return {
        student,
        lastPeriodEnd: suggestion?.lastPeriodEnd ?? null,
        hasPreviousReport: Boolean(suggestion?.suggestedPeriodStart),
        effectiveStart,
        effectiveEnd,
        isOverridden: isStartOverridden || isEndOverridden,
      };
    });
  });

  function setStudentStartOverride(studentId: string, value: string) {
    perStudentStartOverrides = { ...perStudentStartOverrides, [studentId]: value };
  }

  function setStudentEndOverride(studentId: string, value: string) {
    perStudentEndOverrides = { ...perStudentEndOverrides, [studentId]: value };
  }

  function resetStudentOverride(studentId: string) {
    const nextStarts = { ...perStudentStartOverrides };
    delete nextStarts[studentId];
    const nextEnds = { ...perStudentEndOverrides };
    delete nextEnds[studentId];
    perStudentStartOverrides = nextStarts;
    perStudentEndOverrides = nextEnds;
  }

  function handleDialogKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !isSubmitting) {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const activeClass = classroom.activeClass;
    if (!activeClass) {
      return;
    }
    if (!periodEnd.trim()) {
      formError = 'Choose a cutoff date (period end).';
      return;
    }

    const overrides: StudentReportWindowOverride[] = [];
    for (const row of studentRows) {
      const hasStart = Object.prototype.hasOwnProperty.call(
        perStudentStartOverrides,
        row.student.id
      );
      const hasEnd = Object.prototype.hasOwnProperty.call(
        perStudentEndOverrides,
        row.student.id
      );
      if (hasStart || hasEnd) {
        overrides.push({
          studentId: row.student.id,
          periodStart: hasStart ? perStudentStartOverrides[row.student.id] : undefined,
          periodEnd: hasEnd ? perStudentEndOverrides[row.student.id] : undefined,
        });
      }
    }

    formError = null;
    isSubmitting = true;
    try {
      if (!(await classroom.reports.flushReportDraft())) {
        formError = 'Could not save the current report. Return to the draft and retry.';
        return;
      }
      const result = await classroom.reports.startReportCycle({
        classId: activeClass.id,
        periodEnd: periodEnd.trim(),
        periodLabel: periodLabel.trim() || undefined,
        defaultFirstPeriodStart: defaultFirstPeriodStart.trim() || undefined,
        studentOverrides: overrides,
      });
      if (result) {
        onClose();
      } else {
        formError = classroom.errorMessage ?? 'Could not start report cycle.';
        classroom.clearError();
      }
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-[1px]"
  role="presentation"
  onclick={(event) => {
    if (event.target === event.currentTarget && !isSubmitting) {
      onClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    data-testid="start-report-cycle-modal"
    role="dialog"
    aria-modal="true"
    aria-label="Start Report Cycle"
    tabindex="-1"
    onkeydown={handleDialogKeydown}
    class="flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-xl"
  >
    <div class="flex items-center justify-between border-b border-slate-200 px-5 py-4">
      <div class="flex items-center gap-2.5">
        <span
          class="flex h-8 w-8 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600"
        >
          <CalendarRange class="h-4 w-4" aria-hidden="true" />
        </span>
        <div>
          <h2 class="text-sm font-semibold text-slate-900">Start Report Cycle</h2>
          <p class="text-xs text-slate-500">
            Initializes a Monthly Report for each active Student, chaining automatically from their
            last cutoff date.
          </p>
        </div>
      </div>
      <button
        type="button"
        aria-label="Close Start Report Cycle modal"
        disabled={isSubmitting}
        onclick={onClose}
        class="rounded-lg p-1.5 text-slate-600 transition hover:bg-slate-100 hover:text-slate-600"
      >
        <X class="h-4 w-4" aria-hidden="true" />
      </button>
    </div>

    <form onsubmit={handleSubmit} class="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div class="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4">
        {#if formError}
          <div
            role="alert"
            class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-800"
          >
            {formError}
          </div>
        {/if}

        <div class="grid grid-cols-1 gap-3.5 sm:grid-cols-3">
          <label class="block">
            <span class="block text-xs font-medium text-slate-700">Cutoff date (Period end)</span>
            <input
              type="date"
              required
              data-autofocus
              bind:value={periodEnd}
              class="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs text-slate-900 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-500/20"
            />
          </label>

          <label class="block">
            <span class="block text-xs font-medium text-slate-700">Period label (optional)</span>
            <input
              type="text"
              placeholder="e.g. October 2026"
              value={periodLabel} oninput={(e) => (labelOverride = e.currentTarget.value)}
              class="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs text-slate-900 placeholder:text-slate-600 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-500/20"
            />
          </label>

          <label class="block">
            <span class="block text-xs font-medium text-slate-700">First-report start date</span>
            <input
              type="date"
              value={defaultFirstPeriodStart} oninput={(e) => (firstStartOverride = e.currentTarget.value)}
              class="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs text-slate-900 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-500/20"
            />
          </label>
        </div>

        <div>
          <div class="flex items-center justify-between">
            <h3 class="text-xs font-semibold uppercase tracking-wide text-slate-500">
              Student Windows ({studentRows.length})
            </h3>
            <span class="text-[11px] text-slate-500">
              Adjust any Student’s start or end date individually if needed.
            </span>
          </div>

          {#if studentRows.length === 0}
            <p class="mt-2 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-800">
              Add at least one active Student in the Students tab before starting a report cycle.
            </p>
          {:else}
            <ul
              data-testid="cycle-student-windows"
              class="mt-2 divide-y divide-slate-100 rounded-xl border border-slate-200"
            >
              {#each studentRows as row (row.student.id)}
                <li
                  data-testid={`cycle-student-row-${row.student.id}`}
                  class="flex flex-wrap items-center justify-between gap-2.5 px-3.5 py-2.5"
                >
                  <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-2">
                      <span class="truncate text-xs font-semibold text-slate-900">
                        {row.student.fullName}
                      </span>
                      {#if row.isOverridden}
                        <span
                          class="rounded-full bg-amber-100 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800"
                        >
                          Override
                        </span>
                      {:else if row.hasPreviousReport}
                        <span
                          class="rounded-full bg-emerald-50 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-700"
                        >
                          Auto-chained
                        </span>
                      {:else}
                        <span
                          class="rounded-full bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600"
                        >
                          First report
                        </span>
                      {/if}
                    </div>
                    <div class="mt-0.5 text-[11px] text-slate-500">
                      {#if row.lastPeriodEnd}
                        Previous report ended {row.lastPeriodEnd}
                      {:else}
                        Uses default first-report start date
                      {/if}
                    </div>
                  </div>

                  <div class="flex items-center gap-1.5">
                    <input
                      type="date"
                      aria-label={`${row.student.fullName} period start`}
                      value={row.effectiveStart}
                      oninput={(event) =>
                        setStudentStartOverride(row.student.id, event.currentTarget.value)}
                      class="rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none"
                    />
                    <span class="text-xs text-slate-600">→</span>
                    <input
                      type="date"
                      aria-label={`${row.student.fullName} period end`}
                      value={row.effectiveEnd}
                      oninput={(event) =>
                        setStudentEndOverride(row.student.id, event.currentTarget.value)}
                      class="rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none"
                    />
                    {#if row.isOverridden}
                      <button
                        type="button"
                        onclick={() => resetStudentOverride(row.student.id)}
                        class="rounded-md px-1.5 py-1 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-700"
                      >
                        Reset
                      </button>
                    {/if}
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </div>

      <div class="flex items-center justify-end gap-2 border-t border-slate-200 bg-slate-50/70 px-5 py-3">
        <button
          type="button"
          disabled={isSubmitting}
          onclick={onClose}
          class="rounded-xl border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-60"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isSubmitting || studentRows.length === 0}
          class="rounded-xl bg-emerald-700 px-4 py-2 text-xs font-semibold text-white transition hover:bg-emerald-700 disabled:opacity-60"
        >
          {isSubmitting ? 'Starting…' : `Start Cycle (${studentRows.length})`}
        </button>
      </div>
    </form>
  </div>
</div>
