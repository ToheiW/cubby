<script lang="ts">
  import {
    CalendarRange,
    ChevronDown,
    ChevronRight,
    Download,
    RotateCcw,
    Search,
    X,
  } from 'lucide-svelte';
  import { hasBlockingModalOpen } from '$lib/commands/shortcuts';
  import { useClassroomStore } from '$lib/context/appContext';
  import type {
    PhotoReportStatus,
    SemesterPhotoReportStatusFilter,
    SemesterPhotoReportStudentEntry,
  } from '$lib/types';
  import {
    getActivityCategoryOption,
    suggestDefaultSemesterDefaults,
  } from '$lib/types/classroomCatalog';
  import ExportSemesterReportsModal from './ExportSemesterReportsModal.svelte';
  import SemesterPhotoReportPickerView from './SemesterPhotoReportPickerView.svelte';
  import StudentAvatar from './StudentAvatar.svelte';

  const classroom = useClassroomStore();
  const reports = classroom.semesterReports;

  const suggestedSemester = suggestDefaultSemesterDefaults();
  let setupSemesterName = $state(suggestedSemester.name);
  let setupSemesterStart = $state(suggestedSemester.startDate);
  let setupSemesterEnd = $state(suggestedSemester.endDate);
  let searchInputEl = $state<HTMLInputElement | null>(null);

  const overview = $derived(reports.overview);

  $effect(() => {
    if (classroom.activeClass && !reports.hasLoaded && !reports.isLoading) {
      void reports.loadOverview();
    }
  });

  const STATUS_FILTER_PILLS: readonly {
    id: SemesterPhotoReportStatusFilter;
    label: string;
    count: (o: NonNullable<typeof overview>) => number;
  }[] = [
    { id: 'all', label: 'All', count: (o) => o.totalStudents },
    { id: 'notReady', label: 'Not Ready', count: (o) => o.notReadyCount },
    { id: 'ready', label: 'Ready', count: (o) => o.readyCount },
    { id: 'notDone', label: 'Not Done', count: (o) => o.totalStudents - o.doneCount },
    { id: 'readyNotDone', label: 'Ready, not Done', count: (o) => o.readyNotDoneCount },
    { id: 'withOnePhoto', label: 'With one photo', count: (o) => o.withOnePhotoCount },
    { id: 'done', label: 'Done', count: (o) => o.doneCount },
  ];

  async function handleFirstRunSemesterCreate(event: SubmitEvent) {
    event.preventDefault();
    const name = setupSemesterName.trim();
    if (!name) {
      return;
    }
    await reports.createFirstSemester({
      name,
      startDate: setupSemesterStart.trim() || null,
      endDate: setupSemesterEnd.trim() || null,
    });
  }

  function handleSemesterSelectChange(event: Event) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    if (value === '__manage_semesters__') {
      (event.currentTarget as HTMLSelectElement).value = reports.activeSemester?.id ?? '';
      classroom.openManageClass('semesters');
      return;
    }
    if (value) {
      void reports.selectSemester(value);
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (reports.selectedStudentId || hasBlockingModalOpen()) {
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f') {
      if (searchInputEl) {
        event.preventDefault();
        searchInputEl.focus();
        searchInputEl.select();
      }
    }
  }

  function handleSearchKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (reports.searchQuery.length > 0) {
        reports.setSearchQuery('');
      } else {
        searchInputEl?.blur();
      }
    }
  }

  function statusBadgeLabel(status: PhotoReportStatus): string {
    switch (status) {
      case 'done':
        return 'Done ✓';
      case 'ready':
        return 'Ready';
      case 'notReady':
        return 'Not Ready';
    }
  }

  function statusBadgeClasses(status: PhotoReportStatus): string {
    switch (status) {
      case 'done':
        return 'bg-emerald-100 text-emerald-800';
      case 'ready':
        return 'bg-sky-100 text-sky-800';
      case 'notReady':
        return 'bg-amber-100 text-amber-800';
    }
  }

  function categoryActivityName(
    entry: SemesterPhotoReportStudentEntry,
    category: 'english' | 'ib' | 'art'
  ): string | null {
    return entry.report.activities.find((g) => g.category === category)?.activityName ?? null;
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  data-testid="classroom-semester-photo-reports-view"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
>
  {#if reports.errorMessage && !reports.exportModalOpen}
    <div
      role="alert"
      class="mx-5 mt-3 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs text-rose-800"
    >
      <span>{reports.errorMessage}</span>
      <button
        type="button"
        onclick={() => reports.clearError()}
        class="font-semibold text-rose-700 hover:text-rose-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  {#if reports.isLoading && !reports.hasLoaded}
    <div class="flex flex-1 items-center justify-center text-sm text-slate-500">
      Loading Semester Photo Reports…
    </div>
  {:else if reports.semesters.length === 0}
    <!-- Zero-Semester first-run setup card -->
    <div class="flex flex-1 items-center justify-center px-6 py-10">
      <div
        data-testid="semester-first-run-card"
        class="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-6 shadow-xs"
      >
        <div
          class="flex h-10 w-10 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600"
        >
          <CalendarRange class="h-5 w-5" aria-hidden="true" />
        </div>
        <h2 class="mt-3 text-base font-semibold text-slate-900">Start your current Semester</h2>
        <p class="mt-1 text-xs text-slate-600">
          Semester Photo Reports track each Student’s picks across English, IB, and Art Photo
          Activities inside a Semester.
        </p>

        <form onsubmit={handleFirstRunSemesterCreate} class="mt-4 space-y-3.5">
          <div>
            <label
              for="reports-first-run-semester-name"
              class="block text-xs font-semibold text-slate-700"
            >
              Semester name
            </label>
            <input
              id="reports-first-run-semester-name"
              type="text"
              required
              bind:value={setupSemesterName}
              class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label
                for="reports-first-run-semester-start"
                class="block text-xs font-semibold text-slate-700"
              >
                Start date <span class="font-normal text-slate-400">(optional)</span>
              </label>
              <input
                id="reports-first-run-semester-start"
                type="date"
                bind:value={setupSemesterStart}
                class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-1.5 text-xs text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
              />
            </div>
            <div>
              <label
                for="reports-first-run-semester-end"
                class="block text-xs font-semibold text-slate-700"
              >
                End date <span class="font-normal text-slate-400">(optional)</span>
              </label>
              <input
                id="reports-first-run-semester-end"
                type="date"
                bind:value={setupSemesterEnd}
                class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-1.5 text-xs text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
              />
            </div>
          </div>

          <button
            type="submit"
            disabled={reports.isMutating}
            class="w-full rounded-xl bg-slate-900 px-4 py-2.5 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60"
          >
            {reports.isMutating ? 'Creating…' : 'Create Semester & Continue'}
          </button>
        </form>
      </div>
    </div>
  {:else if !reports.activeSemester}
    <div class="flex flex-1 items-center justify-center px-6 py-10">
      <div class="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-6 text-center shadow-xs">
        <h2 class="text-sm font-semibold text-slate-900">All Semesters are archived</h2>
        <p class="mt-1 text-xs text-slate-500">
          Restore a Semester or create a new one in Manage Class → Semesters.
        </p>
        <button
          type="button"
          onclick={() => classroom.openManageClass('semesters')}
          class="mt-4 rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white hover:bg-slate-800"
        >
          Manage Semesters…
        </button>
      </div>
    </div>
  {:else if reports.selectedStudentId}
    <SemesterPhotoReportPickerView />
  {:else if overview}
    <div class="flex-1 overflow-y-auto px-5 py-4">
      <div class="mx-auto flex w-full max-w-5xl flex-col gap-4">
        <!-- Dismissible photo_report_notices banners -->
        {#if reports.notices.length > 0}
          <div data-testid="photo-report-notices" class="space-y-2">
            {#if reports.notices.length > 1}
              <div class="flex justify-end">
                <button
                  type="button"
                  data-testid="dismiss-all-photo-report-notices"
                  disabled={reports.isMutating}
                  onclick={() => void reports.dismissAllNotices()}
                  class="text-[11px] font-semibold text-amber-800 hover:underline disabled:opacity-50"
                >
                  Dismiss all notices ({reports.notices.length})
                </button>
              </div>
            {/if}
            {#each reports.notices as notice (notice.id)}
              <div
                data-testid="photo-report-notice-{notice.id}"
                role="status"
                class="flex items-center justify-between gap-3 rounded-xl border border-amber-200 bg-amber-50 px-4 py-2.5 text-xs text-amber-950"
              >
                <span>{notice.message}</span>
                <button
                  type="button"
                  aria-label="Dismiss notice"
                  data-testid="dismiss-photo-report-notice-{notice.id}"
                  disabled={reports.isMutating}
                  onclick={() => void reports.dismissNotice(notice.id)}
                  class="shrink-0 rounded-lg p-1 text-amber-700 transition hover:bg-amber-100 hover:text-amber-950 disabled:opacity-50"
                >
                  <X class="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              </div>
            {/each}
          </div>
        {/if}

        <!-- Quick Undo Banner -->
        {#if reports.quickUndoDone}
          <div
            data-testid="semester-report-quick-undo-banner"
            role="status"
            class="flex items-center justify-between gap-3 rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-2 text-xs text-emerald-900"
          >
            <span>
              Marked <strong>{reports.quickUndoDone.studentName}</strong> Done ✓.
            </span>
            <div class="flex items-center gap-2">
              <button
                type="button"
                data-testid="semester-report-quick-undo-button"
                disabled={reports.isMutating}
                onclick={() => void reports.undoQuickDone()}
                class="inline-flex items-center gap-1 rounded-lg border border-emerald-300 bg-white px-2.5 py-1 text-xs font-semibold text-emerald-800 hover:bg-emerald-100/60"
              >
                <RotateCcw class="h-3 w-3" aria-hidden="true" />
                <span>Undo</span>
              </button>
              <button
                type="button"
                onclick={() => reports.dismissQuickUndoBanner()}
                class="rounded-lg px-2 py-1 text-xs font-medium text-emerald-700 hover:bg-emerald-100/60"
              >
                Dismiss
              </button>
            </div>
          </div>
        {/if}

        <!-- Stats Bar + Optional >1 Semester Switcher + Export Reports -->
        <div
          data-testid="semester-photo-reports-stats"
          class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-slate-200 bg-white px-4 py-3 shadow-2xs"
        >
          <div class="flex flex-wrap items-center gap-4 text-xs">
            <div>
              <span class="text-slate-500">Students</span>
              <span class="ml-1.5 font-bold tabular-nums text-slate-900">
                {overview.totalStudents}
              </span>
            </div>
            <div>
              <span class="text-slate-500">Done</span>
              <span class="ml-1.5 font-bold tabular-nums text-emerald-700">
                {overview.doneCount}
              </span>
            </div>
            <div>
              <span class="text-slate-500">Ready</span>
              <span class="ml-1.5 font-bold tabular-nums text-sky-700">
                {overview.readyCount}
              </span>
            </div>
            <div>
              <span class="text-slate-500">Not Ready</span>
              <span class="ml-1.5 font-bold tabular-nums text-amber-700">
                {overview.notReadyCount}
              </span>
            </div>

            {#if reports.hasMultipleSemesters}
              <select
                aria-label="Active Semester"
                data-testid="semester-switcher"
                value={reports.activeSemester.id}
                onchange={handleSemesterSelectChange}
                class="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-700 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
              >
                {#each reports.semesters as sem (sem.id)}
                  <option value={sem.id}>
                    {sem.archived ? `${sem.name} (Archived)` : sem.name}
                  </option>
                {/each}
                <option value="__manage_semesters__">Manage Semesters…</option>
              </select>
            {/if}
          </div>

          <button
            type="button"
            data-testid="open-export-semester-reports-button"
            disabled={reports.allWithSelectionsCount === 0}
            onclick={() => reports.openExportModal()}
            class="inline-flex h-8 items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-slate-800 disabled:opacity-45"
          >
            <Download class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Export Reports…</span>
          </button>
        </div>

        <!-- Collapsible Used Activities card -->
        <div
          data-testid="used-activities-card"
          class="overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xs"
        >
          <button
            type="button"
            data-testid="used-activities-toggle"
            aria-expanded={reports.usedActivitiesExpanded}
            onclick={() => reports.toggleUsedActivitiesExpanded()}
            class="flex w-full items-center justify-between gap-2 px-4 py-2.5 text-left text-xs font-semibold text-slate-800 transition hover:bg-slate-50/80"
          >
            <span class="inline-flex items-center gap-2">
              {#if reports.usedActivitiesExpanded}
                <ChevronDown class="h-4 w-4 text-slate-400" aria-hidden="true" />
              {:else}
                <ChevronRight class="h-4 w-4 text-slate-400" aria-hidden="true" />
              {/if}
              <span>
                Used · {reports.usedActivities.length} activit{reports.usedActivities.length === 1
                  ? 'y'
                  : 'ies'}
              </span>
            </span>
            <span class="text-[11px] font-normal text-slate-500">
              {reports.usedActivitiesExpanded ? 'Hide' : 'Show'}
            </span>
          </button>

          {#if reports.usedActivitiesExpanded}
            <div data-testid="used-activities-list" class="border-t border-slate-100 px-4 py-3">
              {#if reports.usedActivities.length === 0}
                <p class="text-xs text-slate-500">
                  No Photo Activities have been selected in any student report yet.
                </p>
              {:else}
                <ul class="grid gap-2 sm:grid-cols-2">
                  {#each reports.usedActivities as item (item.activityId)}
                    {@const catOpt = getActivityCategoryOption(item.category)}
                    <li
                      class="flex items-center justify-between gap-2 rounded-xl border border-slate-200 bg-slate-50/60 px-3 py-2 text-xs"
                    >
                      <div class="flex min-w-0 items-center gap-2">
                        {#if catOpt}
                          <span
                            class="shrink-0 rounded-full border px-1.5 py-0.5 text-[10px] font-semibold {catOpt.badgeClass}"
                          >
                            {catOpt.label}
                          </span>
                        {/if}
                        <span class="truncate font-medium text-slate-900">
                          {item.activityName}
                        </span>
                      </div>
                      <span class="shrink-0 font-semibold tabular-nums text-slate-600">
                        {item.studentCount} student{item.studentCount === 1 ? '' : 's'}
                      </span>
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>
          {/if}
        </div>

        <!-- Status Filter Pills & Search -->
        <div
          class="flex flex-wrap items-center justify-between gap-2.5 rounded-2xl border border-slate-200 bg-white px-3.5 py-2.5 shadow-2xs"
        >
          <div
            data-testid="semester-report-status-filters"
            role="group"
            aria-label="Filter student reports by status"
            class="flex flex-wrap items-center gap-1"
          >
            {#each STATUS_FILTER_PILLS as pill (pill.id)}
              {@const active = reports.statusFilter === pill.id}
              {@const count = pill.count(overview)}
              <button
                type="button"
                data-testid="semester-report-filter-{pill.id}"
                aria-pressed={active}
                onclick={() => reports.setStatusFilter(pill.id)}
                class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium transition {active
                  ? 'bg-slate-900 text-white'
                  : 'bg-slate-100/80 text-slate-600 hover:bg-slate-200/70 hover:text-slate-900'}"
              >
                <span>{pill.label}</span>
                <span class="tabular-nums opacity-75">{count}</span>
              </button>
            {/each}
          </div>

          <div class="relative min-w-[190px] flex-1 sm:max-w-xs">
            <Search
              class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-slate-400"
              aria-hidden="true"
            />
            <input
              bind:this={searchInputEl}
              type="search"
              data-testid="semester-report-search-input"
              aria-label="Search students"
              placeholder="Search students (⌘F)…"
              value={reports.searchQuery}
              oninput={(e) => reports.setSearchQuery(e.currentTarget.value)}
              onkeydown={handleSearchKeydown}
              class="w-full rounded-lg border border-slate-200 bg-slate-50/70 py-1.5 pl-8 pr-2.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-emerald-600 focus:bg-white focus:outline-none"
            />
          </div>
        </div>

        <!-- Student Overview Table -->
        {#if reports.filteredStudents.length === 0}
          <div
            data-testid="semester-report-empty-list"
            class="rounded-2xl border border-dashed border-slate-300 bg-white p-8 text-center text-xs text-slate-500"
          >
            {#if reports.students.length === 0}
              No active Students in this Class yet.
            {:else}
              No Students match the current filter or search.
            {/if}
          </div>
        {:else}
          <div
            data-testid="semester-report-student-list"
            class="overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xs"
          >
            <table class="w-full border-collapse text-left text-xs">
              <thead>
                <tr class="border-b border-slate-200 bg-slate-50/70 text-[11px] font-semibold text-slate-500">
                  <th class="px-4 py-2.5">Student</th>
                  <th class="px-3 py-2.5">English</th>
                  <th class="px-3 py-2.5">IB</th>
                  <th class="px-3 py-2.5">Art</th>
                  <th class="px-4 py-2.5 text-right">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-100">
                {#each reports.filteredStudents as entry (entry.student.id)}
                  {@const engAct = categoryActivityName(entry, 'english')}
                  {@const ibAct = categoryActivityName(entry, 'ib')}
                  {@const artAct = categoryActivityName(entry, 'art')}
                  <tr
                    data-testid="semester-report-student-row-{entry.student.id}"
                    onclick={() => void reports.openStudentPicker(entry.student.id)}
                    class="cursor-pointer transition hover:bg-slate-50/90"
                  >
                    <td class="px-4 py-3">
                      <button
                        type="button"
                        data-testid="semester-report-student-open-{entry.student.id}"
                        onclick={(e) => {
                          e.stopPropagation();
                          void reports.openStudentPicker(entry.student.id);
                        }}
                        class="flex items-center gap-2.5 text-left"
                      >
                        <StudentAvatar student={entry.student} size="sm" />
                        <div>
                          <div class="font-semibold text-slate-900">{entry.student.fullName}</div>
                          {#if entry.student.shortName !== entry.student.fullName}
                            <div class="text-[11px] text-slate-500">{entry.student.shortName}</div>
                          {/if}
                        </div>
                      </button>
                    </td>

                    <td class="px-3 py-3 tabular-nums">
                      <div class="font-semibold text-slate-900">
                        {entry.selectedCounts.english} picked
                      </div>
                      <div
                        class="text-[11px] {entry.taggedCounts.english === 0 &&
                        entry.selectedCounts.english === 0
                          ? 'text-amber-700'
                          : 'text-slate-500'}"
                      >
                        {entry.taggedCounts.english} tagged{engAct ? ` · ${engAct}` : ''}
                      </div>
                    </td>

                    <td class="px-3 py-3 tabular-nums">
                      <div class="font-semibold text-slate-900">
                        {entry.selectedCounts.ib} picked
                      </div>
                      <div
                        class="text-[11px] {entry.taggedCounts.ib === 0 &&
                        entry.selectedCounts.ib === 0
                          ? 'text-amber-700'
                          : 'text-slate-500'}"
                      >
                        {entry.taggedCounts.ib} tagged{ibAct ? ` · ${ibAct}` : ''}
                      </div>
                    </td>

                    <td class="px-3 py-3 tabular-nums">
                      <div class="font-semibold text-slate-900">
                        {entry.selectedCounts.art} picked
                      </div>
                      <div
                        class="text-[11px] {entry.taggedCounts.art === 0 &&
                        entry.selectedCounts.art === 0
                          ? 'text-amber-700'
                          : 'text-slate-500'}"
                      >
                        {entry.taggedCounts.art} tagged{artAct ? ` · ${artAct}` : ''}
                      </div>
                    </td>

                    <td class="px-4 py-3 text-right">
                      <span
                        class="inline-flex rounded-full px-2.5 py-0.5 text-[11px] font-semibold {statusBadgeClasses(
                          entry.report.status
                        )}"
                      >
                        {statusBadgeLabel(entry.report.status)}
                      </span>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>
    </div>
  {/if}

  {#if reports.exportModalOpen}
    <ExportSemesterReportsModal />
  {/if}
</div>
