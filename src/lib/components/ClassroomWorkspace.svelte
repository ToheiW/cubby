<script lang="ts">
  import { ArchiveRestore, BookOpenText, ClipboardList, Plus, SlidersHorizontal } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import ClassroomHeader from './ClassroomHeader.svelte';
  import ClassroomSetupCard from './ClassroomSetupCard.svelte';
  import ClassroomStudentsView from './ClassroomStudentsView.svelte';
  import ManageClassModal from './ManageClassModal.svelte';
  import StudentInspectorDrawer from './StudentInspectorDrawer.svelte';

  const classroom = useClassroomStore();

  $effect(() => {
    if (!classroom.hasLoaded && !classroom.isLoading) {
      void classroom.loadWorkspace();
    }
  });
</script>

<div
  data-testid="classroom-workspace"
  class="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[#f5f6f8]"
>
  <ClassroomHeader />

  {#if classroom.errorMessage}
    <div
      role="alert"
      class="mx-5 mt-3 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs text-rose-800"
    >
      <span>{classroom.errorMessage}</span>
      <button
        type="button"
        onclick={() => classroom.clearError()}
        class="font-semibold text-rose-700 hover:text-rose-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  {#if classroom.isLoading && !classroom.hasLoaded}
    <div class="flex flex-1 items-center justify-center text-sm text-slate-500">
      Loading Classroom…
    </div>
  {:else if classroom.classes.length === 0}
    <ClassroomSetupCard />
  {:else if !classroom.activeClass}
    <!-- All existing Classes are archived: let teacher restore one or start a new Class -->
    <div class="flex flex-1 items-center justify-center px-6 py-10">
      <div
        data-testid="classroom-all-archived-card"
        class="w-full max-w-lg rounded-2xl border border-slate-200 bg-white p-6 shadow-xs"
      >
        <h2 class="text-base font-semibold text-slate-900">All Classes are archived</h2>
        <p class="mt-1 text-sm text-slate-600">
          Restore a previous Class below or create a new active Class for this school year.
        </p>

        <ul class="mt-4 divide-y divide-slate-100 rounded-xl border border-slate-200">
          {#each classroom.archivedClasses as archivedClass (archivedClass.id)}
            <li class="flex items-center justify-between gap-3 px-3.5 py-2.5">
              <div class="min-w-0">
                <div class="truncate text-sm font-medium text-slate-900">
                  {archivedClass.name}
                </div>
                {#if archivedClass.academicYear}
                  <div class="text-xs text-slate-500">{archivedClass.academicYear}</div>
                {/if}
              </div>
              <button
                type="button"
                disabled={classroom.isMutating}
                onclick={() => void classroom.setClassArchived(archivedClass.id, false)}
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-60"
              >
                <ArchiveRestore class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
                <span>Restore</span>
              </button>
            </li>
          {/each}
        </ul>

        <div class="mt-5 flex items-center justify-end">
          <button
            type="button"
            onclick={() => classroom.openManageClass('classSettings')}
            class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-slate-800"
          >
            <Plus class="h-3.5 w-3.5" aria-hidden="true" />
            <span>New Class…</span>
          </button>
        </div>
      </div>
    </div>
  {:else}
    <div class="flex min-h-0 flex-1 overflow-hidden">
      {#if classroom.activeTab === 'students'}
        <ClassroomStudentsView />
      {:else if classroom.activeTab === 'reports'}
        <!-- Lightweight placeholder until Ticket 04 (Report Studio) lands -->
        <div
          data-testid="classroom-reports-placeholder"
          class="flex flex-1 items-center justify-center p-6"
        >
          <div class="max-w-md rounded-2xl border border-slate-200 bg-white p-6 text-center shadow-xs">
            <div
              class="mx-auto flex h-11 w-11 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600"
            >
              <BookOpenText class="h-5 w-5" aria-hidden="true" />
            </div>
            <h2 class="mt-3 text-base font-semibold text-slate-900">Report Studio</h2>
            <p class="mt-1 text-sm text-slate-600">
              {classroom.reportSections.length} Report
              {classroom.reportSections.length === 1 ? 'Section' : 'Sections'} configured for this
              Class. Monthly narrative drafting arrives next.
            </p>
            <div class="mt-4 flex justify-center">
              <button
                type="button"
                onclick={() => classroom.openManageClass('reportSections')}
                class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
              >
                <SlidersHorizontal class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <span>Configure Sections</span>
              </button>
            </div>
          </div>
        </div>
      {:else}
        <!-- Lightweight placeholder until Ticket 02 (Daily Log) lands -->
        <div
          data-testid="classroom-daily-log-placeholder"
          class="flex flex-1 items-center justify-center p-6"
        >
          <div class="max-w-md rounded-2xl border border-slate-200 bg-white p-6 text-center shadow-xs">
            <div
              class="mx-auto flex h-11 w-11 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600"
            >
              <ClipboardList class="h-5 w-5" aria-hidden="true" />
            </div>
            <h2 class="mt-3 text-base font-semibold text-slate-900">Daily Log</h2>
            <p class="mt-1 text-sm text-slate-600">
              {classroom.activeStudents.length} active
              {classroom.activeStudents.length === 1 ? 'Student' : 'Students'} ready for
              Observations and Coverage Radar.
            </p>
            <div class="mt-4 flex justify-center">
              <button
                type="button"
                onclick={() => classroom.setActiveTab('students')}
                class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-slate-800"
              >
                <span>Open Students Roster</span>
              </button>
            </div>
          </div>
        </div>
      {/if}
    </div>
  {/if}

  {#if classroom.inspectedStudent}
    <StudentInspectorDrawer
      student={classroom.inspectedStudent}
      onClose={() => classroom.closeStudentInspector()}
    />
  {/if}

  {#if classroom.manageClassTab}
    <ManageClassModal
      initialTab={classroom.manageClassTab}
      onClose={() => classroom.closeManageClass()}
    />
  {/if}
</div>
