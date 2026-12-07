<script lang="ts">
  import { untrack } from 'svelte';
  import { RotateCcw, SlidersHorizontal, X } from 'lucide-svelte';
  import type { TimetableSlot, TimetableWeekDay, TimetableWeekRow } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import {
    formatTimeRange,
    getWeekdayMeta,
    isEndTimeAfterStartTime,
    isValidHhmm,
  } from '$lib/utils/timetableDate';

  interface Props {
    row: TimetableWeekRow;
    day: TimetableWeekDay;
    slot: TimetableSlot | null;
    alignRight?: boolean;
    onSave: (overrides: {
      labelOverride: string | null;
      timeOverride: string | null;
      noPlanNeededOverride: boolean | null;
      clearNoPlanNeededOverride: boolean;
    }) => Promise<boolean>;
    onClose: () => void;
  }

  let {
    row,
    day,
    slot,
    alignRight = false,
    onSave,
    onClose,
  }: Props = $props();

  let labelDraft = $state(untrack(() => slot?.labelOverride ?? ''));
  let timeDraft = $state(untrack(() => slot?.timeOverride ?? ''));
  let noPlanDraft = $state(untrack(() => slot?.effectiveNoPlanNeeded ?? false));
  let validationError = $state<string | null>(null);
  let isSubmitting = $state(false);

  const meta = $derived(getWeekdayMeta(day.weekday));
  const triggerKey = $derived(`slot-override:${row.id}:${day.weekday}`);
  const defaultLabel = $derived(slot?.baseLabel ?? row.defaultLabel ?? null);
  const defaultNoPlanNeeded = $derived(slot?.baseNoPlanNeeded ?? false);
  const defaultTimeLabel = $derived(formatTimeRange(row.startTime, row.endTime));
  const hasAnyOverride = $derived(
    Boolean(slot?.labelOverride) ||
      Boolean(slot?.timeOverride) ||
      slot?.noPlanNeededOverride !== null && slot?.noPlanNeededOverride !== undefined
  );

  function validateTimeOverride(value: string): string | null {
    const trimmed = value.trim();
    if (!trimmed) {
      return null;
    }
    const parts = trimmed.includes('–')
      ? trimmed.split('–')
      : trimmed.includes('-')
        ? trimmed.split('-')
        : [trimmed];
    if (parts.length > 2 || !parts.every((part) => isValidHhmm(part))) {
      return 'Use HH:MM or HH:MM–HH:MM (24-hour time, e.g. 11:00).';
    }
    if (parts.length === 2 && !isEndTimeAfterStartTime(parts[0], parts[1])) {
      return 'End time must be after start time.';
    }
    return null;
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (isSubmitting) {
      return;
    }
    const trimmedTime = timeDraft.trim();
    const timeError = validateTimeOverride(trimmedTime);
    if (timeError) {
      validationError = timeError;
      return;
    }
    validationError = null;
    isSubmitting = true;
    try {
      const trimmedLabel = labelDraft.trim();
      const matchesDefaultNoPlan = noPlanDraft === defaultNoPlanNeeded;
      const saved = await onSave({
        labelOverride: trimmedLabel.length > 0 ? trimmedLabel : '',
        timeOverride: trimmedTime.length > 0 ? trimmedTime : '',
        noPlanNeededOverride: matchesDefaultNoPlan ? null : noPlanDraft,
        clearNoPlanNeededOverride: matchesDefaultNoPlan,
      });
      if (saved) {
        onClose();
      } else {
        validationError = 'Could not save Slot override. Your draft was kept — try again.';
      }
    } finally {
      isSubmitting = false;
    }
  }

  async function handleReset() {
    if (isSubmitting) {
      return;
    }
    validationError = null;
    isSubmitting = true;
    try {
      const saved = await onSave({
        labelOverride: '',
        timeOverride: '',
        noPlanNeededOverride: null,
        clearNoPlanNeededOverride: true,
      });
      if (saved) {
        onClose();
      } else {
        validationError = 'Could not reset Slot override. Please try again.';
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
  aria-label="Override {meta.shortLabel} Slot"
  data-testid="slot-override-popover"
  class="lv-popover-enter {alignRight ? 'origin-top-right' : 'origin-top-left'} fixed z-50 max-h-[calc(100vh-16px)] w-64 overflow-y-auto rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <div class="flex min-w-0 items-center gap-1.5">
      <SlidersHorizontal class="h-3.5 w-3.5 shrink-0 text-slate-600" aria-hidden="true" />
      <span class="truncate text-xs font-semibold text-slate-800">
        Override Slot · {meta.shortLabel}
      </span>
    </div>
    <button
      type="button"
      aria-label="Close Slot override"
      onclick={onClose}
      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <form onsubmit={(event) => void handleSubmit(event)} class="space-y-2.5">
    <div>
      <label
        for="slot-label-override-{row.id}-{day.weekday}"
        class="block text-[11px] font-medium text-slate-600"
      >
        Slot label (this week only)
      </label>
      <input
        id="slot-label-override-{row.id}-{day.weekday}"
        type="text"
        placeholder={defaultLabel ?? 'Row default'}
        bind:value={labelDraft}
        class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-800 placeholder:text-slate-500 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
      />
    </div>

    <div>
      <label
        for="slot-time-override-{row.id}-{day.weekday}"
        class="block text-[11px] font-medium text-slate-600"
      >
        Displayed time (HH:MM or HH:MM–HH:MM)
      </label>
      <input
        id="slot-time-override-{row.id}-{day.weekday}"
        type="text"
        placeholder={defaultTimeLabel}
        bind:value={timeDraft}
        class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs tabular-nums text-slate-800 placeholder:text-slate-500 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
      />
    </div>

    <label class="flex cursor-pointer items-center gap-2 text-xs font-medium text-slate-700">
      <input
        type="checkbox"
        bind:checked={noPlanDraft}
        class="h-3.5 w-3.5 rounded border-slate-300 text-slate-800 focus:ring-emerald-600/50"
      />
      <span>No plan needed</span>
    </label>

    {#if validationError}
      <p role="alert" class="rounded-md bg-rose-50 px-2 py-1 text-[11px] text-rose-700">
        {validationError}
      </p>
    {/if}

    <div class="flex items-center justify-between gap-2 pt-1">
      <button
        type="button"
        disabled={isSubmitting || !hasAnyOverride}
        onclick={() => void handleReset()}
        class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-40"
      >
        <RotateCcw class="h-3 w-3" aria-hidden="true" />
        <span>Reset to default</span>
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
</div>
