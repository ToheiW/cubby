<script lang="ts">
  import { tick } from 'svelte';
  import {
    AlertCircle,
    Archive,
    ArrowLeft,
    ArrowUpCircle,
    CheckCircle2,
    Copy,
    FolderOpen,
    Images,
    Minus,
    Pause,
    Pencil,
    Play,
    Plus,
    ScanFace,
    Share2,
    Star,
    Trash2,
    Upload,
    X,
  } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import { getActivityCategoryOption } from '$lib/types/classroomCatalog';
  import { isAvailablePhotoState, isPrunedPhotoState } from '$lib/utils/classroomStorageDisplay';
  import { focusTrap } from '$lib/utils/focusTrap';
  import CachedPhotoImage from './CachedPhotoImage.svelte';
  import ClassroomPhotoLightbox from './ClassroomPhotoLightbox.svelte';
  import FileDropOverlay from './FileDropOverlay.svelte';
  import ParentPickRowsView from './ParentPickRowsView.svelte';
  import PhotoActivityFormModal from './PhotoActivityFormModal.svelte';
  import ReviewSuggestionsBar from './ReviewSuggestionsBar.svelte';
  import StudentAvatar from './StudentAvatar.svelte';

  const classroom = useClassroomStore();
  const photosStore = classroom.photos;
  const parentPicker = photosStore.parentPicker;
  const faceReview = photosStore.faceReview;

  let activeModal = $state<'edit' | 'delete' | null>(null);

  const detail = $derived(photosStore.activeActivityDetail);
  const categoryOption = $derived(getActivityCategoryOption(detail?.activity.category));
  const filteredStudent = $derived(
    photosStore.filteredStudentId ? (classroom.studentById.get(photosStore.filteredStudentId) ?? null) : null
  );
  const missingStudentCount = $derived(
    detail ? detail.coverage.unphotographedStudentIds.length : 0
  );
  const firstAvailablePhotoRelativePath = $derived(
    detail?.photos.find((photo) => isAvailablePhotoState(photo.fileState))?.relativePath ?? null
  );

  $effect(() => {
    return faceReview.subscribeToFaceAnalysisUpdates();
  });

  async function handleDropFiles(paths: string[]) {
    if (!detail) {
      return;
    }
    await photosStore.importPhotos(paths, detail.activity.id);
  }

  async function handleConfirmDeleteActivity() {
    if (!detail) {
      return;
    }
    activeModal = null;
    await photosStore.deleteActivity(detail.activity.id);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (
      activeModal === 'delete' &&
      event.key === 'Escape' &&
      !event.defaultPrevented &&
      !photosStore.isMutating
    ) {
      event.preventDefault();
      event.stopPropagation();
      activeModal = null;
    }
  }

  function handlePhotoCardClick(photoId: string) {
    photosStore.openLightbox(photoId);
  }

  async function handleRosterStudentClick(studentId: string) {
    if (parentPicker.parentPickMode) {
      if (parentPicker.parentUncoveredOnly && parentPicker.parentCoveredStudentIds.has(studentId)) {
        parentPicker.setParentUncoveredOnly(false);
        await tick();
      }
      const rowEl = document.getElementById(`parent-row-${studentId}`);
      rowEl?.scrollIntoView?.({ behavior: 'smooth', block: 'start' });
      return;
    }
    photosStore.toggleFilteredStudent(studentId);
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#if detail}
  <FileDropOverlay
    scopeLabel={detail.activity.name}
    allowCommandMove={false}
    onDropFiles={(paths) => handleDropFiles(paths)}
  />

  <div
    data-testid="photo-activity-workspace"
    class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
  >
    <!-- Activity sub-header -->
    <div
      class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 bg-white px-5 py-2.5"
    >
      <div class="flex min-w-0 items-center gap-3">
        <button
          type="button"
          data-testid="back-to-activities-button"
          onclick={() => photosStore.closeActivity()}
          class="inline-flex shrink-0 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-50 hover:text-slate-900"
        >
          <ArrowLeft class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Activities</span>
        </button>

        <div class="min-w-0">
          <div class="flex items-center gap-2">
            <h2 class="truncate text-sm font-semibold text-slate-900">{detail.activity.name}</h2>
            {#if categoryOption}
              <span
                class="inline-flex shrink-0 items-center rounded-full border px-2 py-0.5 text-[10px] font-semibold {categoryOption.badgeClass}"
              >
                {categoryOption.label}
              </span>
            {/if}
          </div>
          <p class="text-[11px] text-slate-500 tabular-nums">
            {detail.activity.activityDate} · {detail.photos.length} photo{detail.photos.length === 1
              ? ''
              : 's'} · {detail.coverage.photographedCount}/{detail.coverage.rosteredCount}
            photographed
          </p>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          data-testid="pick-for-parents-toggle"
          aria-pressed={parentPicker.parentPickMode}
          disabled={!parentPicker.parentPickMode && !photosStore.hasAvailablePhotos}
          title={!photosStore.hasAvailablePhotos
            ? 'Photos in this Activity are archived externally'
            : undefined}
          onclick={() => parentPicker.toggleParentPickMode()}
          class="inline-flex h-8 items-center gap-1.5 rounded-lg border px-2.5 text-xs font-semibold transition disabled:cursor-not-allowed disabled:opacity-45 {parentPicker.parentPickMode
            ? 'border-emerald-600 bg-emerald-600 text-white hover:bg-emerald-700'
            : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'}"
        >
          <Share2 class="h-3.5 w-3.5" aria-hidden="true" />
          <span>{parentPicker.parentPickMode ? 'Picking for Parents' : 'Pick for Parents'}</span>
        </button>

        <button
          type="button"
          data-testid="edit-activity-button"
          onclick={() => (activeModal = 'edit')}
          class="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
        >
          <Pencil class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
          <span>Edit</span>
        </button>

        <button
          type="button"
          data-testid="delete-activity-button"
          onclick={() => (activeModal = 'delete')}
          aria-label="Delete Photo Activity"
          class="inline-flex h-8 items-center justify-center rounded-lg border border-slate-200 bg-white px-2 text-slate-500 transition hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
        >
          <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
        </button>

        <button
          type="button"
          data-testid="import-activity-photos-button"
          disabled={photosStore.isMutating}
          onclick={() => void photosStore.pickAndImportPhotos(detail.activity.id)}
          class="inline-flex h-8 items-center gap-1.5 rounded-lg bg-slate-900 px-3 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60"
        >
          <Upload class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Import Photos</span>
        </button>
      </div>
    </div>

    <!-- Two-pane split: Left Activity Roster Rail + Right Photo Grid -->
    <div class="flex min-h-0 flex-1 overflow-hidden">
      <!-- Left Activity Roster Rail -->
      <aside
        data-testid="activity-roster-rail"
        class="flex w-72 shrink-0 flex-col border-r border-slate-200 bg-white"
      >
        <div class="border-b border-slate-100 px-3.5 py-2.5">
          <div class="flex items-center justify-between gap-2">
            <span class="text-xs font-semibold text-slate-800">Activity Roster</span>
            <button
              type="button"
              data-testid="roster-missing-only-toggle"
              aria-pressed={photosStore.missingOnlyFilter}
              onclick={() => photosStore.toggleMissingOnlyFilter()}
              class="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-semibold transition {photosStore.missingOnlyFilter
                ? 'border-amber-300 bg-amber-100 text-amber-900'
                : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
            >
              <span>Missing only</span>
              {#if missingStudentCount > 0}
                <span class="tabular-nums">({missingStudentCount})</span>
              {/if}
            </button>
          </div>

          {#if parentPicker.parentPickMode}
            <div
              data-testid="parent-picks-coverage-banner"
              class="mt-2 rounded-xl border px-2.5 py-2 text-xs {parentPicker.parentTotalPhotographedKids > 0 &&
              parentPicker.parentCoveredCount === parentPicker.parentTotalPhotographedKids
                ? 'border-emerald-200 bg-emerald-50 text-emerald-900'
                : 'border-amber-200 bg-amber-50/80 text-amber-950'}"
            >
              <div class="font-semibold tabular-nums">
                Album picks: {parentPicker.parentCoveredCount} / {parentPicker.parentTotalPhotographedKids}
                kids covered
              </div>
              <p class="mt-0.5 text-[11px] opacity-85">
                {#if parentPicker.parentTotalPhotographedKids === 0}
                  Tag Students in photos to track album coverage.
                {:else if parentPicker.parentCoveredCount === parentPicker.parentTotalPhotographedKids}
                  Every tagged child is represented in your selected album.
                {:else}
                  Click a highlighted child to jump straight to their photos.
                {/if}
              </p>
            </div>
          {/if}
        </div>

        <ul class="flex-1 divide-y divide-slate-100 overflow-y-auto">
          {#each photosStore.visibleRoster as entry (entry.studentId)}
            {@const student = classroom.studentById.get(entry.studentId)}
            {@const isFiltered =
              !parentPicker.parentPickMode && photosStore.filteredStudentId === entry.studentId}
            {@const isMissing = entry.photoCount === 0}
            {@const isParentCovered = parentPicker.parentCoveredStudentIds.has(entry.studentId)}
            {@const isUncoveredPhotographed =
              parentPicker.parentPickMode &&
              parentPicker.uncoveredPhotographedStudentIds.has(entry.studentId)}
            {#if student}
              <li
                data-testid="roster-row-{student.id}"
                data-missing={isMissing ? 'true' : 'false'}
                data-parent-covered={isParentCovered ? 'true' : 'false'}
                class="flex items-center justify-between gap-2 px-3 py-2 transition {isFiltered
                  ? 'bg-emerald-50/80'
                  : isUncoveredPhotographed
                    ? 'bg-amber-50/70'
                    : isMissing
                      ? 'bg-amber-50/35'
                      : 'hover:bg-slate-50/70'}"
              >
                <button
                  type="button"
                  data-testid="roster-filter-student-{student.id}"
                  onclick={() => void handleRosterStudentClick(student.id)}
                  class="flex min-w-0 flex-1 items-center gap-2 text-left"
                >
                  <StudentAvatar {student} size="sm" />
                  <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-1.5">
                      <span
                        class="truncate text-xs font-semibold {isMissing && !parentPicker.parentPickMode
                          ? 'text-amber-950'
                          : 'text-slate-900'}"
                      >
                        {student.shortName}
                      </span>
                      {#if parentPicker.parentPickMode}
                        {#if isParentCovered}
                          <span
                            data-testid="roster-covered-badge-{student.id}"
                            class="inline-flex shrink-0 items-center gap-0.5 rounded-full bg-emerald-100 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-800"
                          >
                            <CheckCircle2 class="h-2.5 w-2.5" aria-hidden="true" />
                            <span>Covered</span>
                          </span>
                        {:else if isUncoveredPhotographed}
                          <span
                            data-testid="roster-uncovered-badge-{student.id}"
                            class="inline-flex shrink-0 items-center rounded-full bg-amber-200/80 px-1.5 py-0.5 text-[10px] font-semibold text-amber-950"
                          >
                            Needs pick
                          </span>
                        {/if}
                      {:else if isMissing}
                        <span
                          class="inline-flex shrink-0 items-center rounded-full bg-amber-100 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800"
                        >
                          Missing
                        </span>
                      {/if}
                    </div>
                    <div class="text-[10px] text-slate-500 tabular-nums">
                      {entry.taggedPhotoCount} tagged
                    </div>
                  </div>
                </button>

                <!-- Manual - count + stepper -->
                <div class="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    aria-label="Decrease photo count for {student.shortName}"
                    disabled={photosStore.isMutating || entry.photoCount <= 0}
                    onclick={() =>
                      void photosStore.setPhotoCount(
                        detail.activity.id,
                        student.id,
                        entry.photoCount - 1
                      )}
                    class="flex h-6 w-6 items-center justify-center rounded-md border border-slate-200 bg-white text-slate-600 transition hover:bg-slate-50 disabled:opacity-35"
                  >
                    <Minus class="h-3 w-3" />
                  </button>
                  <span
                    data-testid="roster-photo-count-{student.id}"
                    class="w-6 text-center text-xs font-bold tabular-nums {isMissing
                      ? 'text-amber-800'
                      : 'text-slate-900'}"
                  >
                    {entry.photoCount}
                  </span>
                  <button
                    type="button"
                    aria-label="Increase photo count for {student.shortName}"
                    disabled={photosStore.isMutating}
                    onclick={() =>
                      void photosStore.setPhotoCount(
                        detail.activity.id,
                        student.id,
                        entry.photoCount + 1
                      )}
                    class="flex h-6 w-6 items-center justify-center rounded-md border border-slate-200 bg-white text-slate-600 transition hover:bg-slate-50 disabled:opacity-35"
                  >
                    <Plus class="h-3 w-3" />
                  </button>
                </div>
              </li>
            {/if}
          {/each}
        </ul>

        <!-- Bottom upward-only Sync count ↑ footer -->
        <div class="border-t border-slate-200 bg-slate-50/70 p-3">
          <button
            type="button"
            data-testid="sync-tag-counts-button"
            disabled={photosStore.isMutating}
            onclick={() => void photosStore.syncTagCounts(detail.activity.id)}
            class="flex w-full items-center justify-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 disabled:opacity-60"
          >
            <ArrowUpCircle class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
            <span>Sync count ↑</span>
          </button>
        </div>
      </aside>

      <!-- Right Photo Grid -->
      <section class="flex min-w-0 flex-1 flex-col overflow-hidden bg-[#f5f6f8]">
        {#if classroom.semesterReports.errorMessage && !photosStore.lightboxPhoto}
          <div
            role="alert"
            class="mx-5 mt-3 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-2 text-xs text-rose-800"
          >
            <span>{classroom.semesterReports.errorMessage}</span>
            <button
              type="button"
              onclick={() => classroom.semesterReports.clearError()}
              class="font-semibold text-rose-700 hover:text-rose-900"
            >
              Dismiss
            </button>
          </div>
        {/if}
        <!-- Ephemeral "Pick for Parents" action bar -->
        {#if parentPicker.parentPickMode}
          <div
            data-testid="parent-picks-action-bar"
            class="flex flex-wrap items-center justify-between gap-2 border-b border-emerald-200 bg-emerald-50/90 px-5 py-2.5"
          >
            <div class="flex flex-wrap items-center gap-2 text-xs">
              <span class="font-semibold text-emerald-950 tabular-nums">
                {parentPicker.parentSelectedPhotoIds.length} photo{parentPicker.parentSelectedPhotoIds
                  .length === 1
                  ? ''
                  : 's'} selected
              </span>
              {#if parentPicker.parentTotalPhotographedKids > 0}
                <button
                  type="button"
                  data-testid="parent-need-only-toggle"
                  aria-pressed={parentPicker.parentUncoveredOnly}
                  onclick={() => parentPicker.toggleParentUncoveredOnly()}
                  class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-semibold tabular-nums transition {parentPicker.parentUncoveredOnly
                    ? 'border-amber-500 bg-amber-500 text-white hover:bg-amber-600'
                    : 'border-emerald-300 bg-white text-emerald-900 hover:bg-emerald-100/70'}"
                >
                  {parentPicker.parentUncoveredOnly
                    ? `Need only (${parentPicker.uncoveredPhotographedStudentIds.size})`
                    : 'Need only'}
                </button>
              {/if}
              {#if parentPicker.lastParentExportResult}
                <button
                  type="button"
                  data-testid="reveal-parent-export-button"
                  onclick={() => void parentPicker.revealLastParentExportInFinder()}
                  class="inline-flex items-center gap-1 rounded-lg border border-emerald-300 bg-white px-2 py-1 text-[11px] font-semibold text-emerald-800 hover:bg-emerald-50"
                >
                  <FolderOpen class="h-3 w-3" aria-hidden="true" />
                  <span>Reveal in Finder</span>
                </button>
              {/if}
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                data-testid="export-parent-picks-folder-button"
                disabled={photosStore.isMutating || parentPicker.parentSelectedPhotoIds.length === 0}
                onclick={() => void parentPicker.exportParentPicksToFolder()}
                class="inline-flex h-8 items-center gap-1.5 rounded-lg bg-slate-900 px-3 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-50"
              >
                <FolderOpen class="h-3.5 w-3.5" aria-hidden="true" />
                <span>Export Selected to Folder…</span>
              </button>

              <button
                type="button"
                data-testid="copy-parent-picks-clipboard-button"
                disabled={photosStore.isMutating || parentPicker.parentSelectedPhotoIds.length === 0}
                onclick={() => void parentPicker.copyParentPicksToClipboard()}
                class="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
              >
                <Copy class="h-3.5 w-3.5" aria-hidden="true" />
                <span>Copy Files to Clipboard</span>
              </button>

              {#if parentPicker.parentSelectedPhotoIds.length > 0}
                <button
                  type="button"
                  onclick={() => parentPicker.clearParentPicks()}
                  class="rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-600 hover:bg-emerald-100/70"
                >
                  Clear
                </button>
              {/if}

              <button
                type="button"
                onclick={() => parentPicker.toggleParentPickMode()}
                class="rounded-lg px-2.5 py-1.5 text-xs font-semibold text-emerald-900 hover:bg-emerald-100"
              >
                Done
              </button>
            </div>
          </div>
        {/if}

        <!-- Subtle CoreML Analysis Pause / Resume Progress Strip -->
        {#if faceReview.showFaceProgressStrip && faceReview.activeFaceJobProgress}
          {@const prog = faceReview.activeFaceJobProgress}
          {@const jobStatus = prog.job?.status ?? 'pending'}
          <div
            data-testid="face-analysis-progress-strip"
            data-status={jobStatus}
            class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-white/95 px-5 py-2 text-xs"
          >
            <div class="flex min-w-0 items-center gap-2 text-slate-600">
              <ScanFace
                class="h-3.5 w-3.5 shrink-0 {jobStatus === 'running'
                  ? 'animate-pulse text-emerald-600'
                  : jobStatus === 'failed'
                    ? 'text-rose-600'
                    : 'text-slate-400'}"
                aria-hidden="true"
              />
              <span class="truncate tabular-nums">
                {#if jobStatus === 'running'}
                  Analysing faces on device… {prog.completedPhotos} / {prog.totalPhotos} photos
                {:else if jobStatus === 'paused'}
                  Face analysis paused · {prog.completedPhotos} / {prog.totalPhotos} photos
                {:else if jobStatus === 'failed'}
                  Face analysis paused: {prog.job?.message ?? 'worker unavailable'}
                {:else if prog.pendingPhotos > 0}
                  {prog.pendingPhotos} photo{prog.pendingPhotos === 1 ? '' : 's'} ready for face matching
                {:else}
                  Face matching complete ({prog.analysedPhotos} analysed)
                {/if}
              </span>
              {#if prog.unreadablePhotos > 0}
                <span
                  data-testid="face-analysis-unreadable-badge"
                  class="inline-flex shrink-0 items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[10px] font-medium text-amber-800 tabular-nums"
                >
                  <AlertCircle class="h-3 w-3" aria-hidden="true" />
                  <span>{prog.unreadablePhotos} unreadable skipped</span>
                </span>
              {/if}
            </div>

            <div class="flex shrink-0 items-center gap-1.5">
              {#if jobStatus === 'running'}
                <button
                  type="button"
                  data-testid="pause-face-analysis-button"
                  onclick={() => void faceReview.pauseFaceAnalysis(detail.activity.id)}
                  class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-700 transition hover:bg-slate-50"
                >
                  <Pause class="h-3 w-3" aria-hidden="true" />
                  <span>Pause</span>
                </button>
              {:else if prog.pendingPhotos > 0 || jobStatus === 'paused' || jobStatus === 'failed'}
                <button
                  type="button"
                  data-testid="resume-face-analysis-button"
                  disabled={!photosStore.hasAvailablePhotos}
                  onclick={() => void faceReview.startOrResumeFaceAnalysis(detail.activity.id)}
                  class="inline-flex items-center gap-1 rounded-lg border border-emerald-200 bg-emerald-50 px-2.5 py-1 text-[11px] font-semibold text-emerald-800 transition hover:bg-emerald-100 disabled:cursor-not-allowed disabled:opacity-45"
                >
                  <Play class="h-3 w-3" aria-hidden="true" />
                  <span>Resume</span>
                </button>
              {/if}
            </div>
          </div>
        {/if}

        <!-- Collapsible Top-3 Review Suggestions Bar -->
        <ReviewSuggestionsBar />

        <!-- Active student filter pill -->
        {#if filteredStudent && !parentPicker.parentPickMode}
          <div
            data-testid="active-student-photo-filter-bar"
            class="flex items-center justify-between gap-2 border-b border-slate-200 bg-white px-5 py-2 text-xs"
          >
            <span class="text-slate-600">
              Showing photos tagged with <strong class="text-slate-900">{filteredStudent.shortName}</strong>
              ({photosStore.visibleActivityPhotos.length})
            </span>
            <button
              type="button"
              onclick={() => photosStore.clearFilteredStudent()}
              class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 font-semibold text-emerald-700 hover:bg-emerald-50"
            >
              <X class="h-3 w-3" />
              <span>Show all</span>
            </button>
          </div>
        {:else if !parentPicker.parentPickMode && photosStore.untaggedPhotoCount > 0}
          <div
            data-testid="untagged-photos-banner"
            class="flex flex-wrap items-center justify-between gap-3 border-b border-amber-200 bg-amber-50/90 px-5 py-2.5 text-xs"
          >
            <div class="flex min-w-0 items-center gap-2.5">
              <span
                class="inline-flex h-6 min-w-6 shrink-0 items-center justify-center rounded-full bg-amber-500 px-2 text-[11px] font-bold text-white tabular-nums"
              >
                {photosStore.untaggedPhotoCount}
              </span>
              <div class="min-w-0">
                <div class="font-semibold text-amber-950">
                  Tag {photosStore.untaggedPhotoCount} untagged photo{photosStore.untaggedPhotoCount === 1
                    ? ''
                    : 's'}
                </div>
                <p class="truncate text-[11px] text-amber-900/80">
                  {#if missingStudentCount > 0}
                    {missingStudentCount} student{missingStudentCount === 1 ? '' : 's'} still missing ·
                    Shown first so nothing is missed
                  {:else}
                    Shown first so no untagged photos are missed
                  {/if}
                </p>
              </div>
            </div>

            <div class="flex shrink-0 items-center gap-2">
              <button
                type="button"
                data-testid="untagged-only-filter-toggle"
                aria-pressed={photosStore.untaggedOnlyFilter}
                onclick={() => photosStore.toggleUntaggedOnlyFilter()}
                class="inline-flex h-7 items-center gap-1 rounded-lg border px-2.5 text-[11px] font-semibold transition {photosStore.untaggedOnlyFilter
                  ? 'border-amber-600 bg-amber-600 text-white hover:bg-amber-700'
                  : 'border-amber-300 bg-white text-amber-950 hover:bg-amber-100/70'}"
              >
                <span>{photosStore.untaggedOnlyFilter ? 'Showing untagged' : 'Untagged only'}</span>
              </button>
              <button
                type="button"
                data-testid="review-untagged-photos-button"
                onclick={() => photosStore.openFirstUntaggedPhoto()}
                class="inline-flex h-7 items-center gap-1 rounded-lg bg-amber-600 px-2.5 text-[11px] font-semibold text-white transition hover:bg-amber-700"
              >
                <span>Review</span>
              </button>
            </div>
          </div>
        {/if}

        <!-- Photo grid content -->
        <div class="flex-1 overflow-y-auto p-5">
          {#if detail.photos.length === 0}
            <div
              class="mx-auto mt-10 max-w-md rounded-2xl border border-dashed border-slate-300 bg-white p-8 text-center"
            >
              <div
                class="mx-auto flex h-11 w-11 items-center justify-center rounded-xl bg-slate-100 text-slate-500"
              >
                <Images class="h-5 w-5" aria-hidden="true" />
              </div>
              <h3 class="mt-3 text-sm font-semibold text-slate-900">No photos in this Activity yet</h3>
              <p class="mt-1 text-xs text-slate-500">
                Drag and drop classroom photos here or import them from Finder. Photos are copied and
                SHA-256 verified inside your Vault.
              </p>
              <button
                type="button"
                disabled={photosStore.isMutating}
                onclick={() => void photosStore.pickAndImportPhotos(detail.activity.id)}
                class="mt-4 inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
              >
                <Upload class="h-3.5 w-3.5" aria-hidden="true" />
                <span>Import Photos</span>
              </button>
            </div>
          {:else if parentPicker.parentPickMode}
            <ParentPickRowsView />
          {:else if photosStore.visibleActivityPhotos.length === 0}
            <div
              class="mx-auto mt-10 max-w-md rounded-2xl border border-dashed border-slate-300 bg-white p-8 text-center"
            >
              {#if photosStore.untaggedOnlyFilter}
                <h3 class="text-sm font-semibold text-slate-900">All photos are tagged</h3>
                <p class="mt-1 text-xs text-slate-500">
                  Every photo in this Activity has at least one Student tagged.
                </p>
              {:else}
                <h3 class="text-sm font-semibold text-slate-900">
                  No tagged photos for {filteredStudent?.shortName ?? 'this Student'} yet
                </h3>
                <p class="mt-1 text-xs text-slate-500">
                  Open any photo to tag {filteredStudent?.shortName ?? 'Students'}, or show all
                  activity photos.
                </p>
              {/if}
              <button
                type="button"
                onclick={() => photosStore.clearFilteredStudent()}
                class="mt-3 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-50"
              >
                Show all photos
              </button>
            </div>
          {:else}
            <div
              data-testid="activity-photo-grid"
              class="grid grid-cols-2 gap-3.5 sm:grid-cols-3 lg:grid-cols-4"
            >
              {#each photosStore.visibleActivityPhotos as photo (photo.id)}
                {@const isPruned = isPrunedPhotoState(photo.fileState)}
                {@const isAvailable = isAvailablePhotoState(photo.fileState)}
                {@const imgUrl = isAvailable ? classroom.resolveMediaUrl(photo.relativePath) : ''}
                {@const tags = photosStore.tagsByPhotoId.get(photo.id) ?? []}
                {@const isUntagged = tags.length === 0}
                {@const suggestions = isAvailable ? (faceReview.suggestionsByPhotoId.get(photo.id) ?? []) : []}
                {@const unreadableReason = isAvailable ? faceReview.unreadableByPhotoId.get(photo.id) : undefined}
                {@const reportSelectedSet = photosStore.reportSelectionsByPhotoId.get(photo.id)}
                {@const starTargetStudentId =
                  detail.activity.category !== null
                    ? (photosStore.filteredStudentId ?? (tags.length === 1 ? tags[0].studentId : null))
                    : null}
                {@const starTargetStudent = starTargetStudentId
                  ? (classroom.studentById.get(starTargetStudentId) ?? null)
                  : null}
                {@const isStarredForTarget = starTargetStudentId
                  ? (reportSelectedSet?.has(starTargetStudentId) ?? false)
                  : false}
                {@const isStarredAny = (reportSelectedSet?.size ?? 0) > 0}
                <div
                  data-testid="activity-photo-card-{photo.id}"
                  data-untagged={isUntagged ? 'true' : 'false'}
                  class="group relative flex flex-col overflow-hidden rounded-xl border bg-white shadow-2xs transition {isUntagged
                    ? 'border-amber-300/90 ring-1 ring-amber-200/70 hover:border-amber-400'
                    : 'border-slate-200 hover:border-slate-300'}"
                >
                  <button
                    type="button"
                    onclick={() => handlePhotoCardClick(photo.id)}
                    class="relative aspect-4/3 w-full overflow-hidden bg-slate-100 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
                  >
                    {#if isPruned}
                      <div
                        data-testid="photo-pruned-placeholder-{photo.id}"
                        class="flex h-full flex-col items-center justify-center gap-1.5 bg-slate-100/90 px-3 text-center text-slate-500"
                      >
                        <Archive class="h-5 w-5 text-slate-400" aria-hidden="true" />
                        <span
                          data-testid="photo-pruned-badge-{photo.id}"
                          class="rounded-full bg-slate-200/80 px-2 py-0.5 text-[10px] font-semibold text-slate-600"
                        >
                          Archived externally
                        </span>
                      </div>
                    {:else if imgUrl}
                      <CachedPhotoImage
                        relativePath={photo.relativePath}
                        fallbackUrl={imgUrl}
                        alt={photo.originalFilename}
                        imgClass="h-full w-full object-cover transition duration-200 group-hover:scale-[1.02]"
                      />
                    {:else}
                      <div class="flex h-full items-center justify-center text-xs text-slate-400">
                        No preview
                      </div>
                    {/if}

                    {#if isUntagged}
                      <span
                        data-testid="photo-untagged-badge-{photo.id}"
                        class="absolute bottom-2 left-2 inline-flex items-center gap-1.5 rounded-full bg-slate-900/75 px-2 py-0.5 text-[10px] font-semibold text-white backdrop-blur-[2px]"
                      >
                        <span class="h-1.5 w-1.5 rounded-full bg-amber-400" aria-hidden="true"></span>
                        <span>Untagged</span>
                      </span>
                    {/if}
                    {#if isStarredAny && !starTargetStudent}
                      <span
                        data-testid="card-report-selected-badge-{photo.id}"
                        title="Selected for Semester Report"
                        class="absolute top-2 right-2 flex h-5 w-5 items-center justify-center rounded-full bg-amber-400/95 text-white shadow-xs"
                      >
                        <Star class="h-3 w-3 fill-white" aria-hidden="true" />
                      </span>
                    {/if}
                  </button>

                  {#if starTargetStudent}
                    {@const starDisabled =
                      photosStore.isMutating ||
                      classroom.semesterReports.isMutating ||
                      (!isStarredForTarget && !isAvailable)}
                    <button
                      type="button"
                      data-testid="card-report-star-{photo.id}"
                      aria-label="Toggle Semester Report for {starTargetStudent.shortName}"
                      aria-pressed={isStarredForTarget}
                      disabled={starDisabled}
                      title={!isStarredForTarget && !isAvailable
                        ? 'Unavailable because photo is archived externally'
                        : undefined}
                      onclick={() =>
                        void classroom.semesterReports.toggleReportPhoto(
                          starTargetStudent.id,
                          photo.id,
                          isStarredForTarget,
                          {
                            studentName: starTargetStudent.shortName,
                            activityName: detail.activity.name,
                          }
                        )}
                      class="absolute top-2 right-2 flex h-6 w-6 items-center justify-center rounded-full border shadow-xs transition disabled:opacity-60 {isStarredForTarget
                        ? 'border-amber-400 bg-amber-400 text-white'
                        : 'border-white/80 bg-slate-900/50 text-white hover:bg-slate-900/75'}"
                    >
                      <Star
                        class="h-3.5 w-3.5 {isStarredForTarget ? 'fill-white' : ''}"
                        aria-hidden="true"
                      />
                    </button>
                  {/if}

                  <div class="flex flex-1 flex-col justify-between gap-1.5 p-2.5">
                    <div class="flex items-center justify-between gap-1.5">
                      <span class="truncate text-[11px] font-medium text-slate-700">
                        {photo.originalFilename}
                      </span>
                    </div>

                    {#if unreadableReason}
                      <div
                        data-testid="photo-unreadable-notice-{photo.id}"
                        title={unreadableReason}
                        class="inline-flex items-center gap-1 text-[10px] font-medium text-amber-700"
                      >
                        <AlertCircle class="h-3 w-3 shrink-0" aria-hidden="true" />
                        <span class="truncate">Unreadable image skipped</span>
                      </div>
                    {/if}

                    {#if tags.length > 0 || suggestions.length > 0}
                      <div class="flex flex-wrap gap-1">
                        {#each tags as tag (tag.studentId)}
                          {@const stu = classroom.studentById.get(tag.studentId)}
                          {#if stu}
                            <span
                              data-testid="photo-tag-pill-{photo.id}-{stu.id}"
                              data-source={tag.source}
                              class="inline-flex items-center rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-700"
                            >
                              {stu.shortName}
                            </span>
                          {/if}
                        {/each}

                        {#each suggestions as suggestion (suggestion.faceId)}
                          {@const stu = classroom.studentById.get(suggestion.studentId)}
                          {#if stu}
                            <span
                              class="inline-flex items-center overflow-hidden rounded-full border border-dashed border-emerald-400 bg-emerald-50/90 text-[10px] font-semibold text-emerald-800"
                            >
                              <button
                                type="button"
                                data-testid="face-suggestion-chip-{photo.id}-{stu.id}"
                                disabled={photosStore.isMutating}
                                onclick={() => void faceReview.acceptFaceChip(suggestion)}
                                class="inline-flex items-center gap-0.5 py-0.5 pr-1 pl-2 transition hover:bg-emerald-100 disabled:opacity-50"
                              >
                                <span>{stu.shortName}</span>
                                <span aria-hidden="true">✓</span>
                              </button>
                              <button
                                type="button"
                                data-testid="face-suggestion-reject-{photo.id}-{stu.id}"
                                aria-label="Reject {stu.shortName} suggestion"
                                disabled={photosStore.isMutating}
                                onclick={() =>
                                  void faceReview.rejectFaceSuggestion(
                                    suggestion.photoId,
                                    suggestion.studentId,
                                    suggestion.faceBox
                                  )}
                                class="inline-flex items-center justify-center py-0.5 pr-1.5 pl-0.5 text-emerald-700/70 transition hover:bg-rose-100 hover:text-rose-700 disabled:opacity-50"
                              >
                                <X class="h-2.5 w-2.5" aria-hidden="true" />
                              </button>
                            </span>
                          {/if}
                        {/each}
                      </div>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </section>
    </div>
  </div>

  {#if photosStore.lightboxPhoto}
    <ClassroomPhotoLightbox
      photo={photosStore.lightboxPhoto}
      {detail}
      photosList={photosStore.visibleActivityPhotos}
      initialFaceId={photosStore.lightboxInitialFaceId}
      onSelectPhoto={(id) => photosStore.openLightbox(id)}
      onClose={() => photosStore.closeLightbox()}
    />
  {/if}

  {#if activeModal === 'edit' && classroom.activeClass}
    <PhotoActivityFormModal
      mode="edit"
      activity={detail.activity}
      fallbackCoverRelativePath={firstAvailablePhotoRelativePath}
      initialRoster={detail.roster}
      classId={classroom.activeClass.id}
      semesterId={detail.activity.semesterId}
      onClose={() => (activeModal = null)}
    />
  {/if}

  {#if activeModal === 'delete'}
    <div
      class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
    >
      <div
        use:focusTrap={{ trap: true }}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="confirm-delete-activity-title"
        tabindex="-1"
        class="lv-modal-enter w-full max-w-md rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl"
      >
        <h3 id="confirm-delete-activity-title" class="text-sm font-semibold text-slate-900">
          Delete “{detail.activity.name}”?
        </h3>
        <p class="mt-1.5 text-xs text-slate-600">
          {#if detail.photos.length > 0}
            All {detail.photos.length} photo{detail.photos.length === 1 ? '' : 's'} will move safely
            to <strong>Unassigned</strong> — no photo files will be deleted.
          {:else}
            This empty Photo Activity will be removed.
          {/if}
        </p>
        <div class="mt-4 flex items-center justify-end gap-2">
          <button
            type="button"
            onclick={() => (activeModal = null)}
            class="rounded-xl px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100"
          >
            Cancel
          </button>
          <button
            type="button"
            data-testid="confirm-delete-activity-button"
            onclick={() => void handleConfirmDeleteActivity()}
            class="rounded-xl bg-rose-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-rose-700"
          >
            Delete Activity
          </button>
        </div>
      </div>
    </div>
  {/if}
{:else}
  <div class="flex flex-1 items-center justify-center text-sm text-slate-500">
    Loading Activity…
  </div>
{/if}
