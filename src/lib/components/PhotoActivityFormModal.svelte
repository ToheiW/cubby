<script lang="ts">
  import { ImagePlus, Trash2, X } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ActivityCategory, ActivityRosterEntry, PhotoActivity } from '$lib/types';
  import { ACTIVITY_CATEGORY_OPTIONS } from '$lib/types/classroomCatalog';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { getTodayIsoDate } from '$lib/utils/timetableDate';
  import CachedPhotoImage from './CachedPhotoImage.svelte';

  interface Props {
    mode: 'create' | 'edit';
    activity?: PhotoActivity | null;
    fallbackCoverRelativePath?: string | null;
    initialRoster?: ActivityRosterEntry[];
    semesterId: string;
    classId: string;
    onCreated?: (activity: PhotoActivity) => void | Promise<void>;
    onSaved?: (activity: PhotoActivity) => void | Promise<void>;
    onClose: () => void;
  }

  let {
    mode,
    activity = null,
    fallbackCoverRelativePath = null,
    initialRoster = [],
    semesterId,
    classId,
    onCreated,
    onSaved,
    onClose,
  }: Props = $props();

  const classroom = useClassroomStore();

  let name = $state(untrack(() => activity?.name ?? ''));
  let activityDate = $state(untrack(() => activity?.activityDate ?? getTodayIsoDate()));
  let category = $state<ActivityCategory | ''>(untrack(() => activity?.category ?? ''));
  let description = $state(untrack(() => activity?.description ?? ''));
  let selectedRosterIds = $state<string[]>(
    untrack(() => initialRoster.map((entry) => entry.studentId))
  );
  let formError = $state<string | null>(null);

  const explicitCoverUrl = $derived(
    activity?.coverRelativePath
      ? classroom.photos.resolveMediaUrl(activity.coverRelativePath)
      : ''
  );
  const fallbackCoverUrl = $derived(
    !explicitCoverUrl && fallbackCoverRelativePath
      ? classroom.photos.resolveMediaUrl(fallbackCoverRelativePath)
      : ''
  );
  const coverRelativePath = $derived(
    explicitCoverUrl ? activity?.coverRelativePath ?? null : fallbackCoverRelativePath
  );
  const coverUrl = $derived(explicitCoverUrl || fallbackCoverUrl);

  // Include all active students plus any archived student already on the activity roster
  const selectableStudents = $derived.by(() => {
    const rosterSet = new Set(selectedRosterIds);
    return classroom.students.filter((s) => s.active || rosterSet.has(s.id));
  });

  function toggleRosterStudent(studentId: string) {
    if (selectedRosterIds.includes(studentId)) {
      selectedRosterIds = selectedRosterIds.filter((id) => id !== studentId);
    } else {
      selectedRosterIds = [...selectedRosterIds, studentId];
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !classroom.photos.isMutating) {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }

  async function handleUploadCover() {
    if (!activity) {
      return;
    }
    formError = null;
    const updated = await classroom.photos.setCoverFromPicker(activity.id);
    if (!updated && classroom.photos.errorMessage) {
      formError = classroom.photos.errorMessage;
      classroom.photos.clearError();
    }
  }

  async function handleClearCover() {
    if (!activity) {
      return;
    }
    formError = null;
    const updated = await classroom.photos.clearCover(activity.id);
    if (!updated && classroom.photos.errorMessage) {
      formError = classroom.photos.errorMessage;
      classroom.photos.clearError();
    }
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    formError = null;

    const trimmedName = name.trim();
    if (!trimmedName) {
      formError = 'Activity name is required.';
      return;
    }

    const chosenCategory: ActivityCategory | null = category === '' ? null : category;
    const trimmedDescription = description.trim();

    if (mode === 'create') {
      const created = await classroom.photos.createActivity({
        classId,
        semesterId,
        name: trimmedName,
        activityDate,
        description: trimmedDescription || null,
        category: chosenCategory,
      });
      if (created) {
        await onCreated?.(created);
        onClose();
      } else if (classroom.photos.errorMessage) {
        formError = classroom.photos.errorMessage;
        classroom.photos.clearError();
      }
      return;
    }

    if (!activity) {
      return;
    }

    const updated = await classroom.photos.updateActivity({
      id: activity.id,
      name: trimmedName,
      activityDate,
      description: trimmedDescription || null,
      clearDescription: trimmedDescription.length === 0,
      category: chosenCategory,
      clearCategory: chosenCategory === null,
    });
    if (!updated) {
      if (classroom.photos.errorMessage) {
        formError = classroom.photos.errorMessage;
        classroom.photos.clearError();
      }
      return;
    }

    if (initialRoster.length > 0 || selectedRosterIds.length > 0) {
      const prevIds = new Set(initialRoster.map((r) => r.studentId));
      const changed =
        prevIds.size !== selectedRosterIds.length ||
        selectedRosterIds.some((id) => !prevIds.has(id));
      if (changed) {
        const updatedRoster = await classroom.photos.updateRoster(activity.id, selectedRosterIds);
        if (!updatedRoster) {
          if (classroom.photos.errorMessage) {
            formError = classroom.photos.errorMessage;
            classroom.photos.clearError();
          }
          return;
        }
      }
    }

    await onSaved?.(updated);
    onClose();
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
    aria-labelledby="photo-activity-modal-title"
    data-testid="photo-activity-form-modal"
    tabindex="-1"
    class="lv-modal-enter flex max-h-[88vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <div class="flex items-center justify-between gap-2 border-b border-slate-200 px-5 py-3.5">
      <h2 id="photo-activity-modal-title" class="text-base font-semibold text-slate-900">
        {mode === 'create' ? 'New Photo Activity' : 'Edit Photo Activity'}
      </h2>
      <button
        type="button"
        aria-label="Close"
        disabled={classroom.photos.isMutating}
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 disabled:opacity-50"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <form onsubmit={handleSubmit} class="flex min-h-0 flex-1 flex-col">
      <div class="flex-1 space-y-4 overflow-y-auto p-5">
        {#if formError}
          <div
            role="alert"
            class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-700"
          >
            {formError}
          </div>
        {/if}

        <div>
          <label for="photo-activity-name" class="block text-xs font-semibold text-slate-700">
            Activity name
          </label>
          <input
            id="photo-activity-name"
            data-autofocus
            type="text"
            required
            placeholder="e.g. Autumn Leaf Rubbings"
            bind:value={name}
            class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          />
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label for="photo-activity-date" class="block text-xs font-semibold text-slate-700">
              Date
            </label>
            <input
              id="photo-activity-date"
              type="date"
              required
              bind:value={activityDate}
              class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>

          <div>
            <label
              for="photo-activity-category"
              class="block text-xs font-semibold text-slate-700"
            >
              Category <span class="font-normal text-slate-400">(optional)</span>
            </label>
            <select
              id="photo-activity-category"
              bind:value={category}
              class="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            >
              <option value="">Uncategorised</option>
              {#each ACTIVITY_CATEGORY_OPTIONS as opt (opt.id)}
                <option value={opt.id}>{opt.label}</option>
              {/each}
            </select>
          </div>
        </div>

        <div>
          <label
            for="photo-activity-description"
            class="block text-xs font-semibold text-slate-700"
          >
            Notes <span class="font-normal text-slate-400">(optional)</span>
          </label>
          <textarea
            id="photo-activity-description"
            rows="2"
            placeholder="Optional activity note…"
            bind:value={description}
            class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          ></textarea>
        </div>

        {#if mode === 'edit' && activity}
          <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5">
            <div class="flex items-center justify-between gap-2">
              <span class="text-xs font-semibold text-slate-700">Cover Photo</span>
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  disabled={classroom.photos.isMutating}
                  onclick={() => void handleUploadCover()}
                  class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50"
                >
                  <ImagePlus class="h-3.5 w-3.5" aria-hidden="true" />
                  <span>{explicitCoverUrl ? 'Replace Cover…' : 'Choose Cover…'}</span>
                </button>
                {#if explicitCoverUrl}
                  <button
                    type="button"
                    disabled={classroom.photos.isMutating}
                    onclick={() => void handleClearCover()}
                    class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-rose-600 hover:bg-rose-50 disabled:opacity-50"
                  >
                    <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
                    <span>Clear</span>
                  </button>
                {/if}
              </div>
            </div>
            {#if coverUrl}
              <CachedPhotoImage
                relativePath={coverRelativePath}
                fallbackUrl={coverUrl}
                alt="{activity.name} cover"
                bucket="inspector"
                eager
                containerClass="mt-2.5 h-28 w-full overflow-hidden rounded-lg bg-slate-100"
                imgClass="h-full w-full object-cover"
              />
              {#if !explicitCoverUrl}
                <p class="mt-1.5 text-[11px] text-slate-500">
                  Using the first photo from this Activity as its cover. Choose a cover or set any
                  photo inside this Activity to override.
                </p>
              {/if}
            {:else}
              <p class="mt-1.5 text-[11px] text-slate-500">
                No cover set yet. Once you add photos, the first photo will be used automatically,
                or you can set any photo inside this Activity as its cover.
              </p>
            {/if}
          </div>

          {#if selectableStudents.length > 0}
            <div>
              <div class="flex items-center justify-between">
                <span class="text-xs font-semibold text-slate-700">Activity Roster Snapshot</span>
                <span class="text-[11px] text-slate-500 tabular-nums">
                  {selectedRosterIds.length} selected
                </span>
              </div>
              <p class="mt-0.5 text-[11px] text-slate-500">
                Existing manual counts are preserved for kept Students. Newly checked Students start
                at 0.
              </p>
              <div
                data-testid="edit-activity-roster-list"
                class="mt-2 grid max-h-44 grid-cols-2 gap-1.5 overflow-y-auto rounded-xl border border-slate-200 bg-slate-50/50 p-2.5"
              >
                {#each selectableStudents as student (student.id)}
                  {@const checked = selectedRosterIds.includes(student.id)}
                  <label
                    class="flex cursor-pointer items-center gap-2 rounded-lg border px-2.5 py-1.5 text-xs transition {checked
                      ? 'border-emerald-200 bg-white font-medium text-slate-900'
                      : 'border-transparent text-slate-500 hover:bg-white/70'}"
                  >
                    <input
                      type="checkbox"
                      {checked}
                      onchange={() => toggleRosterStudent(student.id)}
                      class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600"
                    />
                    <span class="truncate">{student.shortName}</span>
                  </label>
                {/each}
              </div>
            </div>
          {/if}
        {:else}
          <p class="text-[11px] text-slate-500">
            All active Students ({classroom.activeStudents.length}) will be automatically
            snapshotted into this Activity Roster at 0 photos.
          </p>
        {/if}
      </div>

      <div class="flex items-center justify-end gap-2 border-t border-slate-200 px-5 py-3.5">
        <button
          type="button"
          disabled={classroom.photos.isMutating}
          onclick={onClose}
          class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={classroom.photos.isMutating}
          class="rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60"
        >
          {mode === 'create' ? 'Create Activity' : 'Save Changes'}
        </button>
      </div>
    </form>
  </div>
</div>
