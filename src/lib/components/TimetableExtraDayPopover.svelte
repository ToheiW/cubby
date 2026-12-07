<script lang="ts">
  import { CalendarPlus, Plus, Trash2, X } from 'lucide-svelte';
  import type { TimetableWeekDay } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import {
    WEEKDAY_META,
    formatDayHeaderDate,
    getWeekdayMeta,
    isoDateForWeekday,
  } from '$lib/utils/timetableDate';

  interface Props {
    weekStartDate: string;
    days: TimetableWeekDay[];
    onToggleExtraDay: (weekday: number, enabled: boolean) => Promise<boolean>;
    onClose: () => void;
  }

  let { weekStartDate, days, onToggleExtraDay, onClose }: Props = $props();

  let isSubmitting = $state(false);
  let saveError = $state<string | null>(null);

  const activeWeekdaySet = $derived(new Set(days.map((d) => d.weekday)));
  const inactiveWeekdays = $derived(
    WEEKDAY_META.filter((m) => !activeWeekdaySet.has(m.weekday))
  );
  const activeExtraDays = $derived(days.filter((d) => d.isExtraDay));

  async function handleToggle(weekday: number, enabled: boolean) {
    if (isSubmitting) {
      return;
    }
    saveError = null;
    isSubmitting = true;
    try {
      const saved = await onToggleExtraDay(weekday, enabled);
      if (saved) {
        onClose();
      } else {
        saveError = enabled
          ? 'Could not add extra day. Please try again.'
          : 'Could not remove extra day. Please try again.';
      }
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div
  use:portalPopover={{ triggerKey: 'extra-day', preferAlignRight: true }}
  use:popoverDismiss={{ onClose, triggerKey: 'extra-day' }}
  use:focusTrap={{ trap: false }}
  role="dialog"
  aria-label="Extra days for this week"
  data-testid="extra-day-popover"
  class="lv-popover-enter origin-top-right fixed z-50 max-h-[calc(100vh-16px)] w-64 overflow-y-auto rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <div class="flex items-center gap-1.5">
      <CalendarPlus class="h-3.5 w-3.5 text-sky-700" aria-hidden="true" />
      <span class="text-xs font-semibold text-slate-800">Extra Days (this week only)</span>
    </div>
    <button
      type="button"
      aria-label="Close Extra Day menu"
      onclick={onClose}
      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  {#if saveError}
    <p role="alert" class="mb-2 rounded-md bg-rose-50 px-2 py-1 text-[11px] text-rose-700">
      {saveError}
    </p>
  {/if}

  {#if inactiveWeekdays.length > 0}
    <div class="space-y-1">
      {#each inactiveWeekdays as meta (meta.weekday)}
        {@const dateStr = formatDayHeaderDate(isoDateForWeekday(weekStartDate, meta.weekday))}
        <button
          type="button"
          disabled={isSubmitting}
          aria-label="Add {meta.longLabel}"
          onclick={() => void handleToggle(meta.weekday, true)}
          class="flex w-full items-center justify-between gap-2 rounded-lg border border-slate-200/80 bg-slate-50/70 px-2.5 py-1.5 text-left text-xs font-medium text-slate-800 transition hover:border-sky-300 hover:bg-sky-50/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
        >
          <span>{meta.longLabel} · {dateStr}</span>
          <span class="inline-flex items-center gap-0.5 text-[11px] font-semibold text-sky-700">
            <Plus class="h-3 w-3" aria-hidden="true" />
            Add
          </span>
        </button>
      {/each}
    </div>
  {/if}

  {#if activeExtraDays.length > 0}
    <div class="{inactiveWeekdays.length > 0 ? 'mt-2.5 border-t border-slate-100 pt-2.5' : ''} space-y-1">
      <div class="text-[11px] font-semibold uppercase tracking-wider text-slate-600">
        Active Extra Days
      </div>
      {#each activeExtraDays as extra (extra.weekday)}
        {@const meta = getWeekdayMeta(extra.weekday)}
        <button
          type="button"
          disabled={isSubmitting}
          aria-label="Remove {meta.longLabel}"
          onclick={() => void handleToggle(extra.weekday, false)}
          class="flex w-full items-center justify-between gap-2 rounded-lg border border-rose-200/80 bg-rose-50/60 px-2.5 py-1.5 text-left text-xs font-medium text-rose-800 transition hover:bg-rose-100/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
        >
          <span>{meta.longLabel} · {formatDayHeaderDate(extra.date)}</span>
          <span class="inline-flex items-center gap-1 text-[11px] font-semibold text-rose-700">
            <Trash2 class="h-3 w-3" aria-hidden="true" />
            Remove
          </span>
        </button>
      {/each}
      <p class="pt-0.5 text-xs leading-snug text-slate-600">
        Removing an extra day moves its placed items safely to the Unscheduled Tray.
      </p>
    </div>
  {/if}
</div>
