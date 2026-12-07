<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import {
    ArrowDown,
    ArrowUp,
    ChevronDown,
    Plus,
    RotateCcw,
    Sparkles,
    Trash2,
    X,
  } from 'lucide-svelte';
  import type { SaveScheduleTemplateInput, ScheduleTemplate } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import {
    WEEKDAY_META,
    createKindergartenStarterSchedule,
    getNextRowTimeRange,
    getWeekdayMeta,
    isEndTimeAfterStartTime,
    isValidHhmm,
  } from '$lib/utils/timetableDate';

  interface Props {
    template: ScheduleTemplate;
    isSaving?: boolean;
    saveError?: string | null;
    onSave: (input: SaveScheduleTemplateInput) => Promise<boolean>;
    onClose: () => void;
  }

  interface EditableSlot {
    labelOverride: string;
    noPlanNeeded: boolean;
  }

  interface EditableRow {
    clientKey: string;
    id: string | null;
    startTime: string;
    endTime: string;
    defaultLabel: string;
    slotsByWeekday: Record<number, EditableSlot>;
    varyByWeekdayOpen: boolean;
  }

  let { template, isSaving = false, saveError = null, onSave, onClose }: Props = $props();

  let nextClientKey = 1;
  function makeClientKey(prefix: string): string {
    return `${prefix}-${nextClientKey++}`;
  }

  function createEmptySlotsMap(): Record<number, EditableSlot> {
    const map: Record<number, EditableSlot> = {};
    for (const day of WEEKDAY_META) {
      map[day.weekday] = { labelOverride: '', noPlanNeeded: false };
    }
    return map;
  }

  function rowVariesByWeekday(
    slotsByWeekday: Record<number, EditableSlot>,
    weekdays: number[]
  ): boolean {
    if (weekdays.length === 0) {
      return false;
    }
    const firstNoPlan = Boolean(slotsByWeekday[weekdays[0]]?.noPlanNeeded);
    for (const weekday of weekdays) {
      const slot = slotsByWeekday[weekday];
      if ((slot?.labelOverride ?? '').trim().length > 0) {
        return true;
      }
      if (Boolean(slot?.noPlanNeeded) !== firstNoPlan) {
        return true;
      }
    }
    return false;
  }

  function syncInactiveWeekdaysIfUniform(
    slotsByWeekday: Record<number, EditableSlot>,
    weekdays: number[]
  ) {
    if (weekdays.length === 0 || rowVariesByWeekday(slotsByWeekday, weekdays)) {
      return;
    }
    const uniformNoPlan = Boolean(slotsByWeekday[weekdays[0]]?.noPlanNeeded);
    for (const day of WEEKDAY_META) {
      if (!weekdays.includes(day.weekday)) {
        slotsByWeekday[day.weekday] = {
          labelOverride: '',
          noPlanNeeded: uniformNoPlan,
        };
      }
    }
  }

  function getRowUniformNoPlan(row: EditableRow): boolean {
    if (activeWeekdays.length === 0) {
      return false;
    }
    return activeWeekdays.every((weekday) => Boolean(row.slotsByWeekday[weekday]?.noPlanNeeded));
  }

  function setRowUniformNoPlan(row: EditableRow, checked: boolean) {
    for (const day of WEEKDAY_META) {
      if (!row.slotsByWeekday[day.weekday]) {
        row.slotsByWeekday[day.weekday] = { labelOverride: '', noPlanNeeded: checked };
      } else {
        row.slotsByWeekday[day.weekday].noPlanNeeded = checked;
      }
    }
  }

  function hydrateRowsFromTemplate(source: ScheduleTemplate): EditableRow[] {
    return source.rows.map((row) => {
      const slotsByWeekday = createEmptySlotsMap();
      for (const slot of row.slots) {
        slotsByWeekday[slot.weekday] = {
          labelOverride: slot.labelOverride ?? '',
          noPlanNeeded: slot.noPlanNeeded,
        };
      }
      const varies = rowVariesByWeekday(slotsByWeekday, source.activeWeekdays);
      syncInactiveWeekdaysIfUniform(slotsByWeekday, source.activeWeekdays);
      return {
        clientKey: row.id,
        id: row.id,
        startTime: row.startTime,
        endTime: row.endTime ?? '',
        defaultLabel: row.defaultLabel ?? '',
        slotsByWeekday,
        varyByWeekdayOpen: varies,
      };
    });
  }

  let activeWeekdays = $state<number[]>(untrack(() => [...template.activeWeekdays]));
  let rows = $state<EditableRow[]>(untrack(() => hydrateRowsFromTemplate(template)));
  let validationError = $state<string | null>(null);
  let showDiscardConfirm = $state(false);
  let deletedRowUndo = $state<{ row: EditableRow; index: number; label: string } | null>(null);
  let undoTimer: ReturnType<typeof setTimeout> | null = null;
  const displayError = $derived(validationError ?? saveError);

  function serializeDraft(weekdays: number[], draftRows: EditableRow[]): string {
    return JSON.stringify({
      activeWeekdays: weekdays,
      rows: draftRows.map((row) => ({
        id: row.id,
        startTime: row.startTime,
        endTime: row.endTime,
        defaultLabel: row.defaultLabel,
        slots: WEEKDAY_META.map((d) => ({
          w: d.weekday,
          l: row.slotsByWeekday[d.weekday]?.labelOverride ?? '',
          n: Boolean(row.slotsByWeekday[d.weekday]?.noPlanNeeded),
        })),
      })),
    });
  }

  const initialSnapshot = untrack(() => serializeDraft(activeWeekdays, rows));
  const isDirty = $derived(serializeDraft(activeWeekdays, rows) !== initialSnapshot);

  $effect(() => {
    if (!isDirty) {
      showDiscardConfirm = false;
    }
  });

  function requestClose() {
    if (isSaving) {
      return;
    }
    if (isDirty && !showDiscardConfirm) {
      showDiscardConfirm = true;
      return;
    }
    onClose();
  }

  function clearDeletedRowUndo() {
    if (undoTimer) {
      clearTimeout(undoTimer);
      undoTimer = null;
    }
    deletedRowUndo = null;
  }

  onDestroy(() => {
    if (undoTimer) {
      clearTimeout(undoTimer);
      undoTimer = null;
    }
  });

  function toggleWeekday(weekday: number) {
    validationError = null;
    if (activeWeekdays.includes(weekday)) {
      if (activeWeekdays.length <= 1) {
        validationError = 'Keep at least one active weekday in your Schedule Template.';
        return;
      }
      activeWeekdays = activeWeekdays.filter((d) => d !== weekday);
    } else {
      activeWeekdays = [...activeWeekdays, weekday].sort((a, b) => a - b);
    }
  }

  function addRow() {
    validationError = null;
    const { startTime, endTime } = getNextRowTimeRange(rows[rows.length - 1]);
    rows = [
      ...rows,
      {
        clientKey: makeClientKey('new-row'),
        id: null,
        startTime,
        endTime,
        defaultLabel: '',
        slotsByWeekday: createEmptySlotsMap(),
        varyByWeekdayOpen: false,
      },
    ];
  }

  function removeRow(index: number) {
    validationError = null;
    const removed = rows[index];
    if (!removed) {
      return;
    }
    const label = removed.defaultLabel.trim() || removed.startTime.trim() || `Row ${index + 1}`;
    rows = rows.filter((_, i) => i !== index);
    clearDeletedRowUndo();
    deletedRowUndo = { row: removed, index, label };
    undoTimer = setTimeout(() => {
      deletedRowUndo = null;
      undoTimer = null;
    }, 6000);
  }

  function undoRemoveRow() {
    if (!deletedRowUndo) {
      return;
    }
    const { row, index } = deletedRowUndo;
    const insertAt = Math.max(0, Math.min(index, rows.length));
    const next = [...rows];
    next.splice(insertAt, 0, row);
    rows = next;
    clearDeletedRowUndo();
  }

  function moveRow(index: number, delta: -1 | 1) {
    const target = index + delta;
    if (target < 0 || target >= rows.length) {
      return;
    }
    const next = [...rows];
    const [moved] = next.splice(index, 1);
    next.splice(target, 0, moved);
    rows = next;
  }

  function loadStarterPresetIntoDraft() {
    validationError = null;
    clearDeletedRowUndo();
    const preset = createKindergartenStarterSchedule();
    activeWeekdays = [...preset.activeWeekdays];
    rows = preset.rows.map((row) => {
      const slotsByWeekday = createEmptySlotsMap();
      for (const slot of row.slots ?? []) {
        slotsByWeekday[slot.weekday] = {
          labelOverride: slot.labelOverride ?? '',
          noPlanNeeded: Boolean(slot.noPlanNeeded),
        };
      }
      const varies = rowVariesByWeekday(slotsByWeekday, preset.activeWeekdays);
      syncInactiveWeekdaysIfUniform(slotsByWeekday, preset.activeWeekdays);
      return {
        clientKey: makeClientKey('preset-row'),
        id: null,
        startTime: row.startTime,
        endTime: row.endTime ?? '',
        defaultLabel: row.defaultLabel ?? '',
        slotsByWeekday,
        varyByWeekdayOpen: varies,
      };
    });
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (activeWeekdays.length === 0) {
      validationError = 'Select at least one active weekday.';
      return;
    }

    for (let i = 0; i < rows.length; i += 1) {
      const row = rows[i];
      if (!isValidHhmm(row.startTime)) {
        validationError = `Row ${i + 1}: Start time must use 24-hour HH:MM format (e.g. 08:30).`;
        return;
      }
      if (row.endTime.trim().length > 0 && !isValidHhmm(row.endTime)) {
        validationError = `Row ${i + 1}: End time must use 24-hour HH:MM format (e.g. 09:15).`;
        return;
      }
      if (row.endTime.trim().length > 0 && !isEndTimeAfterStartTime(row.startTime, row.endTime)) {
        validationError = `Row ${i + 1}: End time must be after start time.`;
        return;
      }
    }

    validationError = null;
    const payload: SaveScheduleTemplateInput = {
      activeWeekdays: [...activeWeekdays],
      rows: rows.map((row) => ({
        id: row.id,
        startTime: row.startTime.trim(),
        endTime: row.endTime.trim().length > 0 ? row.endTime.trim() : null,
        defaultLabel: row.defaultLabel.trim().length > 0 ? row.defaultLabel.trim() : null,
        slots: activeWeekdays.map((weekday) => {
          const slot = row.slotsByWeekday[weekday] ?? { labelOverride: '', noPlanNeeded: false };
          return {
            weekday,
            labelOverride:
              slot.labelOverride.trim().length > 0 ? slot.labelOverride.trim() : null,
            noPlanNeeded: slot.noPlanNeeded,
          };
        }),
      })),
    };

    await onSave(payload);
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !isSaving) {
      event.preventDefault();
      if (showDiscardConfirm) {
        showDiscardConfirm = false;
      } else {
        requestClose();
      }
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  onclick={(event) => {
    if (event.target === event.currentTarget) {
      requestClose();
    }
  }}
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="schedule-template-modal-title"
    class="lv-modal-enter flex max-h-[90vh] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <div class="flex items-center justify-between border-b border-slate-100 px-6 py-4">
      <div>
        <h2 id="schedule-template-modal-title" class="text-base font-semibold text-slate-900">
          Edit Schedule Template
        </h2>
        <p class="mt-0.5 text-xs text-slate-500">
          Untouched future weeks inherit these defaults automatically. Past and edited weeks keep
          their own saved layout.
        </p>
      </div>
      <button
        type="button"
        aria-label="Close"
        disabled={isSaving}
        onclick={requestClose}
        class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <form onsubmit={handleSubmit} class="flex min-h-0 flex-1 flex-col">
      <div class="min-h-0 flex-1 space-y-6 overflow-y-auto px-6 py-5">
        {#if displayError}
          <div
            role="alert"
            class="rounded-xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs font-medium text-rose-700"
          >
            {displayError}
          </div>
        {/if}

        <!-- Active weekdays -->
        <div>
          <div class="text-xs font-semibold text-slate-800">Active Weekdays</div>
          <p class="mt-0.5 text-xs text-slate-500">
            Monday–Friday are active by default. Toggle Saturday or Sunday if your class meets on
            weekends.
          </p>
          <div
            role="group"
            aria-label="Active weekdays"
            class="mt-2.5 flex flex-wrap items-center gap-2"
          >
            {#each WEEKDAY_META as day (day.weekday)}
              {@const active = activeWeekdays.includes(day.weekday)}
              <button
                type="button"
                aria-pressed={active}
                aria-label="Toggle {day.longLabel}"
                onclick={() => toggleWeekday(day.weekday)}
                class="rounded-lg border px-3 py-1.5 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {active
                  ? 'border-slate-900 bg-slate-900 text-white shadow-2xs'
                  : 'border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50'}"
              >
                {day.shortLabel}
              </button>
            {/each}
          </div>
        </div>

        <!-- Daily time rows & per-weekday Slots -->
        <div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <div class="text-xs font-semibold text-slate-800">Daily Time Rows & Slot Labels</div>
              <p class="mt-0.5 text-xs text-slate-500">
                Leave a weekday Slot blank to inherit the row default label. Flag routine Slots
                like P.E. or Lunch as "No plan needed".
              </p>
            </div>
            <div class="flex items-center gap-2">
              {#if rows.length === 0}
                <button
                  type="button"
                  onclick={loadStarterPresetIntoDraft}
                  class="inline-flex items-center gap-1.5 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-1.5 text-xs font-semibold text-emerald-800 transition hover:bg-emerald-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                >
                  <Sparkles class="h-3.5 w-3.5" />
                  <span>Load Kindergarten Starter</span>
                </button>
              {/if}
              <button
                type="button"
                onclick={addRow}
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
              >
                <Plus class="h-3.5 w-3.5" />
                <span>Add Time Row</span>
              </button>
            </div>
          </div>

          {#if deletedRowUndo}
            <div
              role="status"
              aria-live="polite"
              data-testid="template-row-undo"
              class="mt-3 flex items-center justify-between gap-3 rounded-xl border border-slate-200 bg-slate-900 px-3.5 py-2 text-xs text-white shadow-xs"
            >
              <span class="truncate">Removed row '{deletedRowUndo.label}'</span>
              <div class="flex shrink-0 items-center gap-2">
                <button
                  type="button"
                  onclick={undoRemoveRow}
                  class="inline-flex items-center gap-1 rounded-md bg-white/15 px-2.5 py-1 text-xs font-semibold text-white transition hover:bg-white/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400"
                >
                  <RotateCcw class="h-3 w-3" aria-hidden="true" />
                  <span>Undo</span>
                </button>
                <button
                  type="button"
                  aria-label="Dismiss undo"
                  onclick={clearDeletedRowUndo}
                  class="rounded-md p-1 text-slate-300 transition hover:bg-white/10 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400"
                >
                  <X class="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          {/if}

          {#if rows.length === 0}
            <div
              class="mt-3 rounded-xl border border-dashed border-slate-200 bg-slate-50/70 px-6 py-8 text-center text-xs text-slate-600"
            >
              No daily time rows yet. Click <strong>Add Time Row</strong> or load the kindergarten
              starter schedule.
            </div>
          {:else}
            <div class="mt-3 space-y-3">
              {#each rows as row, index (row.clientKey)}
                {@const varies = rowVariesByWeekday(row.slotsByWeekday, activeWeekdays)}
                <div
                  data-testid="template-row-editor"
                  class="rounded-xl border border-slate-200 bg-slate-50/60 p-4"
                >
                  <!-- Row header controls -->
                  <div class="flex flex-wrap items-end justify-between gap-3">
                    <div class="flex flex-wrap items-end gap-3">
                      <div class="w-24">
                        <label
                          for="row-start-{row.clientKey}"
                          class="block text-[11px] font-semibold text-slate-600"
                        >
                          Start Time
                        </label>
                        <input
                          id="row-start-{row.clientKey}"
                          type="text"
                          inputmode="numeric"
                          aria-label="Row {index + 1} start time"
                          placeholder="08:30"
                          bind:value={row.startTime}
                          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
                        />
                      </div>

                      <div class="w-24">
                        <label
                          for="row-end-{row.clientKey}"
                          class="block text-[11px] font-semibold text-slate-600"
                        >
                          End Time
                        </label>
                        <input
                          id="row-end-{row.clientKey}"
                          type="text"
                          inputmode="numeric"
                          aria-label="Row {index + 1} end time"
                          placeholder="09:15"
                          bind:value={row.endTime}
                          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 placeholder:text-slate-500 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
                        />
                      </div>

                      <div class="w-56">
                        <label
                          for="row-label-{row.clientKey}"
                          class="block text-[11px] font-semibold text-slate-600"
                        >
                          Default Row Label
                        </label>
                        <input
                          id="row-label-{row.clientKey}"
                          type="text"
                          aria-label="Row {index + 1} default label"
                          placeholder="e.g. Circle Time"
                          bind:value={row.defaultLabel}
                          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-500 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
                        />
                      </div>
                    </div>

                    <div class="flex items-center gap-1">
                      <button
                        type="button"
                        aria-label="Move row {index + 1} up"
                        title="Move up"
                        disabled={index === 0}
                        onclick={() => moveRow(index, -1)}
                        class="rounded-lg border border-slate-200 bg-white p-1.5 text-slate-600 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-40"
                      >
                        <ArrowUp class="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        aria-label="Move row {index + 1} down"
                        title="Move down"
                        disabled={index === rows.length - 1}
                        onclick={() => moveRow(index, 1)}
                        class="rounded-lg border border-slate-200 bg-white p-1.5 text-slate-600 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-40"
                      >
                        <ArrowDown class="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        aria-label="Remove row {index + 1}"
                        title="Remove row"
                        onclick={() => removeRow(index)}
                        class="rounded-lg border border-slate-200 bg-white p-1.5 text-slate-500 transition hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                      >
                        <Trash2 class="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>

                  <!-- Row-level uniform controls & per-weekday disclosure -->
                  <div class="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/70 pt-2.5">
                    <div>
                      {#if !row.varyByWeekdayOpen}
                        {#if !varies}
                          <label
                            class="inline-flex cursor-pointer items-center gap-1.5 text-xs text-slate-700 select-none"
                          >
                            <input
                              type="checkbox"
                              aria-label="Row {index + 1} no plan needed"
                              checked={getRowUniformNoPlan(row)}
                              onchange={(event) =>
                                setRowUniformNoPlan(row, event.currentTarget.checked)}
                              class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 focus:ring-emerald-600/50"
                            />
                            <span>No plan needed</span>
                          </label>
                        {:else}
                          <span class="text-[11px] font-medium text-slate-500">
                            Custom per-weekday Slots
                          </span>
                        {/if}
                      {/if}
                    </div>

                    <button
                      type="button"
                      data-testid="vary-by-weekday-toggle"
                      aria-expanded={row.varyByWeekdayOpen}
                      aria-controls="row-weekdays-{row.clientKey}"
                      onclick={() => {
                        row.varyByWeekdayOpen = !row.varyByWeekdayOpen;
                      }}
                      class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-semibold text-slate-600 transition hover:bg-slate-200/60 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                    >
                      <ChevronDown
                        class="h-3.5 w-3.5 transition-transform duration-150 ease-[var(--ease-out)] motion-reduce:transition-none {row.varyByWeekdayOpen
                          ? 'rotate-180'
                          : ''}"
                        aria-hidden="true"
                      />
                      <span>Vary by weekday</span>
                    </button>
                  </div>

                  <!-- Per-weekday Slot overrides -->
                  {#if row.varyByWeekdayOpen}
                    <div id="row-weekdays-{row.clientKey}" class="mt-2.5 overflow-x-auto pb-0.5">
                      <div
                        class="grid gap-2"
                        style:grid-template-columns="repeat({activeWeekdays.length}, minmax(110px, 1fr))"
                      >
                        {#each activeWeekdays as weekday (weekday)}
                          {@const meta = getWeekdayMeta(weekday)}
                          {@const slot = row.slotsByWeekday[weekday]}
                          <div class="rounded-lg border border-slate-200/80 bg-white p-2">
                            <div class="text-[11px] font-semibold uppercase tracking-wide text-slate-600">
                              {meta.shortLabel}
                            </div>
                            <input
                              type="text"
                              aria-label="Row {index + 1} {meta.longLabel} label"
                              placeholder={row.defaultLabel.trim() || 'Slot label'}
                              bind:value={slot.labelOverride}
                              class="mt-1 w-full rounded-md border border-slate-200 bg-slate-50/70 px-2 py-1 text-xs text-slate-900 placeholder:text-slate-500 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
                            />
                            <label
                              class="mt-1.5 flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-600 select-none"
                            >
                              <input
                                type="checkbox"
                                aria-label="Row {index + 1} {meta.longLabel} no plan needed"
                                bind:checked={slot.noPlanNeeded}
                                class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 focus:ring-emerald-600/50"
                              />
                              <span>No plan needed</span>
                            </label>
                          </div>
                        {/each}
                      </div>
                    </div>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </div>

      {#if showDiscardConfirm}
        <div
          role="alert"
          data-testid="template-discard-confirm"
          class="flex flex-wrap items-center justify-between gap-2 border-t border-amber-200 bg-amber-50 px-6 py-3 text-xs text-amber-950"
        >
          <span class="font-medium">Discard unsaved Schedule Template changes?</span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              onclick={() => (showDiscardConfirm = false)}
              class="rounded-lg border border-amber-300 bg-white px-3 py-1.5 text-xs font-semibold text-amber-900 transition hover:bg-amber-100/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
            >
              Keep editing
            </button>
            <button
              type="button"
              onclick={onClose}
              class="rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-rose-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
            >
              Discard changes
            </button>
          </div>
        </div>
      {/if}

      <!-- Footer -->
      <div class="flex items-center justify-end gap-2.5 border-t border-slate-100 px-6 py-4">
        <button
          type="button"
          disabled={isSaving}
          onclick={requestClose}
          class="rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isSaving}
          class="rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-60"
        >
          {isSaving ? 'Saving…' : 'Save Schedule Template'}
        </button>
      </div>
    </form>
  </div>
</div>
