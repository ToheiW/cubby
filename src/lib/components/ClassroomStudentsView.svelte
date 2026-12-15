<script lang="ts">
  import { MoreHorizontal, Plus, Search, UserPlus, X } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import {
    CLASSROOM_COLORS,
    DEFAULT_STUDENT_AVATAR_COLOR,
    parseAliasesInput,
    suggestShortName,
  } from '$lib/types/classroomCatalog';
  import { focusTrap } from '$lib/utils/focusTrap';
  import StudentAvatar from './StudentAvatar.svelte';

  const classroom = useClassroomStore();

  let addModalOpen = $state(false);
  let newFullName = $state('');
  let newShortName = $state('');
  let newShortNameTouched = $state(false);
  let newAliases = $state('');
  let newPronouns = $state('');
  let newAvatarColor = $state(DEFAULT_STUDENT_AVATAR_COLOR);
  let addError = $state<string | null>(null);

  const radarTarget = $derived(classroom.activeClass?.coverageRadarTarget ?? 3);

  function openAddStudentModal() {
    newFullName = '';
    newShortName = '';
    newShortNameTouched = false;
    newAliases = '';
    newPronouns = '';
    newAvatarColor =
      CLASSROOM_COLORS[classroom.students.length % CLASSROOM_COLORS.length].id;
    addError = null;
    addModalOpen = true;
  }

  function closeAddStudentModal() {
    addModalOpen = false;
    addError = null;
  }

  function handleFullNameInput(value: string) {
    newFullName = value;
    if (!newShortNameTouched) {
      newShortName = suggestShortName(value);
    }
  }

  function handleShortNameInput(value: string) {
    newShortName = value;
    newShortNameTouched = value.trim().length > 0;
  }

  async function handleAddStudentSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!classroom.activeClass) {
      return;
    }
    addError = null;
    const fullName = newFullName.trim();
    const shortName = newShortName.trim();
    if (!fullName || !shortName) {
      addError = 'Full name and @short name are required.';
      return;
    }

    const created = await classroom.createStudent({
      classId: classroom.activeClass.id,
      fullName,
      shortName,
      aliases: parseAliasesInput(newAliases),
      pronouns: newPronouns.trim() || null,
      avatarColor: newAvatarColor,
    });

    if (created) {
      closeAddStudentModal();
    } else if (classroom.errorMessage) {
      addError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  function handleAddModalKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !classroom.isMutating) {
      event.preventDefault();
      event.stopPropagation();
      closeAddStudentModal();
    }
  }

  function handleSearchKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && classroom.studentSearchQuery.length > 0) {
      event.preventDefault();
      classroom.setStudentSearchQuery('');
    }
  }
</script>

<div
  data-testid="classroom-students-view"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
>
  <!-- Students toolbar -->
  <div
    class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50/70 px-5 py-2.5"
  >
    <div class="flex min-w-0 flex-wrap items-center gap-2">
      <div class="relative w-56 sm:w-64">
        <Search
          class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-slate-400"
          aria-hidden="true"
        />
        <input
          type="search"
          aria-label="Filter Students"
          placeholder="Filter by name, @short, alias…"
          value={classroom.studentSearchQuery}
          oninput={(e) =>
            classroom.setStudentSearchQuery((e.currentTarget as HTMLInputElement).value)}
          onkeydown={handleSearchKeydown}
          class="h-8 w-full rounded-lg border border-slate-200 bg-white pr-7 pl-8 text-xs text-slate-800 placeholder:text-slate-400 transition focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
        {#if classroom.studentSearchQuery.length > 0}
          <button
            type="button"
            aria-label="Clear student filter"
            onclick={() => classroom.setStudentSearchQuery('')}
            class="absolute top-1/2 right-1.5 flex h-5 w-5 -translate-y-1/2 items-center justify-center rounded text-slate-400 hover:bg-slate-200/70 hover:text-slate-700"
          >
            <X class="h-3 w-3" />
          </button>
        {/if}
      </div>

      <label
        class="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-600 transition hover:bg-slate-50 select-none"
      >
        <input
          type="checkbox"
          checked={classroom.showArchivedStudents}
          onchange={(e) =>
            classroom.setShowArchivedStudents((e.currentTarget as HTMLInputElement).checked)}
          class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600"
        />
        <span>
          Show archived{#if classroom.archivedStudents.length > 0}
            ({classroom.archivedStudents.length}){/if}
        </span>
      </label>
    </div>

    <div class="flex shrink-0 items-center gap-2">
      <button
        type="button"
        data-testid="manage-class-button"
        onclick={() => classroom.openManageClass('classSettings')}
        class="inline-flex h-8 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-medium text-slate-600 transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900"
      >
        <span>Manage Class</span>
        <MoreHorizontal class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
      </button>

      <button
        type="button"
        data-testid="add-student-button"
        onclick={openAddStudentModal}
        class="inline-flex h-8 items-center gap-1.5 rounded-lg bg-slate-900 px-3 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800"
      >
        <Plus class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Add Student</span>
      </button>
    </div>
  </div>

  <!-- Roster list -->
  <div class="flex-1 overflow-y-auto p-5">
    {#if classroom.visibleStudents.length === 0}
      <div
        class="mx-auto mt-8 max-w-md rounded-2xl border border-dashed border-slate-300 bg-white p-8 text-center"
      >
        <div
          class="mx-auto flex h-11 w-11 items-center justify-center rounded-xl bg-slate-100 text-slate-500"
        >
          <UserPlus class="h-5 w-5" aria-hidden="true" />
        </div>
        {#if classroom.studentSearchQuery.trim().length > 0}
          <h2 class="mt-3 text-sm font-semibold text-slate-900">No matching Students</h2>
          <p class="mt-1 text-xs text-slate-500">
            No Students matched “{classroom.studentSearchQuery.trim()}”.
          </p>
        {:else}
          <h2 class="mt-3 text-sm font-semibold text-slate-900">No Students yet</h2>
          <p class="mt-1 text-xs text-slate-500">
            Add your first Student to start logging Observations and tracking Coverage Radar.
          </p>
          <button
            type="button"
            onclick={openAddStudentModal}
            class="mt-4 inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-slate-800"
          >
            <Plus class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Add Student</span>
          </button>
        {/if}
      </div>
    {:else}
      <div class="overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xs">
        <table class="w-full border-collapse text-left">
          <thead>
            <tr
              class="border-b border-slate-100 bg-slate-50/70 text-[11px] font-semibold uppercase tracking-wider text-slate-500"
            >
              <th class="px-4 py-2.5">Student</th>
              <th class="px-3 py-2.5">@Short</th>
              <th class="hidden px-3 py-2.5 sm:table-cell">Aliases</th>
              <th class="hidden px-3 py-2.5 md:table-cell">Pronouns</th>
              <th class="hidden px-3 py-2.5 lg:table-cell">Face Matching</th>
              <th class="px-4 py-2.5 text-right">Window Notes</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-slate-100 text-sm">
            {#each classroom.visibleStudents as student (student.id)}
              {@const windowEntry = classroom.windowCountByStudentId.get(student.id)}
              {@const obsCount = windowEntry?.observationCount ?? 0}
              {@const faceRefCount = classroom.faceRefCountByStudentId.get(student.id) ?? 0}
              {@const isSelected = classroom.inspectedStudentId === student.id}
              <tr
                data-testid="student-row-{student.id}"
                onclick={() => void classroom.openStudentInspector(student.id)}
                class="group cursor-pointer transition {isSelected
                  ? 'bg-emerald-50/60'
                  : 'hover:bg-slate-50/80'} {!student.active ? 'opacity-70' : ''}"
              >
                <td class="px-4 py-2.5">
                  <button
                    type="button"
                    onclick={(e) => {
                      e.stopPropagation();
                      void classroom.openStudentInspector(student.id);
                    }}
                    class="flex w-full items-center gap-3 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 rounded-lg"
                  >
                    <StudentAvatar {student} size="md" />
                    <div class="min-w-0">
                      <div class="flex items-center gap-2">
                        <span class="truncate font-medium text-slate-900">
                          {student.fullName}
                        </span>
                        {#if !student.active}
                          <span
                            class="inline-flex shrink-0 items-center rounded-full bg-slate-200 px-2 py-0.5 text-[10px] font-semibold text-slate-600"
                          >
                            Archived
                          </span>
                        {/if}
                      </div>
                    </div>
                  </button>
                </td>
                <td class="px-3 py-2.5">
                  <span class="font-mono text-xs font-medium text-slate-600">
                    @{student.shortName}
                  </span>
                </td>
                <td class="hidden px-3 py-2.5 text-xs text-slate-500 sm:table-cell">
                  {#if student.aliases.length > 0}
                    <div class="flex flex-wrap gap-1">
                      {#each student.aliases as alias (alias)}
                        <span
                          class="rounded-md bg-slate-100 px-1.5 py-0.5 text-[11px] text-slate-600"
                        >
                          {alias}
                        </span>
                      {/each}
                    </div>
                  {:else}
                    <span class="text-slate-300">—</span>
                  {/if}
                </td>
                <td class="hidden px-3 py-2.5 text-xs text-slate-500 md:table-cell">
                  {student.pronouns || '—'}
                </td>
                <td class="hidden px-3 py-2.5 lg:table-cell">
                  {#if !student.faceConsent}
                    <span
                      data-testid="student-face-status-{student.id}"
                      class="inline-flex items-center rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500"
                    >
                      Consent off
                    </span>
                  {:else if faceRefCount > 0}
                    <span
                      data-testid="student-face-status-{student.id}"
                      class="inline-flex items-center rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 tabular-nums"
                    >
                      Enrolled · {faceRefCount}
                    </span>
                  {:else}
                    <span
                      data-testid="student-face-status-{student.id}"
                      class="inline-flex items-center rounded-full bg-sky-50 px-2 py-0.5 text-[11px] font-medium text-sky-700 tabular-nums"
                    >
                      Enrolled · 0
                    </span>
                  {/if}
                </td>
                <td class="px-4 py-2.5 text-right">
                  <span
                    data-testid="student-window-count-{student.id}"
                    title={windowEntry
                      ? `Open window: ${windowEntry.windowStart} to ${windowEntry.windowEnd}`
                      : 'Open reporting window'}
                    class="inline-flex items-center rounded-full px-2 py-0.5 text-xs font-semibold tabular-nums {obsCount <
                    radarTarget
                      ? 'bg-amber-50 text-amber-800'
                      : 'bg-emerald-50 text-emerald-700'}"
                  >
                    {obsCount} / {radarTarget}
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

{#if addModalOpen}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    role="presentation"
    onkeydown={handleAddModalKeydown}
    class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/45 p-4 backdrop-blur-[2px]"
  >
    <div
      use:focusTrap={{ trap: true }}
      role="dialog"
      aria-modal="true"
      aria-labelledby="add-student-dialog-title"
      class="lv-modal-enter w-full max-w-md rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl"
    >
      <form onsubmit={handleAddStudentSubmit}>
      <div class="flex items-center justify-between gap-2">
        <h2 id="add-student-dialog-title" class="text-base font-semibold text-slate-900">
          Add Student
        </h2>
        <button
          type="button"
          aria-label="Close"
          disabled={classroom.isMutating}
          onclick={closeAddStudentModal}
          class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600 disabled:opacity-50"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      {#if addError}
        <div
          role="alert"
          class="mt-3 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs font-medium text-rose-700"
        >
          {addError}
        </div>
      {/if}

      <div class="mt-4 space-y-3.5">
        <div>
          <label for="add-student-full-name" class="block text-xs font-semibold text-slate-700">
            Full name
          </label>
          <input
            id="add-student-full-name"
            data-autofocus
            type="text"
            required
            placeholder="e.g. Maya Chen"
            value={newFullName}
            oninput={(e) => handleFullNameInput((e.currentTarget as HTMLInputElement).value)}
            class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          />
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label for="add-student-short-name" class="block text-xs font-semibold text-slate-700">
              @Short name
            </label>
            <input
              id="add-student-short-name"
              type="text"
              required
              placeholder="Maya"
              value={newShortName}
              oninput={(e) => handleShortNameInput((e.currentTarget as HTMLInputElement).value)}
              class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>

          <div>
            <label for="add-student-pronouns" class="block text-xs font-semibold text-slate-700">
              Pronouns <span class="font-normal text-slate-400">(optional)</span>
            </label>
            <input
              id="add-student-pronouns"
              type="text"
              placeholder="she/her"
              bind:value={newPronouns}
              class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>
        </div>

        <div>
          <label for="add-student-aliases" class="block text-xs font-semibold text-slate-700">
            Aliases <span class="font-normal text-slate-400">(comma-separated, optional)</span>
          </label>
          <input
            id="add-student-aliases"
            type="text"
            placeholder="Mimi, 小美"
            bind:value={newAliases}
            class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          />
        </div>

        <div>
          <span class="block text-xs font-semibold text-slate-700">Avatar color</span>
          <div class="mt-1.5 flex flex-wrap gap-2">
            {#each CLASSROOM_COLORS as color (color.id)}
              <button
                type="button"
                aria-label="Avatar color {color.label}"
                aria-pressed={newAvatarColor === color.id}
                onclick={() => (newAvatarColor = color.id)}
                class="h-6 w-6 rounded-full {color.swatchClass} transition {newAvatarColor ===
                color.id
                  ? 'ring-2 ring-slate-900 ring-offset-2'
                  : 'opacity-80 hover:opacity-100'}"
              ></button>
            {/each}
          </div>
        </div>
      </div>

      <div class="mt-5 flex items-center justify-end gap-2">
        <button
          type="button"
          onclick={closeAddStudentModal}
          disabled={classroom.isMutating}
          class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={classroom.isMutating}
          class="rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60"
        >
          {classroom.isMutating ? 'Adding…' : 'Add Student'}
        </button>
      </div>
      </form>
    </div>
  </div>
{/if}
