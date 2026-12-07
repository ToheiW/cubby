<script lang="ts">
  import { untrack } from 'svelte';
  import { Clock, X } from 'lucide-svelte';
  import type { TimetableWeekRow } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import { isEndTimeAfterStartTime, isValidHhmm } from '$lib/utils/timetableDate';

  interface Props {
    row?: TimetableWeekRow | null;
    openUpward?: boolean;
    triggerKey?: string;
    onSave: (input: {
      rowId?: string | null;
      startTime: string;
      endTime: string | null;
      defaultLabel: string | null;
    }) => Promise<boolean>;
    onClose: () => void;
  }

  let { row = null, openUpward = false, triggerKey, onSave, onClose }: Props = $props();

  let startTime = $state(untrack(() => row?.startTime ?? '15:00'));
  let endTime = $state(untrack(() => row?.endTime ?? ''));
  let defaultLabel = $state(untrack(() => row?.defaultLabel ?? ''));
  let validationError = $state<string | null>(null);
  let isSubmitting = $state(false);

  const isEditing = $derived(row !== null);
  const effectiveTriggerKey = $derived(triggerKey ?? (row ? `week-row:${row.id}` : 'week-row:new'));

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (isSubmitting) {
      return;
    }
    const trimmedStart = startTime.trim();
    const trimmedEnd = endTime.trim();
    if (!isValidHhmm(trimmedStart)) {
      validationError = 'Start time must use HH:MM 24-hour format (e.g. 15:00).';
      return;
    }
    if (trimmedEnd && !isValidHhmm(trimmedEnd)) {
      validationError = 'End time must use HH:MM 24-hour format (e.g. 16:00).';
      return;
    }
    if (trimmedEnd && !isEndTimeAfterStartTime(trimmedStart, trimmedEnd)) {
      validationError = 'End time must be after start time.';
      return;
    }
    validationError = null;
    isSubmitting = true;
    try {
      const trimmedLabel = defaultLabel.trim();
      const saved = await onSave({
        rowId: row?.id ?? null,
        startTime: trimmedStart,
        endTime: trimmedEnd.length > 0 ? trimmedEnd : null,
        defaultLabel: trimmedLabel.length > 0 ? trimmedLabel : null,
      });
      if (saved) {
        onClose();
      } else {
        validationError = isEditing
          ? 'Could not save row changes. Your draft was kept — try again.'
          : 'Could not add row. Your draft was kept — try again.';
      }
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div
  use:portalPopover={{ triggerKey: effectiveTriggerKey, preferUpward: openUpward }}
  use:popoverDismiss={{ onClose, triggerKey: effectiveTriggerKey }}
  use:focusTrap={{ trap: false }}
  role="dialog"
  aria-label={isEditing ? 'Edit week row' : 'Add week-only row'}
  data-testid="week-row-popover"
  class="{openUpward ? 'lv-popover-up-enter origin-bottom-left' : 'lv-popover-enter origin-top-left'} fixed z-50 max-h-[calc(100vh-16px)] w-64 overflow-y-auto rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <div class="flex items-center gap-1.5">
      <Clock class="h-3.5 w-3.5 text-slate-600" aria-hidden="true" />
      <span class="text-xs font-semibold text-slate-800">
        {isEditing ? 'Edit Row (this week only)' : 'Add Week-Only Row'}
      </span>
    </div>
    <button
      type="button"
      aria-label="Close row editor"
      onclick={onClose}
      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <form onsubmit={(event) => void handleSubmit(event)} class="space-y-2.5">
    <div class="grid grid-cols-2 gap-2">
      <div>
        <label for="week-row-start-{row?.id ?? 'new'}" class="block text-[11px] font-medium text-slate-600">
          Start time
        </label>
        <input
          id="week-row-start-{row?.id ?? 'new'}"
          type="text"
          placeholder="15:00"
          bind:value={startTime}
          class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs tabular-nums text-slate-800 placeholder:text-slate-500 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
        />
      </div>
      <div>
        <label for="week-row-end-{row?.id ?? 'new'}" class="block text-[11px] font-medium text-slate-600">
          End time (opt.)
        </label>
        <input
          id="week-row-end-{row?.id ?? 'new'}"
          type="text"
          placeholder="16:00"
          bind:value={endTime}
          class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs tabular-nums text-slate-800 placeholder:text-slate-500 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
        />
      </div>
    </div>

    <div>
      <label for="week-row-label-{row?.id ?? 'new'}" class="block text-[11px] font-medium text-slate-600">
        Default label (optional)
      </label>
      <input
        id="week-row-label-{row?.id ?? 'new'}"
        type="text"
        placeholder="e.g. Parent Showcase"
        bind:value={defaultLabel}
        class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-800 placeholder:text-slate-500 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
      />
    </div>

    {#if validationError}
      <p role="alert" class="rounded-md bg-rose-50 px-2 py-1 text-[11px] text-rose-700">
        {validationError}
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
        {isEditing ? 'Save' : 'Add Row'}
      </button>
    </div>
  </form>
</div>
