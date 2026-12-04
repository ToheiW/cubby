<script lang="ts">
  import { onMount } from 'svelte';
  import { CalendarOff, Trash2, X } from 'lucide-svelte';
  import type { TimetableWeekDay } from '$lib/types';
  import { formatDayHeaderDate, getWeekdayMeta } from '$lib/utils/timetableDate';

  interface Props {
    day: TimetableWeekDay;
    alignRight?: boolean;
    onSave: (isDayOff: boolean, reason: string | null) => Promise<void>;
    onRemoveExtraDay?: () => Promise<void>;
    onClose: () => void;
  }

  let {
    day,
    alignRight = false,
    onSave,
    onRemoveExtraDay,
    onClose,
  }: Props = $props();

  let isDayOff = $state(false);
  let reason = $state('');
  let isSubmitting = $state(false);
  let popoverEl: HTMLDivElement | null = $state(null);

  const meta = $derived(getWeekdayMeta(day.weekday));

  $effect(() => {
    isDayOff = day.isDayOff;
    reason = day.dayOffReason ?? '';
  });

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

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (isSubmitting) {
      return;
    }
    isSubmitting = true;
    try {
      const trimmed = reason.trim();
      await onSave(isDayOff, isDayOff && trimmed.length > 0 ? trimmed : null);
      onClose();
    } finally {
      isSubmitting = false;
    }
  }

  async function handleRemoveExtra() {
    if (!onRemoveExtraDay || isSubmitting) {
      return;
    }
    isSubmitting = true;
    try {
      await onRemoveExtraDay();
      onClose();
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div
  bind:this={popoverEl}
  role="dialog"
  aria-label="{meta.longLabel} Day Off settings"
  data-testid="day-off-popover"
  class="absolute {alignRight ? 'right-0' : 'left-0'} top-full z-30 mt-1.5 w-64 rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <div class="flex items-center gap-1.5 min-w-0">
      <CalendarOff class="h-3.5 w-3.5 shrink-0 text-amber-600" aria-hidden="true" />
      <span class="truncate text-xs font-semibold text-slate-800">
        {meta.longLabel} · {formatDayHeaderDate(day.date)}
      </span>
    </div>
    <button
      type="button"
      aria-label="Close Day Off settings"
      onclick={onClose}
      class="rounded p-0.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <form onsubmit={(event) => void handleSubmit(event)} class="space-y-2.5">
    <label class="flex cursor-pointer items-center gap-2 text-xs font-medium text-slate-700">
      <input
        type="checkbox"
        bind:checked={isDayOff}
        class="h-3.5 w-3.5 rounded border-slate-300 text-amber-600 focus:ring-amber-500"
      />
      <span>Mark as Day Off</span>
    </label>

    <div>
      <label
        for="day-off-reason-{day.weekday}"
        class="block text-[11px] font-medium text-slate-500"
      >
        Day Off reason (optional)
      </label>
      <input
        id="day-off-reason-{day.weekday}"
        type="text"
        aria-label="Day Off reason"
        placeholder="e.g. Public Holiday, Teacher Prep…"
        bind:value={reason}
        oninput={() => {
          if (reason.trim().length > 0) {
            isDayOff = true;
          }
        }}
        class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-amber-400 focus:bg-white focus:outline-none"
      />
    </div>

    <p class="text-[11px] leading-snug text-slate-400">
      Placed items and notes stay intact and draggable to other days or the Unscheduled Tray.
    </p>

    <div class="flex items-center justify-end gap-2 pt-1">
      <button
        type="button"
        onclick={onClose}
        class="rounded-lg px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
      >
        Cancel
      </button>
      <button
        type="submit"
        disabled={isSubmitting}
        class="rounded-lg bg-slate-900 px-3 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-50"
      >
        Save
      </button>
    </div>
  </form>

  {#if day.isExtraDay && onRemoveExtraDay}
    <div class="mt-3 border-t border-slate-100 pt-2.5">
      <button
        type="button"
        disabled={isSubmitting}
        onclick={() => void handleRemoveExtra()}
        class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs font-semibold text-rose-700 transition hover:bg-rose-100 disabled:opacity-50"
      >
        <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Remove extra {meta.longLabel}</span>
      </button>
      <p class="mt-1 text-center text-[10px] text-slate-400">
        Any placed items move safely to the Unscheduled Tray.
      </p>
    </div>
  {/if}
</div>
