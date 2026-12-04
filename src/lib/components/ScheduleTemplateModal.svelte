<script lang="ts">
  import { ArrowDown, ArrowUp, Plus, Sparkles, Trash2, X } from 'lucide-svelte';
  import type { SaveScheduleTemplateInput, ScheduleTemplate } from '$lib/types';
  import {
    WEEKDAY_META,
    createKindergartenStarterSchedule,
    getWeekdayMeta,
  } from '$lib/utils/timetableDate';

  interface Props {
    template: ScheduleTemplate;
    isSaving?: boolean;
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
  }

  let { template, isSaving = false, onSave, onClose }: Props = $props();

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

  function hydrateRowsFromTemplate(source: ScheduleTemplate): EditableRow[] {
    return source.rows.map((row) => {
      const slotsByWeekday = createEmptySlotsMap();
      for (const slot of row.slots) {
        slotsByWeekday[slot.weekday] = {
          labelOverride: slot.labelOverride ?? '',
          noPlanNeeded: slot.noPlanNeeded,
        };
      }
      return {
        clientKey: row.id,
        id: row.id,
        startTime: row.startTime,
        endTime: row.endTime ?? '',
        defaultLabel: row.defaultLabel ?? '',
        slotsByWeekday,
      };
    });
  }

  let activeWeekdays = $state<number[]>([1, 2, 3, 4, 5]);
  let rows = $state<EditableRow[]>([]);
  let validationError = $state<string | null>(null);

  $effect(() => {
    activeWeekdays = [...template.activeWeekdays];
    rows = hydrateRowsFromTemplate(template);
    validationError = null;
  });

  function isValidTime(value: string): boolean {
    const trimmed = value.trim();
    if (!/^\d{2}:\d{2}$/.test(trimmed)) {
      return false;
    }
    const [hh, mm] = trimmed.split(':').map((n) => Number.parseInt(n, 10));
    return hh >= 0 && hh <= 23 && mm >= 0 && mm <= 59;
  }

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
    rows = [
      ...rows,
      {
        clientKey: makeClientKey('new-row'),
        id: null,
        startTime: '08:30',
        endTime: '',
        defaultLabel: '',
        slotsByWeekday: createEmptySlotsMap(),
      },
    ];
  }

  function removeRow(index: number) {
    validationError = null;
    rows = rows.filter((_, i) => i !== index);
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
      return {
        clientKey: makeClientKey('preset-row'),
        id: null,
        startTime: row.startTime,
        endTime: row.endTime ?? '',
        defaultLabel: row.defaultLabel ?? '',
        slotsByWeekday,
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
      if (!isValidTime(row.startTime)) {
        validationError = `Row ${i + 1}: Start time must use 24-hour HH:MM format (e.g. 08:30).`;
        return;
      }
      if (row.endTime.trim().length > 0 && !isValidTime(row.endTime)) {
        validationError = `Row ${i + 1}: End time must use 24-hour HH:MM format (e.g. 09:15).`;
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
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
>
  <div
    role="dialog"
    aria-modal="true"
    aria-labelledby="schedule-template-modal-title"
    class="flex max-h-[90vh] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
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
        onclick={onClose}
        class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600 disabled:opacity-50"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <form onsubmit={handleSubmit} class="flex min-h-0 flex-1 flex-col">
      <div class="min-h-0 flex-1 space-y-6 overflow-y-auto px-6 py-5">
        {#if validationError}
          <div
            role="alert"
            class="rounded-xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs font-medium text-rose-700"
          >
            {validationError}
          </div>
        {/if}

        <!-- Active weekdays -->
        <div>
          <div class="text-xs font-semibold text-slate-800">Active Weekdays</div>
          <p class="mt-0.5 text-[11px] text-slate-500">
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
                class="rounded-lg border px-3 py-1.5 text-xs font-semibold transition {active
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
              <p class="mt-0.5 text-[11px] text-slate-500">
                Leave a weekday Slot blank to inherit the row default label. Flag routine periods
                like P.E. or Lunch as "No plan needed".
              </p>
            </div>
            <div class="flex items-center gap-2">
              {#if rows.length === 0}
                <button
                  type="button"
                  onclick={loadStarterPresetIntoDraft}
                  class="inline-flex items-center gap-1.5 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-1.5 text-xs font-semibold text-emerald-800 transition hover:bg-emerald-100"
                >
                  <Sparkles class="h-3.5 w-3.5" />
                  <span>Load Kindergarten Starter</span>
                </button>
              {/if}
              <button
                type="button"
                onclick={addRow}
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
              >
                <Plus class="h-3.5 w-3.5" />
                <span>Add Time Row</span>
              </button>
            </div>
          </div>

          {#if rows.length === 0}
            <div
              class="mt-3 rounded-xl border border-dashed border-slate-200 bg-slate-50/70 px-6 py-8 text-center text-xs text-slate-500"
            >
              No daily time rows yet. Click <strong>Add Time Row</strong> or load the kindergarten
              starter schedule.
            </div>
          {:else}
            <div class="mt-3 space-y-3">
              {#each rows as row, index (row.clientKey)}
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
                          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 focus:border-slate-400 focus:outline-none"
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
                          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 placeholder:text-slate-300 focus:border-slate-400 focus:outline-none"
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
                          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-300 focus:border-slate-400 focus:outline-none"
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
                        class="rounded-lg border border-slate-200 bg-white p-1.5 text-slate-600 transition hover:bg-slate-100 disabled:opacity-40"
                      >
                        <ArrowUp class="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        aria-label="Move row {index + 1} down"
                        title="Move down"
                        disabled={index === rows.length - 1}
                        onclick={() => moveRow(index, 1)}
                        class="rounded-lg border border-slate-200 bg-white p-1.5 text-slate-600 transition hover:bg-slate-100 disabled:opacity-40"
                      >
                        <ArrowDown class="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        aria-label="Remove row {index + 1}"
                        title="Remove row"
                        onclick={() => removeRow(index)}
                        class="rounded-lg border border-slate-200 bg-white p-1.5 text-slate-500 transition hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
                      >
                        <Trash2 class="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>

                  <!-- Per-weekday Slot overrides -->
                  <div
                    class="mt-3 grid gap-2"
                    style:grid-template-columns="repeat({activeWeekdays.length}, minmax(110px, 1fr))"
                  >
                    {#each activeWeekdays as weekday (weekday)}
                      {@const meta = getWeekdayMeta(weekday)}
                      {@const slot = row.slotsByWeekday[weekday]}
                      <div class="rounded-lg border border-slate-200/80 bg-white p-2">
                        <div class="text-[10px] font-semibold uppercase tracking-wide text-slate-400">
                          {meta.shortLabel}
                        </div>
                        <input
                          type="text"
                          aria-label="Row {index + 1} {meta.longLabel} label"
                          placeholder={row.defaultLabel.trim() || 'Slot label'}
                          bind:value={slot.labelOverride}
                          class="mt-1 w-full rounded-md border border-slate-200 bg-slate-50/70 px-2 py-1 text-xs text-slate-900 placeholder:text-slate-300 focus:border-slate-400 focus:bg-white focus:outline-none"
                        />
                        <label
                          class="mt-1.5 flex cursor-pointer items-center gap-1.5 text-[11px] text-slate-500 select-none"
                        >
                          <input
                            type="checkbox"
                            aria-label="Row {index + 1} {meta.longLabel} no plan needed"
                            bind:checked={slot.noPlanNeeded}
                            class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 focus:ring-slate-900"
                          />
                          <span>No plan needed</span>
                        </label>
                      </div>
                    {/each}
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </div>

      <!-- Footer -->
      <div class="flex items-center justify-end gap-2.5 border-t border-slate-100 px-6 py-4">
        <button
          type="button"
          disabled={isSaving}
          onclick={onClose}
          class="rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isSaving}
          class="rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:opacity-60"
        >
          {isSaving ? 'Saving…' : 'Save Schedule'}
        </button>
      </div>
    </form>
  </div>
</div>
