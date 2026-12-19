<script lang="ts">
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ClassroomReportsSubTab } from '$lib/types';
  import ClassroomReportStudioView from './ClassroomReportStudioView.svelte';
  import ClassroomSemesterPhotoReportsView from './ClassroomSemesterPhotoReportsView.svelte';

  const classroom = useClassroomStore();

  const SUB_TABS: readonly { id: ClassroomReportsSubTab; label: string }[] = [
    { id: 'monthlyNarrative', label: 'Monthly Narrative' },
    { id: 'semesterPhoto', label: 'Semester Photo' },
  ];

  let tabRefs: Partial<Record<ClassroomReportsSubTab, HTMLButtonElement | null>> = {};

  async function handleSubTabKeydown(event: KeyboardEvent) {
    const currentIndex = SUB_TABS.findIndex((t) => t.id === classroom.reportsSubTab);
    if (currentIndex === -1) {
      return;
    }
    let nextIndex: number | null = null;
    if (event.key === 'ArrowRight') {
      nextIndex = (currentIndex + 1) % SUB_TABS.length;
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (currentIndex - 1 + SUB_TABS.length) % SUB_TABS.length;
    } else if (event.key === 'Home') {
      nextIndex = 0;
    } else if (event.key === 'End') {
      nextIndex = SUB_TABS.length - 1;
    }
    if (nextIndex !== null) {
      event.preventDefault();
      const nextSubTab = SUB_TABS[nextIndex].id;
      await classroom.setReportsSubTab(nextSubTab);
      tabRefs[classroom.reportsSubTab]?.focus();
    }
  }
</script>

<div
  data-testid="classroom-reports-workspace"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
>
  <div
    class="flex items-center justify-between gap-3 border-b border-slate-200 bg-slate-50/80 px-5 py-2"
  >
    <div
      role="tablist"
      aria-label="Classroom reports mode"
      tabindex="-1"
      onkeydown={handleSubTabKeydown}
      class="inline-flex items-center rounded-lg bg-slate-200/70 p-0.5"
    >
      {#each SUB_TABS as tab (tab.id)}
        {@const selected = classroom.reportsSubTab === tab.id}
        <button
          bind:this={tabRefs[tab.id]}
          type="button"
          role="tab"
          data-testid="reports-subtab-{tab.id}"
          aria-selected={selected}
          tabindex={selected ? 0 : -1}
          onclick={() => classroom.setReportsSubTab(tab.id)}
          class="rounded-md px-3 py-1 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {selected
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-600 hover:text-slate-900'}"
        >
          {tab.label}
        </button>
      {/each}
    </div>
  </div>

  {#if classroom.reportsSubTab === 'semesterPhoto'}
    <ClassroomSemesterPhotoReportsView />
  {:else}
    <ClassroomReportStudioView />
  {/if}
</div>
