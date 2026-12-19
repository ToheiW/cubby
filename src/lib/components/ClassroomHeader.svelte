<script lang="ts">
  import { Activity, GraduationCap } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ClassroomTab } from '$lib/types';

  interface Props {
    classPulseOpen?: boolean;
    onOpenClassPulse?: (triggerEl: HTMLElement | null) => void;
  }

  let { classPulseOpen = false, onOpenClassPulse }: Props = $props();

  const classroom = useClassroomStore();

  const TABS: readonly { id: ClassroomTab; label: string }[] = [
    { id: 'dailyLog', label: 'Daily Log' },
    { id: 'photoActivities', label: 'Photo Activities' },
    { id: 'students', label: 'Students' },
    { id: 'reports', label: 'Reports' },
  ];

  let tabRefs: Partial<Record<ClassroomTab, HTMLButtonElement | null>> = {};

  async function handleTabKeydown(event: KeyboardEvent) {
    const currentIndex = TABS.findIndex((t) => t.id === classroom.activeTab);
    if (currentIndex === -1) {
      return;
    }
    let nextIndex: number | null = null;
    if (event.key === 'ArrowRight') {
      nextIndex = (currentIndex + 1) % TABS.length;
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (currentIndex - 1 + TABS.length) % TABS.length;
    } else if (event.key === 'Home') {
      nextIndex = 0;
    } else if (event.key === 'End') {
      nextIndex = TABS.length - 1;
    }
    if (nextIndex !== null) {
      event.preventDefault();
      const nextTab = TABS[nextIndex].id;
      await classroom.setActiveTab(nextTab);
      tabRefs[classroom.activeTab]?.focus();
    }
  }
</script>

<header
  data-testid="classroom-header"
  class="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-slate-200 bg-white px-5"
>
  <!-- Calm header: Classroom identity + top workspace tabs (never shows Class name or Class switcher) -->
  <div class="flex min-w-0 items-center gap-3">
    <div class="flex shrink-0 items-center gap-2">
      <span
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
      >
        <GraduationCap class="h-4 w-4" aria-hidden="true" />
      </span>
      <h1 class="text-base font-semibold tracking-tight text-slate-900">Classroom</h1>
    </div>

    {#if classroom.activeClass}
      <div
        role="tablist"
        aria-label="Classroom workspace"
        tabindex="-1"
        onkeydown={handleTabKeydown}
        class="ml-1 inline-flex shrink-0 items-center rounded-lg bg-slate-100 p-0.5"
      >
        {#each TABS as tab (tab.id)}
          {@const selected = classroom.activeTab === tab.id}
          <button
            bind:this={tabRefs[tab.id]}
            type="button"
            role="tab"
            aria-selected={selected}
            tabindex={selected ? 0 : -1}
            onclick={() => classroom.setActiveTab(tab.id)}
            class="inline-flex items-center gap-1.5 rounded-md px-3 py-1 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {selected
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            <span>{tab.label}</span>
            {#if tab.id === 'dailyLog' && classroom.unsortedNotesCount > 0}
              <span
                class="inline-flex min-w-[18px] items-center justify-center rounded-full bg-amber-100 px-1.5 py-0.5 text-[10px] font-bold leading-none tabular-nums text-amber-800"
              >
                {classroom.unsortedNotesCount}
              </span>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </div>

  {#if classroom.activeClass && onOpenClassPulse}
    <button
      type="button"
      data-testid="class-pulse-btn"
      aria-haspopup="dialog"
      aria-expanded={classPulseOpen}
      onclick={(event) => onOpenClassPulse(event.currentTarget)}
      class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {classroom.classPulse?.isStale
        ? 'border-amber-200 bg-amber-50 text-amber-900 hover:bg-amber-100'
        : 'border-slate-200 bg-white text-slate-700 hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-800'}"
    >
      <Activity class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      <span>Class Pulse</span>
      {#if classroom.classPulse?.isStale}
        <span
          data-testid="class-pulse-stale-dot"
          class="h-1.5 w-1.5 rounded-full bg-amber-500"
          aria-hidden="true"
        ></span>
        <span class="sr-only">(needs refresh)</span>
      {/if}
    </button>
  {/if}
</header>
