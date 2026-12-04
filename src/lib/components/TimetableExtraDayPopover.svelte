<script lang="ts">
  import { onMount } from 'svelte';
  import { CalendarPlus, Plus, Trash2, X } from 'lucide-svelte';
  import type { TimetableWeekDay } from '$lib/types';
  import { WEEKDAY_META, formatDayHeaderDate, getWeekdayMeta } from '$lib/utils/timetableDate';

  interface Props {
    weekStartDate: string;
    days: TimetableWeekDay[];
    onToggleExtraDay: (weekday: number, enabled: boolean) => Promise<void>;
    onClose: () => void;
  }

  let { weekStartDate, days, onToggleExtraDay, onClose }: Props = $props();

  let isSubmitting = $state(false);
  let popoverEl: HTMLDivElement | null = $state(null);

  function isoDateForWeekday(mondayIso: string, weekday: number): string {
    const [y, m, d] = mondayIso.split('-').map((n) => Number.parseInt(n, 10));
    const dt = new Date(Date.UTC(y, (m || 1) - 1, (d || 1) + (weekday - 1)));
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${dt.getUTCFullYear()}-${pad(dt.getUTCMonth() + 1)}-${pad(dt.getUTCDate())}`;
  }

  const activeWeekdaySet = $derived(new Set(days.map((d) => d.weekday)));
  const inactiveWeekdays = $derived(
    WEEKDAY_META.filter((m) => !activeWeekdaySet.has(m.weekday))
  );
  const activeExtraDays = $derived(days.filter((d) => d.isExtraDay));

  onMount(() => {
    function handlePointerDown(event: MouseEvent) {
      if (popoverEl && !popoverEl.contains(event.target as Node)) {
        onClose();
      }
    }

    function handleKeydown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
      }
    }

    document.addEventListener('mousedown', handlePointerDown);
    document.addEventListener('keydown', handleKeydown);
    return () => {
      document.removeEventListener('mousedown', handlePointerDown);
      document.removeEventListener('keydown', handleKeydown);
    };
  });

  async function handleToggle(weekday: number, enabled: boolean) {
    if (isSubmitting) {
      return;
    }
    isSubmitting = true;
    try {
      await onToggleExtraDay(weekday, enabled);
      onClose();
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div
  bind:this={popoverEl}
  role="dialog"
  aria-label="Extra days for this week"
  data-testid="extra-day-popover"
  class="absolute right-0 top-full z-30 mt-1.5 w-64 rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <div class="flex items-center gap-1.5">
      <CalendarPlus class="h-3.5 w-3.5 text-indigo-600" aria-hidden="true" />
      <span class="text-xs font-semibold text-slate-800">Extra Days (this week only)</span>
    </div>
    <button
      type="button"
      aria-label="Close Extra Day menu"
      onclick={onClose}
      class="rounded p-0.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  {#if inactiveWeekdays.length > 0}
    <div class="space-y-1">
      {#each inactiveWeekdays as meta (meta.weekday)}
        {@const dateStr = formatDayHeaderDate(isoDateForWeekday(weekStartDate, meta.weekday))}
        <button
          type="button"
          disabled={isSubmitting}
          aria-label="Add {meta.longLabel}"
          onclick={() => void handleToggle(meta.weekday, true)}
          class="flex w-full items-center justify-between gap-2 rounded-lg border border-slate-200/80 bg-slate-50/70 px-2.5 py-1.5 text-left text-xs font-medium text-slate-800 transition hover:border-indigo-300 hover:bg-indigo-50/60 disabled:opacity-50"
        >
          <span>{meta.longLabel} · {dateStr}</span>
          <span class="inline-flex items-center gap-0.5 text-[11px] font-semibold text-indigo-600">
            <Plus class="h-3 w-3" aria-hidden="true" />
            Add
          </span>
        </button>
      {/each}
    </div>
  {/if}

  {#if activeExtraDays.length > 0}
    <div class="{inactiveWeekdays.length > 0 ? 'mt-2.5 border-t border-slate-100 pt-2.5' : ''} space-y-1">
      <div class="text-[10px] font-semibold uppercase tracking-wider text-slate-400">
        Active Extra Days
      </div>
      {#each activeExtraDays as extra (extra.weekday)}
        {@const meta = getWeekdayMeta(extra.weekday)}
        <button
          type="button"
          disabled={isSubmitting}
          aria-label="Remove {meta.longLabel}"
          onclick={() => void handleToggle(extra.weekday, false)}
          class="flex w-full items-center justify-between gap-2 rounded-lg border border-rose-200/80 bg-rose-50/60 px-2.5 py-1.5 text-left text-xs font-medium text-rose-800 transition hover:bg-rose-100/80 disabled:opacity-50"
        >
          <span>{meta.longLabel} · {formatDayHeaderDate(extra.date)}</span>
          <span class="inline-flex items-center gap-1 text-[11px] font-semibold text-rose-700">
            <Trash2 class="h-3 w-3" aria-hidden="true" />
            Remove
          </span>
        </button>
      {/each}
      <p class="pt-0.5 text-[10px] leading-snug text-slate-400">
        Removing an extra day moves its placed items safely to the Unscheduled Tray.
      </p>
    </div>
  {/if}
</div>
