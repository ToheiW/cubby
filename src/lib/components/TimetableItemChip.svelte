<script lang="ts">
  import {
    BookOpen,
    File,
    FileAudio,
    FileText,
    GripVertical,
    Image,
    Layers,
    StickyNote,
    X,
  } from 'lucide-svelte';
  import type { Theme, TimetableItemTarget, TimetablePlacedItem } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatAssetBadgeLabel, getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  interface Props {
    placement: TimetablePlacedItem;
    themesById: ReadonlyMap<string, Theme>;
    draggable?: boolean;
    isDragging?: boolean;
    isDropTarget?: boolean;
    removeTooltip?: string;
    onInspect: (target: TimetableItemTarget) => void;
    onRemove: (placementId: string) => void;
    ondragstart?: (event: DragEvent) => void;
    ondragover?: (event: DragEvent) => void;
    ondrop?: (event: DragEvent) => void;
    ondragend?: () => void;
  }

  let {
    placement,
    themesById,
    draggable = true,
    isDragging = false,
    isDropTarget = false,
    removeTooltip = 'Remove from Slot',
    onInspect,
    onRemove,
    ondragstart,
    ondragover,
    ondrop,
    ondragend,
  }: Props = $props();

  const target = $derived(placement.target);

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

  const countLabel = $derived.by(() => {
    switch (target.itemKind) {
      case 'lesson':
        if (target.propCount <= 0) {
          return null;
        }
        return `${target.propCount} ${target.propCount === 1 ? 'prop' : 'props'}`;
      case 'assetGroup': {
        const count = target.group.assets.length;
        return `${count} ${count === 1 ? 'file' : 'files'}`;
      }
      case 'asset':
        return formatAssetBadgeLabel(target.asset);
    }
  });
</script>

<div
  role="listitem"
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
      class="flex shrink-0 items-center text-slate-300 transition group-hover/chip:text-slate-400"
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

  <!-- Main click-to-inspect button -->
  <button
    type="button"
    onclick={() => onInspect(target)}
    class="flex min-w-0 flex-1 items-start gap-1.5 text-left focus:outline-none"
  >
    <span class="mt-0.5 shrink-0" aria-hidden="true">
      {#if target.itemKind === 'lesson'}
        <BookOpen class="h-3.5 w-3.5 text-indigo-600" />
      {:else if target.itemKind === 'assetGroup'}
        <Layers class="h-3.5 w-3.5 text-amber-600" />
      {:else if target.asset.kind === 'audio'}
        <FileAudio class="h-3.5 w-3.5 text-violet-600" />
      {:else if target.asset.kind === 'pdf'}
        <FileText class="h-3.5 w-3.5 text-rose-600" />
      {:else if target.asset.kind === 'image'}
        <Image class="h-3.5 w-3.5 text-emerald-600" />
      {:else if target.asset.kind === 'office' && officeMeta}
        <OfficeFormatIcon format={officeMeta.format} class="h-3.5 w-3.5 text-blue-600" />
      {:else if target.asset.kind === 'text'}
        <StickyNote class="h-3.5 w-3.5 text-amber-600" />
      {:else}
        <File class="h-3.5 w-3.5 text-slate-500" />
      {/if}
    </span>

    <span class="min-w-0 flex-1">
      <span class="block truncate text-xs font-medium leading-tight text-slate-800">
        {title}
      </span>
      {#if countLabel}
        <span
          data-testid="chip-meta-badge"
          class="mt-0.5 inline-block text-[10px] font-medium leading-none text-slate-400"
        >
          {countLabel}
        </span>
      {/if}
    </span>
  </button>

  <!-- Quick remove button -->
  <button
    type="button"
    aria-label="Remove {title}"
    title={removeTooltip}
    onclick={(event) => {
      event.stopPropagation();
      onRemove(placement.id);
    }}
    class="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded text-slate-400 transition hover:bg-rose-50 hover:text-rose-600 focus:opacity-100"
  >
    <X class="h-3 w-3" />
  </button>
</div>
