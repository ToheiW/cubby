<script lang="ts">
  import { tick } from 'svelte';
  import { Eye, EyeOff, Plus } from 'lucide-svelte';
  import { useTimetableStore, useVaultStore } from '$lib/context/appContext';
  import type {
    LessonSummary,
    PrepChecklistPlacedItemSummary,
    TimetableItemKind,
    TimetableItemTarget,
    TimetablePlacementDestination,
    TimetableSlot,
    TimetableWeekRow,
    TimetableWeek,
    Theme,
  } from '$lib/types';
  import { formatTimeRange, getWeekdayMeta } from '$lib/utils/timetableDate';
  import LessonReflectionModal from './LessonReflectionModal.svelte';
  import type { TimetableSlotOption } from './TimetableItemChip.svelte';
  import TimetableSlotCard from './TimetableSlotCard.svelte';
  import TimetableUnscheduledTray from './TimetableUnscheduledTray.svelte';
  import TimetableWeekRowPopover from './TimetableWeekRowPopover.svelte';
  import type { TimetablePopovers } from '$lib/utils/timetablePopovers.svelte';
  import type { OpenPrepDrawer } from '$lib/utils/timetablePrep.svelte';
  import { getTargetId, type TimetableDndController } from '$lib/utils/timetableDnd.svelte';
  import TimetableDayHeader from './TimetableDayHeader.svelte';
  import TimetableRowHeader from './TimetableRowHeader.svelte';

  interface Props {
    popovers: TimetablePopovers;
    announce: (message: string) => void;
    showUndoToast: (message: string, undo: () => Promise<void>) => void;
    openPrepDrawerWithFocus: OpenPrepDrawer;
    week: TimetableWeek;
    visibleRows: TimetableWeekRow[];
    hiddenRows: TimetableWeekRow[];
    themesById: Map<string, Theme>;
    dnd: TimetableDndController;
    availableSlots: TimetableSlotOption[];
    handleInspectItem: (target: TimetableItemTarget) => void;
    handleAddSlotItem: (rowId: string, weekday: number, kind: TimetableItemKind, id: string) => Promise<boolean>;
    handleAddUnscheduledItem: (kind: TimetableItemKind, id: string) => Promise<boolean>;
  }

  let {
    popovers,
    announce,
    showUndoToast,
    openPrepDrawerWithFocus,
    week,
    visibleRows,
    hiddenRows,
    themesById,
    dnd,
    availableSlots,
    handleInspectItem,
    handleAddSlotItem,
    handleAddUnscheduledItem,
  }: Props = $props();

  const vaultStore = useVaultStore();
  const timetable = useTimetableStore();
  const openPickerKey = $derived(popovers.active?.kind === 'picker' ? popovers.active.slotKey : null);
  const openSlotOverrideKey = $derived(popovers.active?.kind === 'override' ? popovers.active.slotKey : null);
  let reflectTarget = $state<{
    lesson: LessonSummary;
    taughtOn: string;
    triggerEl: HTMLElement | null;
  } | null>(null);

  function closeReflectModal() {
    const trigger = reflectTarget?.triggerEl ?? null;
    reflectTarget = null;
    void tick().then(() => {
      if (trigger && trigger.isConnected) {
        trigger.focus({ preventScroll: true });
      }
    });
  }
  function findSlotForDay(slots: TimetableSlot[], weekday: number): TimetableSlot | null {
    return slots.find((slot) => slot.weekday === weekday) ?? null;
  }

  function isCompactQuietRow(row: TimetableWeekRow): boolean {
    if (!week || week.days.length === 0) {
      return false;
    }
    const rowPrefix = `slot:${row.sourceTemplateRowId ?? row.id}:`;
    if (openPickerKey?.startsWith(rowPrefix) || openSlotOverrideKey?.startsWith(rowPrefix)) {
      return false;
    }
    return week.days.every((day) => {
      const slot = findSlotForDay(row.slots, day.weekday);
      if (!slot) {
        return false;
      }
      return (
        slot.effectiveNoPlanNeeded &&
        slot.items.length === 0 &&
        (slot.freeformNote ?? '').trim().length === 0
      );
    });
  }

  function handleOpenPrepItem(summary: PrepChecklistPlacedItemSummary) {
    popovers.close();
    const focusAssetId = !summary.isReady
      ? (summary.assetIds.find((id) => !timetable.prepAssetById.get(id)?.isReady) ??
          summary.assetIds[0] ??
          null)
      : (summary.assetIds[0] ?? null);
    openPrepDrawerWithFocus({
      scope: summary.weekday ?? 'unscheduled',
      statusFilter: summary.isReady ? 'all' : 'remaining',
      focusAssetId,
    });
  }

  function getTargetTitle(target: TimetableItemTarget): string {
    switch (target.itemKind) {
      case 'lesson':
        return target.lesson.title;
      case 'asset':
        return target.asset.title || target.asset.filename || 'Asset';
      case 'assetGroup':
        return target.group.title;
    }
  }

  async function handleRemoveSlotItem(
    rowId: string,
    weekday: number,
    slot: TimetableSlot | null,
    placementId: string
  ): Promise<void> {
    const originWeekStart = week?.weekStartDate ?? null;
    const items = slot?.items ?? [];
    const idx = items.findIndex((item) => item.id === placementId);
    const placement = idx >= 0 ? items[idx] : null;
    const removed = await timetable.removePlacement(placementId);
    if (
      removed &&
      placement &&
      originWeekStart !== null &&
      timetable.week?.weekStartDate === originWeekStart
    ) {
      const title = getTargetTitle(placement.target);
      const itemKind = placement.target.itemKind;
      const itemId = getTargetId(placement.target);
      announce(`Removed '${title}'`);
      showUndoToast(`Removed '${title}'`, async () => {
        if (timetable.week?.weekStartDate !== originWeekStart) return;
        await timetable.addSlotItem(rowId, weekday, itemKind, itemId, idx);
      });
    }
  }

  async function handleRemoveUnscheduledItem(placementId: string): Promise<void> {
    const originWeekStart = week?.weekStartDate ?? null;
    const items = week?.unscheduledItems ?? [];
    const idx = items.findIndex((item) => item.id === placementId);
    const placement = idx >= 0 ? items[idx] : null;
    const removed = await timetable.removePlacement(placementId);
    if (
      removed &&
      placement &&
      originWeekStart !== null &&
      timetable.week?.weekStartDate === originWeekStart
    ) {
      const title = getTargetTitle(placement.target);
      const itemKind = placement.target.itemKind;
      const itemId = getTargetId(placement.target);
      announce(`Removed '${title}'`);
      showUndoToast(`Removed '${title}'`, async () => {
        if (timetable.week?.weekStartDate !== originWeekStart) return;
        await timetable.addUnscheduledItem(itemKind, itemId, idx);
      });
    }
  }

  async function handleMovePlacement(
    placementId: string,
    destination: TimetablePlacementDestination,
    targetIndex?: number
  ): Promise<void> {
    const moved = await timetable.movePlacement(placementId, destination, targetIndex);
    if (moved) {
      if (destination.kind === 'unscheduled') {
        announce('Moved item to Unscheduled Tray');
      } else {
        const meta = getWeekdayMeta(destination.weekday);
        announce(`Moved item to ${meta.longLabel} Slot`);
      }
    }
  }

  async function handleRestoreRow(rowId: string, rowLabel: string): Promise<void> {
    const restored = await timetable.restoreWeekRow(rowId);
    if (restored) {
      announce(`Restored row ${rowLabel}`);
    }
  }
</script>

<div
  data-testid="timetable-grid"
  class="min-w-[680px] rounded-2xl border border-slate-200 bg-white shadow-2xs transition-opacity duration-150 ease-[var(--ease-out)] {timetable.isLoadingWeek
    ? 'opacity-65'
    : 'opacity-100'}"
>
  <div
    class="grid rounded-t-2xl border-b border-slate-200 bg-slate-50/90"
    style:grid-template-columns="116px repeat({week.days.length}, minmax(130px, 1fr))"
  >
    <div
      class="flex items-center rounded-tl-2xl border-r border-slate-200 px-3.5 py-2.5 text-[11px] font-semibold uppercase tracking-wider text-slate-500"
    >
      Time
    </div>
    {#each week.days as day, dayIdx (day.weekday)}
      <TimetableDayHeader
        {day}
        {popovers}
        {announce}
        {openPrepDrawerWithFocus}
        weekStartDate={week.weekStartDate}
        alignRight={week.days.length > 1 && dayIdx === week.days.length - 1}
      />
    {/each}
  </div>

  <div class="divide-y divide-slate-200">
    {#if visibleRows.length === 0 && hiddenRows.length > 0}
      <div class="px-6 py-10 text-center text-xs text-slate-500">
        All daily rows are hidden for this week. Restore a hidden row below or add a new row.
      </div>
    {/if}
    {#each visibleRows as row, rowIdx (row.sourceTemplateRowId ?? row.id)}
      {@const rowStableKey = row.sourceTemplateRowId ?? row.id}
      {@const compactRow = isCompactQuietRow(row)}
      <div
        data-testid="timetable-row"
        data-row-id={row.id}
        data-compact-row={compactRow ? 'true' : 'false'}
        class="grid"
        style:grid-template-columns="116px repeat({week.days.length}, minmax(130px, 1fr))"
      >
        <TimetableRowHeader
          {row}
          {rowIdx}
          {visibleRows}
          {compactRow}
          {popovers}
          {announce}
          {showUndoToast}
        />

        <!-- Day Slots -->
        {#each week.days as day, dayIdx (day.weekday)}
          {@const slot = findSlotForDay(row.slots, day.weekday)}
          {@const slotKey = `slot:${rowStableKey}:${day.weekday}`}
          <TimetableSlotCard
            {row}
            {day}
            {slot}
            themes={vaultStore.themes}
            {themesById}
            {dnd}
            {availableSlots}
            prepPlacedItemById={timetable.prepPlacedItemById}
            prepAssetsById={timetable.prepAssetById}
            onOpenPrepItem={handleOpenPrepItem}
            isPickerOpen={openPickerKey === slotKey}
            isOverrideOpen={openSlotOverrideKey === slotKey}
            isCompactRow={compactRow}
            alignPickerRight={week.days.length > 1 && dayIdx >= week.days.length - 1}
            onOpenPicker={() => {
              popovers.active = { kind: 'picker', slotKey };
            }}
            onClosePicker={() => {
              if (openPickerKey === slotKey) {
                popovers.close('picker');
              }
            }}
            onOpenOverride={() => {
              popovers.active = { kind: 'override', slotKey };
            }}
            onCloseOverride={() => {
              if (openSlotOverrideKey === slotKey) {
                popovers.close('override');
              }
            }}
            onAddItem={(itemKind, itemId) =>
              handleAddSlotItem(row.id, day.weekday, itemKind, itemId)}
            onRemoveItem={(placementId) =>
              handleRemoveSlotItem(row.id, day.weekday, slot, placementId)}
            onMoveItem={handleMovePlacement}
            onInspectItem={handleInspectItem}
            onReflectLesson={(lesson, taughtOn, triggerEl) => {
              popovers.close();
              reflectTarget = { lesson, taughtOn, triggerEl };
            }}
            onSaveNote={(note) => timetable.setSlotFreeformNote(row.id, day.weekday, note)}
            onSaveOverrides={async (overrides) => {
              return timetable.updateSlotOverrides(row.id, day.weekday, overrides);
            }}
            queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
          />
        {/each}
      </div>
    {/each}
  </div>

  <!-- Week-only row footer: Add Row & compact Hidden Rows restore controls -->
  <div
    class="flex flex-wrap items-center justify-between gap-2 rounded-b-2xl border-t border-slate-200 bg-slate-50/70 px-3.5 py-2"
  >
    <div class="relative">
      <button
        type="button"
        aria-haspopup="dialog"
        aria-expanded={popovers.active?.kind === 'add-row'}
        data-popover-trigger="week-row:new"
        onclick={() => {
          popovers.toggle('add-row');
        }}
        class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <Plus class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
        <span>Add Row</span>
      </button>

      {#if popovers.active?.kind === 'add-row'}
        <TimetableWeekRowPopover
          openUpward={true}
          onSave={async (input) => timetable.upsertWeekRow(input)}
          onClose={() => popovers.close('add-row')}
        />
      {/if}
    </div>

    {#if hiddenRows.length > 0}
      <div
        data-testid="hidden-rows-bar"
        class="flex flex-wrap items-center gap-1.5 text-xs"
      >
        <span class="inline-flex items-center gap-1 text-[11px] font-semibold text-slate-600">
          <EyeOff class="h-3 w-3 text-slate-500" aria-hidden="true" />
          <span>Hidden ({hiddenRows.length}):</span>
        </span>
        {#each hiddenRows as hiddenRow (hiddenRow.id)}
          {@const hiddenLabel = hiddenRow.defaultLabel
            ? `${formatTimeRange(hiddenRow.startTime, hiddenRow.endTime)} · ${hiddenRow.defaultLabel}`
            : formatTimeRange(hiddenRow.startTime, hiddenRow.endTime)}
          <span
            class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2 py-0.5 text-[11px] text-slate-600"
          >
            <span class="tabular-nums">{hiddenLabel}</span>
            <button
              type="button"
              aria-label="Restore row {hiddenLabel}"
              onclick={() => void handleRestoreRow(hiddenRow.id, hiddenLabel)}
              class="inline-flex items-center gap-0.5 rounded font-semibold text-emerald-700 transition hover:text-emerald-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
            >
              <Eye class="h-3 w-3" aria-hidden="true" />
              <span>Restore</span>
            </button>
          </span>
        {/each}
      </div>
    {/if}
  </div>
</div>

<!-- Per-week Unscheduled Tray -->
<TimetableUnscheduledTray
  items={week.unscheduledItems}
  themes={vaultStore.themes}
  {themesById}
  {dnd}
  {availableSlots}
  prepPlacedItemById={timetable.prepPlacedItemById}
  prepAssetsById={timetable.prepAssetById}
  remainingUnscheduledPrintCount={timetable.prepChecklist?.remainingUnscheduledPrintCount ?? 0}
  remainingUnscheduledOtherPrepCount={timetable.prepChecklist?.remainingUnscheduledOtherPrepCount ?? 0}
  remainingUnscheduledTotalCount={timetable.prepChecklist?.remainingUnscheduledTotalCount ?? 0}
  unscheduledTotalAssets={timetable.prepChecklist?.totalUnscheduledAssets ?? 0}
  onOpenPrepItem={handleOpenPrepItem}
  onOpenPrepUnscheduled={() => {
    popovers.close();
    const isReady = (timetable.prepChecklist?.remainingUnscheduledTotalCount ?? 0) === 0;
    openPrepDrawerWithFocus({
      scope: 'unscheduled',
      statusFilter: isReady ? 'all' : 'remaining',
    });
  }}
  isPickerOpen={openPickerKey === 'unscheduled'}
  onOpenPicker={() => {
    popovers.active = { kind: 'picker', slotKey: 'unscheduled' };
  }}
  onClosePicker={() => {
    if (openPickerKey === 'unscheduled') {
      popovers.close('picker');
    }
  }}
  onAddItem={(itemKind, itemId) => handleAddUnscheduledItem(itemKind, itemId)}
  onRemoveItem={(placementId) => handleRemoveUnscheduledItem(placementId)}
  onMoveItem={handleMovePlacement}
  onInspectItem={handleInspectItem}
  queryLibraryItems={(input) => timetable.queryLibraryItems(input)}
/>

{#if reflectTarget}
  <LessonReflectionModal
    lesson={reflectTarget.lesson}
    taughtOn={reflectTarget.taughtOn}
    onSaved={(lessonTitle) => {
      announce(`Saved Lesson Reflection for ${lessonTitle}`);
      closeReflectModal();
    }}
    onClose={closeReflectModal}
  />
{/if}
