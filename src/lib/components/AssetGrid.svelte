<script lang="ts">
  import { AlertTriangle, FileText, Hash, Layers, StickyNote, Trash2 } from 'lucide-svelte';
  import type { Asset, AssetGroup, AssetLibraryItem, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import {
    formatAssetBadgeLabel,
    getThemesForAsset,
    isVisualAssetKind,
    notesExcerpt,
  } from '$lib/utils/assetDisplay';
  import { createAssetDragGrouping } from '$lib/utils/dragGroup.svelte';
  import AssetThumbnail from './AssetThumbnail.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    items: AssetLibraryItem[];
    themes: Theme[];
    selectedAssetIds?: string[];
    selectedGroupIds?: string[];
    onToggleAssetSelection?: (assetId: string) => void;
    onToggleGroupSelection?: (groupId: string) => void;
    resolveAssetUrl: (relativePath: string) => string;
    onInspectAsset: (asset: Asset) => void;
    onInspectGroup: (group: AssetGroup) => void;
    onRequestDeleteAsset: (asset: Asset) => void;
    onRequestDeleteGroup: (group: AssetGroup) => void;
    onDropAssetOntoGroup?: (assetId: string, groupId: string) => void;
    onDropAssetOntoAsset?: (sourceAssetId: string, targetAssetId: string) => void;
  }

  let {
    items,
    themes,
    selectedAssetIds = [],
    selectedGroupIds = [],
    onToggleAssetSelection,
    onToggleGroupSelection,
    resolveAssetUrl,
    onInspectAsset,
    onInspectGroup,
    onRequestDeleteAsset,
    onRequestDeleteGroup,
    onDropAssetOntoGroup,
    onDropAssetOntoAsset,
  }: Props = $props();

  const dragGrouping = createAssetDragGrouping({
    onDropAssetOntoGroup: (assetId, groupId) => onDropAssetOntoGroup?.(assetId, groupId),
    onDropAssetOntoAsset: (sourceId, targetId) => onDropAssetOntoAsset?.(sourceId, targetId),
  });

  const themeById = $derived(new Map(themes.map((t) => [t.id, t])));
  const selectedAssetSet = $derived(new Set(selectedAssetIds));
  const selectedGroupSet = $derived(new Set(selectedGroupIds));

  function getVisualMembers(group: AssetGroup): Asset[] {
    return group.assets.filter((a) => isVisualAssetKind(a.kind));
  }
</script>

<div
  data-testid="asset-grid"
  class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4"
>
  {#each items as item (item.itemKind === 'asset' ? `asset:${item.asset.id}` : `group:${item.group.id}`)}
    {#if item.itemKind === 'asset'}
      {@const asset = item.asset}
      {@const assetThemes = getThemesForAsset(asset, themeById)}
      {@const hasNotes = asset.notesMarkdown.trim().length > 0}
      {@const lessonCount = asset.lessonIds.length}
      {@const isSelected = selectedAssetSet.has(asset.id)}
      {@const isDragging = dragGrouping.isDraggingAsset(asset.id)}
      {@const isDropTarget = dragGrouping.isAssetDropTarget(asset.id)}
      <article
        data-testid="asset-card-{asset.id}"
        data-dragging={isDragging ? 'true' : undefined}
        data-drop-target={isDropTarget ? 'true' : undefined}
        {...dragGrouping.assetHandlers(asset.id, asset.title)}
        class="grid-card-virtual group relative flex flex-col overflow-hidden rounded-2xl border bg-white shadow-2xs transition hover:border-slate-300 hover:shadow-sm {isDropTarget
          ? 'border-indigo-500 bg-indigo-50/30 ring-2 ring-indigo-400/80'
          : isSelected
            ? 'border-emerald-400 ring-2 ring-emerald-200/70'
            : asset.isMissing
              ? 'border-amber-200'
              : 'border-slate-200/90'} {isDragging ? 'opacity-50' : ''}"
      >
        <!-- Selection checkbox (sibling of inspect button for valid HTML & a11y) -->
        <label
          data-no-drag="true"
          draggable="false"
          class="absolute left-2.5 top-2.5 z-10 flex h-5 w-5 cursor-pointer items-center justify-center rounded-md bg-white/95 shadow-2xs ring-1 transition {isSelected
            ? 'ring-emerald-500'
            : 'ring-slate-300/90 opacity-90 group-hover:opacity-100'}"
        >
          <input
            type="checkbox"
            aria-label="Select {asset.title}"
            checked={isSelected}
            onclick={(e) => e.stopPropagation()}
            onchange={() => onToggleAssetSelection?.(asset.id)}
            class="h-3.5 w-3.5 cursor-pointer rounded border-slate-300 accent-emerald-600"
          />
        </label>

        <!-- Clickable main preview + title area -->
        <button
          type="button"
          aria-label="Inspect {asset.title}"
          onclick={() => onInspectAsset(asset)}
          class="flex w-full min-w-0 flex-1 flex-col text-left focus:outline-none"
        >
          <!-- Visual preview or text-note card header -->
          <div class="relative h-36 w-full overflow-hidden border-b border-slate-100 bg-slate-50">
            {#if asset.kind === 'text'}
              <div class="flex h-full w-full flex-col justify-between bg-amber-50/50 p-3.5 text-left">
                <div class="flex items-center gap-1.5 pl-6 text-[11px] font-semibold text-amber-800">
                  <StickyNote class="h-3.5 w-3.5 shrink-0 text-amber-600" />
                  <span>Activity Note</span>
                </div>
                <p class="line-clamp-4 text-xs leading-relaxed text-slate-700">
                  {hasNotes ? notesExcerpt(asset.notesMarkdown) : 'No instructions written yet.'}
                </p>
              </div>
            {:else}
              <AssetThumbnail {asset} {resolveAssetUrl} variant="cover" maxWidth={360} />
            {/if}

            <!-- Kind badge -->
            <span
              class="absolute left-9 top-2.5 rounded-md bg-white/95 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-slate-700 shadow-2xs ring-1 ring-slate-200/80"
            >
              {formatAssetBadgeLabel(asset)}
            </span>

            <!-- Notes indicator on file Assets -->
            {#if asset.kind !== 'text' && hasNotes}
              <span
                title="Has notes"
                aria-label="Has notes"
                class="absolute right-2.5 top-2.5 inline-flex items-center gap-1 rounded-md bg-amber-50/95 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 shadow-2xs ring-1 ring-amber-200/80"
              >
                <FileText class="h-3 w-3" />
                <span>Notes</span>
              </span>
            {/if}

            {#if asset.isMissing}
              <span
                class="absolute bottom-2 left-2.5 inline-flex items-center gap-1 rounded-full bg-amber-100/95 px-2 py-0.5 text-[10px] font-semibold text-amber-900"
              >
                <AlertTriangle class="h-3 w-3" />
                <span>Missing file</span>
              </span>
            {/if}
          </div>

          <!-- Card body -->
          <div class="flex w-full min-w-0 flex-1 flex-col p-3.5 pb-2.5">
            <h3 class="truncate text-sm font-semibold text-slate-900" title={asset.title}>
              {asset.title}
            </h3>

            {#if assetThemes.length > 0}
              <div class="mt-2 flex flex-wrap gap-1.5">
                {#each assetThemes as theme (theme.id)}
                  {@const colorOption = getThemeColorOption(theme.color)}
                  <span
                    class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                  >
                    <ThemeIcon icon={theme.icon} class="h-3 w-3 shrink-0" />
                    <span class="max-w-[110px] truncate">{theme.name}</span>
                  </span>
                {/each}
              </div>
            {/if}

            {#if asset.tags.length > 0}
              <div class="mt-2 flex flex-wrap gap-1">
                {#each asset.tags as tag (tag.id)}
                  <span
                    class="inline-flex items-center gap-0.5 rounded-md border border-slate-200 bg-slate-50 px-1.5 py-0.5 text-[11px] font-medium text-slate-600"
                  >
                    <Hash class="h-2.5 w-2.5 text-slate-400" />
                    <span>{tag.name}</span>
                  </span>
                {/each}
              </div>
            {/if}
          </div>
        </button>

        <!-- Card footer -->
        <div class="flex items-center justify-between border-t border-slate-100 px-3.5 py-2 text-[11px]">
          <span
            class="inline-flex items-center rounded-full px-2 py-0.5 font-medium {lessonCount > 0
              ? 'bg-emerald-50 text-emerald-700'
              : 'bg-slate-100 text-slate-500'}"
          >
            {lessonCount === 0
              ? 'Unused'
              : `${lessonCount} ${lessonCount === 1 ? 'Lesson' : 'Lessons'}`}
          </span>

          <button
            type="button"
            data-no-drag="true"
            draggable="false"
            aria-label="Delete {asset.title}"
            title="Delete Asset"
            onclick={() => onRequestDeleteAsset(asset)}
            class="rounded-md p-1 text-slate-400 opacity-0 transition hover:bg-rose-50 hover:text-rose-600 focus:opacity-100 group-hover:opacity-100"
          >
            <Trash2 class="h-3.5 w-3.5" />
          </button>
        </div>
      </article>
    {:else}
      {@const group = item.group}
      {@const groupThemes = getThemesForAsset(group, themeById)}
      {@const hasNotes = group.notesMarkdown.trim().length > 0}
      {@const lessonCount = group.lessonIds.length}
      {@const isSelected = selectedGroupSet.has(group.id)}
      {@const isDropTarget = dragGrouping.isGroupDropTarget(group.id)}
      {@const visualMembers = getVisualMembers(group)}
      {@const collageMembers = visualMembers.slice(0, 4)}
      <div class="grid-card-virtual relative pt-1.5">
        <!-- Stacked card backing layer -->
        <div
          aria-hidden="true"
          class="pointer-events-none absolute inset-x-2 top-0 h-4 rounded-t-2xl border border-indigo-200/80 bg-indigo-50/70"
        ></div>

        <article
          data-testid="asset-group-card-{group.id}"
          data-drop-target={isDropTarget ? 'true' : undefined}
          {...dragGrouping.groupHandlers(group.id)}
          class="group relative flex h-full flex-col overflow-hidden rounded-2xl border bg-white shadow-2xs transition hover:border-indigo-300 hover:shadow-sm {isDropTarget
            ? 'border-indigo-500 bg-indigo-50/40 ring-2 ring-indigo-400/80'
            : isSelected
              ? 'border-emerald-400 ring-2 ring-emerald-200/70'
              : group.hasMissingFiles
                ? 'border-amber-200'
                : 'border-indigo-200/80'}"
        >
          <!-- Selection checkbox -->
          <label
            class="absolute left-2.5 top-2.5 z-10 flex h-5 w-5 cursor-pointer items-center justify-center rounded-md bg-white/95 shadow-2xs ring-1 transition {isSelected
              ? 'ring-emerald-500'
              : 'ring-slate-300/90 opacity-90 group-hover:opacity-100'}"
          >
            <input
              type="checkbox"
              aria-label="Select {group.title}"
              checked={isSelected}
              onclick={(e) => e.stopPropagation()}
              onchange={() => onToggleGroupSelection?.(group.id)}
              class="h-3.5 w-3.5 cursor-pointer rounded border-slate-300 accent-emerald-600"
            />
          </label>

          <!-- Clickable group preview + metadata area -->
          <button
            type="button"
            aria-label="Inspect {group.title}"
            onclick={() => onInspectGroup(group)}
            class="flex w-full min-w-0 flex-1 flex-col text-left focus:outline-none"
          >
            <!-- Cover or up-to-4-item visual collage -->
            <div class="relative h-36 w-full overflow-hidden border-b border-slate-100 bg-indigo-50/40">
              {#if group.coverAssetId && group.coverAsset}
                <AssetThumbnail
                  asset={group.coverAsset}
                  {resolveAssetUrl}
                  variant="cover"
                  maxWidth={360}
                />
              {:else if collageMembers.length === 1}
                <AssetThumbnail
                  asset={collageMembers[0]}
                  {resolveAssetUrl}
                  variant="cover"
                  maxWidth={360}
                />
              {:else if collageMembers.length > 1}
                <div class="grid h-full w-full grid-cols-2 grid-rows-2 gap-0.5 bg-slate-200/70">
                  {#each collageMembers as member (member.id)}
                    <div class="h-full w-full overflow-hidden bg-slate-50">
                      <AssetThumbnail asset={member} {resolveAssetUrl} variant="cover" maxWidth={180} />
                    </div>
                  {/each}
                </div>
              {:else}
                <div class="flex h-full w-full flex-col items-center justify-center gap-1.5 text-indigo-400">
                  <Layers class="h-8 w-8" />
                  <span class="text-[11px] font-medium text-indigo-600/80">
                    {group.assets.length === 0
                      ? 'Empty Asset Group'
                      : `${group.assets.length} ${group.assets.length === 1 ? 'item' : 'items'}`}
                  </span>
                </div>
              {/if}

              <!-- GROUP + item count badge -->
              <span
                class="absolute left-9 top-2.5 inline-flex items-center gap-1 rounded-md bg-indigo-600/95 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-white shadow-2xs"
              >
                <Layers class="h-3 w-3" />
                <span>GROUP · {group.assets.length}</span>
              </span>

              <!-- Notes indicator -->
              {#if hasNotes}
                <span
                  title="Has notes"
                  aria-label="Has notes"
                  class="absolute right-2.5 top-2.5 inline-flex items-center gap-1 rounded-md bg-amber-50/95 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 shadow-2xs ring-1 ring-amber-200/80"
                >
                  <FileText class="h-3 w-3" />
                  <span>Notes</span>
                </span>
              {/if}

              {#if group.hasMissingFiles}
                <span
                  class="absolute bottom-2 left-2.5 inline-flex items-center gap-1 rounded-full bg-amber-100/95 px-2 py-0.5 text-[10px] font-semibold text-amber-900"
                >
                  <AlertTriangle class="h-3 w-3" />
                  <span>Missing file</span>
                </span>
              {/if}
            </div>

            <!-- Card body -->
            <div class="flex w-full min-w-0 flex-1 flex-col p-3.5 pb-2.5">
              <h3 class="truncate text-sm font-semibold text-slate-900" title={group.title}>
                {group.title}
              </h3>

              {#if group.searchMatchHint}
                <p class="mt-1 truncate text-[11px] font-medium text-indigo-600">
                  Matches: {group.searchMatchHint}
                </p>
              {/if}

              {#if groupThemes.length > 0}
                <div class="mt-2 flex flex-wrap gap-1.5">
                  {#each groupThemes as theme (theme.id)}
                    {@const colorOption = getThemeColorOption(theme.color)}
                    <span
                      class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                    >
                      <ThemeIcon icon={theme.icon} class="h-3 w-3 shrink-0" />
                      <span class="max-w-[110px] truncate">{theme.name}</span>
                    </span>
                  {/each}
                </div>
              {/if}

              {#if group.tags.length > 0}
                <div class="mt-2 flex flex-wrap gap-1">
                  {#each group.tags as tag (tag.id)}
                    <span
                      class="inline-flex items-center gap-0.5 rounded-md border border-slate-200 bg-slate-50 px-1.5 py-0.5 text-[11px] font-medium text-slate-600"
                    >
                      <Hash class="h-2.5 w-2.5 text-slate-400" />
                      <span>{tag.name}</span>
                    </span>
                  {/each}
                </div>
              {/if}
            </div>
          </button>

          <!-- Card footer -->
          <div class="flex items-center justify-between border-t border-slate-100 px-3.5 py-2 text-[11px]">
            <span
              class="inline-flex items-center rounded-full px-2 py-0.5 font-medium {lessonCount > 0
                ? 'bg-emerald-50 text-emerald-700'
                : 'bg-slate-100 text-slate-500'}"
            >
              {lessonCount === 0
                ? 'Unused'
                : `${lessonCount} ${lessonCount === 1 ? 'Lesson' : 'Lessons'}`}
            </span>

            <button
              type="button"
              aria-label="Delete {group.title}"
              title="Delete Asset Group"
              onclick={() => onRequestDeleteGroup(group)}
              class="rounded-md p-1 text-slate-400 opacity-0 transition hover:bg-rose-50 hover:text-rose-600 focus:opacity-100 group-hover:opacity-100"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </article>
      </div>
    {/if}
  {/each}
</div>

{#if dragGrouping.draggedAssetId && dragGrouping.dragPosition}
  <div
    data-testid="asset-drag-preview"
    class="pointer-events-none fixed z-50 flex max-w-xs items-center gap-2 rounded-xl border border-indigo-300 bg-white/95 px-3 py-2 shadow-lg ring-1 ring-indigo-200/70 backdrop-blur-xs"
    style="left: {dragGrouping.dragPosition.x + 14}px; top: {dragGrouping.dragPosition.y + 14}px;"
  >
    <Layers class="h-4 w-4 shrink-0 text-indigo-600" />
    <div class="min-w-0">
      <p class="truncate text-xs font-semibold text-slate-900">
        {dragGrouping.draggedLabel}
      </p>
      <p class="text-[10px] font-medium text-indigo-600">
        {#if dragGrouping.dropTarget?.kind === 'asset'}
          Drop to stack into new Asset Group
        {:else if dragGrouping.dropTarget?.kind === 'group'}
          Drop to add to Asset Group
        {:else}
          Drag onto an Asset or Asset Group
        {/if}
      </p>
    </div>
  </div>
{/if}
