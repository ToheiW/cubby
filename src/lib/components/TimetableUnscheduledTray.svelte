<script lang="ts">
  import { Inbox, Plus } from 'lucide-svelte';
  import type {
    Theme,
    TimetableItemKind,
    TimetableItemTarget,
    TimetableLibraryInput,
    TimetablePlacedItem,
    TimetablePlacementDestination,
  } from '$lib/types';
  import {
    UNSCHEDULED_ZONE_KEY,
    type TimetableDndController,
  } from '$lib/utils/timetableDnd.svelte';
  import TimetableItemChip from './TimetableItemChip.svelte';
  import TimetableSlotPickerPopover from './TimetableSlotPickerPopover.svelte';

  interface Props {
    items: TimetablePlacedItem[];
    themesById: ReadonlyMap<string, Theme>;
    dnd: TimetableDndController;
    isPickerOpen: boolean;
    onOpenPicker: () => void;
    onClosePicker: () => void;
    onAddItem: (itemKind: TimetableItemKind, itemId: string) => Promise<void>;
    onRemoveItem: (placementId: string) => Promise<void>;
    onInspectItem: (target: TimetableItemTarget) => void;
    queryLibraryItems: (input: TimetableLibraryInput) => Promise<TimetableItemTarget[]>;
  }

  let {
    items,
    themesById,
    dnd,
    isPickerOpen,
    onOpenPicker,
    onClosePicker,
    onAddItem,
    onRemoveItem,
    onInspectItem,
    queryLibraryItems,
  }: Props = $props();

  const trayDestination: TimetablePlacementDestination = { kind: 'unscheduled' };
  const isDropOver = $derived(dnd.isZoneOver(UNSCHEDULED_ZONE_KEY));
</script>

<section
  aria-label="Unscheduled Tray"
  data-testid="timetable-unscheduled-tray"
  data-drop-over={isDropOver ? 'true' : 'false'}
  ondragover={(event) => dnd.handleZoneDragOver(event, UNSCHEDULED_ZONE_KEY)}
  ondragleave={(event) => dnd.handleZoneDragLeave(event, UNSCHEDULED_ZONE_KEY)}
  ondrop={(event) => dnd.handleDropOnZone(event, trayDestination)}
  class="mt-5 rounded-2xl border bg-white p-4 shadow-2xs transition {isDropOver
    ? 'border-emerald-400 bg-emerald-50/40 ring-2 ring-emerald-300/60'
    : 'border-slate-200'}"
>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="flex min-w-0 items-center gap-2.5">
      <span
        class="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-amber-50 text-amber-600"
      >
        <Inbox class="h-3.5 w-3.5" aria-hidden="true" />
      </span>
      <div class="min-w-0">
        <div class="flex items-center gap-2">
          <h2 class="text-xs font-semibold text-slate-900">Unscheduled Tray</h2>
          <span
            class="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-semibold tabular-nums text-slate-600"
          >
            {items.length}
          </span>
        </div>
        <p class="text-[11px] text-slate-500">
          Backup items for this week — included under
          <code class="rounded bg-slate-100 px-1 py-0.5 font-mono text-[10px] text-slate-700"
            >Unscheduled_Assets/</code
          >
          on export.
        </p>
      </div>
    </div>

    <div class="relative shrink-0">
      <button
        type="button"
        aria-label="Add unscheduled item"
        aria-expanded={isPickerOpen}
        data-popover-trigger="slot-picker:unscheduled"
        title="Add Lesson, Asset, or Asset Group to Unscheduled Tray"
        onclick={() => (isPickerOpen ? onClosePicker() : onOpenPicker())}
        class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
      >
        <Plus class="h-3.5 w-3.5 text-slate-500" />
        <span>Add item</span>
      </button>

      {#if isPickerOpen}
        <TimetableSlotPickerPopover
          slotLabel="Unscheduled Tray"
          {themesById}
          alignRight={true}
          openUpward={true}
          triggerKey="slot-picker:unscheduled"
          {queryLibraryItems}
          onSelect={onAddItem}
          onClose={onClosePicker}
        />
      {/if}
    </div>
  </div>

  {#if items.length > 0}
    <div role="list" class="mt-3 flex flex-wrap gap-2">
      {#each items as placement, idx (placement.id)}
        <div class="w-56 max-w-full">
          <TimetableItemChip
            {placement}
            {themesById}
            removeTooltip="Remove from Unscheduled Tray"
            isDragging={dnd.isDraggingPlacement(placement.id)}
            isDropTarget={dnd.isChipOver(placement.id)}
            onInspect={onInspectItem}
            onRemove={(id) => void onRemoveItem(id)}
            ondragstart={(event) => dnd.startPlacedDrag(event, placement.id)}
            ondragover={(event) =>
              dnd.handleChipDragOver(event, UNSCHEDULED_ZONE_KEY, placement.id)}
            ondrop={(event) => dnd.handleDropOnChip(event, trayDestination, idx, placement.id)}
            ondragend={() => dnd.endDrag()}
          />
        </div>
      {/each}
    </div>
  {:else}
    <div
      class="mt-3 rounded-xl border border-dashed border-slate-200 bg-slate-50/70 px-4 py-4 text-center text-xs text-slate-400"
    >
      Drag Lessons, Assets, or Asset Groups here to hold for this week, or click Add item.
    </div>
  {/if}
</section>
