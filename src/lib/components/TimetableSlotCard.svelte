<script lang="ts">
  import { tick } from 'svelte';
  import { Clock, Plus, SlidersHorizontal, StickyNote } from 'lucide-svelte';
  import type {
    Theme,
    TimetableItemKind,
    TimetableItemTarget,
    TimetableLibraryInput,
    TimetablePlacementDestination,
    TimetableSlot,
    TimetableWeekDay,
    TimetableWeekRow,
  } from '$lib/types';
  import { slotZoneKey, type TimetableDndController } from '$lib/utils/timetableDnd.svelte';
  import { getWeekdayMeta } from '$lib/utils/timetableDate';
  import TimetableItemChip from './TimetableItemChip.svelte';
  import TimetableSlotOverridePopover from './TimetableSlotOverridePopover.svelte';
  import TimetableSlotPickerPopover from './TimetableSlotPickerPopover.svelte';

  interface Props {
    row: TimetableWeekRow;
    day: TimetableWeekDay;
    slot: TimetableSlot | null;
    themesById: ReadonlyMap<string, Theme>;
    dnd: TimetableDndController;
    isPickerOpen: boolean;
    isOverrideOpen: boolean;
    alignPickerRight?: boolean;
    onOpenPicker: () => void;
    onClosePicker: () => void;
    onOpenOverride: () => void;
    onCloseOverride: () => void;
    onAddItem: (itemKind: TimetableItemKind, itemId: string) => Promise<void>;
    onRemoveItem: (placementId: string) => Promise<void>;
    onInspectItem: (target: TimetableItemTarget) => void;
    onSaveNote: (note: string | null) => Promise<void>;
    onSaveOverrides: (overrides: {
      labelOverride: string | null;
      timeOverride: string | null;
      noPlanNeededOverride: boolean | null;
      clearNoPlanNeededOverride: boolean;
    }) => Promise<boolean>;
    queryLibraryItems: (input: TimetableLibraryInput) => Promise<TimetableItemTarget[]>;
  }

  let {
    row,
    day,
    slot,
    themesById,
    dnd,
    isPickerOpen,
    isOverrideOpen,
    alignPickerRight = false,
    onOpenPicker,
    onClosePicker,
    onOpenOverride,
    onCloseOverride,
    onAddItem,
    onRemoveItem,
    onInspectItem,
    onSaveNote,
    onSaveOverrides,
    queryLibraryItems,
  }: Props = $props();

  let isEditingNote = $state(false);
  let noteDraft = $state('');
  let noteInputEl: HTMLInputElement | null = $state(null);

  const isQuiet = $derived(slot?.effectiveNoPlanNeeded ?? false);
  const isDayOff = $derived(day.isDayOff);
  const hasSlotOverride = $derived(
    Boolean(slot?.labelOverride) ||
      Boolean(slot?.timeOverride) ||
      (slot?.noPlanNeededOverride !== null && slot?.noPlanNeededOverride !== undefined)
  );
  const placedItems = $derived(slot?.items ?? []);
  const freeformNote = $derived(slot?.freeformNote ?? null);
  const weekdayMeta = $derived(getWeekdayMeta(day.weekday));
  const slotContextLabel = $derived(
    slot?.effectiveLabel ? `${weekdayMeta.shortLabel} ${slot.effectiveLabel}` : `${weekdayMeta.shortLabel} ${row.startTime}`
  );
  const zoneKey = $derived(slotZoneKey(row.id, day.weekday));
  const slotDestination = $derived<TimetablePlacementDestination>({
    kind: 'slot',
    weekRowId: row.id,
    weekday: day.weekday,
  });
  const isDropOver = $derived(dnd.isZoneOver(zoneKey));

  async function startEditingNote() {
    noteDraft = freeformNote ?? '';
    isEditingNote = true;
    await tick();
    noteInputEl?.focus();
    noteInputEl?.select();
  }

  async function commitNote() {
    if (!isEditingNote) {
      return;
    }
    const nextTrimmed = noteDraft.trim();
    const currentTrimmed = (freeformNote ?? '').trim();
    isEditingNote = false;
    if (nextTrimmed === currentTrimmed) {
      return;
    }
    await onSaveNote(nextTrimmed.length > 0 ? nextTrimmed : null);
  }

  function handleNoteKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitNote();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      isEditingNote = false;
      noteDraft = freeformNote ?? '';
    }
  }
</script>

<div
  role="region"
  aria-label="{slotContextLabel} Slot"
  data-testid="timetable-slot"
  data-row-id={row.id}
  data-weekday={day.weekday}
  data-day-off={isDayOff ? 'true' : 'false'}
  data-no-plan-needed={isQuiet ? 'true' : 'false'}
  data-drop-over={isDropOver ? 'true' : 'false'}
  ondragover={(event) => dnd.handleZoneDragOver(event, zoneKey)}
  ondragleave={(event) => dnd.handleZoneDragLeave(event, zoneKey)}
  ondrop={(event) => dnd.handleDropOnZone(event, slotDestination)}
  class="relative min-h-[96px] border-r border-slate-200 p-2 last:border-r-0 {isDayOff
    ? 'bg-slate-100/80'
    : isQuiet
      ? 'bg-slate-50/80'
      : 'bg-white'}"
>
  <div
    class="flex h-full flex-col gap-1.5 rounded-xl border px-2.5 py-2 transition {isDropOver
      ? 'border-emerald-400 bg-emerald-50/40 ring-2 ring-emerald-300/60'
      : isDayOff
        ? 'border-dashed border-amber-200/90 bg-slate-100/60 text-slate-500 opacity-75'
        : isQuiet
          ? 'border-dashed border-slate-200 bg-slate-100/50 text-slate-400'
          : 'border-slate-200/80 bg-white text-slate-800'}"
  >
    <!-- Slot header row -->
    <div class="flex items-start justify-between gap-1.5">
      <div class="min-w-0 space-y-0.5">
        {#if slot?.timeOverride}
          <span
            data-testid="slot-time-override"
            data-time-overridden="true"
            class="inline-flex items-center gap-1 rounded-md border border-amber-300/90 bg-amber-100/90 px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-amber-900"
          >
            <Clock class="h-2.5 w-2.5 shrink-0 text-amber-700" aria-hidden="true" />
            <span>{slot.timeOverride}</span>
          </span>
        {/if}
        {#if slot?.effectiveLabel}
          <span
            class="block truncate text-xs font-semibold leading-snug {isQuiet
              ? 'text-slate-500'
              : 'text-slate-800'}"
          >
            {slot.effectiveLabel}
          </span>
        {:else}
          <span class="text-[11px] italic text-slate-300">Open Slot</span>
        {/if}
      </div>

      <div class="flex shrink-0 items-center gap-0.5">
        <button
          type="button"
          aria-label="Override Slot"
          aria-expanded={isOverrideOpen}
          data-popover-trigger="slot-override:{row.id}:{day.weekday}"
          data-has-override={hasSlotOverride ? 'true' : 'false'}
          title="Override Slot for this week"
          onclick={() => (isOverrideOpen ? onCloseOverride() : onOpenOverride())}
          class="flex h-5 w-5 items-center justify-center rounded-md transition {hasSlotOverride
            ? 'bg-amber-100 text-amber-800 hover:bg-amber-200/80'
            : 'text-slate-400 hover:bg-slate-100 hover:text-slate-700'}"
        >
          <SlidersHorizontal class="h-3 w-3" />
        </button>

        <button
          type="button"
          aria-label={freeformNote ? 'Edit note' : 'Add note'}
          title={freeformNote ? 'Edit Slot note' : 'Add Slot note'}
          onclick={() => void startEditingNote()}
          class="flex h-5 w-5 items-center justify-center rounded-md text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
        >
          <StickyNote class="h-3 w-3" />
        </button>

        <button
          type="button"
          aria-label="Add item"
          aria-expanded={isPickerOpen}
          data-popover-trigger="slot-picker:{row.id}:{day.weekday}"
          title="Add Lesson, Asset, or Asset Group"
          onclick={() => (isPickerOpen ? onClosePicker() : onOpenPicker())}
          class="flex h-5 w-5 items-center justify-center rounded-md text-slate-400 transition hover:bg-slate-100 hover:text-slate-800"
        >
          <Plus class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

    <!-- Placed items -->
    {#if placedItems.length > 0}
      <div role="list" class="flex flex-col gap-1.5">
        {#each placedItems as placement, idx (placement.id)}
          <TimetableItemChip
            {placement}
            {themesById}
            isDragging={dnd.isDraggingPlacement(placement.id)}
            isDropTarget={dnd.isChipOver(placement.id)}
            onInspect={onInspectItem}
            onRemove={(id) => void onRemoveItem(id)}
            ondragstart={(event) => dnd.startPlacedDrag(event, placement.id)}
            ondragover={(event) => dnd.handleChipDragOver(event, zoneKey, placement.id)}
            ondrop={(event) => dnd.handleDropOnChip(event, slotDestination, idx, placement.id)}
            ondragend={() => dnd.endDrag()}
          />
        {/each}
      </div>
    {/if}

    <!-- Inline freeform note editor / display -->
    {#if isEditingNote}
      <input
        bind:this={noteInputEl}
        type="text"
        aria-label="Slot note"
        placeholder="Quick note (e.g. Leo's Birthday)…"
        bind:value={noteDraft}
        onblur={() => void commitNote()}
        onkeydown={handleNoteKeydown}
        class="w-full rounded-md border border-amber-300 bg-amber-50/70 px-2 py-1 text-[11px] font-medium text-amber-950 placeholder:text-amber-500/80 focus:border-amber-400 focus:bg-white focus:outline-none"
      />
    {:else if freeformNote}
      <button
        type="button"
        data-testid="slot-freeform-note"
        onclick={() => void startEditingNote()}
        class="flex w-full items-start gap-1.5 rounded-md border border-amber-200/80 bg-amber-50/70 px-2 py-1 text-left text-[11px] font-medium leading-snug text-amber-900 transition hover:border-amber-300 hover:bg-amber-50"
      >
        <StickyNote class="mt-0.5 h-3 w-3 shrink-0 text-amber-500" aria-hidden="true" />
        <span class="min-w-0 break-words">{freeformNote}</span>
      </button>
    {/if}

    {#if isQuiet}
      <span class="mt-auto pt-1 text-[10px] font-medium tracking-wide text-slate-400">
        No plan needed
      </span>
    {/if}
  </div>

  {#if isPickerOpen}
    <TimetableSlotPickerPopover
      slotLabel={slotContextLabel}
      {themesById}
      alignRight={alignPickerRight}
      triggerKey="slot-picker:{row.id}:{day.weekday}"
      {queryLibraryItems}
      onSelect={onAddItem}
      onClose={onClosePicker}
    />
  {/if}

  {#if isOverrideOpen}
    <TimetableSlotOverridePopover
      {row}
      {day}
      {slot}
      alignRight={alignPickerRight}
      onSave={onSaveOverrides}
      onClose={onCloseOverride}
    />
  {/if}
</div>
