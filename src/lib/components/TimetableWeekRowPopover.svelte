<script lang="ts">
  import { onMount } from 'svelte';
  import { Clock, X } from 'lucide-svelte';
  import type { TimetableWeekRow } from '$lib/types';

  interface Props {
    row?: TimetableWeekRow | null;
    openUpward?: boolean;
    onSave: (input: {
      rowId?: string | null;
      startTime: string;
      endTime: string | null;
      defaultLabel: string | null;
    }) => Promise<boolean>;
    onClose: () => void;
  }

  let { row = null, openUpward = false, onSave, onClose }: Props = $props();

  let startTime = $state('15:00');
  let endTime = $state('');
  let defaultLabel = $state('');
  let validationError = $state<string | null>(null);
  let isSubmitting = $state(false);
  let popoverEl: HTMLDivElement | null = $state(null);

  const isEditing = $derived(row !== null);

  $effect(() => {
    startTime = row?.startTime ?? '15:00';
    endTime = row?.endTime ?? '';
    defaultLabel = row?.defaultLabel ?? '';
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
      }
    } finally {
      isSubmitting = false;
    }
  }
</script>

<div
  bind:this={popoverEl}
  role="dialog"
  aria-label={isEditing ? 'Edit week row' : 'Add week-only row'}
  data-testid="week-row-popover"
  class="absolute left-0 {openUpward
    ? 'bottom-full mb-1.5'
    : 'top-full mt-1.5'} z-30 w-64 rounded-xl border border-slate-200 bg-white p-3 shadow-xl ring-1 ring-slate-900/5"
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
      class="rounded p-0.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <form onsubmit={(event) => void handleSubmit(event)} class="space-y-2.5">
    <div class="grid grid-cols-2 gap-2">
      <div>
        <label for="week-row-start-{row?.id ?? 'new'}" class="block text-[11px] font-medium text-slate-500">
          Start time
        </label>
        <input
          id="week-row-start-{row?.id ?? 'new'}"
          type="text"
          aria-label="Start time"
          placeholder="15:00"
          bind:value={startTime}
          class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs tabular-nums text-slate-800 placeholder:text-slate-400 focus:border-slate-400 focus:bg-white focus:outline-none"
        />
      </div>
      <div>
        <label for="week-row-end-{row?.id ?? 'new'}" class="block text-[11px] font-medium text-slate-500">
          End time (opt.)
        </label>
        <input
          id="week-row-end-{row?.id ?? 'new'}"
          type="text"
          aria-label="End time"
          placeholder="16:00"
          bind:value={endTime}
          class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs tabular-nums text-slate-800 placeholder:text-slate-400 focus:border-slate-400 focus:bg-white focus:outline-none"
        />
      </div>
    </div>

    <div>
      <label for="week-row-label-{row?.id ?? 'new'}" class="block text-[11px] font-medium text-slate-500">
        Default label (optional)
      </label>
      <input
        id="week-row-label-{row?.id ?? 'new'}"
        type="text"
        aria-label="Default label"
        placeholder="e.g. Parent Showcase"
        bind:value={defaultLabel}
        class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-slate-400 focus:bg-white focus:outline-none"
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
        class="rounded-lg px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
      >
        Cancel
      </button>
      <button
        type="submit"
        disabled={isSubmitting}
        class="rounded-lg bg-slate-900 px-3 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-50"
      >
        {isEditing ? 'Save' : 'Add Row'}
      </button>
    </div>
  </form>
</div>
