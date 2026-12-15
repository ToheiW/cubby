<script lang="ts">
  import {
    Archive,
    ArchiveRestore,
    BookOpenText,
    Camera,
    FileText,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { hasBlockingModalOpen } from '$lib/commands/shortcuts';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { Student } from '$lib/types';
  import { CLASSROOM_COLORS, parseAliasesInput } from '$lib/types/classroomCatalog';
  import { focusTrap } from '$lib/utils/focusTrap';
  import StudentAvatar from './StudentAvatar.svelte';
  import StudentFaceEnrolmentCard from './StudentFaceEnrolmentCard.svelte';

  interface Props {
    student: Student;
    onClose: () => void;
  }

  let { student, onClose }: Props = $props();

  const classroom = useClassroomStore();

  let lastStudentId = $state<string | null>(null);
  let fullName = $state('');
  let shortName = $state('');
  let aliasesText = $state('');
  let pronouns = $state('');
  let avatarColor = $state('blue');
  let isDirty = $state(false);
  let saveError = $state<string | null>(null);
  let saveSuccessMessage = $state<string | null>(null);
  let deleteConfirmOpen = $state(false);

  const detail = $derived(
    classroom.inspectedStudentDetail?.student.id === student.id
      ? classroom.inspectedStudentDetail
      : null
  );
  const windowEntry = $derived(classroom.windowCountByStudentId.get(student.id));
  const radarTarget = $derived(classroom.activeClass?.coverageRadarTarget ?? 3);

  // Sync draft fields when switching students or when an external refresh arrives while clean
  $effect(() => {
    const id = student.id;
    const nextFullName = student.fullName;
    const nextShortName = student.shortName;
    const nextAliases = student.aliases.join(', ');
    const nextPronouns = student.pronouns ?? '';
    const nextColor = student.avatarColor;

    if (id !== lastStudentId) {
      lastStudentId = id;
      fullName = nextFullName;
      shortName = nextShortName;
      aliasesText = nextAliases;
      pronouns = nextPronouns;
      avatarColor = nextColor;
      isDirty = false;
      saveError = null;
      saveSuccessMessage = null;
      deleteConfirmOpen = false;
    } else if (!isDirty) {
      fullName = nextFullName;
      shortName = nextShortName;
      aliasesText = nextAliases;
      pronouns = nextPronouns;
      avatarColor = nextColor;
    }
  });

  function markDirty() {
    isDirty = true;
    saveError = null;
    saveSuccessMessage = null;
  }

  function resetDraft() {
    fullName = student.fullName;
    shortName = student.shortName;
    aliasesText = student.aliases.join(', ');
    pronouns = student.pronouns ?? '';
    avatarColor = student.avatarColor;
    isDirty = false;
    saveError = null;
    saveSuccessMessage = null;
  }

  async function handleSave(event: SubmitEvent) {
    event.preventDefault();
    saveError = null;
    saveSuccessMessage = null;

    const trimmedFull = fullName.trim();
    const trimmedShort = shortName.trim();
    if (!trimmedFull || !trimmedShort) {
      saveError = 'Full name and @short name cannot be empty.';
      return;
    }

    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    const trimmedPronouns = pronouns.trim();
    const updated = await classroom.updateStudent({
      id: targetStudentId,
      fullName: trimmedFull,
      shortName: trimmedShort,
      aliases: parseAliasesInput(aliasesText),
      pronouns: trimmedPronouns || null,
      clearPronouns: trimmedPronouns.length === 0,
      avatarColor,
    });
    if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
      return;
    }

    if (updated) {
      isDirty = false;
      saveSuccessMessage = 'Saved';
    } else if (classroom.errorMessage) {
      saveError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  async function handleUploadAvatar() {
    saveError = null;
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    const updated = await classroom.pickAndUploadStudentAvatar(targetStudentId);
    if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
      return;
    }
    if (!updated && classroom.errorMessage) {
      saveError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  async function handleClearAvatar() {
    saveError = null;
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    const updated = await classroom.clearStudentAvatar(targetStudentId);
    if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
      return;
    }
    if (!updated && classroom.errorMessage) {
      saveError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  async function handleToggleActive() {
    saveError = null;
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    const updated = await classroom.setStudentActive(targetStudentId, !student.active);
    if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
      return;
    }
    if (!updated && classroom.errorMessage) {
      saveError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  async function handleConfirmPermanentDelete() {
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    const deleted = await classroom.deleteStudent(targetStudentId);
    if (classroom.getVaultGeneration() !== generation) {
      return;
    }
    if (deleted) {
      deleteConfirmOpen = false;
      onClose();
    } else if (student.id === targetStudentId && classroom.errorMessage) {
      saveError = classroom.errorMessage;
      classroom.clearError();
      deleteConfirmOpen = false;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape' || event.defaultPrevented) {
      return;
    }
    if (deleteConfirmOpen) {
      event.preventDefault();
      event.stopPropagation();
      deleteConfirmOpen = false;
      return;
    }
    if (hasBlockingModalOpen()) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    onClose();
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<aside
  use:focusTrap={{ trap: false }}
  data-testid="student-inspector-drawer"
  aria-label="Student Inspector"
  class="fixed inset-y-0 right-0 z-30 flex w-full max-w-md flex-col border-l border-slate-200 bg-white shadow-2xl"
>
  <!-- Drawer header -->
  <div class="flex items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
    <div class="flex min-w-0 items-center gap-2.5">
      <h2 class="truncate text-sm font-semibold text-slate-900">{student.fullName}</h2>
      {#if !student.active}
        <span
          class="inline-flex shrink-0 items-center rounded-full bg-slate-200 px-2 py-0.5 text-[10px] font-semibold text-slate-600"
        >
          Archived
        </span>
      {/if}
    </div>
    <button
      type="button"
      aria-label="Close Student Inspector"
      onclick={onClose}
      class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
    >
      <X class="h-4 w-4" />
    </button>
  </div>

  <!-- Scrollable body -->
  <div class="flex-1 space-y-6 overflow-y-auto px-5 py-5">
    <!-- Avatar photo & color -->
    <div class="flex items-center gap-4">
      <StudentAvatar {student} size="lg" />
      <div class="min-w-0 flex-1 space-y-2">
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            data-testid="upload-student-avatar-button"
            disabled={classroom.isMutating}
            onclick={() => void handleUploadAvatar()}
            class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-60"
          >
            <Camera class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
            <span>{student.avatarRelativePath ? 'Replace Photo…' : 'Upload Photo…'}</span>
          </button>
          {#if student.avatarRelativePath}
            <button
              type="button"
              data-testid="remove-student-avatar-button"
              disabled={classroom.isMutating}
              onclick={() => void handleClearAvatar()}
              class="rounded-lg px-2 py-1.5 text-xs font-medium text-rose-600 transition hover:bg-rose-50 disabled:opacity-60"
            >
              Remove Photo
            </button>
          {/if}
        </div>
        <p class="text-[11px] text-slate-500">
          Open window: <strong class="font-semibold text-slate-700"
            >{windowEntry?.observationCount ?? 0} / {radarTarget}</strong
          >
          Observations
        </p>
      </div>
    </div>

    {#if saveError}
      <div
        role="alert"
        class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-700"
      >
        {saveError}
      </div>
    {/if}

    <!-- Editable details form -->
    <form onsubmit={handleSave} class="space-y-3.5">
      <div>
        <label for="inspector-student-full-name" class="block text-xs font-semibold text-slate-700">
          Full name
        </label>
        <input
          id="inspector-student-full-name"
          data-autofocus
          type="text"
          required
          value={fullName}
          oninput={(e) => {
            fullName = (e.currentTarget as HTMLInputElement).value;
            markDirty();
          }}
          class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-1.5 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>

      <div class="grid grid-cols-2 gap-3">
        <div>
          <label
            for="inspector-student-short-name"
            class="block text-xs font-semibold text-slate-700"
          >
            @Short name
          </label>
          <input
            id="inspector-student-short-name"
            type="text"
            required
            value={shortName}
            oninput={(e) => {
              shortName = (e.currentTarget as HTMLInputElement).value;
              markDirty();
            }}
            class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-1.5 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          />
        </div>

        <div>
          <label for="inspector-student-pronouns" class="block text-xs font-semibold text-slate-700">
            Pronouns
          </label>
          <input
            id="inspector-student-pronouns"
            type="text"
            placeholder="she/her"
            value={pronouns}
            oninput={(e) => {
              pronouns = (e.currentTarget as HTMLInputElement).value;
              markDirty();
            }}
            class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-1.5 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          />
        </div>
      </div>

      <div>
        <label for="inspector-student-aliases" class="block text-xs font-semibold text-slate-700">
          Aliases <span class="font-normal text-slate-400">(comma-separated)</span>
        </label>
        <input
          id="inspector-student-aliases"
          type="text"
          placeholder="Mimi, 小美"
          value={aliasesText}
          oninput={(e) => {
            aliasesText = (e.currentTarget as HTMLInputElement).value;
            markDirty();
          }}
          class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-1.5 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>

      <div>
        <span class="block text-xs font-semibold text-slate-700">Avatar color</span>
        <div class="mt-1.5 flex flex-wrap gap-2">
          {#each CLASSROOM_COLORS as color (color.id)}
            <button
              type="button"
              aria-label="Inspector avatar color {color.label}"
              aria-pressed={avatarColor === color.id}
              onclick={() => {
                avatarColor = color.id;
                markDirty();
              }}
              class="h-6 w-6 rounded-full {color.swatchClass} transition {avatarColor === color.id
                ? 'ring-2 ring-slate-900 ring-offset-2'
                : 'opacity-80 hover:opacity-100'}"
            ></button>
          {/each}
        </div>
      </div>

      <div class="flex items-center justify-between gap-2 pt-1">
        <div class="text-xs text-emerald-700 font-medium">
          {#if saveSuccessMessage && !isDirty}
            {saveSuccessMessage}
          {/if}
        </div>
        <div class="flex items-center gap-2">
          {#if isDirty}
            <button
              type="button"
              onclick={resetDraft}
              class="rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
            >
              Reset
            </button>
          {/if}
          <button
            type="submit"
            disabled={!isDirty || classroom.isMutating}
            class="rounded-xl bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-40"
          >
            Save Changes
          </button>
        </div>
      </div>
    </form>

    <!-- On-Device Face Matching & Reference Gallery -->
    <StudentFaceEnrolmentCard
      {student}
      faceReferences={detail?.faceReferences ?? []}
    />

    <!-- Observation history -->
    <section class="border-t border-slate-100 pt-5">
      <div class="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-slate-500">
        <FileText class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Observations ({detail?.observations.length ?? 0})</span>
      </div>
      {#if classroom.isLoadingInspector && !detail}
        <p class="mt-2 text-xs text-slate-400">Loading history…</p>
      {:else if !detail || detail.observations.length === 0}
        <p class="mt-2 text-xs text-slate-500">No Observations recorded for this Student yet.</p>
      {:else}
        <ul class="mt-2.5 space-y-2">
          {#each detail.observations as obs (obs.id)}
            <li class="rounded-xl border border-slate-100 bg-slate-50/70 p-2.5 text-xs">
              <div class="flex items-center justify-between gap-2 text-[11px] text-slate-500">
                <span class="tabular-nums">{obs.observedAt.slice(0, 10)}</span>
                <div class="flex items-center gap-1">
                  {#if obs.isQuote}
                    <span class="rounded bg-amber-100 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800">
                      Quote
                    </span>
                  {/if}
                  {#if obs.isMilestone}
                    <span class="rounded bg-emerald-100 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-800">
                      Milestone
                    </span>
                  {/if}
                </div>
              </div>
              <p class="mt-1 text-slate-800 whitespace-pre-wrap">{obs.rawText}</p>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <!-- Monthly Report history -->
    <section class="border-t border-slate-100 pt-5">
      <div class="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-slate-500">
        <BookOpenText class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Monthly Reports ({detail?.monthlyReports.length ?? 0})</span>
      </div>
      {#if classroom.isLoadingInspector && !detail}
        <p class="mt-2 text-xs text-slate-400">Loading reports…</p>
      {:else if !detail || detail.monthlyReports.length === 0}
        <p class="mt-2 text-xs text-slate-500">No Monthly Reports for this Student yet.</p>
      {:else}
        <ul class="mt-2.5 space-y-2">
          {#each detail.monthlyReports as report (report.id)}
            <li
              class="flex items-center justify-between gap-2 rounded-xl border border-slate-100 bg-slate-50/70 px-3 py-2 text-xs"
            >
              <div class="min-w-0">
                <div class="truncate font-medium text-slate-800">
                  {report.periodLabel || `${report.periodStart} – ${report.periodEnd}`}
                </div>
                <div class="text-[11px] tabular-nums text-slate-500">
                  {report.periodStart} → {report.periodEnd}
                </div>
              </div>
              <span
                class="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold uppercase {report.status ===
                'done'
                  ? 'bg-emerald-100 text-emerald-800'
                  : report.status === 'draft'
                    ? 'bg-amber-100 text-amber-800'
                    : 'bg-slate-200 text-slate-600'}"
              >
                {report.status}
              </span>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  </div>

  <!-- Footer: primary Archive/Restore + secondary Permanent Delete -->
  <div class="flex items-center justify-between gap-2 border-t border-slate-200 bg-slate-50/70 px-5 py-3">
    <button
      type="button"
      data-testid="toggle-archive-student-button"
      disabled={classroom.isMutating}
      onclick={() => void handleToggleActive()}
      class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-100 disabled:opacity-60"
    >
      {#if student.active}
        <Archive class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
        <span>Archive Student</span>
      {:else}
        <ArchiveRestore class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
        <span>Restore Student</span>
      {/if}
    </button>

    <button
      type="button"
      data-testid="delete-student-button"
      disabled={classroom.isMutating}
      onclick={() => (deleteConfirmOpen = true)}
      class="inline-flex items-center gap-1 rounded-xl px-2.5 py-2 text-xs font-medium text-rose-600 transition hover:bg-rose-50 disabled:opacity-60"
    >
      <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
      <span>Delete Permanently…</span>
    </button>
  </div>
</aside>

{#if deleteConfirmOpen}
  <div
    class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
  >
    <div
      use:focusTrap={{ trap: true }}
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="delete-student-confirm-title"
      class="lv-modal-enter w-full max-w-sm rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl"
    >
      <div class="flex items-start gap-3">
        <div
          class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-rose-50 text-rose-600"
        >
          <Trash2 class="h-5 w-5" aria-hidden="true" />
        </div>
        <div>
          <h3 id="delete-student-confirm-title" class="text-base font-semibold text-slate-900">
            Delete Student Permanently?
          </h3>
          <p class="mt-1 text-xs text-slate-600">
            This permanently deletes <strong>{student.fullName}</strong>, their Monthly Reports, and
            unlinks them from Observations. Use <strong>Archive Student</strong> instead if they left
            mid-year and you want to keep their history.
          </p>
        </div>
      </div>

      <div class="mt-5 flex items-center justify-end gap-2">
        <button
          type="button"
          data-autofocus
          onclick={() => (deleteConfirmOpen = false)}
          disabled={classroom.isMutating}
          class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
        >
          Cancel
        </button>
        <button
          type="button"
          data-testid="confirm-delete-student-button"
          onclick={() => void handleConfirmPermanentDelete()}
          disabled={classroom.isMutating}
          class="rounded-xl bg-rose-600 px-4 py-2 text-xs font-semibold text-white transition hover:bg-rose-700 disabled:opacity-60"
        >
          Delete Permanently
        </button>
      </div>
    </div>
  </div>
{/if}
