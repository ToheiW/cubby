<script lang="ts">
  import { untrack } from 'svelte';
  import { CalendarPlus, StickyNote } from 'lucide-svelte';
  import { useTimetableStore } from '$lib/context/appContext';
  import TimetableExtraDayPopover from './TimetableExtraDayPopover.svelte';
  import type { TimetablePopovers } from '$lib/utils/timetablePopovers.svelte';

  interface Props {
    popovers: TimetablePopovers;
    showFirstRunSetup: boolean;
  }

  let {
    popovers,
    showFirstRunSetup,
  }: Props = $props();

  const timetable = useTimetableStore();
  const week = $derived(timetable.week);
  let noteDraft = $state('');
  let lastSyncedWeekStart = $state<string | null>(null);
  let isWeekNoteFocused = $state(false);
  let weekNoteDirty = $state(false);
  const isEditingWeekNote = $derived(isWeekNoteFocused || weekNoteDirty);

  const canManageExtraDays = $derived(
    week !== null &&
      !showFirstRunSetup &&
      (week.days.length < 7 || week.days.some((day) => day.isExtraDay))
  );
  $effect(() => {
    const weekStart = week?.weekStartDate ?? null;
    if (weekStart !== lastSyncedWeekStart) {
      lastSyncedWeekStart = weekStart;
      noteDraft = untrack(() => week?.note ?? '');
      weekNoteDirty = false;
    }
  });

  // Sync week note from server updates only when the user is not actively editing it
  $effect(() => {
    const serverNote = week?.note ?? '';
    if (!isEditingWeekNote) {
      noteDraft = serverNote;
    }
  });

  async function commitWeekNote() {
    const currentWeek = timetable.week;
    if (!currentWeek) {
      return;
    }
    const nextTrimmed = noteDraft.trim();
    const currentTrimmed = (currentWeek.note ?? '').trim();
    if (nextTrimmed === currentTrimmed) {
      weekNoteDirty = false;
      return;
    }
    const saved = await timetable.setWeekNote(nextTrimmed.length > 0 ? nextTrimmed : null);
    if (saved) {
      weekNoteDirty = false;
    }
  }

  function handleNoteKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      (event.currentTarget as HTMLInputElement).blur();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      noteDraft = timetable.week?.note ?? '';
      weekNoteDirty = false;
      (event.currentTarget as HTMLInputElement).blur();
    }
  }
</script>

{#if week}
  <div
    class="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200/80 bg-white/80 px-4 py-2 lg:px-6"
  >
    <div class="flex min-w-0 flex-1 items-center gap-2.5">
      <StickyNote class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
      <input
        type="text"
        aria-label="Week title or note"
        placeholder="Add week title or note (e.g. Christmas Week, Parent Visit Thursday)…"
        bind:value={noteDraft}
        onfocus={() => (isWeekNoteFocused = true)}
        oninput={() => (weekNoteDirty = true)}
        onblur={() => {
          isWeekNoteFocused = false;
          void commitWeekNote();
        }}
        onkeydown={handleNoteKeydown}
        disabled={timetable.isSavingWeekNote}
        class="w-full max-w-xl rounded-md border border-transparent bg-transparent px-2 py-1 text-xs font-medium text-slate-800 placeholder:text-slate-500 transition hover:border-slate-200 hover:bg-slate-50/80 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
      />
      {#if timetable.isSavingWeekNote}
        <span class="text-[11px] text-slate-500">Saving…</span>
      {/if}
    </div>

    {#if canManageExtraDays}
      <div class="relative shrink-0">
        <button
          type="button"
          aria-haspopup="dialog"
          aria-expanded={popovers.active?.kind === 'extra-day'}
          data-popover-trigger="extra-day"
          onclick={() => {
            popovers.toggle('extra-day');
          }}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-sky-300 hover:bg-sky-50/70 hover:text-sky-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <CalendarPlus class="h-3.5 w-3.5 text-sky-700" aria-hidden="true" />
          <span>Extra Day</span>
        </button>

        {#if popovers.active?.kind === 'extra-day'}
          <TimetableExtraDayPopover
            weekStartDate={week.weekStartDate}
            days={week.days}
            onToggleExtraDay={(weekday, enabled) => timetable.toggleExtraDay(weekday, enabled)}
            onClose={() => popovers.close('extra-day')}
          />
        {/if}
      </div>
    {/if}
  </div>
{/if}
