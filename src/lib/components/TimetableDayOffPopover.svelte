<script lang="ts">
  import { untrack } from 'svelte';
  import { CalendarOff, Trash2, X } from 'lucide-svelte';
  import type { TimetableWeekDay } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import { formatDayHeaderDate, getWeekdayMeta } from '$lib/utils/timetableDate';

  interface Props {
    day: TimetableWeekDay;
    alignRight?: boolean;
    onSave: (isDayOff: boolean, reason: string | null) => Promise<boolean>;
    onRemoveExtraDay?: () => Promise<boolean>;
    onClose: () => void;
  }

  let {
    day,
    alignRight = false,
    onSave,
    onRemoveExtraDay,
    onClose,
  }: Props = $props();

  let isDayOff = $state(untrack(() => day.isDayOff));
  let reason = $state(untrack(() => day.dayOffReason ?? ''));
  let isSubmitting = $state(false);
  let saveError = $state<string | null>(null);

  const meta = $derived(getWeekdayMeta(day.weekday));
  const triggerKey = $derived(`day-off:${day.weekday}`);

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (isSubmitting) {
      return;
    }
    saveError = null;
    isSubmitting = true;
    try {
      const trimmed = reason.trim();
      const saved = await onSave(isDayOff, isDayOff && trimmed.length > 0 ? trimmed : null);
      if (saved) {
        onClose();
      } else {
        saveError = 'Could not save Day Off settings. Your draft was kept — try again.';
      }
    } finally {
      isSubmitting = false;
    }
  }

  async function handleRemoveExtra() {
    if (!onRemoveExtraDay || isSubmitting) {
      return;
    }
    saveError = null;
    isSubmitting = true;
    try {
      const removed = await onRemoveExtraDay();
      if (removed) {
        onClose();
      } else {
        saveError = 'Could not remove extra day. Please try again.';
      }
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div
  use:portalPopover={{ triggerKey, preferAlignRight: alignRight }}
  use:popoverDismiss={{ onClose, triggerKey }}
  use:focusTrap={{ trap: false }}
  role="dialog"
  aria-label="{meta.longLabel} Day Off settings"
  data-testid="day-off-popover"
  class="lv-popover-enter {alignRight ? 'origin-top-right' : 'origin-top-left'} fixed z-50 max-h-[calc(100vh-16px)] w-64 overflow-y-auto rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <div class="flex items-center gap-1.5 min-w-0">
      <CalendarOff class="h-3.5 w-3.5 shrink-0 text-amber-700" aria-hidden="true" />
      <span class="truncate text-xs font-semibold text-slate-800">
        {meta.longLabel} · {formatDayHeaderDate(day.date)}
      </span>
    </div>
    <button
      type="button"
      aria-label="Close Day Off settings"
      onclick={onClose}
      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <form onsubmit={(event) => void handleSubmit(event)} class="space-y-2.5">
    <label class="flex cursor-pointer items-center gap-2 text-xs font-medium text-slate-700">
      <input
        type="checkbox"
        bind:checked={isDayOff}
        class="h-3.5 w-3.5 rounded border-slate-300 text-amber-600 focus:ring-emerald-600/50"
      />
      <span>Mark as Day Off</span>
    </label>

    <div>
      <label
        for="day-off-reason-{day.weekday}"
        class="block text-[11px] font-medium text-slate-600"
      >
        Day Off reason (optional)
      </label>
      <input
        id="day-off-reason-{day.weekday}"
        type="text"
        placeholder="e.g. Public Holiday, Teacher Prep…"
        bind:value={reason}
        oninput={() => {
          if (reason.trim().length > 0) {
            isDayOff = true;
          }
        }}
        class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-800 placeholder:text-slate-500 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
      />
    </div>

    <p class="text-xs leading-snug text-slate-600">
      Placed items and notes stay intact and draggable to other days or the Unscheduled Tray.
    </p>

    {#if saveError}
      <p role="alert" class="rounded-md bg-rose-50 px-2 py-1 text-[11px] text-rose-700">
        {saveError}
      </p>
    {/if}

    <div class="flex items-center justify-end gap-2 pt-1">
      <button
        type="button"
        onclick={onClose}
        class="rounded-lg px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        Cancel
      </button>
      <button
        type="submit"
        disabled={isSubmitting}
        class="rounded-lg bg-slate-900 px-3 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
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
        class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs font-semibold text-rose-700 transition hover:bg-rose-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
      >
        <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Remove extra {meta.longLabel}</span>
      </button>
      <p class="mt-1 text-center text-xs text-slate-600">
        Any placed items move safely to the Unscheduled Tray.
      </p>
    </div>
  {/if}
</div>
