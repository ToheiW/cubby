<script lang="ts">
  import { ArrowRight, CheckCircle2, Plus, Quote, Sparkles, X } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { Student } from '$lib/types';
  import {
    formatRadarWindowLabel,
    formatShortWindowRange,
  } from '$lib/utils/dailyLogFormat';
  import { focusTrap } from '$lib/utils/focusTrap';
  import ObservationCard from './ObservationCard.svelte';
  import StudentAvatar from './StudentAvatar.svelte';

  interface Props {
    student: Student;
    onClose: () => void;
  }

  let { student, onClose }: Props = $props();

  const classroom = useClassroomStore();
  const dailyLog = classroom.dailyLog;

  const detail = $derived(
    dailyLog.peekedStudentDetail?.student.id === student.id
      ? dailyLog.peekedStudentDetail
      : null
  );
  const target = $derived(detail?.target ?? classroom.activeClass?.coverageRadarTarget ?? 3);
  const windowObsCount = $derived(detail?.windowObservationCount ?? 0);
  const belowTarget = $derived(windowObsCount < target);

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }
</script>

<div
  use:focusTrap={{ trap: false }}
  data-testid="student-peek-drawer"
  role="dialog"
  aria-modal="false"
  aria-label={`Student Peek: ${student.fullName}`}
  tabindex="-1"
  onkeydown={handleKeydown}
  class="flex h-full w-full max-w-sm shrink-0 flex-col border-l border-slate-200 bg-white shadow-sm xl:w-[380px]"
>
  <!-- Header -->
  <div class="flex items-start justify-between gap-3 border-b border-slate-100 px-4 py-3.5">
    <div class="flex min-w-0 items-center gap-3">
      <StudentAvatar {student} size="md" />
      <div class="min-w-0">
        <h2 class="truncate text-sm font-semibold text-slate-900">{student.fullName}</h2>
        <div class="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs text-slate-500">
          <span class="font-mono text-slate-600">@{student.shortName}</span>
          {#if student.pronouns}
            <span>·</span>
            <span>{student.pronouns}</span>
          {/if}
        </div>
      </div>
    </div>

    <button
      type="button"
      aria-label="Close Student Peek"
      onclick={onClose}
      class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
    >
      <X class="h-4 w-4" aria-hidden="true" />
    </button>
  </div>

  <!-- Scrollable body -->
  <div class="flex-1 space-y-4 overflow-y-auto px-4 py-4">
    <!-- Window coverage card + quick actions -->
    <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5">
      <div class="flex items-baseline justify-between gap-2">
        <span class="text-xs font-semibold text-slate-700">
          {formatRadarWindowLabel(detail?.window ?? dailyLog.radarWindow)}
        </span>
        <span
          data-testid="student-peek-window-count"
          class="rounded-full px-2 py-0.5 text-xs font-bold tabular-nums {belowTarget
            ? 'bg-amber-100 text-amber-900'
            : 'bg-emerald-100 text-emerald-800'}"
        >
          {windowObsCount} / {target}
        </span>
      </div>

      {#if detail}
        <p class="mt-1 text-[11px] text-slate-500">
          {formatShortWindowRange(detail.windowStart, detail.windowEnd)} · {detail.windowQuoteCount}
          {detail.windowQuoteCount === 1 ? 'Quote' : 'Quotes'} in window
        </p>
      {/if}

      <div class="mt-3 flex flex-wrap items-center gap-2">
        <button
          type="button"
          data-testid="student-peek-log-button"
          onclick={() => void dailyLog.prefillDailyLogForStudent(student)}
          class="inline-flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800"
        >
          <Plus class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Log for {student.shortName}</span>
        </button>
        <button
          type="button"
          data-testid="student-peek-open-report-button"
          onclick={() => classroom.openStudentMonthlyReport(student.id)}
          class="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
        >
          <span>Open Monthly Report</span>
          <ArrowRight class="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      </div>
    </div>

    {#if dailyLog.isLoadingPeek && !detail}
      <p class="py-4 text-center text-xs text-slate-400">Loading Student details…</p>
    {:else if detail}
      <!-- Quotes section (marking Used vs Unused) -->
      <section data-testid="student-peek-quotes" aria-label="Student Quotes">
        <div class="flex items-center justify-between">
          <h3 class="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-slate-500">
            <Quote class="h-3.5 w-3.5 text-violet-600" aria-hidden="true" />
            <span>Quotes ({detail.quotes.length})</span>
          </h3>
        </div>

        {#if detail.quotes.length === 0}
          <p class="mt-2 rounded-xl border border-dashed border-slate-200 px-3 py-3 text-xs text-slate-400">
            No verbatim Quotes captured for {student.shortName} yet.
          </p>
        {:else}
          <ul class="mt-2 space-y-2">
            {#each detail.quotes as item (item.observation.id)}
              <li
                data-testid={`student-peek-quote-${item.observation.id}`}
                class="rounded-xl border border-slate-200/80 bg-white px-3 py-2.5 text-xs"
              >
                <div class="flex items-center justify-between gap-2">
                  <span class="text-[11px] tabular-nums text-slate-400">
                    {item.observation.observedAt.slice(0, 10)}
                  </span>
                  {#if item.usedInReportId}
                    <span
                      data-testid={`quote-used-badge-${item.observation.id}`}
                      class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-semibold text-amber-900"
                    >
                      <CheckCircle2 class="h-3 w-3" aria-hidden="true" />
                      <span>Used in {item.usedInPeriodLabel}</span>
                    </span>
                  {:else}
                    <span
                      data-testid={`quote-unused-badge-${item.observation.id}`}
                      class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700"
                    >
                      <Sparkles class="h-3 w-3" aria-hidden="true" />
                      <span>Unused</span>
                    </span>
                  {/if}
                </div>
                <p class="mt-1.5 italic leading-relaxed text-slate-800">
                  “{item.observation.rawText}”
                </p>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <!-- Recent Observations section -->
      <section data-testid="student-peek-observations" aria-label="Recent Observations">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
          Recent Observations ({detail.recentObservations.length})
        </h3>

        {#if detail.recentObservations.length === 0}
          <p class="mt-2 rounded-xl border border-dashed border-slate-200 px-3 py-3 text-xs text-slate-400">
            No Observations logged for {student.shortName} yet.
          </p>
        {:else}
          <div class="mt-2 space-y-2">
            {#each detail.recentObservations as obs (obs.id)}
              <ObservationCard observation={obs} compact={true} />
            {/each}
          </div>
        {/if}
      </section>
    {/if}
  </div>
</div>
