<script lang="ts">
  import { Quote, Radar } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { CoverageRadarFilter, CoverageRadarWindow } from '$lib/types';
  import { getClassroomColorOption, getStudentInitials } from '$lib/types/classroomCatalog';

  const classroom = useClassroomStore();
  const dailyLog = classroom.dailyLog;

  const WINDOWS: readonly { value: CoverageRadarWindow; label: string }[] = [
    { value: 'since_last_report', label: 'Since last report' },
    { value: 'last_30_days', label: 'Last 30 days' },
    { value: 'last_14_days', label: 'Last 14 days' },
  ];

  const FILTERS: readonly { id: CoverageRadarFilter; label: string }[] = [
    { id: 'needs_notes', label: 'Needs Notes' },
    { id: 'no_quote', label: 'No Quote Yet' },
    { id: 'all', label: 'All' },
  ];

  const radar = $derived(dailyLog.coverageRadar);
  const target = $derived(radar?.target ?? classroom.activeClass?.coverageRadarTarget ?? 3);
</script>

<section
  data-testid="coverage-radar-bar"
  aria-label="Coverage Radar"
  class="rounded-2xl border border-slate-200 bg-white px-4 py-3 shadow-2xs"
>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="flex flex-wrap items-center gap-2">
      <span class="inline-flex items-center gap-1.5 text-xs font-semibold text-slate-800">
        <Radar class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
        <span>Coverage Radar</span>
      </span>

      <select
        aria-label="Coverage Radar window"
        data-testid="coverage-radar-window-select"
        value={dailyLog.radarWindow}
        onchange={(e) =>
          dailyLog.setRadarWindow(e.currentTarget.value as CoverageRadarWindow)}
        class="rounded-lg border border-slate-200 bg-slate-50 px-2 py-1 text-xs font-medium text-slate-700 focus:border-emerald-500 focus:bg-white focus:outline-none"
      >
        {#each WINDOWS as option (option.value)}
          <option value={option.value}>{option.label}</option>
        {/each}
      </select>

      <span class="text-[11px] text-slate-600">Target {target}</span>
    </div>

    <!-- Filter chips: Needs Notes | No Quote Yet | All -->
    <div
      role="group"
      aria-label="Coverage Radar filter"
      class="inline-flex flex-wrap items-center gap-1"
    >
      {#each FILTERS as filter (filter.id)}
        {@const active = dailyLog.radarFilter === filter.id}
        {@const badgeCount =
          filter.id === 'needs_notes'
            ? dailyLog.radarNeedsNotesCount
            : filter.id === 'no_quote'
              ? dailyLog.radarNoQuoteCount
              : (radar?.students.length ?? 0)}
        <button
          type="button"
          data-testid={`radar-filter-${filter.id}`}
          aria-pressed={active}
          onclick={() => dailyLog.setRadarFilter(filter.id)}
          class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-semibold transition {active
            ? 'border-slate-900 bg-slate-900 text-white'
            : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
        >
          <span>{filter.label}</span>
          <span
            class="tabular-nums {active ? 'text-slate-300' : 'text-slate-600'}"
          >
            {badgeCount}
          </span>
        </button>
      {/each}
    </div>
  </div>

  <!-- Student pills -->
  {#if !radar}
    <p class="mt-2.5 text-xs text-slate-600">Loading coverage…</p>
  {:else if radar.students.length === 0}
    <p class="mt-2.5 text-xs text-slate-500">
      No active Students yet. Add Students in the Students tab to track coverage.
    </p>
  {:else if dailyLog.filteredRadarStudents.length === 0}
    <p data-testid="coverage-radar-filter-empty" class="mt-2.5 text-xs text-emerald-700">
      {#if dailyLog.radarFilter === 'needs_notes'}
        Every active Student has reached the target of {target} observations!
      {:else}
        Every active Student has at least one Quote in this window!
      {/if}
    </p>
  {:else}
    <div data-testid="coverage-radar-students" class="mt-2.5 flex flex-wrap items-center gap-1.5">
      {#each dailyLog.filteredRadarStudents as entry (entry.studentId)}
        {@const color = getClassroomColorOption(entry.avatarColor)}
        {@const initials = getStudentInitials(entry.fullName, entry.shortName)}
        {@const isPeeked = dailyLog.peekedStudentId === entry.studentId}
        <button
          type="button"
          data-testid={`radar-student-pill-${entry.studentId}`}
          aria-pressed={isPeeked}
          title={`${entry.fullName}: ${entry.observationCount}/${entry.target} observations, ${entry.quoteCount} quotes (${entry.windowStart} – ${entry.windowEnd})`}
          onclick={() => void dailyLog.openStudentPeek(entry.studentId)}
          class="inline-flex items-center gap-1.5 rounded-full border py-1 pl-1 pr-2.5 text-xs transition {isPeeked
            ? 'border-emerald-500 bg-emerald-50 text-emerald-950 ring-2 ring-emerald-500/20'
            : entry.belowTarget
              ? 'border-amber-200 bg-amber-50/70 text-slate-800 hover:border-amber-300 hover:bg-amber-50'
              : 'border-slate-200 bg-slate-50/70 text-slate-800 hover:border-slate-300 hover:bg-slate-100'}"
        >
          <span
            aria-hidden="true"
            class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[10px] font-semibold {color.avatarBgClass} {color.avatarTextClass}"
          >
            {initials}
          </span>
          <span class="font-medium">{entry.shortName}</span>
          <span
            class="rounded-full px-1.5 py-0.5 text-[10px] font-bold tabular-nums leading-none {entry.belowTarget
              ? 'bg-amber-200/80 text-amber-900'
              : 'bg-emerald-100 text-emerald-800'}"
          >
            {entry.observationCount}/{entry.target}
          </span>
          {#if entry.quoteCount > 0}
            <span
              title={`${entry.quoteCount} quote${entry.quoteCount === 1 ? '' : 's'} in window`}
              class="inline-flex items-center text-violet-600"
            >
              <Quote class="h-3 w-3" aria-hidden="true" />
            </span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</section>
