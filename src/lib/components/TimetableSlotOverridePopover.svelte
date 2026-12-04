<script lang="ts">
  import { onMount } from 'svelte';
  import { RotateCcw, SlidersHorizontal, X } from 'lucide-svelte';
  import type { TimetableSlot, TimetableWeekDay, TimetableWeekRow } from '$lib/types';
  import { formatTimeRange, getWeekdayMeta } from '$lib/utils/timetableDate';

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

  let labelDraft = $state('');
  let timeDraft = $state('');
  let noPlanDraft = $state(false);
  let validationError = $state<string | null>(null);
  let isSubmitting = $state(false);
  let popoverEl: HTMLDivElement | null = $state(null);

  const meta = $derived(getWeekdayMeta(day.weekday));
  const defaultLabel = $derived(slot?.baseLabel ?? row.defaultLabel ?? null);
  const defaultNoPlanNeeded = $derived(slot?.baseNoPlanNeeded ?? false);
  const defaultTimeLabel = $derived(formatTimeRange(row.startTime, row.endTime));
  const hasAnyOverride = $derived(
    Boolean(slot?.labelOverride) ||
      Boolean(slot?.timeOverride) ||
      slot?.noPlanNeededOverride !== null && slot?.noPlanNeededOverride !== undefined
  );

  $effect(() => {
    labelDraft = slot?.labelOverride ?? '';
    timeDraft = slot?.timeOverride ?? '';
    noPlanDraft = slot?.effectiveNoPlanNeeded ?? false;
    validationError = null;
  });

  function isValidHhmm(value: string): boolean {
    const trimmed = value.trim();
    if (!/^\d{2}:\d{2}$/.test(trimmed)) {
      return false;
    }
    const [hh, mm] = trimmed.split(':').map((n) => Number.parseInt(n, 10));
    return hh >= 0 && hh <= 23 && mm >= 0 && mm <= 59;
  }

  function isValidTimeOverride(value: string): boolean {
    const trimmed = value.trim();
    if (!trimmed) {
      return true;
    }
    const parts = trimmed.includes('–')
      ? trimmed.split('–')
      : trimmed.includes('-')
        ? trimmed.split('-')
        : [trimmed];
    if (parts.length > 2) {
      return false;
    }
    return parts.every((part) => isValidHhmm(part));
  }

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
    const trimmedTime = timeDraft.trim();
    if (!isValidTimeOverride(trimmedTime)) {
      validationError = 'Use HH:MM or HH:MM–HH:MM (24-hour time, e.g. 11:00).';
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
      }
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div
  bind:this={popoverEl}
  role="dialog"
  aria-label="Override {meta.shortLabel} Slot"
  data-testid="slot-override-popover"
  class="absolute {alignRight ? 'right-0' : 'left-0'} top-full z-30 mt-1.5 w-64 rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <div class="flex min-w-0 items-center gap-1.5">
      <SlidersHorizontal class="h-3.5 w-3.5 shrink-0 text-amber-600" aria-hidden="true" />
      <span class="truncate text-xs font-semibold text-slate-800">
        Override Slot · {meta.shortLabel}
      </span>
    </div>
    <button
      type="button"
      aria-label="Close Slot override"
      onclick={onClose}
      class="rounded p-0.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <form onsubmit={(event) => void handleSubmit(event)} class="space-y-2.5">
    <div>
      <label
        for="slot-label-override-{row.id}-{day.weekday}"
        class="block text-[11px] font-medium text-slate-500"
      >
        Slot label (this week only)
      </label>
      <input
        id="slot-label-override-{row.id}-{day.weekday}"
        type="text"
        aria-label="Slot label"
        placeholder={defaultLabel ?? 'Row default'}
        bind:value={labelDraft}
        class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-amber-400 focus:bg-white focus:outline-none"
      />
    </div>

    <div>
      <label
        for="slot-time-override-{row.id}-{day.weekday}"
        class="block text-[11px] font-medium text-slate-500"
      >
        Displayed time (HH:MM)
      </label>
      <input
        id="slot-time-override-{row.id}-{day.weekday}"
        type="text"
        aria-label="Displayed time"
        placeholder={defaultTimeLabel}
        bind:value={timeDraft}
        class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs tabular-nums text-slate-800 placeholder:text-slate-400 focus:border-amber-400 focus:bg-white focus:outline-none"
      />
    </div>

    <label class="flex cursor-pointer items-center gap-2 text-xs font-medium text-slate-700">
      <input
        type="checkbox"
        bind:checked={noPlanDraft}
        class="h-3.5 w-3.5 rounded border-slate-300 text-slate-800 focus:ring-slate-500"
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
        class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium text-slate-500 transition hover:bg-slate-100 hover:text-slate-800 disabled:opacity-40"
      >
        <RotateCcw class="h-3 w-3" aria-hidden="true" />
        <span>Reset to default</span>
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
</div>
