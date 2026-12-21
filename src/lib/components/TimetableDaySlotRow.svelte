<script lang="ts">
  import { tick, untrack } from 'svelte';
  import {
    Archive,
    ArrowRightLeft,
    Clock,
    GripVertical,
    Layers,
    Plus,
    SlidersHorizontal,
    StickyNote,
    X,
  } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type {
    Asset,
    LessonDetail,
    LessonReflectionSummary,
    LessonSummary,
    PrepChecklistAssetItem,
    Theme,
    TimetableItemKind,
    TimetableItemTarget,
    TimetableLibraryInput,
    TimetablePlacementDestination,
    TimetableSlot,
    TimetableWeekDay,
    TimetableWeekRow,
  } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import { formatTimeRange, getWeekdayMeta } from '$lib/utils/timetableDate';
  import { getTargetThemeSwatch, getTargetTitle } from '$lib/utils/timetableDayDisplay';
  import { slotZoneKey, type TimetableDndController } from '$lib/utils/timetableDnd.svelte';
  import type { TimetablePrep } from '$lib/utils/timetablePrep.svelte';
  import type { TimetableSlotOption } from './TimetableItemChip.svelte';
  import TimetableDayAssetRow from './TimetableDayAssetRow.svelte';
  import TimetableDayLessonCard from './TimetableDayLessonCard.svelte';
  import TimetableSlotOverridePopover from './TimetableSlotOverridePopover.svelte';
  import TimetableSlotPickerPopover from './TimetableSlotPickerPopover.svelte';

  interface Props {
    row: TimetableWeekRow;
    day: TimetableWeekDay;
    slot: TimetableSlot | null;
    themes: Theme[];
    themesById: ReadonlyMap<string, Theme>;
    dnd: TimetableDndController;
    prep: TimetablePrep;
    prepAssetsById: ReadonlyMap<string, PrepChecklistAssetItem>;
    lessonDetailsById: ReadonlyMap<string, LessonDetail>;
    latestReflectionByLessonId: ReadonlyMap<string, LessonReflectionSummary>;
    availableSlots: TimetableSlotOption[];
    compactQuietSlots: boolean;
    isPickerOpen: boolean;
    isOverrideOpen: boolean;
    expandedLessonIds: ReadonlyMap<string, boolean>;
    playingAssetId: string | null;
    onToggleLessonExpanded: (placementId: string) => void;
    onOpenPicker: () => void;
    onClosePicker: () => void;
    onOpenOverride: () => void;
    onCloseOverride: () => void;
    onAddItem: (itemKind: TimetableItemKind, itemId: string) => Promise<boolean>;
    onRemoveItem: (placementId: string) => Promise<void>;
    onMoveItem: (
      placementId: string,
      destination: TimetablePlacementDestination,
      targetIndex?: number
    ) => Promise<void>;
    onInspectItem: (target: TimetableItemTarget) => void;
    onInspectAsset: (asset: Asset) => void;
    onReflectLesson: (lesson: LessonSummary, triggerEl: HTMLElement | null) => void;
    onSaveNote: (note: string | null) => Promise<boolean>;
    onSaveOverrides: (overrides: {
      labelOverride: string | null;
      timeOverride: string | null;
      noPlanNeededOverride: boolean | null;
      clearNoPlanNeededOverride: boolean;
    }) => Promise<boolean>;
    onToggleAudio: (asset: Asset) => void;
    onQuickLook: (asset: Asset) => void;
    queryLibraryItems: (input: TimetableLibraryInput) => Promise<TimetableItemTarget[]>;
  }

  let {
    row,
    day,
    slot,
    themes,
    themesById,
    dnd,
    prep,
    prepAssetsById,
    lessonDetailsById,
    latestReflectionByLessonId,
    availableSlots,
    compactQuietSlots,
    isPickerOpen,
    isOverrideOpen,
    expandedLessonIds,
    playingAssetId,
    onToggleLessonExpanded,
    onOpenPicker,
    onClosePicker,
    onOpenOverride,
    onCloseOverride,
    onAddItem,
    onRemoveItem,
    onMoveItem,
    onInspectItem,
    onInspectAsset,
    onReflectLesson,
    onSaveNote,
    onSaveOverrides,
    onToggleAudio,
    onQuickLook,
    queryLibraryItems,
  }: Props = $props();

  const vaultStore = useVaultStore();

  let isEditingNote = $state(false);
  let isSavingNote = $state(false);
  let noteDraft = $state('');
  let noteError = $state<string | null>(null);
  let noteInputEl: HTMLInputElement | null = $state(null);
  let expandedQuiet = $state(false);
  let moveMenuPlacementId = $state<string | null>(null);
  let moveMenuAnchorEl = $state<HTMLElement | null>(null);

  let noteVisitSeq = 0;
  let lastSyncedDayDate = $state(untrack(() => day.date));
  let lastSyncedVaultGen = $state(untrack(() => vaultStore.vaultGeneration));

  $effect(() => {
    const currentDate = day.date;
    const currentGen = vaultStore.vaultGeneration;
    if (currentDate !== lastSyncedDayDate || currentGen !== lastSyncedVaultGen) {
      lastSyncedDayDate = currentDate;
      lastSyncedVaultGen = currentGen;
      noteVisitSeq += 1;
      isEditingNote = false;
      isSavingNote = false;
      noteError = null;
      noteDraft = '';
      expandedQuiet = false;
      moveMenuPlacementId = null;
      moveMenuAnchorEl = null;
    }
  });

  const isQuiet = $derived(slot?.effectiveNoPlanNeeded ?? false);
  const placedItems = $derived(slot?.items ?? []);
  const freeformNote = $derived(slot?.freeformNote ?? null);
  const effectiveLabel = $derived(slot?.effectiveLabel ?? row.defaultLabel ?? 'Open Slot');
  const effectiveTime = $derived(
    slot?.timeOverride || formatTimeRange(row.startTime, row.endTime)
  );
  const weekdayMeta = $derived(getWeekdayMeta(day.weekday));
  const slotContextLabel = $derived(
    slot?.effectiveLabel
      ? `${weekdayMeta.shortLabel} ${slot.effectiveLabel}`
      : `${weekdayMeta.shortLabel} ${row.startTime}`
  );
  const currentSlotKey = $derived(`${row.id}:${day.weekday}`);
  const rowStableKey = $derived(row.sourceTemplateRowId ?? row.id);
  const zoneKey = $derived(slotZoneKey(row.id, day.weekday));
  const slotDestination = $derived<TimetablePlacementDestination>({
    kind: 'slot',
    weekRowId: row.id,
    weekday: day.weekday,
  });
  const isDropOver = $derived(dnd.isZoneOver(zoneKey));
  const isCompactQuiet = $derived(
    isQuiet &&
      compactQuietSlots &&
      !expandedQuiet &&
      placedItems.length === 0 &&
      !freeformNote &&
      !isEditingNote &&
      !isPickerOpen &&
      !isOverrideOpen &&
      !isDropOver
  );

  const moveTargetSlotsByDay = $derived.by(() => {
    const filtered = availableSlots.filter(
      (opt) => `${opt.weekRowId}:${opt.weekday}` !== currentSlotKey
    );
    const groups: Array<{
      weekday: number;
      dayLongLabel: string;
      slots: TimetableSlotOption[];
    }> = [];
    const byWeekday = new Map<number, TimetableSlotOption[]>();
    for (const opt of filtered) {
      let list = byWeekday.get(opt.weekday);
      if (!list) {
        list = [];
        byWeekday.set(opt.weekday, list);
        groups.push({ weekday: opt.weekday, dayLongLabel: opt.dayLongLabel, slots: list });
      }
      list.push(opt);
    }
    return groups;
  });

  function openMoveMenu(placementId: string, anchorEl: HTMLElement) {
    if (moveMenuPlacementId === placementId) {
      moveMenuPlacementId = null;
      moveMenuAnchorEl = null;
      return;
    }
    moveMenuPlacementId = placementId;
    moveMenuAnchorEl = anchorEl;
  }

  function closeMoveMenu() {
    moveMenuPlacementId = null;
    moveMenuAnchorEl = null;
  }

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
    const originVaultGen = vaultStore.vaultGeneration;
    const originSeq = ++noteVisitSeq;
    isSavingNote = true;
    noteError = null;
    let shouldRefocus = false;
    try {
      const saved = await onSaveNote(nextTrimmed.length > 0 ? nextTrimmed : null);
      if (
        day.date !== originDate ||
        vaultStore.vaultGeneration !== originVaultGen ||
        noteVisitSeq !== originSeq
      ) {
        return;
      }
      if (saved) {
        isEditingNote = false;
      } else {
        noteError = 'Could not save Slot note. Press Enter to retry or Esc to discard.';
        shouldRefocus = true;
      }
    } finally {
      if (
        day.date === originDate &&
        vaultStore.vaultGeneration === originVaultGen &&
        noteVisitSeq === originSeq
      ) {
        isSavingNote = false;
      }
    }
    if (shouldRefocus) {
      await tick();
      noteInputEl?.focus();
    }
  }

  function cancelNote() {
    noteVisitSeq += 1;
    noteError = null;
    isEditingNote = false;
    noteDraft = freeformNote ?? '';
  }

  function handleNoteKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitNote();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      cancelNote();
    }
  }
</script>

{#if isCompactQuiet}
  <div
    role="group"
    aria-label="{slotContextLabel} Slot"
    data-testid="day-slot-row"
    data-row-id={row.id}
    data-weekday={day.weekday}
    data-compact="true"
    data-drop-over={isDropOver ? 'true' : 'false'}
    ondragover={(event) => dnd.handleZoneDragOver(event, zoneKey)}
    ondragleave={(event) => dnd.handleZoneDragLeave(event, zoneKey)}
    ondrop={(event) => dnd.handleDropOnZone(event, slotDestination)}
    class="group/slot flex items-center justify-between gap-4 bg-slate-50/70 px-4 py-2.5 text-xs transition hover:bg-slate-100/70"
  >
    <button
      type="button"
      data-testid="day-slot-expand-quiet-btn"
      onclick={() => (expandedQuiet = true)}
      class="flex min-w-0 flex-1 items-center gap-4 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 rounded"
      title="Expand {effectiveLabel}"
    >
      <span class="w-24 shrink-0 font-medium tabular-nums text-slate-500">{effectiveTime}</span>
      <span class="truncate font-medium text-slate-600">{effectiveLabel}</span>
      <span class="shrink-0 text-[11px] text-slate-400">No plan needed</span>
    </button>
    <div
      class="flex shrink-0 items-center gap-1 opacity-0 transition group-hover/slot:opacity-100 focus-within:opacity-100"
    >
      <button
        type="button"
        onclick={() => {
          expandedQuiet = true;
          void startEditingNote();
        }}
        class="rounded-md px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-white hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        + Note
      </button>
      <button
        type="button"
        aria-haspopup="dialog"
        aria-expanded={isPickerOpen}
        data-popover-trigger="slot-picker:{rowStableKey}:{day.weekday}"
        onclick={() => {
          expandedQuiet = true;
          onOpenPicker();
        }}
        class="rounded-md px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-white hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        + Add
      </button>
    </div>
  </div>
{:else}
  <div
    role="group"
    aria-label="{slotContextLabel} Slot"
    data-testid="day-slot-row"
    data-row-id={row.id}
    data-weekday={day.weekday}
    data-compact="false"
    data-drop-over={isDropOver ? 'true' : 'false'}
    ondragover={(event) => dnd.handleZoneDragOver(event, zoneKey)}
    ondragleave={(event) => dnd.handleZoneDragLeave(event, zoneKey)}
    ondrop={(event) => dnd.handleDropOnZone(event, slotDestination)}
    class="grid grid-cols-1 gap-3 px-4 py-4 transition-colors sm:grid-cols-[112px_1fr] sm:gap-5 {isDropOver
      ? 'bg-emerald-50/70 ring-2 ring-inset ring-emerald-500/60'
      : ''}"
  >
    <!-- Time column -->
    <div class="flex items-baseline justify-between sm:block">
      <div
        class="text-xs font-semibold tabular-nums {slot?.timeOverride
          ? 'text-slate-900'
          : 'text-slate-700'}"
      >
        {effectiveTime}
      </div>
      {#if slot?.timeOverride}
        <div
          class="mt-0.5 inline-flex items-center gap-1 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold text-slate-600"
        >
          <Clock class="h-2.5 w-2.5" aria-hidden="true" />
          <span>Adjusted</span>
        </div>
      {/if}
    </div>

    <!-- Slot body -->
    <div class="min-w-0 space-y-2.5">
      <div class="flex items-center justify-between gap-2">
        <div class="flex min-w-0 items-center gap-2">
          <h3 class="truncate text-sm font-semibold text-slate-900">{effectiveLabel}</h3>
          {#if slot?.labelOverride}
            <span class="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600">
              Renamed
            </span>
          {/if}
          {#if isQuiet && expandedQuiet && compactQuietSlots && placedItems.length === 0 && !freeformNote}
            <button
              type="button"
              onclick={() => (expandedQuiet = false)}
              class="rounded px-1.5 py-0.5 text-[11px] font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-700"
            >
              Collapse
            </button>
          {/if}
        </div>
        <div class="flex shrink-0 items-center gap-1">
          <button
            type="button"
            data-testid="day-slot-note-btn"
            onclick={() => void startEditingNote()}
            title={freeformNote ? 'Edit Slot note' : 'Add Slot note'}
            class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
          >
            <StickyNote class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
            <span>{freeformNote ? 'Edit note' : 'Note'}</span>
          </button>
          <button
            type="button"
            data-testid="day-slot-add-btn"
            aria-haspopup="dialog"
            aria-expanded={isPickerOpen}
            data-popover-trigger="slot-picker:{rowStableKey}:{day.weekday}"
            onclick={() => (isPickerOpen ? onClosePicker() : onOpenPicker())}
            class="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-1 text-xs font-semibold text-slate-700 transition hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
          >
            <Plus class="h-3.5 w-3.5" aria-hidden="true" />
            <span>Add</span>
          </button>
          <button
            type="button"
            aria-label="Override {slotContextLabel} Slot"
            aria-haspopup="dialog"
            aria-expanded={isOverrideOpen}
            data-popover-trigger="slot-override:{row.id}:{day.weekday}"
            onclick={() => (isOverrideOpen ? onCloseOverride() : onOpenOverride())}
            title="Slot settings"
            class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
          >
            <SlidersHorizontal class="h-3.5 w-3.5" aria-hidden="true" />
          </button>
        </div>
      </div>

      <!-- Inline Slot note -->
      {#if isEditingNote}
        <div class="space-y-1">
          <div class="flex items-center gap-2">
            <input
              bind:this={noteInputEl}
              type="text"
              aria-label="Slot note"
              data-testid="day-slot-note-input"
              bind:value={noteDraft}
              disabled={isSavingNote}
              placeholder="Add a quick note for this Slot (e.g., split groups, room change)…"
              onkeydown={handleNoteKeydown}
              class="flex-1 rounded-lg border border-emerald-500 bg-white px-3 py-1.5 text-xs text-slate-900 focus:outline-none focus:ring-2 focus:ring-emerald-600/30 disabled:opacity-60"
            />
            <button
              type="button"
              disabled={isSavingNote}
              onclick={() => void commitNote()}
              class="rounded-lg bg-slate-900 px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
            >
              Save
            </button>
            <button
              type="button"
              disabled={isSavingNote}
              onclick={cancelNote}
              class="rounded-lg px-2 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100"
            >
              Cancel
            </button>
          </div>
          {#if noteError}
            <p role="alert" class="rounded bg-rose-50 px-2 py-1 text-[11px] text-rose-700">
              {noteError}
            </p>
          {/if}
        </div>
      {:else if freeformNote}
        <button
          type="button"
          data-testid="day-slot-freeform-note"
          onclick={() => void startEditingNote()}
          class="flex w-full items-start gap-2 rounded-lg border border-amber-200/70 bg-amber-50/60 px-3 py-2 text-left text-xs text-amber-950 transition hover:bg-amber-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <StickyNote class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600" aria-hidden="true" />
          <span class="min-w-0 break-words">{freeformNote}</span>
        </button>
      {/if}

      <!-- Placed items -->
      {#if placedItems.length > 0}
        <div role="list" class="space-y-2">
          {#each placedItems as placement, idx (placement.id)}
            {@const target = placement.target}
            {@const itemTitle = getTargetTitle(target)}
            {@const isDragging = dnd.isDraggingPlacement(placement.id)}
            {@const isDropTarget = dnd.isChipOver(placement.id)}
            <div
              role="listitem"
              draggable="true"
              data-placement-id={placement.id}
              ondragstart={(event) => dnd.startPlacedDrag(event, placement.id)}
              ondragover={(event) => dnd.handleChipDragOver(event, zoneKey, placement.id)}
              ondrop={(event) => dnd.handleDropOnChip(event, slotDestination, idx, placement.id)}
              ondragend={() => dnd.endDrag()}
              class="rounded-xl transition {isDragging
                ? 'opacity-50'
                : isDropTarget
                  ? 'ring-2 ring-emerald-500/70'
                  : ''}"
            >
              {#if target.itemKind === 'lesson'}
                <TimetableDayLessonCard
                  placementId={placement.id}
                  lesson={target.lesson}
                  detail={lessonDetailsById.get(target.lesson.id) ?? null}
                  latestReflection={latestReflectionByLessonId.get(target.lesson.id) ?? null}
                  {themesById}
                  {prepAssetsById}
                  {prep}
                  isExpanded={expandedLessonIds.get(placement.id) ?? true}
                  {playingAssetId}
                  onToggleExpanded={() => onToggleLessonExpanded(placement.id)}
                  {onInspectItem}
                  {onInspectAsset}
                  onReflect={onReflectLesson}
                  onMoveToTray={() => void onMoveItem(placement.id, { kind: 'unscheduled' })}
                  onOpenMoveMenu={moveTargetSlotsByDay.length > 0
                    ? (el) => openMoveMenu(placement.id, el)
                    : undefined}
                  onRemove={() => void onRemoveItem(placement.id)}
                  {onToggleAudio}
                  {onQuickLook}
                />
              {:else if target.itemKind === 'assetGroup'}
                <div
                  data-testid="day-asset-group-card"
                  data-placement-id={placement.id}
                  class="rounded-xl border border-slate-200 bg-white p-3.5 transition hover:border-slate-300"
                >
                  <div class="flex items-center justify-between gap-2">
                    <div class="flex min-w-0 items-center gap-2">
                      <span
                        aria-hidden="true"
                        class="hidden sm:inline-flex cursor-grab text-slate-300 hover:text-slate-500 active:cursor-grabbing"
                        title="Drag to reorder or move to another Slot"
                      >
                        <GripVertical class="h-3.5 w-3.5" />
                      </span>
                      <span
                        aria-hidden="true"
                        class="h-2.5 w-2.5 shrink-0 rounded-full {getTargetThemeSwatch(
                          target.group.themeIds,
                          themesById
                        )}"
                      ></span>
                      <Layers class="h-4 w-4 shrink-0 text-slate-500" aria-hidden="true" />
                      <button
                        type="button"
                        onclick={() => onInspectItem(target)}
                        class="truncate text-sm font-semibold text-slate-900 hover:text-emerald-700 hover:underline focus-visible:outline-none focus-visible:underline"
                      >
                        {target.group.title}
                      </button>
                      <span
                        class="shrink-0 rounded-md bg-slate-100 px-1.5 py-0.5 text-[11px] font-medium text-slate-600"
                      >
                        Asset Group · {target.group.assets.length}
                      </span>
                    </div>
                    <div class="flex shrink-0 items-center gap-0.5">
                      {#if moveTargetSlotsByDay.length > 0}
                        <button
                          type="button"
                          aria-label="Move {itemTitle} to another Slot"
                          title="Move to Slot…"
                          onclick={(event) => openMoveMenu(placement.id, event.currentTarget)}
                          class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                        >
                          <ArrowRightLeft class="h-3.5 w-3.5" aria-hidden="true" />
                        </button>
                      {/if}
                      <button
                        type="button"
                        aria-label="Move {itemTitle} to Unscheduled Tray"
                        title="Move to Unscheduled Tray"
                        onclick={() => void onMoveItem(placement.id, { kind: 'unscheduled' })}
                        class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                      >
                        <Archive class="h-3.5 w-3.5" aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        aria-label="Remove {itemTitle} from Slot"
                        title="Remove from Slot"
                        onclick={() => void onRemoveItem(placement.id)}
                        class="rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                      >
                        <X class="h-3.5 w-3.5" aria-hidden="true" />
                      </button>
                    </div>
                  </div>
                  {#if target.group.assets.length > 0}
                    <div class="mt-2.5 space-y-1.5">
                      {#each target.group.assets as asset (asset.id)}
                        <TimetableDayAssetRow
                          {asset}
                          prepItem={prepAssetsById.get(asset.id) ?? null}
                          {prep}
                          isPlaying={playingAssetId === asset.id}
                          {onToggleAudio}
                          {onQuickLook}
                          {onInspectAsset}
                        />
                      {/each}
                    </div>
                  {/if}
                </div>
              {:else}
                <div class="flex items-center gap-1.5">
                  <span
                    aria-hidden="true"
                    class="hidden sm:inline-flex cursor-grab text-slate-300 hover:text-slate-500 active:cursor-grabbing"
                    title="Drag to reorder or move to another Slot"
                  >
                    <GripVertical class="h-3.5 w-3.5" />
                  </span>
                  <div class="min-w-0 flex-1">
                    <TimetableDayAssetRow
                      asset={target.asset}
                      prepItem={prepAssetsById.get(target.asset.id) ?? null}
                      {prep}
                      isPlaying={playingAssetId === target.asset.id}
                      {onToggleAudio}
                      {onQuickLook}
                      {onInspectAsset}
                    />
                  </div>
                  {#if moveTargetSlotsByDay.length > 0}
                    <button
                      type="button"
                      aria-label="Move {itemTitle} to another Slot"
                      title="Move to Slot…"
                      onclick={(event) => openMoveMenu(placement.id, event.currentTarget)}
                      class="shrink-0 rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                    >
                      <ArrowRightLeft class="h-3.5 w-3.5" aria-hidden="true" />
                    </button>
                  {/if}
                  <button
                    type="button"
                    aria-label="Move {itemTitle} to Unscheduled Tray"
                    title="Move to Unscheduled Tray"
                    onclick={() => void onMoveItem(placement.id, { kind: 'unscheduled' })}
                    class="shrink-0 rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                  >
                    <Archive class="h-3.5 w-3.5" aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    aria-label="Remove {itemTitle} from Slot"
                    title="Remove from Slot"
                    onclick={() => void onRemoveItem(placement.id)}
                    class="shrink-0 rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                  >
                    <X class="h-3.5 w-3.5" aria-hidden="true" />
                  </button>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {:else if !isPickerOpen}
        <button
          type="button"
          onclick={onOpenPicker}
          class="flex w-full items-center justify-between rounded-xl border border-dashed border-slate-200 bg-slate-50/40 px-3.5 py-2.5 text-xs text-slate-500 transition hover:border-emerald-300 hover:bg-emerald-50/30 hover:text-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <span>Open Slot — click to place a Lesson, Asset, or Asset Group</span>
          <Plus class="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
        </button>
      {/if}

      {#if moveMenuPlacementId && moveMenuAnchorEl}
        {@const activePlacementId = moveMenuPlacementId}
        <div
          use:portalPopover={{ anchor: moveMenuAnchorEl, preferAlignRight: true, gap: 4, margin: 8 }}
          use:popoverDismiss={{ onClose: closeMoveMenu, stopEscapePropagation: true }}
          use:focusTrap={{ trap: false }}
          role="menu"
          aria-label="Move item to Slot"
          data-testid="day-move-slot-menu"
          class="lv-popover-enter fixed z-50 max-h-64 w-56 overflow-y-auto rounded-xl border border-slate-200 bg-white p-1.5 shadow-xl ring-1 ring-slate-900/5"
        >
          {#each moveTargetSlotsByDay as group (group.weekday)}
            <div
              class="px-2 pb-0.5 pt-1.5 text-[11px] font-semibold uppercase tracking-wide text-slate-500 first:pt-0.5"
            >
              {group.dayLongLabel}
            </div>
            {#each group.slots as opt (`${opt.weekRowId}:${opt.weekday}`)}
              <button
                type="button"
                role="menuitem"
                onclick={() => {
                  closeMoveMenu();
                  void onMoveItem(activePlacementId, {
                    kind: 'slot',
                    weekRowId: opt.weekRowId,
                    weekday: opt.weekday,
                  });
                }}
                class="flex w-full items-center justify-between gap-2 rounded-md px-2 py-1 text-left text-xs text-slate-700 transition hover:bg-emerald-50 hover:text-emerald-900 focus-visible:bg-emerald-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
              >
                <span class="truncate font-medium">{opt.slotLabel}</span>
                <span class="shrink-0 tabular-nums text-[11px] text-slate-500">{opt.timeLabel}</span>
              </button>
            {/each}
          {/each}
        </div>
      {/if}

      {#if isPickerOpen}
        <TimetableSlotPickerPopover
          slotLabel={slotContextLabel}
          {themes}
          {themesById}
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
          onSave={onSaveOverrides}
          onClose={onCloseOverride}
        />
      {/if}
    </div>
  </div>
{/if}
