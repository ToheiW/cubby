<script lang="ts">
  import { ClipboardList, ClipboardPaste, LoaderCircle, Quote, Search, Star, Trophy, X } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import { groupObservationsByDate } from '$lib/utils/dailyLogFormat';
  import CoverageRadarBar from './CoverageRadarBar.svelte';
  import DailyLogQuickCaptureBar from './DailyLogQuickCaptureBar.svelte';
  import ObservationCard from './ObservationCard.svelte';
  import StudentPeekDrawer from './StudentPeekDrawer.svelte';
  import UnsortedNotesDrawer from './UnsortedNotesDrawer.svelte';

  const classroom = useClassroomStore();
  let pasteRawNoteOpen = $state(false);

  $effect(() => {
    const activeClassId = classroom.activeClass?.id ?? null;
    if (
      activeClassId && !classroom.hasLoadedDailyLog &&
      !classroom.isLoadingDailyLog && !classroom.dailyLogError
    ) {
      void classroom.loadDailyLog();
    }
  });

  const dateGroups = $derived(groupObservationsByDate(classroom.observations));

  const studentSelectValue = $derived(
    classroom.logWholeClassOnly ? '__whole_class__' : (classroom.logStudentId ?? '')
  );

  function handleStudentFilterChange(value: string) {
    if (value === '__whole_class__') {
      classroom.setLogStudentFilter(null, true);
    } else if (value === '') {
      classroom.setLogStudentFilter(null, false);
    } else {
      classroom.setLogStudentFilter(value, false);
    }
  }
</script>

<div
  data-testid="classroom-daily-log-view"
  class="flex min-h-0 min-w-0 flex-1 overflow-hidden"
>
  <!-- Main Daily Log scroll column -->
  <div class="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto px-5 py-4">
    <div class="mx-auto flex w-full max-w-4xl flex-col gap-4">
      <div class="flex items-start gap-2.5">
        <div class="min-w-0 flex-1">
          {#key classroom.activeClass?.id}
            <DailyLogQuickCaptureBar />
          {/key}
        </div>
        <button
          type="button"
          data-testid="paste-raw-note-button"
          aria-pressed={pasteRawNoteOpen}
          onclick={() => (pasteRawNoteOpen = !pasteRawNoteOpen)}
          class="inline-flex shrink-0 items-center gap-1.5 rounded-2xl border px-3.5 py-3 text-xs font-semibold shadow-2xs transition {pasteRawNoteOpen
            ? 'border-amber-300 bg-amber-100/80 text-amber-950'
            : 'border-slate-200 bg-white text-slate-700 hover:border-amber-300 hover:bg-amber-50/70 hover:text-amber-950'}"
        >
          <ClipboardPaste class="h-3.5 w-3.5 text-amber-700" aria-hidden="true" />
          <span>Paste Raw Note</span>
        </button>
      </div>

      <UnsortedNotesDrawer bind:pasteOpen={pasteRawNoteOpen} />
      <CoverageRadarBar />

      <!-- Daily Log Search & Filters -->
      <div
        data-testid="daily-log-filters"
        class="flex flex-wrap items-center gap-2 rounded-2xl border border-slate-200/90 bg-white px-3.5 py-2.5 shadow-2xs"
      >
        <div class="relative min-w-[180px] flex-1">
          <span class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-slate-600" aria-hidden="true">
            {#if classroom.isLoadingDailyLog}
              <LoaderCircle class="h-3.5 w-3.5 motion-safe:animate-spin" />
            {:else}
              <Search class="h-3.5 w-3.5" />
            {/if}
          </span>
          <input
            type="search"
            data-testid="daily-log-search-input"
            aria-label="Search Observations"
            placeholder="Search observations or context…"
            value={classroom.logSearchQuery}
            oninput={(e) => classroom.setLogSearchQuery(e.currentTarget.value)}
            class="w-full rounded-lg border border-slate-200 bg-slate-50/70 py-1.5 pl-8 pr-2.5 text-xs text-slate-800 placeholder:text-slate-600 focus:border-emerald-500 focus:bg-white focus:outline-none"
          />
        </div>

        <select
          aria-label="Filter by Student"
          data-testid="daily-log-student-filter"
          value={studentSelectValue}
          onchange={(e) => handleStudentFilterChange(e.currentTarget.value)}
          class="max-w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 focus:border-emerald-500 focus:outline-none"
        >
          <option value="">All Students</option>
          <option value="__whole_class__">Whole Class</option>
          {#each classroom.activeStudents as student (student.id)}
            <option value={student.id}>{student.shortName} ({student.fullName})</option>
          {/each}
        </select>

        <select
          aria-label="Filter by Learning Domain"
          data-testid="daily-log-domain-filter"
          value={classroom.logDomainId ?? ''}
          onchange={(e) =>
            classroom.setLogDomainId(e.currentTarget.value || null)}
          class="max-w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 focus:border-emerald-500 focus:outline-none"
        >
          <option value="">All Domains</option>
          {#each classroom.learningDomains as domain (domain.id)}
            <option value={domain.id}>#{domain.name}</option>
          {/each}
        </select>

        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            data-testid="daily-log-filter-quotes"
            aria-pressed={classroom.logQuotesOnly}
            onclick={() => classroom.toggleLogQuotesOnly()}
            class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition {classroom.logQuotesOnly
              ? 'border-violet-300 bg-violet-50 text-violet-800'
              : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
          >
            <Quote class="h-3 w-3" aria-hidden="true" />
            <span>Quotes</span>
          </button>

          <button
            type="button"
            data-testid="daily-log-filter-milestones"
            aria-pressed={classroom.logMilestonesOnly}
            onclick={() => classroom.toggleLogMilestonesOnly()}
            class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition {classroom.logMilestonesOnly
              ? 'border-amber-300 bg-amber-50 text-amber-800'
              : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
          >
            <Trophy class="h-3 w-3" aria-hidden="true" />
            <span>Milestones</span>
          </button>

          <button
            type="button"
            data-testid="daily-log-filter-starred"
            aria-pressed={classroom.logStarredOnly}
            onclick={() => classroom.toggleLogStarredOnly()}
            class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition {classroom.logStarredOnly
              ? 'border-amber-300 bg-amber-50 text-amber-800'
              : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
          >
            <Star
              class="h-3 w-3 {classroom.logStarredOnly ? 'fill-amber-400 text-amber-500' : ''}"
              aria-hidden="true"
            />
            <span>Starred</span>
          </button>

          {#if classroom.hasActiveLogFilters}
            <button
              type="button"
              data-testid="daily-log-clear-filters"
              onclick={() => classroom.clearLogFilters()}
              class="inline-flex items-center gap-1 rounded-lg px-2 py-1.5 text-xs font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-800"
            >
              <X class="h-3 w-3" aria-hidden="true" />
              <span>Clear</span>
            </button>
          {/if}
        </div>
      </div>

      <!-- Chronological Observation Feed -->
      <div role="status" class="sr-only">
        {#if classroom.isLoadingDailyLog}
          Updating observations…
        {:else if classroom.hasLoadedDailyLog && !classroom.dailyLogError}
          {classroom.observations.length} {classroom.observations.length === 1 ? 'observation' : 'observations'}
        {/if}
      </div>
      {#if classroom.dailyLogError}
        <div role="alert" class="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-rose-50 p-4 text-sm text-rose-900">
          <div>
            <p class="font-semibold">Couldn’t load Daily Log</p>
            <p class="break-words text-xs">{classroom.dailyLogError}</p>
            {#if classroom.hasLoadedDailyLog}<p class="text-xs">Showing previous results.</p>{/if}
          </div>
          <button type="button" class="rounded-lg border border-rose-300 bg-white px-3 py-1.5 font-semibold"
            onclick={() => void classroom.loadDailyLog()}>Retry</button>
        </div>
      {/if}
      <div data-testid="daily-log-feed" aria-busy={classroom.isLoadingDailyLog} class="space-y-5 pb-6">
        {#if classroom.isLoadingDailyLog && !classroom.hasLoadedDailyLog}
          <div class="py-10 text-center text-sm text-slate-600">Loading Daily Log…</div>
        {:else if classroom.observations.length === 0 && !classroom.dailyLogError && !classroom.isLoadingDailyLog}
          <div
            data-testid="daily-log-empty"
            class="flex flex-col items-center justify-center rounded-2xl border border-dashed border-slate-200 bg-white/80 px-6 py-12 text-center"
          >
            <span
              class="flex h-10 w-10 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600"
            >
              <ClipboardList class="h-5 w-5" aria-hidden="true" />
            </span>
            {#if classroom.hasActiveLogFilters}
              <p class="mt-3 text-sm font-semibold text-slate-800">
                No matching Observations
              </p>
              <p class="mt-1 text-xs text-slate-500">
                Try adjusting your search or filters to see more entries.
              </p>
              <button
                type="button"
                onclick={() => classroom.clearLogFilters()}
                class="mt-3 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-50"
              >
                Clear filters
              </button>
            {:else}
              <p class="mt-3 text-sm font-semibold text-slate-800">No Observations logged yet</p>
              <p class="mt-1 text-xs text-slate-500">
                Use the composer above, press <kbd class="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 font-mono text-[10px]">⌘J</kbd>, or type <kbd class="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 font-mono text-[10px]">@</kbd> in <kbd class="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 font-mono text-[10px]">⌘K</kbd> from any screen.
              </p>
            {/if}
          </div>
        {:else}
          {#each dateGroups as group (group.isoDate)}
            <section aria-label={group.label} class="space-y-2.5">
              <div class="flex items-center gap-2 px-1">
                <h2 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
                  {group.label}
                </h2>
                <span class="text-[11px] tabular-nums text-slate-600">
                  {group.observations.length}
                </span>
              </div>

              <div class="space-y-2">
                {#each group.observations as obs (obs.id)}
                  <ObservationCard
                    observation={obs}
                    highlighted={classroom.highlightedObservationId === obs.id}
                    onSelectStudent={(studentId) => void classroom.openStudentPeek(studentId)}
                  />
                {/each}
              </div>
            </section>
          {/each}
        {/if}
      </div>
    </div>
  </div>

  <!-- Right-hand Live Student Peek Drawer -->
  {#if classroom.peekedStudent}
    <StudentPeekDrawer
      student={classroom.peekedStudent}
      onClose={() => classroom.closeStudentPeek()}
    />
  {/if}
</div>
