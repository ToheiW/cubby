<script lang="ts">
  import { statusBadgeClasses, statusBadgeLabel } from '$lib/utils/semesterPhotoDisplay';

  import {
    Archive,
    ArrowLeft,
    Check,
    CheckCircle2,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    RotateCcw,
    Maximize2,
  } from 'lucide-svelte';
  import { tick } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ClassroomPhoto, StudentReportPickerActivity } from '$lib/types';
  import { getActivityCategoryOption } from '$lib/types/classroomCatalog';
  import CachedPhotoImage from './CachedPhotoImage.svelte';
  import ReportPhotoPreview from './ReportPhotoPreview.svelte';

  const classroom = useClassroomStore();
  const reports = classroom.semesterReports;

  let { returnToOverview }: { returnToOverview: () => void } = $props();
  let studentMenuOpen = $state(false);
  let stepperContainerEl = $state<HTMLDivElement | null>(null);
  let studentMenuTriggerEl = $state<HTMLButtonElement | null>(null);
  let studentMenuOptionEls = $state<Record<string, HTMLButtonElement | null>>({});

  let showAllPhotosByActivity = $state<Record<string, boolean>>({});
  let showUntaggedActivities = $state(false);

  let showSelectedPhotos = $state(false);
  let preview = $state<ClassroomPhoto | null>(null);
  let expanded = $state<Record<string, boolean>>({});
  const detail = $derived(
    reports.pickerDetail?.student.id === reports.selectedStudentId &&
      reports.pickerDetail?.semester.id === classroom.activeSemester?.id
      ? reports.pickerDetail
      : null
  );
  const report = $derived(detail?.report ?? null);
  const student = $derived(detail?.student ?? null);
  const stepperEntries = $derived(reports.stepperStudents);
  const currentIndex = $derived(reports.selectedStudentIndex);

  const studentCountByActivity = $derived(
    new Map(
      reports.usedActivities.map(({ activityId, studentCount }) => [activityId, studentCount])
    )
  );
  const selectedActivities = $derived(report?.activities ?? []);
  const selectedActivityById = $derived(new Map(selectedActivities.map((g) => [g.activityId, g])));
  const selectedActivityByCategory = $derived(
    new Map(selectedActivities.map((g) => [g.category, g]))
  );

  const photosById = $derived(
    new Map(
      detail?.activities.flatMap((item) =>
        item.photos.map(({ photo }) => [photo.id, photo] as const)
      )
    )
  );
  const activities = $derived(detail?.activities ?? []);
  const hasTags = $derived(activities.some((item) => item.taggedPhotoCount > 0));
  const primaryActivities = $derived(
    hasTags
      ? activities.filter((item) => item.taggedPhotoCount || item.selectedPhotoCount)
      : activities
  );
  const hiddenCount = $derived(activities.length - primaryActivities.length);
  const displayedActivities = $derived(showUntaggedActivities ? activities : primaryActivities);

  $effect(() => {
    // Reset per-student display expansions when switching students
    void reports.selectedStudentId;
    void classroom.activeSemester?.id;
    preview = null;
    showSelectedPhotos = false;
    expanded = {};
    showAllPhotosByActivity = {};
    showUntaggedActivities = false;
  });

  $effect(() => {
    if (!selectedActivities.length) showSelectedPhotos = false;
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

  function focusOnEntry(node: HTMLButtonElement) {
    void tick().then(() => {
      if (node.isConnected && document.activeElement === document.body) node.focus();
    });
  }

  function editActivity(id: string) {
    const section = document.getElementById('report-activity-' + id);
    section?.scrollIntoView?.({ block: 'start' });
    section
      ?.querySelector<HTMLButtonElement>('button[aria-pressed="true"]')
      ?.focus({ preventScroll: true });
  }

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
      return 'Remove one of the two chosen activities to use this one.';
    }
    return null;
  }

  function readinessGuidance(): string {
    if (!report) {
      return '';
    }
    if (report.isDone) {
      return 'Changing a selection reopens this report.';
    }
    if (report.isReady) {
      return 'Review the selected photos, then mark the report done.';
    }
    if (selectedActivities.length === 0) {
      return 'Select 2–3 photos in each of 2 different categories (English, IB, Art).';
    }
    const issues = selectedActivities
      .filter((g) => !g.meetsPhotoCount)
      .map((g) =>
        g.photoIds.length < 2
          ? `Add ${2 - g.photoIds.length} more photo in ${g.activityName}`
          : `Trim ${g.activityName} to 2–3 photos`
      );
    if (selectedActivities.length === 1) {
      const category = getActivityCategoryOption(selectedActivities[0].category)?.label;
      issues.push(`Choose 2–3 photos from an activity outside ${category}`);
    }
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
        onclick={returnToOverview}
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
            use:focusOnEntry
            type="button"
            data-testid="semester-report-student-stepper-trigger"
            disabled={reports.isMutating}
            aria-haspopup="listbox"
            aria-expanded={studentMenuOpen}
            onclick={() => (studentMenuOpen ? closeStudentMenu(false) : openStudentMenu())}
            class="inline-flex items-center gap-2 rounded-lg px-2.5 py-1 text-xs font-semibold text-slate-900 transition hover:bg-white"
          >
            <span class="max-w-44 truncate" title={student.fullName}>{student.fullName}</span>
            <span class="font-normal tabular-nums text-slate-500">
              ({currentIndex + 1} of {stepperEntries.length})
            </span>
            <span
              data-testid="picker-report-status-badge"
              class="rounded-full px-1.5 py-0.5 text-[11px] font-semibold {statusBadgeClasses(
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
                    closeStudentMenu(false);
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
          disabled={reports.isMutating ||
            reports.isTogglingDone ||
            (!report.isReady && !report.isDone)}
          onclick={() =>
            void reports.setReportDone(
              student.id,
              report.semesterId,
              !report.isDone,
              student.shortName
            )}
          class="inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold transition disabled:opacity-45 {report.isDone
            ? 'border border-slate-300 text-slate-700 hover:bg-slate-50'
            : report.isReady
              ? 'bg-slate-900 text-white hover:bg-slate-800'
              : 'border border-slate-200 bg-slate-100 text-slate-500'}"
        >
          {#if report.isDone}<RotateCcw class="size-4" aria-hidden="true" />{:else}<CheckCircle2
              class="size-4"
              aria-hidden="true"
            />{/if}
          <span>{report.isDone ? 'Reopen report' : 'Mark Done'}</span>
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
    <div role="status" class="flex flex-1 items-center justify-center text-sm text-slate-500">
      Loading photos for {stepperEntries[currentIndex]?.student.fullName ?? 'student'}…
    </div>
  {:else if !detail && reports.selectedStudentId && classroom.activeSemester}
    <div class="m-auto text-center text-sm">
      <p>
        Couldn’t open the report for {stepperEntries[currentIndex]?.student.fullName ??
          'this student'}.
      </p>
      <button
        type="button"
        use:focusOnEntry
        class="mt-2 rounded-lg bg-slate-900 px-4 py-2 text-white"
        onclick={() => {
          if (reports.selectedStudentId && classroom.activeSemester) {
            void reports.loadStudentPicker(reports.selectedStudentId, classroom.activeSemester.id);
          }
        }}>Retry</button
      >
    </div>
  {:else if detail && student && report}
    {#if preview}
      <ReportPhotoPreview
        photo={preview}
        studentName={student.fullName}
        close={() => (preview = null)}
      />
    {/if}
    <div
      class="min-h-0 flex-1 overflow-y-auto px-5 pb-5 {showSelectedPhotos
        ? 'scroll-pt-[calc(4rem+clamp(6rem,16vh,9rem))]'
        : 'scroll-pt-14'}"
    >
      <div class="mx-auto flex w-full max-w-5xl flex-col gap-5">
        {#if selectedActivities.length}
          <div
            role="group"
            aria-label="Chosen activities"
            class="sticky top-0 z-10 flex items-start gap-4 border-b border-slate-200 bg-[#f5f6f8] py-2"
          >
            {#each selectedActivities as group (group.activityId)}
              {@const catOpt = getActivityCategoryOption(group.category)}
              <div class="min-w-0 flex-1">
                <div class="flex h-8 items-center gap-2 text-xs">
                  {#if catOpt}
                    <span
                      class="rounded-full border px-2 py-0.5 text-[11px] font-semibold {catOpt.badgeClass}"
                      >{catOpt.label}</span
                    >
                  {/if}
                  <button
                    type="button"
                    aria-label={'Edit selections for ' + group.activityName}
                    title={group.activityName}
                    class="truncate rounded py-1 font-semibold hover:underline"
                    onclick={() => editActivity(group.activityId)}>{group.activityName}</button
                  >
                  <span
                    class="ml-auto shrink-0 font-medium tabular-nums {group.meetsPhotoCount
                      ? 'text-emerald-800'
                      : 'text-amber-800'}"
                  >
                    {group.photoIds.length} selected
                  </span>
                </div>
                {#if showSelectedPhotos}
                  <div class="mt-2 flex gap-1.5">
                    {#each group.photoIds as id (id)}
                      {@const photo = photosById.get(id)}
                      {#if photo && photo.fileState === 'available'}
                        <button
                          type="button"
                          aria-label={'Preview selected photo ' + photo.originalFilename}
                          class="h-[clamp(6rem,16vh,9rem)] min-w-0 flex-1 overflow-hidden rounded-lg bg-slate-200 hover:ring-2 hover:ring-emerald-600"
                          onclick={() => (preview = photo)}
                        >
                          <CachedPhotoImage
                            relativePath={photo.relativePath}
                            fallbackUrl={classroom.resolveMediaUrl(photo.relativePath)}
                            alt=""
                            eager
                            imgClass="h-full w-full object-contain"
                          />
                        </button>
                      {:else}
                        <span
                          class="grid h-[clamp(6rem,16vh,9rem)] min-w-0 flex-1 place-items-center rounded-lg bg-slate-200 text-center text-xs text-slate-700 [overflow-wrap:anywhere]"
                          >{photo?.fileState === 'pruned'
                            ? 'Archived externally'
                            : 'Unavailable'}</span
                        >
                      {/if}
                    {/each}
                  </div>
                {/if}
              </div>
            {/each}
            <button
              type="button"
              aria-expanded={showSelectedPhotos}
              aria-label={showSelectedPhotos ? 'Hide selected photos' : 'Show selected photos'}
              title={showSelectedPhotos ? 'Hide selected photos' : 'Show selected photos'}
              class="grid size-8 shrink-0 place-items-center rounded-lg text-slate-600 hover:bg-slate-200"
              onclick={() => (showSelectedPhotos = !showSelectedPhotos)}
            >
              <ChevronDown
                class="size-4 {showSelectedPhotos ? 'rotate-180' : ''}"
                aria-hidden="true"
              />
            </button>
          </div>
        {/if}

        <p
          role="status"
          aria-atomic="true"
          class={report.isReady
            ? 'sr-only'
            : 'text-xs leading-5 text-slate-700 [overflow-wrap:anywhere] ' +
              (selectedActivities.length ? '-my-2' : 'pt-3')}
        >
          {readinessGuidance()}
        </p>

        <!-- Categorized Photo Activities -->
        {#if detail.activities.length === 0}
          <div class="rounded-2xl border border-dashed border-slate-300 bg-white p-8 text-center">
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
              {@const studentCount = studentCountByActivity.get(item.activity.id) ?? 0}
              {@const blockReason = getActivityBlockReason(item)}
              {@const showAll = Boolean(showAllPhotosByActivity[item.activity.id])}
              {@const taggedOrSelected = item.photos.filter((p) => p.isTagged || p.isSelected)}
              {@const visiblePhotos =
                showAll || item.taggedPhotoCount === 0 ? item.photos : taggedOrSelected}
              <section
                id={'report-activity-' + item.activity.id}
                data-testid="picker-activity-card-{item.activity.id}"
                class="border-b border-slate-200 pb-4 last:border-0"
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
                    <h3 class="text-sm font-semibold text-slate-900 [overflow-wrap:anywhere]">
                      {item.activity.name}
                    </h3>
                    <span
                      class="whitespace-nowrap text-xs font-medium tabular-nums text-slate-600"
                      title="Each student with selected photos from this activity counts once this semester."
                    >
                      Used by {studentCount}
                      {studentCount === 1 ? 'student' : 'students'}
                    </span>
                    <span class="text-xs text-slate-500">{item.activity.activityDate}</span>
                  </div>

                  <div class="flex items-center gap-2 text-xs">
                    <span class="text-slate-500 tabular-nums">
                      {item.taggedPhotoCount} tagged · {item.selectedPhotoCount} selected
                    </span>
                    {#if (!blockReason || expanded[item.activity.id]) && item.photos.length > taggedOrSelected.length && item.taggedPhotoCount > 0}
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
                          ? `Tagged or selected (${taggedOrSelected.length})`
                          : `Show all (${item.photos.length})`}
                      </button>
                    {/if}
                  </div>
                </div>

                {#if blockReason}
                  <button
                    type="button"
                    class="mt-1 flex items-center gap-1 rounded py-1 text-left text-xs text-slate-600 hover:text-slate-900"
                    aria-expanded={!!expanded[item.activity.id]}
                    onclick={() => (expanded[item.activity.id] = !expanded[item.activity.id])}
                  >
                    <ChevronRight
                      class="size-4 shrink-0 {expanded[item.activity.id] ? 'rotate-90' : ''}"
                      aria-hidden="true"
                    />
                    {blockReason}
                    {expanded[item.activity.id] ? 'Hide photos' : 'View photos'}
                  </button>
                {/if}
                <div hidden={!!blockReason && !expanded[item.activity.id]}>
                  {#if item.photos.length === 0}
                    <p class="mt-3 text-xs text-slate-400">
                      No photos imported in this Activity yet.
                    </p>
                  {:else}
                    <div class="mt-3 grid grid-cols-[repeat(auto-fill,minmax(138px,1fr))] gap-3">
                      {#each visiblePhotos as entry (entry.photo.id)}
                        {@const isPruned = entry.photo.fileState === 'pruned'}
                        {@const isAvailable = entry.photo.fileState === 'available'}
                        {@const imgUrl = isAvailable
                          ? classroom.resolveMediaUrl(entry.photo.relativePath)
                          : ''}
                        {@const disabled =
                          reports.isPhotoToggleInFlight(student.id, entry.photo.id) ||
                          (!entry.isSelected && (!isAvailable || blockReason !== null))}
                        <div class="relative min-w-0 self-start">
                          <button
                            type="button"
                            aria-label={entry.photo.originalFilename +
                              (isPruned
                                ? ', archived externally'
                                : !isAvailable
                                  ? ', unavailable'
                                  : '') +
                              (entry.isTagged ? ', tagged' : '')}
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
                            class="group relative flex w-full flex-col overflow-hidden rounded-xl border text-left transition disabled:cursor-not-allowed disabled:opacity-45 {entry.isSelected
                              ? 'border-emerald-500 ring-2 ring-emerald-500/30'
                              : 'border-slate-200 hover:border-slate-300'}"
                          >
                            <div
                              class="relative aspect-4/3 w-full shrink-0 overflow-hidden bg-slate-100"
                            >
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
                                  containerClass="absolute inset-0"
                                  imgClass="h-full w-full object-cover"
                                />
                              {:else}
                                <div
                                  class="flex h-full items-center justify-center text-[11px] text-slate-400"
                                >
                                  No preview
                                </div>
                              {/if}

                              <span
                                class="absolute top-1.5 left-1.5 flex h-5 w-5 items-center justify-center rounded-md border text-white shadow-2xs {entry.isSelected
                                  ? 'border-emerald-600 bg-emerald-600'
                                  : 'border-white/85 bg-slate-900/45'}"
                              >
                                {#if entry.isSelected}
                                  <Check
                                    data-testid="picker-photo-starred-{entry.photo.id}"
                                    class="h-3.5 w-3.5"
                                    aria-hidden="true"
                                  />
                                {/if}
                              </span>

                              <div class="absolute top-1.5 right-1.5 flex items-center gap-1">
                                {#if entry.isTagged}
                                  <span
                                    class="rounded-full bg-slate-900/75 px-1.5 py-0.5 text-[9px] font-semibold text-white"
                                  >
                                    Tagged
                                  </span>
                                {/if}
                              </div>
                            </div>

                            <div
                              class="w-full truncate bg-white py-2 pl-2 pr-9 text-[11px] font-medium text-slate-700"
                            >
                              {entry.photo.originalFilename}
                            </div>
                          </button>
                          {#if imgUrl}
                            <button
                              type="button"
                              aria-label={'Preview ' + entry.photo.originalFilename}
                              title="Preview photo"
                              class="absolute bottom-0.5 right-0.5 rounded-lg p-2 text-slate-600 hover:bg-slate-100"
                              onclick={() => (preview = entry.photo)}
                            >
                              <Maximize2 class="size-3.5" aria-hidden="true" />
                            </button>
                          {/if}
                        </div>
                      {/each}
                    </div>
                  {/if}
                </div>
              </section>
            {/each}

            {#if hiddenCount > 0}
              <div class="flex justify-center pt-1">
                <button
                  type="button"
                  data-testid="toggle-untagged-activities-button"
                  onclick={() => (showUntaggedActivities = !showUntaggedActivities)}
                  class="rounded-xl border border-slate-200 bg-white px-3.5 py-2 text-xs font-medium text-slate-600 shadow-2xs transition hover:bg-slate-50 hover:text-slate-900"
                >
                  {showUntaggedActivities
                    ? `Hide activities with 0 tagged photos for ${student.shortName}`
                    : `Show ${hiddenCount} more categorized activit${hiddenCount === 1 ? 'y' : 'ies'} without tags for ${student.shortName}`}
                </button>
              </div>
            {/if}
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>
