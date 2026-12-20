<script lang="ts">
  import { Archive, Check, CheckCircle2, Maximize2, Star } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ClassroomPhoto, Student } from '$lib/types';
  import { isAvailablePhotoState, isPrunedPhotoState } from '$lib/utils/classroomStorageDisplay';
  import { formatCompanionNamesLabel } from '$lib/utils/parentAlbumRows';
  import CachedPhotoImage from './CachedPhotoImage.svelte';
  import StudentAvatar from './StudentAvatar.svelte';

  const classroom = useClassroomStore();
  const photosStore = classroom.photos;
  const parentPicker = photosStore.parentPicker;

  const grouped = $derived(parentPicker.parentGroupedRows);
  const untaggedPickedCount = $derived(
    grouped.untaggedPhotos.reduce(
      (count, photo) => count + (parentPicker.parentSelectedPhotoIdSet.has(photo.id) ? 1 : 0),
      0
    )
  );
  const untaggedStudentNames = $derived(
    grouped.untaggedStudents.map((student) => student.shortName).join(', ')
  );
</script>

{#snippet photoTile(
  photo: ClassroomPhoto,
  rowStudent: Student | null,
  tileSizeClass: string,
  tileTestId: string
)}
  {@const isPruned = isPrunedPhotoState(photo.fileState)}
  {@const isAvailable = isAvailablePhotoState(photo.fileState)}
  {@const imgUrl = isAvailable ? classroom.resolveMediaUrl(photo.relativePath) : ''}
  {@const tags = photosStore.tagsByPhotoId.get(photo.id) ?? []}
  {@const isPicked = parentPicker.parentSelectedPhotoIdSet.has(photo.id)}
  {@const isStarredAny = (photosStore.reportSelectionsByPhotoId.get(photo.id)?.size ?? 0) > 0}
  {@const companionLabel = rowStudent
    ? formatCompanionNamesLabel(tags, rowStudent.id, classroom.studentById)
    : null}
  {@const ariaLabel = [
    rowStudent ? `${rowStudent.shortName}: ${photo.originalFilename}` : photo.originalFilename,
    companionLabel,
    !isAvailable ? 'Archived externally' : isPicked ? 'selected for parents' : 'not selected',
  ]
    .filter(Boolean)
    .join(', ')}

  <div
    data-testid={tileTestId}
    data-photo-id={photo.id}
    data-picked={isPicked ? 'true' : 'false'}
    class="group/tile relative shrink-0 overflow-hidden rounded-xl border bg-slate-100 transition {tileSizeClass} {isPicked
      ? 'border-emerald-500 ring-2 ring-emerald-500/40'
      : 'border-slate-200 hover:border-slate-300'} {!isAvailable ? 'opacity-55' : ''}"
  >
    <button
      type="button"
      disabled={!isAvailable}
      aria-label={ariaLabel}
      aria-pressed={isAvailable ? isPicked : undefined}
      title={!isAvailable ? 'Unavailable because photo is archived externally' : photo.originalFilename}
      onclick={() => parentPicker.toggleParentPhotoPick(photo.id)}
      class="relative block h-full w-full text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-inset disabled:cursor-not-allowed"
    >
      {#if isPruned}
        <div
          data-testid="photo-pruned-placeholder-{photo.id}"
          class="flex h-full flex-col items-center justify-center gap-1.5 bg-slate-100/90 px-2 text-center text-slate-500"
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
          imgClass="h-full w-full object-cover transition duration-200 group-hover/tile:scale-[1.03]"
        />
      {:else}
        <div class="flex h-full items-center justify-center text-xs text-slate-400">
          No preview
        </div>
      {/if}

      {#if isStarredAny}
        <span
          title="Selected for Semester Report"
          class="absolute top-2 left-2 flex h-5 w-5 items-center justify-center rounded-full bg-slate-900/65 text-amber-400 shadow-xs"
        >
          <Star class="h-3 w-3 fill-amber-400" aria-hidden="true" />
        </span>
      {/if}

      {#if isAvailable}
        <span
          data-testid="parent-pick-checkbox-{photo.id}"
          class="absolute top-2 right-2 flex h-5 w-5 items-center justify-center rounded-full border text-white shadow-xs transition {isPicked
            ? 'border-emerald-600 bg-emerald-600'
            : 'border-white/90 bg-slate-900/45 group-hover/tile:bg-slate-900/65'}"
        >
          {#if isPicked}
            <Check class="h-3 w-3 stroke-[2.5]" aria-hidden="true" />
          {/if}
        </span>
      {/if}

      {#if companionLabel}
        <span
          data-testid="parent-row-companion-badge-{rowStudent?.id}-{photo.id}"
          class="absolute bottom-2 left-2 max-w-[calc(100%-2.75rem)] truncate rounded-full bg-slate-900/75 px-2 py-0.5 text-[10px] font-semibold text-white backdrop-blur-[2px]"
        >
          {companionLabel}
        </span>
      {/if}
    </button>

    <button
      type="button"
      aria-label="Inspect {photo.originalFilename}"
      title="Inspect photo"
      onclick={() => photosStore.openLightbox(photo.id)}
      class="absolute right-1.5 bottom-1.5 flex h-6 w-6 items-center justify-center rounded-full bg-slate-900/65 text-white opacity-0 shadow-xs transition hover:bg-slate-900/85 focus-visible:opacity-100 group-hover/tile:opacity-100"
    >
      <Maximize2 class="h-3 w-3" aria-hidden="true" />
    </button>
  </div>
{/snippet}

<div data-testid="parent-pick-rows-view" class="flex flex-col gap-3.5">
  {#if !parentPicker.parentUncoveredOnly && grouped.untaggedPhotos.length > 0}
    <section
      data-testid="parent-untagged-photos-row"
      class="rounded-2xl border border-amber-300/90 bg-amber-50/35 p-3.5 shadow-2xs"
    >
      <div class="mb-2.5 flex items-center justify-between gap-3">
        <div class="min-w-0">
          <div class="flex items-center gap-2">
            <h3 class="text-sm font-semibold text-amber-950">Untagged Photos</h3>
            <span
              class="inline-flex shrink-0 items-center rounded-full bg-amber-500 px-2 py-0.5 text-[10px] font-bold text-white tabular-nums"
            >
              {grouped.untaggedPhotos.length} untagged
            </span>
          </div>
          <p class="text-[11px] text-amber-900/80 tabular-nums">
            {grouped.untaggedPhotos.length} photo{grouped.untaggedPhotos.length === 1 ? '' : 's'}
            with no student tagged yet — check in case someone was missed
          </p>
        </div>

        {#if untaggedPickedCount > 0}
          <span
            class="inline-flex shrink-0 items-center gap-1 rounded-full bg-emerald-100 px-2.5 py-0.5 text-[11px] font-semibold text-emerald-800 tabular-nums"
          >
            <Check class="h-3 w-3" aria-hidden="true" />
            <span>{untaggedPickedCount} picked</span>
          </span>
        {/if}
      </div>

      <div class="flex gap-2.5 overflow-x-auto pb-1">
        {#each grouped.untaggedPhotos as photo (photo.id)}
          {@render photoTile(
            photo,
            null,
            'h-32 w-32',
            `parent-untagged-photo-tile-${photo.id}`
          )}
        {/each}
      </div>
    </section>
  {/if}

  {#if parentPicker.parentUncoveredOnly && grouped.studentRows.length === 0}
    <div
      data-testid="parent-all-covered-card"
      class="mx-auto mt-6 flex max-w-md flex-col items-center rounded-2xl border border-emerald-200 bg-white p-7 text-center shadow-2xs"
    >
      <CheckCircle2 class="h-8 w-8 text-emerald-600" aria-hidden="true" />
      <h3 class="mt-2.5 text-sm font-semibold text-slate-900">All Tagged Students Covered</h3>
      <p class="mt-1 text-xs text-slate-500">
        Every student with tagged photos is included in your
        {parentPicker.parentSelectedPhotoIds.length} picked photo{parentPicker.parentSelectedPhotoIds
          .length === 1
          ? ''
          : 's'}.
      </p>
      <button
        type="button"
        data-testid="parent-show-all-rows-button"
        onclick={() => parentPicker.setParentUncoveredOnly(false)}
        class="mt-4 inline-flex items-center rounded-xl border border-emerald-200 bg-emerald-50 px-3.5 py-1.5 text-xs font-semibold text-emerald-800 transition hover:bg-emerald-100"
      >
        Show All Student Rows
      </button>
    </div>
  {:else}
    {#each grouped.studentRows as row (row.studentId)}
      <section
        id="parent-row-{row.studentId}"
        data-testid="parent-student-row-{row.studentId}"
        data-covered={row.isCovered ? 'true' : 'false'}
        class="scroll-mt-3 rounded-2xl border bg-white p-3.5 shadow-2xs transition {row.isCovered
          ? 'border-slate-200'
          : 'border-amber-300/80'}"
      >
        <div class="mb-2.5 flex items-center justify-between gap-3">
          <div class="flex min-w-0 items-center gap-2.5">
            <StudentAvatar student={row.student} size="sm" />
            <div class="min-w-0">
              <h3 class="truncate text-sm font-semibold text-slate-900">{row.student.fullName}</h3>
              <p class="text-[11px] text-slate-500 tabular-nums">
                {row.photos.length} tagged photo{row.photos.length === 1 ? '' : 's'}
              </p>
            </div>
          </div>

          {#if row.isCovered}
            <span
              data-testid="parent-row-covered-badge-{row.studentId}"
              class="inline-flex shrink-0 items-center gap-1 rounded-full bg-emerald-100 px-2.5 py-0.5 text-[11px] font-semibold text-emerald-800 tabular-nums"
            >
              <Check class="h-3 w-3" aria-hidden="true" />
              <span>{row.pickedCount} picked</span>
            </span>
          {:else}
            <span
              data-testid="parent-row-need-badge-{row.studentId}"
              class="inline-flex shrink-0 items-center rounded-full bg-amber-100 px-2.5 py-0.5 text-[11px] font-semibold text-amber-900"
            >
              Need
            </span>
          {/if}
        </div>

        <div class="flex gap-2.5 overflow-x-auto pb-1">
          {#each row.photos as photo (photo.id)}
            {@render photoTile(
              photo,
              row.student,
              'h-36 w-36',
              `parent-row-photo-tile-${row.studentId}-${photo.id}`
            )}
          {/each}
        </div>
      </section>
    {/each}
  {/if}

  {#if grouped.untaggedStudents.length > 0}
    <p
      data-testid="parent-untagged-students-note"
      class="px-1 pb-2 text-xs text-slate-500"
    >
      {grouped.untaggedStudents.length} student{grouped.untaggedStudents.length === 1 ? '' : 's'}
      {grouped.untaggedStudents.length === 1 ? 'has' : 'have'} no tagged photos yet ({untaggedStudentNames}).
    </p>
  {/if}
</div>
