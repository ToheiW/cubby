<script lang="ts">
  import { Database, GraduationCap, Plus, Trash2 } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import {
    CLASSROOM_COLORS,
    suggestShortName,
  } from '$lib/types/classroomCatalog';

  interface StudentDraftRow {
    key: number;
    fullName: string;
    shortName: string;
    shortNameTouched: boolean;
    pronouns: string;
    avatarColor: string;
  }

  const classroom = useClassroomStore();
  const shellModals = tryUseShellModals();

  let nextRowKey = 1;
  let className = $state('');
  let academicYear = $state('');
  let coverageRadarTarget = $state(3);
  let studentRows = $state<StudentDraftRow[]>([
    {
      key: nextRowKey++,
      fullName: '',
      shortName: '',
      shortNameTouched: false,
      pronouns: '',
      avatarColor: CLASSROOM_COLORS[0].id,
    },
  ]);
  let localError = $state<string | null>(null);

  function addStudentRow() {
    const colorIdx = studentRows.length % CLASSROOM_COLORS.length;
    studentRows = [
      ...studentRows,
      {
        key: nextRowKey++,
        fullName: '',
        shortName: '',
        shortNameTouched: false,
        pronouns: '',
        avatarColor: CLASSROOM_COLORS[colorIdx].id,
      },
    ];
  }

  function removeStudentRow(key: number) {
    studentRows = studentRows.filter((row) => row.key !== key);
  }

  function handleFullNameInput(row: StudentDraftRow, value: string) {
    row.fullName = value;
    if (!row.shortNameTouched) {
      row.shortName = suggestShortName(value);
    }
  }

  function handleShortNameInput(row: StudentDraftRow, value: string) {
    row.shortName = value;
    row.shortNameTouched = value.trim().length > 0;
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    localError = null;
    const trimmedName = className.trim();
    if (!trimmedName) {
      localError = 'Please enter a Class name.';
      return;
    }

    const nonEmptyStudents = studentRows.filter(
      (row) => row.fullName.trim().length > 0 || row.shortName.trim().length > 0
    );
    for (const row of nonEmptyStudents) {
      if (!row.fullName.trim() || !row.shortName.trim()) {
        localError = 'Each Student needs both a full name and a @short name.';
        return;
      }
    }

    const created = await classroom.createClassWithStudents({
      name: trimmedName,
      academicYear: academicYear.trim() || null,
      coverageRadarTarget: Math.max(1, Math.floor(Number(coverageRadarTarget) || 3)),
      initialStudents: nonEmptyStudents.map((row) => ({
        fullName: row.fullName.trim(),
        shortName: row.shortName.trim(),
        pronouns: row.pronouns.trim() || null,
        avatarColor: row.avatarColor,
      })),
    });

    if (created) {
      classroom.setActiveTab('students');
    }
  }
</script>

<div class="flex flex-1 items-start justify-center overflow-y-auto px-6 py-10">
  <form
    data-testid="classroom-setup-card"
    onsubmit={handleSubmit}
    class="w-full max-w-2xl rounded-2xl border border-slate-200 bg-white p-6 shadow-xs"
  >
    <div class="flex items-start gap-3.5">
      <div
        class="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600"
      >
        <GraduationCap class="h-5 w-5" aria-hidden="true" />
      </div>
      <div>
        <h2 class="text-lg font-semibold tracking-tight text-slate-900">
          Set up your Classroom
        </h2>
        <p class="mt-1 text-sm text-slate-600">
          Create your Class and optionally add your first Students. Starter Report Sections and
          Learning Domains are ready automatically.
        </p>
      </div>
    </div>

    {#if localError}
      <div
        role="alert"
        class="mt-4 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-700"
      >
        {localError}
      </div>
    {/if}

    <div class="mt-6 grid grid-cols-1 gap-4 sm:grid-cols-3">
      <div class="sm:col-span-2">
        <label for="setup-class-name" class="block text-xs font-semibold text-slate-700">
          Class name
        </label>
        <input
          id="setup-class-name"
          type="text"
          required
          placeholder="e.g. K2 Bears"
          bind:value={className}
          class="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>

      <div>
        <label for="setup-academic-year" class="block text-xs font-semibold text-slate-700">
          Academic year <span class="font-normal text-slate-400">(optional)</span>
        </label>
        <input
          id="setup-academic-year"
          type="text"
          placeholder="2026–27"
          bind:value={academicYear}
          class="mt-1 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>
    </div>

    <div class="mt-4 max-w-xs">
      <label for="setup-radar-target" class="block text-xs font-semibold text-slate-700">
        Coverage Radar target (notes per reporting window)
      </label>
      <input
        id="setup-radar-target"
        type="number"
        min="1"
        max="50"
        bind:value={coverageRadarTarget}
        class="mt-1 w-28 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-sm tabular-nums text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
      />
    </div>

    <div class="mt-6 border-t border-slate-100 pt-5">
      <div class="flex items-center justify-between gap-2">
        <div>
          <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
            Initial Students <span class="font-normal normal-case text-slate-400">(optional)</span>
          </h3>
          <p class="mt-0.5 text-xs text-slate-500">
            You can add or edit Students anytime from the Students tab.
          </p>
        </div>
        <button
          type="button"
          onclick={addStudentRow}
          class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
        >
          <Plus class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Add Row</span>
        </button>
      </div>

      {#if studentRows.length > 0}
        <div class="mt-3 space-y-2">
          {#each studentRows as row, index (row.key)}
            <div class="grid grid-cols-12 items-center gap-2">
              <div class="col-span-5">
                <input
                  type="text"
                  aria-label="Student {index + 1} full name"
                  placeholder="Full name (e.g. Maya Chen)"
                  value={row.fullName}
                  oninput={(e) =>
                    handleFullNameInput(row, (e.currentTarget as HTMLInputElement).value)}
                  class="w-full rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                />
              </div>
              <div class="col-span-3">
                <div class="relative flex items-center">
                  <span
                    class="pointer-events-none absolute left-2 text-xs font-medium text-slate-400"
                    >@</span
                  >
                  <input
                    type="text"
                    aria-label="Student {index + 1} short name"
                    placeholder="Short name"
                    value={row.shortName}
                    oninput={(e) =>
                      handleShortNameInput(row, (e.currentTarget as HTMLInputElement).value)}
                    class="w-full rounded-lg border border-slate-200 py-1.5 pl-6 pr-2 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                  />
                </div>
              </div>
              <div class="col-span-3">
                <input
                  type="text"
                  aria-label="Student {index + 1} pronouns"
                  placeholder="Pronouns"
                  bind:value={row.pronouns}
                  class="w-full rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                />
              </div>
              <div class="col-span-1 flex justify-end">
                <button
                  type="button"
                  aria-label="Remove student row {index + 1}"
                  onclick={() => removeStudentRow(row.key)}
                  class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-rose-600"
                >
                  <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <div class="mt-6 flex flex-wrap items-center justify-between gap-2 border-t border-slate-100 pt-4">
      {#if shellModals}
        <button
          type="button"
          data-testid="setup-card-legacy-import-button"
          onclick={() => shellModals.openLegacyImport()}
          class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-50 hover:text-slate-900"
        >
          <Database class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
          <span>Import from FieldNotes or Photo Coverage…</span>
        </button>
      {:else}
        <div></div>
      {/if}
      <button
        type="submit"
        disabled={classroom.isMutating}
        class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:opacity-60"
      >
        {classroom.isMutating ? 'Creating Class…' : 'Create Class'}
      </button>
    </div>
  </form>
</div>
