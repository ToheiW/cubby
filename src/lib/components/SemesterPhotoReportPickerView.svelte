<script lang="ts">
  import {
    Archive,
    ArrowLeft,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    RotateCcw,
    Star,
  } from 'lucide-svelte';
  import { tick } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { PhotoReportStatus, StudentReportPickerActivity } from '$lib/types';
  import { getActivityCategoryOption } from '$lib/types/classroomCatalog';
  import CachedPhotoImage from './CachedPhotoImage.svelte';
  import StudentAvatar from './StudentAvatar.svelte';

  const classroom = useClassroomStore();
  const reports = classroom.semesterReports;

  let studentMenuOpen = $state(false);
  let stepperContainerEl = $state<HTMLDivElement | null>(null);
  let studentMenuTriggerEl = $state<HTMLButtonElement | null>(null);
  let studentMenuOptionEls = $state<Record<string, HTMLButtonElement | null>>({});

  let showAllPhotosByActivity = $state<Record<string, boolean>>({});
  let showUntaggedActivities = $state(false);

  const detail = $derived(reports.pickerDetail);
  const report = $derived(detail?.report ?? null);
  const student = $derived(detail?.student ?? null);
  const stepperEntries = $derived(reports.stepperStudents);
  const currentIndex = $derived(reports.selectedStudentIndex);

  const selectedActivities = $derived(report?.activities ?? []);
  const selectedCategorySet = $derived(new Set(selectedActivities.map((g) => g.category)));
  const selectedActivityById = $derived(
    new Map(selectedActivities.map((g) => [g.activityId, g]))
  );
  const selectedActivityByCategory = $derived(
    new Map(selectedActivities.map((g) => [g.category, g]))
  );

  const primaryActivities = $derived.by(() => {
    const all = detail?.activities ?? [];
    const relevant = all.filter((item) => item.taggedPhotoCount > 0 || item.selectedPhotoCount > 0);
    return relevant.length > 0 ? relevant : all;
  });

  const secondaryActivities = $derived.by(() => {
    const all = detail?.activities ?? [];
    const relevant = all.filter((item) => item.taggedPhotoCount > 0 || item.selectedPhotoCount > 0);
    if (relevant.length === 0) {
      return [];
    }
    return all.filter((item) => item.taggedPhotoCount === 0 && item.selectedPhotoCount === 0);
  });

  const displayedActivities = $derived(
    showUntaggedActivities ? (detail?.activities ?? []) : primaryActivities
  );

  $effect(() => {
    // Reset per-student display expansions when switching students
    void reports.selectedStudentId;
    showAllPhotosByActivity = {};
    showUntaggedActivities = false;
  });

  $effect(() => {
    if (!studentMenuOpen) {
      return;
    }
    const handlePointerDown = (event: PointerEvent) => {
      if (
        stepperContainerEl &&
        event.target instanceof Node &&
        !stepperContainerEl.contains(event.target)
      ) {
        studentMenuOpen = false;
      }
    };
    window.addEventListener('pointerdown', handlePointerDown, true);
    return () => {
      window.removeEventListener('pointerdown', handlePointerDown, true);
    };
  });

  function openStudentMenu() {
    studentMenuOpen = true;
    const focusId = reports.selectedStudentId ?? stepperEntries[0]?.student.id;
    if (focusId) {
      void tick().then(() => {
        studentMenuOptionEls[focusId]?.focus();
      });
    }
  }

  function closeStudentMenu(restoreFocus = false) {
    studentMenuOpen = false;
    if (restoreFocus) {
      void tick().then(() => {
        studentMenuTriggerEl?.focus();
      });
    }
  }

  function handleStudentMenuKeydown(event: KeyboardEvent) {
    if (stepperEntries.length === 0) {
      return;
    }
    const activeEl = document.activeElement;
    const focusedIdx = stepperEntries.findIndex(
      (entry) => studentMenuOptionEls[entry.student.id] === activeEl
    );
    const currentIdx = focusedIdx === -1 ? Math.max(0, currentIndex) : focusedIdx;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = stepperEntries[(currentIdx + 1) % stepperEntries.length];
      studentMenuOptionEls[next.student.id]?.focus();
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      const prev = stepperEntries[(currentIdx - 1 + stepperEntries.length) % stepperEntries.length];
      studentMenuOptionEls[prev.student.id]?.focus();
    } else if (event.key === 'Home') {
      event.preventDefault();
      studentMenuOptionEls[stepperEntries[0].student.id]?.focus();
    } else if (event.key === 'End') {
      event.preventDefault();
      studentMenuOptionEls[stepperEntries[stepperEntries.length - 1].student.id]?.focus();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      closeStudentMenu(true);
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

  function getActivityBlockReason(item: StudentReportPickerActivity): string | null {
    if (!report || !item.activity.category) {
      return null;
    }
    if (selectedActivityById.has(item.activity.id)) {
      return null;
    }
    const sameCategoryGroup = selectedActivityByCategory.get(item.activity.category);
    if (sameCategoryGroup) {
      const catLabel = getActivityCategoryOption(item.activity.category)?.label ?? 'This category';
      return `${catLabel} is already selected via “${sameCategoryGroup.activityName}”.`;
    }
    if (selectedActivities.length >= 2) {
      return '2 activities are already selected — deselect one first.';
    }
    return null;
  }

  function readinessGuidance(): string {
    if (!report) {
      return '';
    }
    if (report.isDone) {
      return 'Signed off as Done ✓. Any selection change will automatically clear Done.';
    }
    if (report.isReady) {
      return 'Ready — 2 distinct categories with 2–3 photos each. Click Mark Done ✓ to sign off.';
    }
    if (selectedActivities.length === 0) {
      return 'Select 2–3 photos in each of 2 different categories (English, IB, Art).';
    }
    if (selectedActivities.length === 1) {
      const first = selectedActivities[0];
      const catLabel = getActivityCategoryOption(first.category)?.label ?? '';
      return `Pick 1 more Activity from a category other than ${catLabel} (2–3 photos each).`;
    }
    const issues = selectedActivities
      .filter((g) => !g.meetsPhotoCount)
      .map((g) =>
        g.photoIds.length < 2
          ? `Add ${2 - g.photoIds.length} more photo in ${g.activityName}`
          : `Trim ${g.activityName} to 2–3 photos`
      );
    return issues.join(' · ') || 'Adjust selections to 2–3 photos per activity.';
  }
</script>

<div
  data-testid="semester-photo-report-picker"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
>
  <!-- Top Class-Stepper Bar -->
  <div
    class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 bg-white px-5 py-2.5"
  >
    <div class="flex flex-wrap items-center gap-2.5">
      <button
        type="button"
        data-testid="semester-report-back-overview-button"
        onclick={() => reports.closeStudentPicker()}
        class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-50 hover:text-slate-900"
      >
        <ArrowLeft class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Overview</span>
      </button>

      {#if stepperEntries.length > 0 && student && report}
        <div
          bind:this={stepperContainerEl}
          data-testid="semester-report-class-stepper"
          class="relative inline-flex items-center rounded-xl border border-slate-200 bg-slate-50/70 p-0.5"
        >
          <button
            type="button"
            aria-label="Previous student"
            disabled={stepperEntries.length <= 1 || reports.isMutating}
            onclick={() => {
              closeStudentMenu(false);
              void reports.stepStudent(-1);
            }}
            class="rounded-lg p-1.5 text-slate-600 transition hover:bg-white hover:text-slate-900 disabled:opacity-40"
          >
            <ChevronLeft class="h-4 w-4" aria-hidden="true" />
          </button>

          <button
            bind:this={studentMenuTriggerEl}
            type="button"
            data-testid="semester-report-student-stepper-trigger"
            aria-haspopup="listbox"
            aria-expanded={studentMenuOpen}
            onclick={() => (studentMenuOpen ? closeStudentMenu(false) : openStudentMenu())}
            class="inline-flex items-center gap-2 rounded-lg px-2.5 py-1 text-xs font-semibold text-slate-900 transition hover:bg-white"
          >
            <span>{student.fullName}</span>
            <span class="font-normal tabular-nums text-slate-500">
              ({currentIndex + 1} of {stepperEntries.length})
            </span>
            <span
              class="rounded-full px-1.5 py-0.5 text-[10px] font-semibold {statusBadgeClasses(
                report.status
              )}"
            >
              {statusBadgeLabel(report.status)}
            </span>
            <ChevronDown class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
          </button>

          <button
            type="button"
            aria-label="Next student"
            disabled={stepperEntries.length <= 1 || reports.isMutating}
            onclick={() => {
              closeStudentMenu(false);
              void reports.stepStudent(1);
            }}
            class="rounded-lg p-1.5 text-slate-600 transition hover:bg-white hover:text-slate-900 disabled:opacity-40"
          >
            <ChevronRight class="h-4 w-4" aria-hidden="true" />
          </button>

          {#if studentMenuOpen}
            <div
              data-testid="semester-report-student-stepper-menu"
              role="listbox"
              aria-label="Students in semester photo reports"
              tabindex="-1"
              onkeydown={handleStudentMenuKeydown}
              class="absolute left-0 top-full z-30 mt-1.5 max-h-72 w-64 overflow-y-auto rounded-xl border border-slate-200 bg-white py-1 shadow-lg"
            >
              {#each stepperEntries as entry, idx (entry.student.id)}
                {@const isCurrent = entry.student.id === reports.selectedStudentId}
                <button
                  bind:this={studentMenuOptionEls[entry.student.id]}
                  type="button"
                  role="option"
                  aria-selected={isCurrent}
                  onclick={() => {
                    closeStudentMenu(true);
                    void reports.selectStepperStudent(entry.student.id);
                  }}
                  class="flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-xs transition {isCurrent
                    ? 'bg-emerald-50/70 font-semibold text-slate-900'
                    : 'text-slate-700 hover:bg-slate-50'}"
                >
                  <span class="truncate">
                    {idx + 1}. {entry.student.fullName}
                  </span>
                  <span
                    class="shrink-0 rounded-full px-1.5 py-0.5 text-[10px] font-semibold {statusBadgeClasses(
                      entry.report.status
                    )}"
                  >
                    {statusBadgeLabel(entry.report.status)}
                  </span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>

    {#if student && report}
      <div class="flex items-center gap-2">
        <button
          type="button"
          data-testid="semester-report-mark-done-button"
          disabled={reports.isTogglingDone || (!report.isReady && !report.isDone)}
          onclick={() =>
            void reports.setReportDone(
              student.id,
              report.semesterId,
              !report.isDone,
              student.shortName
            )}
          class="inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold transition disabled:opacity-45 {report.isDone
            ? 'bg-emerald-600 text-white hover:bg-emerald-700'
            : report.isReady
              ? 'bg-slate-900 text-white hover:bg-slate-800'
              : 'border border-slate-200 bg-slate-100 text-slate-500'}"
        >
          <CheckCircle2 class="h-3.5 w-3.5" aria-hidden="true" />
          <span>{report.isDone ? 'Done ✓' : 'Mark Done ✓'}</span>
        </button>
      </div>
    {/if}
  </div>

  <!-- Quick Undo Banner after Mark Done ✓ -->
  {#if reports.quickUndoDone}
    <div
      data-testid="semester-report-quick-undo-banner"
      role="status"
      class="mx-5 mt-3 flex items-center justify-between gap-3 rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-2 text-xs text-emerald-900"
    >
      <span class="font-medium">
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

  {#if reports.isLoadingPicker && !detail}
    <div class="flex flex-1 items-center justify-center text-sm text-slate-500">
      Loading Student Photos…
    </div>
  {:else if detail && student && report}
    <div class="flex-1 overflow-y-auto px-5 py-4">
      <div class="mx-auto flex w-full max-w-5xl flex-col gap-4">
        <!-- Student & 2-Category Selection Summary -->
        <div
          data-testid="semester-report-selected-summary"
          class="rounded-2xl border border-slate-200 bg-white p-4 shadow-2xs"
        >
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="flex items-center gap-3">
              <StudentAvatar {student} size="md" />
              <div>
                <div class="flex items-center gap-2">
                  <h2 class="text-sm font-semibold text-slate-900">{student.fullName}</h2>
                  <span
                    data-testid="picker-report-status-badge"
                    class="rounded-full px-2 py-0.5 text-[11px] font-semibold {statusBadgeClasses(
                      report.status
                    )}"
                  >
                    {statusBadgeLabel(report.status)}
                  </span>
                </div>
                <p class="mt-0.5 text-xs text-slate-500">{readinessGuidance()}</p>
              </div>
            </div>

            <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
              {#each ['english', 'ib', 'art'] as catId (catId)}
                {@const opt = getActivityCategoryOption(catId as 'english' | 'ib' | 'art')}
                {@const used = selectedCategorySet.has(catId as 'english' | 'ib' | 'art')}
                {#if opt}
                  <span
                    class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-semibold {used
                      ? opt.badgeClass
                      : 'border-slate-200 bg-slate-50 text-slate-400'}"
                  >
                    {#if used}
                      <Check class="h-3 w-3" aria-hidden="true" />
                    {/if}
                    <span>{opt.label}</span>
                  </span>
                {/if}
              {/each}
            </div>
          </div>

          {#if selectedActivities.length > 0}
            <div class="mt-3 grid gap-2 sm:grid-cols-2">
              {#each selectedActivities as group (group.activityId)}
                {@const catOpt = getActivityCategoryOption(group.category)}
                <div
                  class="flex items-center justify-between gap-2 rounded-xl border border-slate-200 bg-slate-50/70 px-3 py-2 text-xs"
                >
                  <div class="min-w-0">
                    <div class="flex items-center gap-1.5">
                      {#if catOpt}
                        <span
                          class="rounded-full border px-1.5 py-0.5 text-[10px] font-semibold {catOpt.badgeClass}"
                        >
                          {catOpt.label}
                        </span>
                      {/if}
                      <span class="truncate font-semibold text-slate-900">{group.activityName}</span>
                    </div>
                    <div class="mt-0.5 text-[11px] text-slate-500">{group.activityDate}</div>
                  </div>
                  <span
                    class="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums {group.meetsPhotoCount
                      ? 'bg-emerald-100 text-emerald-800'
                      : 'bg-amber-100 text-amber-800'}"
                  >
                    {group.photoIds.length} / 2–3
                  </span>
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <!-- Categorized Photo Activities -->
        {#if detail.activities.length === 0}
          <div
            class="rounded-2xl border border-dashed border-slate-300 bg-white p-8 text-center"
          >
            <h3 class="text-sm font-semibold text-slate-900">
              No categorized Photo Activities in {detail.semester.name}
            </h3>
            <p class="mt-1 text-xs text-slate-500">
              Assign a category (English, IB, or Art) to Photo Activities before picking Semester
              Photo Report photos.
            </p>
          </div>
        {:else}
          <div class="space-y-4">
            {#each displayedActivities as item (item.activity.id)}
              {@const catOpt = getActivityCategoryOption(item.activity.category)}
              {@const blockReason = getActivityBlockReason(item)}
              {@const showAll = Boolean(showAllPhotosByActivity[item.activity.id])}
              {@const taggedOrSelected = item.photos.filter((p) => p.isTagged || p.isSelected)}
              {@const visiblePhotos =
                showAll || taggedOrSelected.length === 0 ? item.photos : taggedOrSelected}
              <section
                data-testid="picker-activity-card-{item.activity.id}"
                class="rounded-2xl border border-slate-200 bg-white p-4 shadow-2xs"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-2">
                    {#if catOpt}
                      <span
                        class="rounded-full border px-2 py-0.5 text-[11px] font-semibold {catOpt.badgeClass}"
                      >
                        {catOpt.label}
                      </span>
                    {/if}
                    <h3 class="text-sm font-semibold text-slate-900">{item.activity.name}</h3>
                    <span class="text-xs text-slate-400">{item.activity.activityDate}</span>
                  </div>

                  <div class="flex items-center gap-2 text-xs">
                    <span class="text-slate-500 tabular-nums">
                      {item.taggedPhotoCount} tagged · {item.selectedPhotoCount} selected
                    </span>
                    {#if item.photos.length > taggedOrSelected.length && taggedOrSelected.length > 0}
                      <button
                        type="button"
                        onclick={() =>
                          (showAllPhotosByActivity = {
                            ...showAllPhotosByActivity,
                            [item.activity.id]: !showAll,
                          })}
                        class="rounded-lg border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-50"
                      >
                        {showAll
                          ? `Tagged only (${taggedOrSelected.length})`
                          : `Show all (${item.photos.length})`}
                      </button>
                    {/if}
                  </div>
                </div>

                {#if blockReason}
                  <p class="mt-2 rounded-lg bg-slate-50 px-3 py-1.5 text-[11px] text-slate-500">
                    {blockReason}
                  </p>
                {/if}

                {#if item.photos.length === 0}
                  <p class="mt-3 text-xs text-slate-400">No photos imported in this Activity yet.</p>
                {:else}
                  <div class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-4 lg:grid-cols-5">
                    {#each visiblePhotos as entry (entry.photo.id)}
                      {@const isPruned = entry.photo.fileState === 'pruned'}
                      {@const isAvailable = entry.photo.fileState === 'available'}
                      {@const imgUrl = isAvailable ? reports.resolveMediaUrl(entry.photo.relativePath) : ''}
                      {@const disabled =
                        reports.isPhotoToggleInFlight(student.id, entry.photo.id) ||
                        (!entry.isSelected && (!isAvailable || blockReason !== null))}
                      <button
                        type="button"
                        data-testid="picker-photo-tile-{entry.photo.id}"
                        aria-pressed={entry.isSelected}
                        {disabled}
                        onclick={() =>
                          void reports.toggleReportPhoto(
                            student.id,
                            entry.photo.id,
                            entry.isSelected,
                            {
                              studentName: student.shortName,
                              activityName: item.activity.name,
                            }
                          )}
                        class="group relative flex flex-col overflow-hidden rounded-xl border text-left transition disabled:cursor-not-allowed disabled:opacity-45 {entry.isSelected
                          ? 'border-emerald-500 ring-2 ring-emerald-500/30'
                          : 'border-slate-200 hover:border-slate-300'}"
                      >
                        <div class="relative aspect-4/3 w-full bg-slate-100">
                          {#if isPruned}
                            <div
                              data-testid="picker-photo-pruned-{entry.photo.id}"
                              class="flex h-full flex-col items-center justify-center gap-1 bg-slate-100/90 px-2 text-center text-slate-500"
                            >
                              <Archive class="h-4 w-4 text-slate-400" aria-hidden="true" />
                              <span
                                class="rounded-full bg-slate-200/80 px-1.5 py-0.5 text-[9px] font-semibold text-slate-600"
                              >
                                Archived externally
                              </span>
                            </div>
                          {:else if imgUrl}
                            <CachedPhotoImage
                              relativePath={entry.photo.relativePath}
                              fallbackUrl={imgUrl}
                              alt={entry.photo.originalFilename}
                              imgClass="h-full w-full object-cover"
                            />
                          {:else}
                            <div class="flex h-full items-center justify-center text-[11px] text-slate-400">
                              No preview
                            </div>
                          {/if}

                          <span
                            class="absolute top-1.5 left-1.5 flex h-5 w-5 items-center justify-center rounded-md border text-white shadow-2xs {entry.isSelected
                              ? 'border-emerald-600 bg-emerald-600'
                              : 'border-white/85 bg-slate-900/45'}"
                          >
                            {#if entry.isSelected}
                              <Check class="h-3.5 w-3.5" aria-hidden="true" />
                            {/if}
                          </span>

                          <div class="absolute top-1.5 right-1.5 flex items-center gap-1">
                            {#if entry.isSelected}
                              <span
                                data-testid="picker-photo-starred-{entry.photo.id}"
                                title="Selected for Semester Report"
                                class="flex h-4 w-4 items-center justify-center rounded-full bg-amber-400 text-white shadow-2xs"
                              >
                                <Star class="h-2.5 w-2.5 fill-white" aria-hidden="true" />
                              </span>
                            {/if}
                            {#if entry.isTagged}
                              <span
                                class="rounded-full bg-slate-900/75 px-1.5 py-0.5 text-[9px] font-semibold text-white"
                              >
                                Tagged
                              </span>
                            {/if}
                          </div>
                        </div>

                        <div class="truncate px-2 py-1.5 text-[11px] font-medium text-slate-700">
                          {entry.photo.originalFilename}
                        </div>
                      </button>
                    {/each}
                  </div>
                {/if}
              </section>
            {/each}

            {#if secondaryActivities.length > 0}
              <div class="flex justify-center pt-1">
                <button
                  type="button"
                  data-testid="toggle-untagged-activities-button"
                  onclick={() => (showUntaggedActivities = !showUntaggedActivities)}
                  class="rounded-xl border border-slate-200 bg-white px-3.5 py-2 text-xs font-medium text-slate-600 shadow-2xs transition hover:bg-slate-50 hover:text-slate-900"
                >
                  {showUntaggedActivities
                    ? `Hide activities with 0 tagged photos for ${student.shortName}`
                    : `Show ${secondaryActivities.length} more categorized activit${secondaryActivities.length === 1 ? 'y' : 'ies'} without tags for ${student.shortName}`}
                </button>
              </div>
            {/if}
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>
