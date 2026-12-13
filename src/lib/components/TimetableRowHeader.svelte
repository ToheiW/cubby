<script lang="ts">
  import {
    ArrowDown,
    ArrowUp,
    EyeOff,
    MoreHorizontal,
    Pencil,
  } from 'lucide-svelte';
  import { useTimetableStore } from '$lib/context/appContext';
  import type { TimetableWeekRow } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import { formatTimeRange } from '$lib/utils/timetableDate';
  import TimetableWeekRowPopover from './TimetableWeekRowPopover.svelte';
  import type { TimetablePopovers } from '$lib/utils/timetablePopovers.svelte';

  interface Props {
    popovers: TimetablePopovers;
    announce: (message: string) => void;
    showUndoToast: (message: string, undo: () => Promise<void>) => void;
    row: TimetableWeekRow;
    rowIdx: number;
    visibleRows: TimetableWeekRow[];
    compactRow: boolean;
  }

  let {
    popovers,
    announce,
    showUndoToast,
    row,
    rowIdx,
    visibleRows,
    compactRow,
  }: Props = $props();

  const timetable = useTimetableStore();
  const week = $derived(timetable.week);
  const openRowMenuId = $derived(popovers.active?.kind === 'row-menu' ? popovers.active.rowId : null);
  const editingRowId = $derived(popovers.active?.kind === 'edit-row' ? popovers.active.rowId : null);

  const rowDisplayName = $derived(
    row.defaultLabel
      ? `${formatTimeRange(row.startTime, row.endTime)} ${row.defaultLabel}`
      : formatTimeRange(row.startTime, row.endTime)
  );

  async function handleHideRow(row: TimetableWeekRow, rowDisplayName: string): Promise<void> {
    const originWeekStart = week?.weekStartDate ?? null;
    const preservedCount = row.slots.reduce((sum, s) => sum + s.items.length, 0);
    const hidden = await timetable.hideWeekRow(row.id);
    if (
      hidden &&
      originWeekStart !== null &&
      timetable.week?.weekStartDate === originWeekStart
    ) {
      const suffix =
        preservedCount > 0
          ? ` (${preservedCount} ${preservedCount === 1 ? 'item' : 'items'} preserved)`
          : '';
      announce(`Hid ${rowDisplayName}`);
      showUndoToast(`Hid ${rowDisplayName}${suffix}`, async () => {
        if (timetable.week?.weekStartDate !== originWeekStart) return;
        await timetable.restoreWeekRow(row.id);
      });
    }
  }

  async function moveVisibleRow(rowIdx: number, delta: -1 | 1) {
    const targetIdx = rowIdx + delta;
    if (targetIdx < 0 || targetIdx >= visibleRows.length) {
      return;
    }
    const movedRow = visibleRows[rowIdx];
    const reordered = visibleRows.map((row) => row.id);
    const [moved] = reordered.splice(rowIdx, 1);
    reordered.splice(targetIdx, 0, moved);
    const saved = await timetable.reorderWeekRows(reordered);
    if (saved && movedRow) {
      const label = movedRow.defaultLabel || formatTimeRange(movedRow.startTime, movedRow.endTime);
      announce(`Moved row ${label} ${delta < 0 ? 'up' : 'down'}`);
    }
  }
</script>

<div
  data-testid="timetable-row-rail"
  class="group/row relative flex border-r border-slate-200 transition-colors {compactRow
    ? 'flex-row items-center justify-between gap-1 bg-slate-50/80 px-3 py-1.5'
    : 'flex-col justify-between gap-2 bg-slate-50/40 px-3 py-2.5'}"
>
  <div class="min-w-0">
    <div
      class="tabular-nums font-semibold {compactRow
        ? 'text-[11px] leading-tight text-slate-600'
        : 'text-xs text-slate-800'}"
    >
      {formatTimeRange(row.startTime, row.endTime)}
    </div>
    {#if row.defaultLabel}
      <div
        class="truncate {compactRow
          ? 'text-[11px] leading-tight text-slate-600'
          : 'mt-0.5 text-[11px] text-slate-600'}"
        title={row.defaultLabel}
      >
        {row.defaultLabel}
      </div>
    {/if}
    {#if row.sourceTemplateRowId === null}
      <span
        class="mt-1 inline-block rounded bg-slate-200/80 px-1.5 py-0.5 text-[11px] font-semibold uppercase tracking-wide text-slate-700"
      >
        Week only
      </span>
    {/if}
  </div>

  <div class="flex shrink-0 items-center">
    <button
      type="button"
      aria-label="Row actions for {rowDisplayName}"
      aria-haspopup="menu"
      aria-expanded={openRowMenuId === row.id}
      data-popover-trigger="row-menu:{row.id}"
      title="Row actions"
      onclick={() => {
        popovers.active = openRowMenuId === row.id || editingRowId === row.id
          ? null
          : { kind: 'row-menu', rowId: row.id };
      }}
      class="flex h-6 w-6 items-center justify-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {openRowMenuId ===
        row.id || editingRowId === row.id
        ? 'bg-slate-200/80 text-slate-800 opacity-100'
        : 'text-slate-500 opacity-70 hover:bg-slate-200/70 hover:text-slate-800 group-hover/row:opacity-100 group-focus-within/row:opacity-100 focus-visible:opacity-100'}"
    >
      <MoreHorizontal class="h-4 w-4" aria-hidden="true" />
    </button>
  </div>

  {#if openRowMenuId === row.id}
    <div
      use:portalPopover={{ triggerKey: `row-menu:${row.id}` }}
      use:popoverDismiss={{
        onClose: () => {
          if (openRowMenuId === row.id) {
            popovers.close('row-menu');
          }
        },
        triggerKey: `row-menu:${row.id}`,
      }}
      use:focusTrap={{ trap: false }}
      role="menu"
      aria-label="Row actions for {rowDisplayName}"
      data-testid="row-actions-menu"
      class="lv-popover-enter origin-top-left fixed z-50 w-52 rounded-xl border border-slate-200 bg-white p-1.5 shadow-xl ring-1 ring-slate-900/5"
    >
      <button
        type="button"
        role="menuitem"
        aria-label="Edit row {rowDisplayName}"
        onclick={() => {
          popovers.active = { kind: 'edit-row', rowId: row.id };
        }}
        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none"
      >
        <Pencil class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
        <span>Edit row</span>
      </button>
      <button
        type="button"
        role="menuitem"
        aria-label="Move row {rowDisplayName} up"
        disabled={rowIdx === 0}
        onclick={() => {
          popovers.close('row-menu');
          void moveVisibleRow(rowIdx, -1);
        }}
        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-40"
      >
        <ArrowUp class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
        <span>Move up</span>
      </button>
      <button
        type="button"
        role="menuitem"
        aria-label="Move row {rowDisplayName} down"
        disabled={rowIdx === visibleRows.length - 1}
        onclick={() => {
          popovers.close('row-menu');
          void moveVisibleRow(rowIdx, 1);
        }}
        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-40"
      >
        <ArrowDown class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
        <span>Move down</span>
      </button>
      <div role="separator" class="my-1 border-t border-slate-100"></div>
      <button
        type="button"
        role="menuitem"
        aria-label="Hide row {rowDisplayName}"
        onclick={() => {
          popovers.close('row-menu');
          void handleHideRow(row, rowDisplayName);
        }}
        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none"
      >
        <EyeOff class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
        <span>Hide row for this week</span>
      </button>
    </div>
  {/if}

  {#if editingRowId === row.id}
    <TimetableWeekRowPopover
      {row}
      triggerKey="row-menu:{row.id}"
      onSave={async (input) => timetable.upsertWeekRow(input)}
      onClose={() => {
        if (editingRowId === row.id) {
          popovers.close('edit-row');
        }
      }}
    />
  {/if}
</div>
