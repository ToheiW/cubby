<script lang="ts">
  import { Archive, Check, Plus } from 'lucide-svelte';
  import type {
    PrepChecklistAssetItem,
    PrepChecklistPlacedItemSummary,
    Theme,
    TimetableItemKind,
    TimetableItemTarget,
    TimetableLibraryInput,
    TimetablePlacedItem,
    TimetablePlacementDestination,
  } from '$lib/types';
  import { formatRemainingPrepCounts } from '$lib/utils/prepDisplay';
  import {
    UNSCHEDULED_ZONE_KEY,
    type TimetableDndController,
  } from '$lib/utils/timetableDnd.svelte';
  import TimetableItemChip, { type TimetableSlotOption } from './TimetableItemChip.svelte';
  import TimetableSlotPickerPopover from './TimetableSlotPickerPopover.svelte';

  interface Props {
    items: TimetablePlacedItem[];
    themes?: Theme[];
    themesById: ReadonlyMap<string, Theme>;
    dnd: TimetableDndController;
    isPickerOpen: boolean;
    availableSlots?: TimetableSlotOption[];
    prepPlacedItemById?: ReadonlyMap<string, PrepChecklistPlacedItemSummary>;
    prepAssetsById?: ReadonlyMap<string, PrepChecklistAssetItem>;
    remainingUnscheduledPrintCount?: number;
    remainingUnscheduledOtherPrepCount?: number;
    remainingUnscheduledTotalCount?: number;
    unscheduledTotalAssets?: number;
    onOpenPrepItem?: (summary: PrepChecklistPlacedItemSummary) => void;
    onOpenPrepUnscheduled?: () => void;
    onOpenPicker: () => void;
    onClosePicker: () => void;
    onAddItem: (itemKind: TimetableItemKind, itemId: string) => Promise<boolean>;
    onRemoveItem: (placementId: string) => Promise<void>;
    onMoveItem?: (
      placementId: string,
      destination: TimetablePlacementDestination,
      targetIndex?: number
    ) => Promise<void>;
    onInspectItem: (target: TimetableItemTarget) => void;
    queryLibraryItems: (input: TimetableLibraryInput) => Promise<TimetableItemTarget[]>;
  }

  let {
    items,
    themes = [],
    themesById,
    dnd,
    isPickerOpen,
    availableSlots = [],
    prepPlacedItemById = new Map<string, PrepChecklistPlacedItemSummary>(),
    prepAssetsById = new Map<string, PrepChecklistAssetItem>(),
    remainingUnscheduledPrintCount = 0,
    remainingUnscheduledOtherPrepCount = 0,
    remainingUnscheduledTotalCount = 0,
    unscheduledTotalAssets = 0,
    onOpenPrepItem,
    onOpenPrepUnscheduled,
    onOpenPicker,
    onClosePicker,
    onAddItem,
    onRemoveItem,
    onMoveItem,
    onInspectItem,
    queryLibraryItems,
  }: Props = $props();

  const trayDestination: TimetablePlacementDestination = { kind: 'unscheduled' };
  const isDropOver = $derived(dnd.isZoneOver(UNSCHEDULED_ZONE_KEY));
  const unscheduledPrepPill = $derived.by(() => {
    if (unscheduledTotalAssets <= 0) {
      return null;
    }
    if (remainingUnscheduledTotalCount === 0) {
      return { label: 'Ready', isReady: true };
    }
    const label =
      formatRemainingPrepCounts(
        remainingUnscheduledPrintCount,
        remainingUnscheduledOtherPrepCount
      ) || `${remainingUnscheduledTotalCount} to prep`;
    return { label, isReady: false };
  });
</script>

<section
  aria-label="Unscheduled Tray"
  data-testid="timetable-unscheduled-tray"
  data-drop-over={isDropOver ? 'true' : 'false'}
  ondragover={(event) => dnd.handleZoneDragOver(event, UNSCHEDULED_ZONE_KEY)}
  ondragleave={(event) => dnd.handleZoneDragLeave(event, UNSCHEDULED_ZONE_KEY)}
  ondrop={(event) => dnd.handleDropOnZone(event, trayDestination)}
  class="mt-5 rounded-2xl border bg-white p-4 shadow-2xs transition-colors {isDropOver
    ? 'border-emerald-400 bg-emerald-50/40 ring-2 ring-emerald-300/60'
    : 'border-slate-200'}"
>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="flex min-w-0 items-center gap-2.5">
      <span
        class="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-slate-100 text-slate-600"
      >
        <Archive class="h-3.5 w-3.5" aria-hidden="true" />
      </span>
      <div class="min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="text-xs font-semibold text-slate-900">Unscheduled Tray</h2>
          <span
            class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-semibold tabular-nums text-slate-600"
          >
            {items.length}
          </span>
          {#if unscheduledPrepPill}
            <button
              type="button"
              data-testid="unscheduled-prep-pill"
              data-prep-ready={unscheduledPrepPill.isReady ? 'true' : 'false'}
              title="Open Prep Checklist for Unscheduled Tray"
              onclick={() => onOpenPrepUnscheduled?.()}
              class="inline-flex min-h-6 w-fit max-w-full items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {unscheduledPrepPill.isReady
                ? 'bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200/80 hover:bg-emerald-100'
                : 'bg-amber-50 text-amber-800 ring-1 ring-amber-200/90 hover:bg-amber-100'}"
            >
              {#if unscheduledPrepPill.isReady}
                <Check class="h-3 w-3 shrink-0" aria-hidden="true" />
              {:else}
                <span class="h-1.5 w-1.5 shrink-0 rounded-full bg-amber-500" aria-hidden="true"></span>
              {/if}
              <span class="truncate">{unscheduledPrepPill.label}</span>
            </button>
          {/if}
        </div>
        <p class="text-xs text-slate-600">
          Backup Lessons, Assets, and Asset Groups for this week — included automatically when you
          export this week's Bundle.
        </p>
      </div>
    </div>

    <div class="relative shrink-0">
      <button
        type="button"
        aria-label="Add unscheduled item"
        aria-haspopup="dialog"
        aria-expanded={isPickerOpen}
        data-popover-trigger="slot-picker:unscheduled"
        title="Add Lesson, Asset, or Asset Group to Unscheduled Tray"
        onclick={() => (isPickerOpen ? onClosePicker() : onOpenPicker())}
        class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <Plus class="h-3.5 w-3.5 text-slate-500" />
        <span>Add item</span>
      </button>

      {#if isPickerOpen}
        <TimetableSlotPickerPopover
          slotLabel="Unscheduled Tray"
          {themes}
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
        <div role="listitem" class="w-56 max-w-full">
          <TimetableItemChip
            {placement}
            {themesById}
            listItem={false}
            inUnscheduledTray={true}
            canMoveUp={idx > 0}
            canMoveDown={idx < items.length - 1}
            {availableSlots}
            prepSummary={prepPlacedItemById.get(placement.id) ?? null}
            {prepAssetsById}
            {onOpenPrepItem}
            removeTooltip="Remove from Unscheduled Tray"
            isDragging={dnd.isDraggingPlacement(placement.id)}
            isDropTarget={dnd.isChipOver(placement.id)}
            onInspect={onInspectItem}
            onRemove={(id) => void onRemoveItem(id)}
            onMoveOrder={onMoveItem
              ? (delta) => onMoveItem(placement.id, trayDestination, idx + delta)
              : undefined}
            onMoveToSlot={onMoveItem
              ? (weekRowId, weekday) =>
                  onMoveItem(placement.id, { kind: 'slot', weekRowId, weekday })
              : undefined}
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
      class="mt-3 rounded-xl border border-dashed border-slate-200 bg-slate-50/70 px-4 py-4 text-center text-xs text-slate-600"
    >
      Drag Lessons, Assets, or Asset Groups here to hold for this week, or click Add item.
    </div>
  {/if}
</section>
