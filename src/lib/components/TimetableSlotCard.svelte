<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { Clock, Plus, SlidersHorizontal, StickyNote } from 'lucide-svelte';
  import type {
    LessonSummary,
    PrepChecklistAssetItem,
    PrepChecklistPlacedItemSummary,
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
  import TimetableItemChip, { type TimetableSlotOption } from './TimetableItemChip.svelte';
  import TimetableSlotOverridePopover from './TimetableSlotOverridePopover.svelte';
  import TimetableSlotPickerPopover from './TimetableSlotPickerPopover.svelte';

  interface Props {
    row: TimetableWeekRow;
    day: TimetableWeekDay;
    slot: TimetableSlot | null;
    themes?: Theme[];
    themesById: ReadonlyMap<string, Theme>;
    dnd: TimetableDndController;
    isPickerOpen: boolean;
    isOverrideOpen: boolean;
    isCompactRow?: boolean;
    alignPickerRight?: boolean;
    availableSlots?: TimetableSlotOption[];
    prepPlacedItemById?: ReadonlyMap<string, PrepChecklistPlacedItemSummary>;
    prepAssetsById?: ReadonlyMap<string, PrepChecklistAssetItem>;
    onOpenPrepItem?: (summary: PrepChecklistPlacedItemSummary) => void;
    onOpenPicker: () => void;
    onClosePicker: () => void;
    onOpenOverride: () => void;
    onCloseOverride: () => void;
    onAddItem: (itemKind: TimetableItemKind, itemId: string) => Promise<boolean>;
    onRemoveItem: (placementId: string) => Promise<void>;
    onMoveItem?: (
      placementId: string,
      destination: TimetablePlacementDestination,
      targetIndex?: number
    ) => Promise<void>;
    onInspectItem: (target: TimetableItemTarget) => void;
    onReflectLesson?: (lesson: LessonSummary, taughtOn: string, triggerEl: HTMLElement | null) => void;
    onSaveNote: (note: string | null) => Promise<boolean>;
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
    themes = [],
    themesById,
    dnd,
    isPickerOpen,
    isOverrideOpen,
    isCompactRow = false,
    alignPickerRight = false,
    availableSlots = [],
    prepPlacedItemById = new Map<string, PrepChecklistPlacedItemSummary>(),
    prepAssetsById = new Map<string, PrepChecklistAssetItem>(),
    onOpenPrepItem,
    onOpenPicker,
    onClosePicker,
    onOpenOverride,
    onCloseOverride,
    onAddItem,
    onRemoveItem,
    onMoveItem,
    onInspectItem,
    onReflectLesson,
    onSaveNote,
    onSaveOverrides,
    queryLibraryItems,
  }: Props = $props();

  let isEditingNote = $state(false);
  let isSavingNote = $state(false);
  let noteDraft = $state('');
  let noteError = $state<string | null>(null);
  let noteInputEl: HTMLInputElement | null = $state(null);
  let lastSyncedDayDate = $state(untrack(() => day.date));

  $effect(() => {
    const currentDate = day.date;
    if (currentDate !== lastSyncedDayDate) {
      lastSyncedDayDate = currentDate;
      isEditingNote = false;
      noteError = null;
      noteDraft = '';
    }
  });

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
  const rowStableKey = $derived(row.sourceTemplateRowId ?? row.id);
  const zoneKey = $derived(slotZoneKey(row.id, day.weekday));
  const slotDestination = $derived<TimetablePlacementDestination>({
    kind: 'slot',
    weekRowId: row.id,
    weekday: day.weekday,
  });
  const isDropOver = $derived(dnd.isZoneOver(zoneKey));
  const isCompact = $derived(
    isCompactRow && !isEditingNote && !isDropOver && placedItems.length === 0
  );
  const cellSurfaceClass = $derived(
    isDropOver
      ? 'bg-emerald-50/80 ring-2 ring-inset ring-emerald-500/70'
      : isDayOff
        ? 'bg-amber-50/55'
        : isQuiet && placedItems.length === 0
          ? 'bg-slate-50/80'
          : hasSlotOverride
            ? 'bg-slate-100/70'
            : 'bg-white hover:bg-slate-50/40'
  );

  async function startEditingNote() {
    noteError = null;
    noteDraft = freeformNote ?? '';
    isEditingNote = true;
    await tick();
    noteInputEl?.focus();
    noteInputEl?.select();
  }

  async function commitNote() {
    if (!isEditingNote || isSavingNote) {
      return;
    }
    const nextTrimmed = noteDraft.trim();
    const currentTrimmed = (freeformNote ?? '').trim();
    if (nextTrimmed === currentTrimmed) {
      noteError = null;
      isEditingNote = false;
      return;
    }
    const originDate = day.date;
    isSavingNote = true;
    noteError = null;
    let shouldRefocus = false;
    try {
      const saved = await onSaveNote(nextTrimmed.length > 0 ? nextTrimmed : null);
      if (day.date !== originDate) {
        return;
      }
      if (saved) {
        isEditingNote = false;
      } else {
        noteError = 'Could not save Slot note. Press Enter to retry or Esc to discard.';
        shouldRefocus = true;
      }
    } finally {
      isSavingNote = false;
    }
    if (shouldRefocus) {
      await tick();
      noteInputEl?.focus();
    }
  }

  function handleNoteKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitNote();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      noteError = null;
      isEditingNote = false;
      noteDraft = freeformNote ?? '';
    }
  }
</script>

<div
  role="group"
  aria-label="{slotContextLabel} Slot"
  data-testid="timetable-slot"
  data-row-id={row.id}
  data-weekday={day.weekday}
  data-day-off={isDayOff ? 'true' : 'false'}
  data-no-plan-needed={isQuiet ? 'true' : 'false'}
  data-has-override={hasSlotOverride ? 'true' : 'false'}
  data-drop-over={isDropOver ? 'true' : 'false'}
  ondragover={(event) => dnd.handleZoneDragOver(event, zoneKey)}
  ondragleave={(event) => dnd.handleZoneDragLeave(event, zoneKey)}
  ondrop={(event) => dnd.handleDropOnZone(event, slotDestination)}
  class="group/slot relative flex flex-col border-r border-slate-200 px-2.5 transition-colors last:border-r-0 {isCompact
    ? 'min-h-[44px] justify-center py-1.5'
    : 'min-h-[96px] gap-1.5 py-2'} {cellSurfaceClass}"
>
  <!-- Slot header row -->
  <div class="flex {isCompact ? 'items-center' : 'items-start'} justify-between gap-1.5">
    <div class="min-w-0 {isCompact ? 'flex items-center gap-1.5' : 'space-y-0.5'}">
      {#if slot?.timeOverride}
        <span
          data-testid="slot-time-override"
          data-time-overridden="true"
          class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-300/90 bg-slate-100 px-1.5 py-0.5 text-[11px] font-semibold tabular-nums text-slate-700"
        >
          <Clock class="h-3 w-3 shrink-0 text-slate-600" aria-hidden="true" />
          <span>{slot.timeOverride}</span>
        </span>
      {/if}
      {#if slot?.effectiveLabel}
        <span
          class="block truncate text-xs leading-snug {isCompact
            ? 'font-medium text-slate-600'
            : isQuiet
              ? 'font-semibold text-slate-600'
              : 'font-semibold text-slate-800'}"
          title={slot.effectiveLabel}
        >
          {slot.effectiveLabel}
        </span>
      {:else if isCompact}
        <span class="block truncate text-[11px] font-medium text-slate-600" title="No plan needed">
          No plan needed
        </span>
      {:else}
        <span class="text-[11px] italic text-slate-500">Open Slot</span>
      {/if}
    </div>

    <div class="flex shrink-0 items-center gap-1">
      <button
        type="button"
        aria-label="Override {slotContextLabel} Slot"
        aria-haspopup="dialog"
        aria-expanded={isOverrideOpen}
        data-popover-trigger="slot-override:{row.id}:{day.weekday}"
        data-has-override={hasSlotOverride ? 'true' : 'false'}
        title="Override Slot for this week"
        onclick={() => (isOverrideOpen ? onCloseOverride() : onOpenOverride())}
        class="flex h-6 w-6 items-center justify-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {hasSlotOverride ||
        isOverrideOpen
          ? 'opacity-100'
          : 'opacity-0 group-hover/slot:opacity-100 group-focus-within/slot:opacity-100 focus-visible:opacity-100'} {hasSlotOverride
          ? 'bg-slate-200/80 text-slate-700 hover:bg-slate-200'
          : isOverrideOpen
            ? 'bg-slate-100 text-slate-700'
            : 'text-slate-500 hover:bg-slate-100 hover:text-slate-700'}"
      >
        <SlidersHorizontal class="h-3.5 w-3.5" />
      </button>

      <button
        type="button"
        aria-label={freeformNote
          ? `Edit note for ${slotContextLabel}`
          : `Add note to ${slotContextLabel}`}
        title={freeformNote ? 'Edit Slot note' : 'Add Slot note'}
        onclick={() => void startEditingNote()}
        class="flex h-6 w-6 items-center justify-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {freeformNote ||
        isEditingNote
          ? 'bg-slate-100 text-slate-700 opacity-100 hover:bg-slate-200/80 hover:text-slate-900'
          : 'text-slate-500 opacity-0 hover:bg-slate-100 hover:text-slate-700 group-hover/slot:opacity-100 group-focus-within/slot:opacity-100 focus-visible:opacity-100'}"
      >
        <StickyNote class="h-3.5 w-3.5" />
      </button>

      <button
        type="button"
        aria-label="Add item to {slotContextLabel}"
        aria-haspopup="dialog"
        aria-expanded={isPickerOpen}
        data-popover-trigger="slot-picker:{rowStableKey}:{day.weekday}"
        title="Add Lesson, Asset, or Asset Group"
        onclick={() => (isPickerOpen ? onClosePicker() : onOpenPicker())}
        class="flex h-6 w-6 items-center justify-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {isPickerOpen
          ? 'bg-slate-100 text-slate-800 opacity-100'
          : isCompact
            ? 'text-slate-500 opacity-0 hover:bg-slate-100 hover:text-slate-800 group-hover/slot:opacity-100 group-focus-within/slot:opacity-100 focus-visible:opacity-100'
            : 'text-slate-500 opacity-60 hover:bg-slate-100 hover:text-slate-800 group-hover/slot:opacity-100 group-focus-within/slot:opacity-100 focus-visible:opacity-100'}"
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
          canMoveUp={idx > 0}
          canMoveDown={idx < placedItems.length - 1}
          currentSlotKey="{row.id}:{day.weekday}"
          {availableSlots}
          prepSummary={prepPlacedItemById.get(placement.id) ?? null}
          {prepAssetsById}
          {onOpenPrepItem}
          onInspect={onInspectItem}
          onReflect={onReflectLesson
            ? (lesson, triggerEl) => onReflectLesson(lesson, day.date, triggerEl)
            : undefined}
          onRemove={(id) => void onRemoveItem(id)}
          onMoveOrder={onMoveItem
            ? (delta) => onMoveItem(placement.id, slotDestination, idx + delta)
            : undefined}
          onMoveToSlot={onMoveItem
            ? (weekRowId, weekday) =>
                onMoveItem(placement.id, { kind: 'slot', weekRowId, weekday })
            : undefined}
          onMoveToTray={onMoveItem
            ? () => onMoveItem(placement.id, { kind: 'unscheduled' })
            : undefined}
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
    <div class="space-y-1">
      <input
        bind:this={noteInputEl}
        type="text"
        aria-label="Slot note"
        placeholder="Quick note (e.g. Leo's Birthday)…"
        bind:value={noteDraft}
        disabled={isSavingNote}
        onblur={() => void commitNote()}
        onkeydown={handleNoteKeydown}
        class="w-full rounded-md border px-2 py-1 text-xs font-medium text-slate-800 placeholder:text-slate-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40 disabled:opacity-60 {noteError
          ? 'border-rose-300 bg-rose-50/70 focus:border-rose-500'
          : 'border-slate-300 bg-slate-100/80 focus:border-emerald-600'}"
      />
      {#if noteError}
        <p role="alert" class="rounded bg-rose-50 px-1.5 py-0.5 text-[11px] font-medium text-rose-700">
          {noteError}
        </p>
      {/if}
    </div>
  {:else if freeformNote}
    <button
      type="button"
      data-testid="slot-freeform-note"
      title={freeformNote}
      onclick={() => void startEditingNote()}
      class="flex w-full items-start gap-1.5 rounded-md border border-slate-200 bg-slate-100/80 px-2 py-1 text-left text-xs font-medium leading-snug text-slate-700 transition hover:border-slate-300 hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
    >
      <StickyNote class="mt-0.5 h-3 w-3 shrink-0 text-slate-600" aria-hidden="true" />
      <span class="min-w-0 break-words">{freeformNote}</span>
    </button>
  {/if}

  {#if isQuiet && !isCompact && placedItems.length === 0}
    <span class="mt-auto pt-1 text-[11px] font-medium tracking-wide text-slate-600">
      No plan needed
    </span>
  {/if}

  {#if isPickerOpen}
    <TimetableSlotPickerPopover
      slotLabel={slotContextLabel}
      {themes}
      {themesById}
      alignRight={alignPickerRight}
      triggerKey="slot-picker:{rowStableKey}:{day.weekday}"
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
