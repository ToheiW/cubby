<script lang="ts">
  import {
    CalendarRange,
    Camera,
    ChevronRight,
    ImageOff,
    Inbox,
    Plus,
    Upload,
  } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ActivityCategory } from '$lib/types';
  import {
    ACTIVITY_CATEGORY_OPTIONS,
    getActivityCategoryOption,
    suggestDefaultSemesterDefaults,
  } from '$lib/types/classroomCatalog';
  import CachedPhotoImage from './CachedPhotoImage.svelte';
  import PhotoActivityFormModal from './PhotoActivityFormModal.svelte';
  import PhotoActivityWorkspaceView from './PhotoActivityWorkspaceView.svelte';
  import UnassignedPhotosView from './UnassignedPhotosView.svelte';

  const classroom = useClassroomStore();
  const photosStore = classroom.photos;

  const suggestedSemester = suggestDefaultSemesterDefaults();
  let setupSemesterName = $state(suggestedSemester.name);
  let setupSemesterStart = $state(suggestedSemester.startDate);
  let setupSemesterEnd = $state(suggestedSemester.endDate);
  let showCreateActivityModal = $state(false);

  $effect(() => {
    if (classroom.activeClass && !photosStore.hasLoaded && !photosStore.isLoading) {
      void photosStore.loadOverview();
    }
  });

  async function handleFirstRunSemesterCreate(event: SubmitEvent) {
    event.preventDefault();
    const name = setupSemesterName.trim();
    if (!name) {
      return;
    }
    await photosStore.createSemester({
      name,
      startDate: setupSemesterStart.trim() || null,
      endDate: setupSemesterEnd.trim() || null,
    });
  }

  function handleSemesterSelectChange(event: Event) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    if (value === '__manage_semesters__') {
      // Reset select back to current active semester visually and open Manage Class -> Semesters
      (event.currentTarget as HTMLSelectElement).value = photosStore.activeSemester?.id ?? '';
      classroom.openManageClass('semesters');
      return;
    }
    if (value) {
      void photosStore.selectSemester(value);
    }
  }

  const CATEGORY_PILLS: readonly { id: ActivityCategory | null; label: string }[] = [
    { id: null, label: 'All' },
    ...ACTIVITY_CATEGORY_OPTIONS.map((opt) => ({ id: opt.id, label: opt.label })),
  ];
</script>

<div
  data-testid="classroom-photo-activities-view"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
>
  {#if photosStore.errorMessage}
    <div
      role="alert"
      class="mx-5 mt-3 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs text-rose-800"
    >
      <span>{photosStore.errorMessage}</span>
      <button
        type="button"
        onclick={() => photosStore.clearError()}
        class="font-semibold text-rose-700 hover:text-rose-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  {#if photosStore.isLoading && !photosStore.hasLoaded}
    <div class="flex flex-1 items-center justify-center text-sm text-slate-500">
      Loading Photo Activities…
    </div>
  {:else if photosStore.semesters.length === 0}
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
          Photo Activities and Semester Photo Reports are organized quietly by Semester. You can
          edit or add future Semesters anytime under <strong>Manage Class → Semesters</strong>.
        </p>

        <form onsubmit={handleFirstRunSemesterCreate} class="mt-4 space-y-3.5">
          <div>
            <label
              for="first-run-semester-name"
              class="block text-xs font-semibold text-slate-700"
            >
              Semester name
            </label>
            <input
              id="first-run-semester-name"
              type="text"
              required
              bind:value={setupSemesterName}
              class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label
                for="first-run-semester-start"
                class="block text-xs font-semibold text-slate-700"
              >
                Start date <span class="font-normal text-slate-400">(optional)</span>
              </label>
              <input
                id="first-run-semester-start"
                type="date"
                bind:value={setupSemesterStart}
                class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-1.5 text-xs text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
              />
            </div>
            <div>
              <label
                for="first-run-semester-end"
                class="block text-xs font-semibold text-slate-700"
              >
                End date <span class="font-normal text-slate-400">(optional)</span>
              </label>
              <input
                id="first-run-semester-end"
                type="date"
                bind:value={setupSemesterEnd}
                class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-1.5 text-xs text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
              />
            </div>
          </div>

          <button
            type="submit"
            disabled={photosStore.isMutating}
            class="w-full rounded-xl bg-slate-900 px-4 py-2.5 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60"
          >
            {photosStore.isMutating ? 'Creating…' : 'Create Semester & Continue'}
          </button>
        </form>
      </div>
    </div>
  {:else if !photosStore.activeSemester}
    <!-- All semesters archived -->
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
  {:else if photosStore.viewingUnassigned}
    <UnassignedPhotosView />
  {:else if photosStore.activeActivityId}
    <PhotoActivityWorkspaceView />
  {:else}
    <!-- Photo Activities list view -->
    <div
      class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50/70 px-5 py-2.5"
    >
      <div class="flex flex-wrap items-center gap-2">
        <!-- Category filter pills -->
        <div
          role="group"
          aria-label="Filter activities by category"
          class="inline-flex items-center rounded-lg bg-slate-200/70 p-0.5"
        >
          {#each CATEGORY_PILLS as pill (pill.label)}
            {@const active = photosStore.categoryFilter === pill.id}
            <button
              type="button"
              aria-pressed={active}
              onclick={() => photosStore.setCategoryFilter(pill.id)}
              class="rounded-md px-2.5 py-1 text-xs font-semibold transition {active
                ? 'bg-white text-slate-900 shadow-2xs'
                : 'text-slate-600 hover:text-slate-900'}"
            >
              {pill.label}
            </button>
          {/each}
        </div>

        <!-- Subtle Semester switcher whenever >1 Semester exists (including archived) -->
        {#if photosStore.hasMultipleSemesters}
          <select
            aria-label="Active Semester"
            data-testid="semester-switcher"
            value={photosStore.activeSemester.id}
            onchange={handleSemesterSelectChange}
            class="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-700 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          >
            {#each photosStore.semesters as sem (sem.id)}
              <option value={sem.id}>
                {sem.archived ? `${sem.name} (Archived)` : sem.name}
              </option>
            {/each}
            <option value="__manage_semesters__">Manage Semesters…</option>
          </select>
        {/if}
      </div>

      <div class="flex items-center gap-2">
        <button
          type="button"
          data-testid="import-unassigned-photos-button"
          disabled={photosStore.isMutating}
          onclick={() => void photosStore.pickAndImportPhotos(null)}
          class="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-60"
        >
          <Upload class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
          <span>Import Unassigned</span>
        </button>

        <button
          type="button"
          data-testid="new-photo-activity-button"
          onclick={() => (showCreateActivityModal = true)}
          class="inline-flex h-8 items-center gap-1.5 rounded-lg bg-slate-900 px-3 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800"
        >
          <Plus class="h-3.5 w-3.5" aria-hidden="true" />
          <span>New Activity</span>
        </button>
      </div>
    </div>

    <div class="flex-1 space-y-5 overflow-y-auto p-5">
      <!-- Unassigned (N) bucket surfaced ONLY when N > 0 -->
      {#if photosStore.unassignedCount > 0}
        <button
          type="button"
          data-testid="unassigned-bucket-banner"
          onclick={() => photosStore.openUnassigned()}
          class="flex w-full items-center justify-between gap-3 rounded-2xl border border-amber-200 bg-amber-50/80 px-4 py-3 text-left transition hover:border-amber-300 hover:bg-amber-50"
        >
          <div class="flex items-center gap-3">
            <span
              class="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-amber-100 text-amber-800"
            >
              <Inbox class="h-4 w-4" aria-hidden="true" />
            </span>
            <div>
              <div class="text-sm font-semibold text-amber-950">
                Unassigned ({photosStore.unassignedCount})
              </div>
              <p class="text-xs text-amber-800/90">
                File these photos into an existing or new Photo Activity, or clean them up.
              </p>
            </div>
          </div>
          <ChevronRight class="h-4 w-4 shrink-0 text-amber-700" aria-hidden="true" />
        </button>
      {/if}

      {#if photosStore.activities.length === 0}
        <div
          class="mx-auto mt-8 max-w-md rounded-2xl border border-dashed border-slate-300 bg-white p-8 text-center"
        >
          <div
            class="mx-auto flex h-11 w-11 items-center justify-center rounded-xl bg-slate-100 text-slate-500"
          >
            <Camera class="h-5 w-5" aria-hidden="true" />
          </div>
          <h2 class="mt-3 text-sm font-semibold text-slate-900">
            {photosStore.categoryFilter
              ? `No ${getActivityCategoryOption(photosStore.categoryFilter)?.label ?? ''} Photo Activities yet`
              : 'No Photo Activities yet'}
          </h2>
          <p class="mt-1 text-xs text-slate-500">
            Create a Photo Activity to import classroom photos, spot missing children, and pick a
            shared album for parents.
          </p>
          <button
            type="button"
            onclick={() => (showCreateActivityModal = true)}
            class="mt-4 inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-slate-800"
          >
            <Plus class="h-3.5 w-3.5" aria-hidden="true" />
            <span>New Activity</span>
          </button>
        </div>
      {:else}
        <div
          data-testid="photo-activities-grid"
          class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3"
        >
          {#each photosStore.activities as item (item.activity.id)}
            {@const coverRelativePath =
              item.activity.coverRelativePath ?? item.fallbackCoverRelativePath}
            {@const coverUrl = photosStore.resolveMediaUrl(coverRelativePath)}
            {@const catOpt = getActivityCategoryOption(item.activity.category)}
            <button
              type="button"
              data-testid="photo-activity-card-{item.activity.id}"
              onclick={() => void photosStore.openActivity(item.activity.id)}
              class="group flex flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white text-left shadow-2xs transition hover:border-slate-300 hover:shadow-sm"
            >
              <div class="relative aspect-16/9 w-full overflow-hidden bg-slate-100">
                {#if coverUrl}
                  <CachedPhotoImage
                    relativePath={coverRelativePath}
                    fallbackUrl={coverUrl}
                    alt="{item.activity.name} cover"
                    bucket="inspector"
                    imgClass="h-full w-full object-cover transition duration-200 group-hover:scale-[1.02]"
                  />
                {:else}
                  <div class="flex h-full items-center justify-center text-slate-300">
                    <ImageOff class="h-6 w-6" aria-hidden="true" />
                  </div>
                {/if}
                {#if catOpt}
                  <span
                    class="absolute top-2.5 left-2.5 inline-flex items-center rounded-full border px-2 py-0.5 text-[10px] font-semibold shadow-2xs {catOpt.badgeClass}"
                  >
                    {catOpt.label}
                  </span>
                {/if}
              </div>

              <div class="flex flex-1 flex-col justify-between gap-2 p-3.5">
                <div>
                  <h3 class="truncate text-sm font-semibold text-slate-900">
                    {item.activity.name}
                  </h3>
                  <p class="mt-0.5 text-[11px] text-slate-500 tabular-nums">
                    {item.activity.activityDate} · {item.photoCount} photo{item.photoCount === 1
                      ? ''
                      : 's'}
                  </p>
                </div>

                <div class="flex items-center justify-between gap-2 text-xs">
                  <span
                    class="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums {item.missingCount ===
                    0
                      ? 'bg-emerald-50 text-emerald-700'
                      : 'bg-amber-50 text-amber-800'}"
                  >
                    {item.photographedCount} / {item.rosteredCount} photographed
                  </span>
                  {#if item.missingCount > 0}
                    <span class="text-[11px] font-medium text-amber-700 tabular-nums">
                      {item.missingCount} missing
                    </span>
                  {/if}
                </div>
              </div>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    {#if showCreateActivityModal && classroom.activeClass}
      <PhotoActivityFormModal
        mode="create"
        classId={classroom.activeClass.id}
        semesterId={photosStore.activeSemester.id}
        onCreated={(created) => photosStore.openActivity(created.id)}
        onClose={() => (showCreateActivityModal = false)}
      />
    {/if}
  {/if}
</div>
