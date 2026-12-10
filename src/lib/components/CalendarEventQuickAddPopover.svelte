<script lang="ts">
  import { untrack } from 'svelte';
  import { Clock, SlidersHorizontal, X } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import type { CalendarQuickAddState } from '$lib/store/calendar.svelte';
  import { THEME_COLORS } from '$lib/types/themeCatalog';
  import { isValidIsoDate } from '$lib/utils/calendarDate';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import { isValidHhmm, parseHhmmToMinutes } from '$lib/utils/timetableDate';

  interface Props {
    state: CalendarQuickAddState;
    onClose: () => void;
  }

  let { state: quickAdd, onClose }: Props = $props();

  const calendar = useCalendarStore();

  let title = $state('');
  let startDate = $state(untrack(() => quickAdd.startDate));
  let endDate = $state(untrack(() => quickAdd.endDate));
  let showTime = $state(false);
  let startTime = $state('');
  let endTime = $state('');
  let color = $state('sky');
  let validationError = $state<string | null>(null);
  let isSubmitting = $state(false);

  // Reset date fields whenever quickAdd target changes while open
  $effect(() => {
    startDate = quickAdd.startDate;
    endDate = quickAdd.endDate;
    validationError = null;
  });

  function validateDatesAndTimes(): string | null {
    if (!isValidIsoDate(startDate)) {
      return 'Enter a valid start date.';
    }
    if (!isValidIsoDate(endDate)) {
      return 'Enter a valid end date.';
    }
    if (endDate < startDate) {
      return 'End date must be on or after start date.';
    }
    if (showTime) {
      const s = startTime.trim();
      const e = endTime.trim();
      if (e.length > 0 && s.length === 0) {
        return 'Start time is required when end time is set.';
      }
      if (s.length > 0 && !isValidHhmm(s)) {
        return 'Start time must use HH:MM (24-hour) format.';
      }
      if (e.length > 0 && !isValidHhmm(e)) {
        return 'End time must use HH:MM (24-hour) format.';
      }
      if (s.length > 0 && e.length > 0) {
        const sMin = parseHhmmToMinutes(s);
        const eMin = parseHhmmToMinutes(e);
        if (sMin !== null && eMin !== null && eMin < sMin) {
          return 'End time must be on or after start time.';
        }
      }
    }
    return null;
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (isSubmitting) {
      return;
    }
    validationError = null;

    const trimmedTitle = title.trim();
    if (!trimmedTitle) {
      validationError = 'Event title is required.';
      return;
    }
    const dtError = validateDatesAndTimes();
    if (dtError) {
      validationError = dtError;
      return;
    }

    isSubmitting = true;
    try {
      const sTime = showTime && startTime.trim().length > 0 ? startTime.trim() : null;
      const eTime = showTime && endTime.trim().length > 0 ? endTime.trim() : null;
      const created = await calendar.createEvent({
        title: trimmedTitle,
        startDate,
        endDate,
        startTime: sTime,
        endTime: eTime,
        color,
      });
      if (created) {
        calendar.announce(`Created event "${created.title}".`);
        onClose();
      } else {
        validationError = calendar.errorMessage ?? 'Could not create Calendar Event.';
      }
    } finally {
      isSubmitting = false;
    }
  }

  async function handleMoreDetails() {
    if (isSubmitting) {
      return;
    }
    validationError = null;
    const dtError = validateDatesAndTimes();
    if (dtError) {
      validationError = dtError;
      return;
    }

    const trimmedTitle = title.trim();
    const sTime = showTime ? startTime.trim() : '';
    const eTime = showTime ? endTime.trim() : '';

    if (trimmedTitle.length > 0) {
      isSubmitting = true;
      try {
        const created = await calendar.createEvent({
          title: trimmedTitle,
          startDate,
          endDate,
          startTime: sTime.length > 0 ? sTime : null,
          endTime: eTime.length > 0 ? eTime : null,
          color,
        });
        if (created) {
          calendar.selectEvent(created.id);
          onClose();
        } else {
          validationError = calendar.errorMessage ?? 'Could not create Calendar Event.';
        }
      } finally {
        isSubmitting = false;
      }
    } else {
      calendar.openDraftEvent({
        title: '',
        startDate,
        endDate,
        startTime: sTime,
        endTime: eTime,
        color,
        notes: '',
      });
    }
  }
</script>

<div
  use:portalPopover={{
    triggerKey: quickAdd.triggerKey,
    anchor: quickAdd.anchor ?? null,
    preferAlignRight: quickAdd.triggerKey === 'calendar-new-event',
  }}
  use:popoverDismiss={{ onClose, triggerKey: quickAdd.triggerKey, stopEscapePropagation: true }}
  use:focusTrap={{ trap: false }}
  role="dialog"
  aria-label="Quick add Calendar Event"
  data-testid="calendar-quick-add-popover"
  class="lv-popover-enter fixed z-50 max-h-[calc(100vh-16px)] w-80 overflow-y-auto rounded-xl border border-slate-200 bg-white p-3.5 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="mb-2.5 flex items-center justify-between gap-2">
    <h2 class="text-xs font-semibold tracking-tight text-slate-900">New Calendar Event</h2>
    <button
      type="button"
      aria-label="Close quick add"
      onclick={onClose}
      class="flex h-6 w-6 items-center justify-center rounded-md text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <form onsubmit={(e) => void handleSubmit(e)} class="space-y-3">
    <div>
      <label for="calendar-quick-add-title" class="sr-only">Event title</label>
      <input
        id="calendar-quick-add-title"
        type="text"
        data-autofocus
        placeholder="e.g. Christmas Performance, Spirit Week…"
        bind:value={title}
        class="w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-sm font-medium text-slate-900 placeholder:font-normal placeholder:text-slate-400 transition focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
      />
    </div>

    <div class="grid grid-cols-2 gap-2">
      <div>
        <label
          for="calendar-quick-add-start-date"
          class="block text-[11px] font-medium text-slate-600"
        >
          Start date
        </label>
        <input
          id="calendar-quick-add-start-date"
          type="date"
          value={startDate}
          oninput={(e) => {
            startDate = (e.currentTarget as HTMLInputElement).value;
            if (endDate < startDate) {
              endDate = startDate;
            }
          }}
          onchange={(e) => {
            startDate = (e.currentTarget as HTMLInputElement).value;
            if (endDate < startDate) {
              endDate = startDate;
            }
          }}
          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs tabular-nums text-slate-800 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>
      <div>
        <label
          for="calendar-quick-add-end-date"
          class="block text-[11px] font-medium text-slate-600"
        >
          End date
        </label>
        <input
          id="calendar-quick-add-end-date"
          type="date"
          min={startDate}
          value={endDate}
          oninput={(e) => {
            endDate = (e.currentTarget as HTMLInputElement).value;
          }}
          onchange={(e) => {
            endDate = (e.currentTarget as HTMLInputElement).value;
          }}
          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs tabular-nums text-slate-800 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>
    </div>

    {#if !showTime}
      <button
        type="button"
        onclick={() => {
          showTime = true;
        }}
        class="inline-flex items-center gap-1.5 rounded-md px-1.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        <Clock class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
        <span>Add time</span>
      </button>
    {:else}
      <div class="rounded-lg border border-slate-200/80 bg-slate-50/70 p-2">
        <div class="mb-1.5 flex items-center justify-between">
          <span class="text-[11px] font-medium text-slate-600">Time (24h HH:MM)</span>
          <button
            type="button"
            onclick={() => {
              showTime = false;
              startTime = '';
              endTime = '';
              validationError = null;
            }}
            class="text-[11px] font-medium text-slate-500 hover:text-slate-800"
          >
            All day
          </button>
        </div>
        <div class="grid grid-cols-2 gap-2">
          <div>
            <label for="calendar-quick-add-start-time" class="sr-only">Start time</label>
            <input
              id="calendar-quick-add-start-time"
              type="text"
              inputmode="numeric"
              placeholder="09:00"
              bind:value={startTime}
              class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs tabular-nums text-slate-800 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>
          <div>
            <label for="calendar-quick-add-end-time" class="sr-only">End time</label>
            <input
              id="calendar-quick-add-end-time"
              type="text"
              inputmode="numeric"
              placeholder="10:30"
              bind:value={endTime}
              class="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs tabular-nums text-slate-800 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>
        </div>
      </div>
    {/if}

    <!-- 10-swatch curated color palette -->
    <div>
      <span class="block text-[11px] font-medium text-slate-600">Color</span>
      <div class="mt-1.5 flex flex-wrap items-center gap-1.5" role="group" aria-label="Event color">
        {#each THEME_COLORS as swatch (swatch.id)}
          {@const selected = color === swatch.id}
          <button
            type="button"
            aria-label={swatch.label}
            aria-pressed={selected}
            title={swatch.label}
            onclick={() => {
              color = swatch.id;
            }}
            class="flex h-6 w-6 items-center justify-center rounded-full transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1 {selected
              ? 'ring-2 ring-slate-900 ring-offset-1'
              : 'hover:scale-110'}"
          >
            <span class="h-4 w-4 rounded-full {swatch.swatchClass}" aria-hidden="true"></span>
          </button>
        {/each}
      </div>
    </div>

    {#if validationError}
      <p
        role="alert"
        class="rounded-lg border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs text-rose-700"
      >
        {validationError}
      </p>
    {/if}

    <div class="flex items-center justify-between gap-2 border-t border-slate-100 pt-2.5">
      <button
        type="button"
        disabled={isSubmitting}
        onclick={() => void handleMoreDetails()}
        class="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:opacity-50"
      >
        <SlidersHorizontal class="h-3 w-3" aria-hidden="true" />
        <span>More details…</span>
      </button>

      <div class="flex items-center gap-1.5">
        <button
          type="button"
          onclick={onClose}
          class="rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isSubmitting}
          class="lv-press rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:opacity-50"
        >
          Add Event
        </button>
      </div>
    </div>
  </form>
</div>
