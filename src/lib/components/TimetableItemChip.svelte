<script module lang="ts">
  export interface TimetableSlotOption {
    weekRowId: string;
    weekday: number;
    dayLabel: string;
    dayLongLabel: string;
    timeLabel: string;
    slotLabel: string;
  }
</script>

<script lang="ts">
  import {
    Archive,
    ArrowDown,
    ArrowRightLeft,
    ArrowUp,
    BookOpen,
    Check,
    ChevronDown,
    ChevronRight,
    File,
    FileAudio,
    FileText,
    GripVertical,
    Image,
    Layers,
    MoreHorizontal,
    Trash2,
    X,
  } from 'lucide-svelte';
  import type {
    PrepChecklistAssetItem,
    PrepChecklistPlacedItemSummary,
    Theme,
    TimetableItemTarget,
    TimetablePlacedItem,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatAssetBadgeLabel, getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import { buildPlacementPrepTooltip } from '$lib/utils/prepDisplay';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  interface Props {
    placement: TimetablePlacedItem;
    themesById: ReadonlyMap<string, Theme>;
    listItem?: boolean;
    draggable?: boolean;
    isDragging?: boolean;
    isDropTarget?: boolean;
    removeTooltip?: string;
    canMoveUp?: boolean;
    canMoveDown?: boolean;
    inUnscheduledTray?: boolean;
    currentSlotKey?: string | null;
    availableSlots?: TimetableSlotOption[];
    prepSummary?: PrepChecklistPlacedItemSummary | null;
    prepAssetsById?: ReadonlyMap<string, PrepChecklistAssetItem>;
    onOpenPrepItem?: (summary: PrepChecklistPlacedItemSummary) => void;
    onInspect: (target: TimetableItemTarget) => void;
    onRemove: (placementId: string) => void;
    onMoveOrder?: (delta: -1 | 1) => void | Promise<void>;
    onMoveToSlot?: (weekRowId: string, weekday: number) => void | Promise<void>;
    onMoveToTray?: () => void | Promise<void>;
    ondragstart?: (event: DragEvent) => void;
    ondragover?: (event: DragEvent) => void;
    ondrop?: (event: DragEvent) => void;
    ondragend?: () => void;
  }

  let {
    placement,
    themesById,
    listItem = true,
    draggable = true,
    isDragging = false,
    isDropTarget = false,
    removeTooltip = 'Remove from Slot',
    canMoveUp = false,
    canMoveDown = false,
    inUnscheduledTray = false,
    currentSlotKey = null,
    availableSlots = [],
    prepSummary = null,
    prepAssetsById = new Map<string, PrepChecklistAssetItem>(),
    onOpenPrepItem,
    onInspect,
    onRemove,
    onMoveOrder,
    onMoveToSlot,
    onMoveToTray,
    ondragstart,
    ondragover,
    ondrop,
    ondragend,
  }: Props = $props();

  let menuOpen = $state(false);
  let slotListExpanded = $state(false);

  const target = $derived(placement.target);
  const triggerKey = $derived(`chip-menu:${placement.id}`);

  const title = $derived.by(() => {
    switch (target.itemKind) {
      case 'lesson':
        return target.lesson.title;
      case 'asset':
        return target.asset.title || target.asset.filename || 'Asset';
      case 'assetGroup':
        return target.group.title;
    }
  });

  const themeIds = $derived.by(() => {
    switch (target.itemKind) {
      case 'lesson':
        return target.lesson.themeIds;
      case 'asset':
        return target.asset.themeIds;
      case 'assetGroup':
        return target.group.themeIds;
    }
  });

  const primaryTheme = $derived.by(() => {
    for (const id of themeIds) {
      const found = themesById.get(id);
      if (found) {
        return found;
      }
    }
    return null;
  });

  const themeSwatchClass = $derived(
    primaryTheme ? getThemeColorOption(primaryTheme.color).swatchClass : 'bg-slate-300'
  );

  const assetKind = $derived(target.itemKind === 'asset' ? target.asset.kind : null);

  const officeMeta = $derived(
    target.itemKind === 'asset' ? getOfficeFormatMeta(target.asset) : null
  );

  const showPrepIndicator = $derived(
    prepSummary !== null && prepSummary.totalAssets > 0 && !prepSummary.allNoPrepNeeded
  );

  const prepTooltip = $derived(
    prepSummary && showPrepIndicator
      ? buildPlacementPrepTooltip(prepSummary, prepAssetsById)
      : ''
  );

  const countLabel = $derived.by(() => {
    switch (target.itemKind) {
      case 'lesson':
        if (target.propCount <= 0) {
          return null;
        }
        return `${target.propCount} ${target.propCount === 1 ? 'Prop' : 'Props'}`;
      case 'assetGroup': {
        const count = target.group.assets.length;
        return `${count} ${count === 1 ? 'Asset' : 'Assets'}`;
      }
      case 'asset':
        return formatAssetBadgeLabel(target.asset);
    }
  });

  const targetSlotsByDay = $derived.by(() => {
    const filtered = availableSlots.filter(
      (slot) => `${slot.weekRowId}:${slot.weekday}` !== currentSlotKey
    );
    const groups: Array<{
      weekday: number;
      dayLongLabel: string;
      slots: TimetableSlotOption[];
    }> = [];
    const byWeekday = new Map<number, TimetableSlotOption[]>();
    for (const slot of filtered) {
      let list = byWeekday.get(slot.weekday);
      if (!list) {
        list = [];
        byWeekday.set(slot.weekday, list);
        groups.push({ weekday: slot.weekday, dayLongLabel: slot.dayLongLabel, slots: list });
      }
      list.push(slot);
    }
    return groups;
  });

  function closeMenu() {
    menuOpen = false;
    slotListExpanded = false;
  }
</script>

<div
  role={listItem ? 'listitem' : undefined}
  data-testid="timetable-item-chip"
  data-placement-id={placement.id}
  data-item-kind={target.itemKind}
  data-asset-kind={assetKind ?? undefined}
  data-theme-color={primaryTheme?.color ?? undefined}
  {draggable}
  {ondragstart}
  {ondragover}
  {ondrop}
  {ondragend}
  class="group/chip relative flex items-stretch gap-1 rounded-lg border bg-white py-1.5 pl-1 pr-1 text-left shadow-2xs transition {draggable
    ? 'cursor-grab active:cursor-grabbing'
    : ''} {isDragging
    ? 'border-emerald-300 opacity-50'
    : isDropTarget
      ? 'border-emerald-500 ring-2 ring-emerald-400/50'
      : 'border-slate-200/90 hover:border-slate-300 hover:bg-slate-50/70'}"
>
  {#if draggable}
    <span
      aria-hidden="true"
      class="flex shrink-0 items-center text-slate-500 transition group-hover/chip:text-slate-700"
    >
      <GripVertical class="h-3 w-3" />
    </span>
  {/if}

  <!-- Theme color accent stripe -->
  <span
    aria-hidden="true"
    class="w-1 shrink-0 rounded-full {themeSwatchClass}"
    title={primaryTheme?.name}
  ></span>
  {#if primaryTheme}
    <span class="sr-only">Theme: {primaryTheme.name}</span>
  {/if}

  <!-- Main click-to-inspect button -->
  <button
    type="button"
    onclick={() => onInspect(target)}
    class="flex min-w-0 flex-1 items-start gap-1.5 rounded text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
  >
    <span class="mt-0.5 shrink-0" aria-hidden="true">
      {#if target.itemKind === 'lesson'}
        <BookOpen class="h-3.5 w-3.5 text-indigo-600" />
      {:else if target.itemKind === 'assetGroup'}
        <Layers class="h-3.5 w-3.5 text-violet-600" />
      {:else if target.asset.kind === 'audio'}
        <FileAudio class="h-3.5 w-3.5 text-sky-600" />
      {:else if target.asset.kind === 'pdf'}
        <FileText class="h-3.5 w-3.5 text-sky-600" />
      {:else if target.asset.kind === 'image'}
        <Image class="h-3.5 w-3.5 text-sky-600" />
      {:else if target.asset.kind === 'office' && officeMeta}
        <OfficeFormatIcon format={officeMeta.format} class="h-3.5 w-3.5 text-sky-600" />
      {:else if target.asset.kind === 'text'}
        <FileText class="h-3.5 w-3.5 text-teal-600" />
      {:else}
        <File class="h-3.5 w-3.5 text-sky-600" />
      {/if}
    </span>

    <span class="min-w-0 flex-1">
      <span
        class="line-clamp-2 break-words text-xs font-medium leading-tight text-slate-800"
        {title}
      >
        {title}
      </span>
      {#if countLabel}
        <span
          data-testid="chip-meta-badge"
          class="mt-0.5 inline-block text-[11px] font-medium leading-none text-slate-500"
        >
          {countLabel}
        </span>
      {/if}
    </span>
  </button>

  <!-- Subtle Prep Checklist readiness indicator -->
  {#if showPrepIndicator && prepSummary}
    <button
      type="button"
      data-testid="chip-prep-indicator"
      data-prep-ready={prepSummary.isReady ? 'true' : 'false'}
      title={prepTooltip}
      aria-label="Prep status for {title}: {prepTooltip}"
      onclick={(event) => {
        event.stopPropagation();
        onOpenPrepItem?.(prepSummary);
      }}
      class="mt-0.5 flex h-5 shrink-0 items-center justify-center self-start rounded-full transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {prepSummary.isReady
        ? 'w-5 bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200/80 hover:bg-emerald-100'
        : 'gap-1 bg-amber-50 px-1.5 text-[10px] font-semibold tabular-nums text-amber-800 ring-1 ring-amber-200/90 hover:bg-amber-100'}"
    >
      {#if prepSummary.isReady}
        <Check class="h-3 w-3" aria-hidden="true" />
      {:else}
        <span class="h-1.5 w-1.5 rounded-full bg-amber-500" aria-hidden="true"></span>
        <span>{prepSummary.remainingTotalCount}</span>
      {/if}
    </button>
  {/if}

  <!-- Keyboard-reachable actions menu trigger -->
  <button
    type="button"
    aria-label="Actions for {title}"
    aria-haspopup="menu"
    aria-expanded={menuOpen}
    data-popover-trigger={triggerKey}
    title="Actions for {title}"
    onclick={(event) => {
      event.stopPropagation();
      if (menuOpen) {
        closeMenu();
      } else {
        menuOpen = true;
        slotListExpanded = false;
      }
    }}
    class="flex h-6 w-6 shrink-0 items-center justify-center self-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {menuOpen
      ? 'bg-slate-100 text-slate-700 opacity-100'
      : 'text-slate-500 opacity-0 hover:bg-slate-100 hover:text-slate-700 group-hover/chip:opacity-100 group-focus-within/chip:opacity-100 focus-visible:opacity-100'}"
  >
    <MoreHorizontal class="h-3.5 w-3.5" aria-hidden="true" />
  </button>

  <!-- Quick remove button -->
  <button
    type="button"
    aria-label="Remove {title}"
    title={removeTooltip}
    onclick={(event) => {
      event.stopPropagation();
      closeMenu();
      onRemove(placement.id);
    }}
    class="flex h-6 w-6 shrink-0 items-center justify-center self-center rounded-md text-slate-500 opacity-0 transition-[opacity,background-color,color] hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 group-hover/chip:opacity-100 group-focus-within/chip:opacity-100 focus-visible:opacity-100"
  >
    <X class="h-3.5 w-3.5" aria-hidden="true" />
  </button>

  {#if menuOpen}
    <div
      use:portalPopover={{ triggerKey, preferAlignRight: true }}
      use:popoverDismiss={{ onClose: closeMenu, triggerKey, stopEscapePropagation: true }}
      use:focusTrap={{ trap: false }}
      role="menu"
      aria-label="Actions for {title}"
      data-testid="chip-actions-menu"
      class="lv-popover-enter origin-top-right fixed z-50 w-56 rounded-xl border border-slate-200 bg-white p-1.5 shadow-xl ring-1 ring-slate-900/5"
    >
      {#if canMoveUp && onMoveOrder}
        <button
          type="button"
          role="menuitem"
          onclick={() => {
            closeMenu();
            void onMoveOrder(-1);
          }}
          class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <ArrowUp class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
          <span>Move up</span>
        </button>
      {/if}

      {#if canMoveDown && onMoveOrder}
        <button
          type="button"
          role="menuitem"
          onclick={() => {
            closeMenu();
            void onMoveOrder(1);
          }}
          class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <ArrowDown class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
          <span>Move down</span>
        </button>
      {/if}

      {#if targetSlotsByDay.length > 0 && onMoveToSlot}
        <button
          type="button"
          role="menuitem"
          aria-expanded={slotListExpanded}
          onclick={() => (slotListExpanded = !slotListExpanded)}
          class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <span class="flex items-center gap-2">
            <ArrowRightLeft class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
            <span>Move to Slot…</span>
          </span>
          {#if slotListExpanded}
            <ChevronDown class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
          {:else}
            <ChevronRight class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
          {/if}
        </button>

        {#if slotListExpanded}
          <div
            data-testid="chip-move-slot-list"
            class="my-1 max-h-48 overflow-y-auto rounded-lg border border-slate-100 bg-slate-50/70 p-1"
          >
            {#each targetSlotsByDay as group (group.weekday)}
              <div
                class="px-2 pb-0.5 pt-1 text-[11px] font-semibold uppercase tracking-wide text-slate-600 first:pt-0.5"
              >
                {group.dayLongLabel}
              </div>
              {#each group.slots as slotOpt (`${slotOpt.weekRowId}:${slotOpt.weekday}`)}
                <button
                  type="button"
                  role="menuitem"
                  aria-label="Move to {slotOpt.dayLongLabel} {slotOpt.timeLabel} {slotOpt.slotLabel}"
                  onclick={() => {
                    closeMenu();
                    void onMoveToSlot(slotOpt.weekRowId, slotOpt.weekday);
                  }}
                  class="flex w-full items-center justify-between gap-2 rounded-md px-2 py-1 text-left text-[11px] text-slate-700 transition hover:bg-emerald-50 hover:text-emerald-900 focus-visible:bg-emerald-50 focus-visible:text-emerald-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                >
                  <span class="truncate font-medium">{slotOpt.slotLabel}</span>
                  <span class="shrink-0 tabular-nums text-[11px] text-slate-600">
                    {slotOpt.timeLabel}
                  </span>
                </button>
              {/each}
            {/each}
          </div>
        {/if}
      {/if}

      {#if !inUnscheduledTray && onMoveToTray}
        <button
          type="button"
          role="menuitem"
          onclick={() => {
            closeMenu();
            void onMoveToTray();
          }}
          class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <Archive class="h-3.5 w-3.5 shrink-0 text-slate-600" aria-hidden="true" />
          <span>Move to Unscheduled Tray</span>
        </button>
      {/if}

      {#if (canMoveUp && onMoveOrder) || (canMoveDown && onMoveOrder) || (targetSlotsByDay.length > 0 && onMoveToSlot) || (!inUnscheduledTray && onMoveToTray)}
        <div role="separator" class="my-1 border-t border-slate-100"></div>
      {/if}

      <button
        type="button"
        role="menuitem"
        onclick={() => {
          closeMenu();
          onRemove(placement.id);
        }}
        class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium text-rose-700 transition hover:bg-rose-50 focus-visible:bg-rose-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <Trash2 class="h-3.5 w-3.5 shrink-0 text-rose-600" aria-hidden="true" />
        <span>Remove</span>
      </button>
    </div>
  {/if}
</div>
