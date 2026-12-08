<script lang="ts">
  import {
    AlertTriangle,
    ChevronDown,
    ChevronRight,
    FileText,
    Layers,
    Trash2,
  } from 'lucide-svelte';
  import type { Asset, AssetGroup, AssetLibraryItem, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import {
    formatAssetBadgeLabel,
    getOfficeFormatMeta,
    getThemesForAsset,
    notesExcerpt,
  } from '$lib/utils/assetDisplay';
  import { createAssetDragGrouping } from '$lib/utils/dragGroup.svelte';
  import AssetShareActions from './AssetShareActions.svelte';
  import AssetThumbnail from './AssetThumbnail.svelte';
  import TagPill from './TagPill.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    items: AssetLibraryItem[];
    themes: Theme[];
    activeTagIds?: string[];
    selectedAssetIds?: string[];
    selectedGroupIds?: string[];
    onToggleAssetSelection?: (assetId: string) => void;
    onToggleGroupSelection?: (groupId: string) => void;
    onSelectTag?: (tagId: string) => void;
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
    activeTagIds = [],
    selectedAssetIds = [],
    selectedGroupIds = [],
    onToggleAssetSelection,
    onToggleGroupSelection,
    onSelectTag,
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

  let expandedGroupIds = $state<Record<string, boolean>>({});

  const themeById = $derived(new Map(themes.map((t) => [t.id, t])));
  const activeTagIdSet = $derived(new Set(activeTagIds));
  const selectedAssetSet = $derived(new Set(selectedAssetIds));
  const selectedGroupSet = $derived(new Set(selectedGroupIds));

  function toggleGroupExpand(groupId: string) {
    expandedGroupIds = {
      ...expandedGroupIds,
      [groupId]: !expandedGroupIds[groupId],
    };
  }
</script>

<div
  data-testid="asset-list"
  class="overflow-hidden rounded-xl border border-slate-200/90 bg-white shadow-2xs"
>
  <ul class="divide-y divide-slate-100">
    {#each items as item (item.itemKind === 'asset' ? `asset:${item.asset.id}` : `group:${item.group.id}`)}
      {#if item.itemKind === 'asset'}
        {@const asset = item.asset}
        {@const assetThemes = getThemesForAsset(asset, themeById)}
        {@const hasNotes = asset.notesMarkdown.trim().length > 0}
        {@const lessonCount = asset.lessonIds.length}
        {@const isSelected = selectedAssetSet.has(asset.id)}
        {@const isDragging = dragGrouping.isDraggingAsset(asset.id)}
        {@const isDropTarget = dragGrouping.isAssetDropTarget(asset.id)}
        {@const officeMeta = getOfficeFormatMeta(asset)}
        <li
          data-testid="asset-row-{asset.id}"
          data-dragging={isDragging ? 'true' : undefined}
          data-drop-target={isDropTarget ? 'true' : undefined}
          {...dragGrouping.assetHandlers(asset.id, asset.title)}
          class="list-row-virtual group flex flex-wrap items-center justify-between gap-3 px-4 py-3 {isDropTarget
            ? 'bg-indigo-50/80 ring-2 ring-inset ring-indigo-400'
            : isSelected
              ? 'bg-emerald-50/50 hover:bg-emerald-50/70'
              : 'hover:bg-slate-50/80'} {isDragging ? 'opacity-50' : ''}"
        >
          <label
            data-no-drag="true"
            draggable="false"
            class="flex shrink-0 cursor-pointer items-center justify-center"
          >
            <input
              type="checkbox"
              aria-label="Select {asset.title}"
              checked={isSelected}
              onclick={(e) => e.stopPropagation()}
              onchange={() => onToggleAssetSelection?.(asset.id)}
              class="h-4 w-4 cursor-pointer rounded border-slate-300 accent-emerald-600"
            />
          </label>

          <div class="min-w-0 flex-1">
            <button
              type="button"
              aria-label="Inspect {asset.title}"
              onclick={() => onInspectAsset(asset)}
              class="flex w-full min-w-0 items-center gap-3 rounded-lg text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1"
            >
              <div class="h-10 w-10 shrink-0 overflow-hidden rounded-lg">
                <AssetThumbnail {asset} {resolveAssetUrl} variant="tile" maxWidth={120} />
              </div>

              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-2">
                  <span class="truncate text-sm font-semibold text-slate-900" title={asset.title}>
                    {asset.title}
                  </span>
                  <span
                    class="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase {officeMeta
                      ? officeMeta.pillClasses
                      : 'bg-slate-100 text-slate-600'}"
                  >
                    {formatAssetBadgeLabel(asset)}
                  </span>
                  {#if asset.kind !== 'text' && hasNotes}
                    <span
                      title="Has notes"
                      aria-label="Has notes"
                      class="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200/70"
                    >
                      <FileText class="h-2.5 w-2.5" />
                      <span>Notes</span>
                    </span>
                  {/if}
                  {#if asset.isMissing}
                    <span
                      class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-medium text-amber-800"
                    >
                      <AlertTriangle class="h-3 w-3" />
                      <span>Missing file</span>
                    </span>
                  {/if}
                </div>

                {#if asset.kind === 'text' && hasNotes}
                  <p class="mt-0.5 truncate text-xs text-slate-500">
                    {notesExcerpt(asset.notesMarkdown, 100)}
                  </p>
                {/if}
              </div>
            </button>

            {#if assetThemes.length > 0 || asset.tags.length > 0}
              <div data-no-drag="true" class="mt-1.5 flex flex-wrap items-center gap-1.5 pl-[52px]">
                {#each assetThemes as theme (theme.id)}
                  {@const colorOption = getThemeColorOption(theme.color)}
                  <span
                    class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                  >
                    <ThemeIcon icon={theme.icon} class="h-3 w-3 shrink-0" />
                    <span class="max-w-[130px] truncate">{theme.name}</span>
                  </span>
                {/each}

                {#each asset.tags as tag (tag.id)}
                  <TagPill
                    name={tag.name}
                    active={activeTagIdSet.has(tag.id)}
                    onclick={onSelectTag ? () => onSelectTag(tag.id) : undefined}
                  />
                {/each}
              </div>
            {/if}
          </div>

          <div class="flex shrink-0 items-center gap-2">
            <span
              class="inline-flex items-center rounded-full px-2.5 py-0.5 text-[11px] font-medium tabular-nums {lessonCount > 0
                ? 'bg-emerald-50 text-emerald-700'
                : 'bg-slate-100 text-slate-500'}"
            >
              {lessonCount === 0
                ? 'Unused'
                : `${lessonCount} ${lessonCount === 1 ? 'Lesson' : 'Lessons'}`}
            </span>

            <div class="flex shrink-0 items-center gap-0.5">
              <AssetShareActions target={{ kind: 'asset', asset }} variant="card" />
              <button
                type="button"
                data-no-drag="true"
                draggable="false"
                aria-label="Delete {asset.title}"
                title="Delete Asset"
                onclick={() => onRequestDeleteAsset(asset)}
                class="rounded-md p-1.5 text-slate-400 opacity-0 transition-opacity hover:bg-rose-50 hover:text-rose-600 focus:opacity-100 group-hover:opacity-100"
              >
                <Trash2 class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        </li>
      {:else}
        {@const group = item.group}
        {@const groupThemes = getThemesForAsset(group, themeById)}
        {@const hasNotes = group.notesMarkdown.trim().length > 0}
        {@const lessonCount = group.lessonIds.length}
        {@const isSelected = selectedGroupSet.has(group.id)}
        {@const isExpanded = Boolean(expandedGroupIds[group.id])}
        {@const isDropTarget = dragGrouping.isGroupDropTarget(group.id)}
        <li
          data-testid="asset-group-row-{group.id}"
          data-drop-target={isDropTarget ? 'true' : undefined}
          {...dragGrouping.groupHandlers(group.id)}
          class="list-row-virtual bg-white {isDropTarget ? 'bg-indigo-50/80 ring-2 ring-inset ring-indigo-400' : ''}"
        >
          <div
            class="group flex flex-wrap items-center justify-between gap-3 px-4 py-3 {isDropTarget
              ? 'bg-indigo-50/60'
              : isSelected
                ? 'bg-emerald-50/50 hover:bg-emerald-50/70'
                : 'hover:bg-slate-50/80'}"
          >
            <div class="flex shrink-0 items-center gap-2">
              <label class="flex shrink-0 cursor-pointer items-center justify-center">
                <input
                  type="checkbox"
                  aria-label="Select {group.title}"
                  checked={isSelected}
                  onclick={(e) => e.stopPropagation()}
                  onchange={() => onToggleGroupSelection?.(group.id)}
                  class="h-4 w-4 cursor-pointer rounded border-slate-300 accent-emerald-600"
                />
              </label>

              <button
                type="button"
                aria-expanded={isExpanded}
                aria-label={isExpanded ? `Collapse ${group.title}` : `Expand ${group.title}`}
                onclick={() => toggleGroupExpand(group.id)}
                class="rounded-md p-1 text-slate-500 transition hover:bg-slate-200/70 hover:text-slate-800"
              >
                {#if isExpanded}
                  <ChevronDown class="h-4 w-4" />
                {:else}
                  <ChevronRight class="h-4 w-4" />
                {/if}
              </button>
            </div>

            <div class="min-w-0 flex-1">
              <button
                type="button"
                aria-label="Inspect {group.title}"
                onclick={() => onInspectGroup(group)}
                class="flex w-full min-w-0 items-center gap-3 rounded-lg text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1"
              >
                <div
                  class="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-indigo-50 text-indigo-600 ring-1 ring-indigo-200/70"
                >
                  {#if group.coverAsset}
                    <AssetThumbnail
                      asset={group.coverAsset}
                      {resolveAssetUrl}
                      variant="tile"
                      maxWidth={120}
                    />
                  {:else}
                    <Layers class="h-5 w-5" />
                  {/if}
                </div>

                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="truncate text-sm font-semibold text-slate-900" title={group.title}>
                      {group.title}
                    </span>
                    <span
                      class="inline-flex items-center gap-1 rounded-md bg-indigo-50 px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-indigo-700 ring-1 ring-indigo-200/70"
                    >
                      <span>
                        {group.assets.length} {group.assets.length === 1 ? 'Asset' : 'Assets'}
                      </span>
                    </span>
                    {#if hasNotes}
                      <span
                        title="Has notes"
                        aria-label="Has notes"
                        class="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200/70"
                      >
                        <FileText class="h-2.5 w-2.5" />
                        <span>Notes</span>
                      </span>
                    {/if}
                    {#if group.hasMissingFiles}
                      <span
                        class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-medium text-amber-800"
                      >
                        <AlertTriangle class="h-3 w-3" />
                        <span>Missing file</span>
                      </span>
                    {/if}
                  </div>

                  {#if group.searchMatchHint}
                    <p class="mt-0.5 truncate text-[11px] font-medium text-indigo-600">
                      Matches: {group.searchMatchHint}
                    </p>
                  {/if}
                </div>
              </button>

              {#if groupThemes.length > 0 || group.tags.length > 0}
                <div data-no-drag="true" class="mt-1.5 flex flex-wrap items-center gap-1.5 pl-[52px]">
                  {#each groupThemes as theme (theme.id)}
                    {@const colorOption = getThemeColorOption(theme.color)}
                    <span
                      class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                    >
                      <ThemeIcon icon={theme.icon} class="h-3 w-3 shrink-0" />
                      <span class="max-w-[130px] truncate">{theme.name}</span>
                    </span>
                  {/each}

                  {#each group.tags as tag (tag.id)}
                    <TagPill
                      name={tag.name}
                      active={activeTagIdSet.has(tag.id)}
                      onclick={onSelectTag ? () => onSelectTag(tag.id) : undefined}
                    />
                  {/each}
                </div>
              {/if}
            </div>

            <div class="flex shrink-0 items-center gap-2">
              <span
                class="inline-flex items-center rounded-full px-2.5 py-0.5 text-[11px] font-medium tabular-nums {lessonCount > 0
                  ? 'bg-emerald-50 text-emerald-700'
                  : 'bg-slate-100 text-slate-500'}"
              >
                {lessonCount === 0
                  ? 'Unused'
                  : `${lessonCount} ${lessonCount === 1 ? 'Lesson' : 'Lessons'}`}
              </span>

              <div class="flex shrink-0 items-center gap-0.5">
                <AssetShareActions target={{ kind: 'group', group }} variant="card" />
                <button
                  type="button"
                  aria-label="Delete {group.title}"
                  title="Delete Asset Group"
                  onclick={() => onRequestDeleteGroup(group)}
                  class="rounded-md p-1.5 text-slate-400 opacity-0 transition-opacity hover:bg-rose-50 hover:text-rose-600 focus:opacity-100 group-hover:opacity-100"
                >
                  <Trash2 class="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          </div>

          {#if isExpanded}
            <ul
              data-testid="asset-group-members-{group.id}"
              class="divide-y divide-slate-100 border-t border-slate-100 bg-slate-50/60 pl-14 pr-4"
            >
              {#if group.assets.length === 0}
                <li class="py-2.5 text-xs text-slate-600">No Assets in this Asset Group yet.</li>
              {:else}
                {#each group.assets as member (member.id)}
                  {@const memberOfficeMeta = getOfficeFormatMeta(member)}
                  <li data-testid="asset-group-member-row-{member.id}">
                    <button
                      type="button"
                      aria-label="Inspect {member.title}"
                      onclick={() => onInspectAsset(member)}
                      class="flex w-full items-center gap-3 rounded-lg py-2 text-left transition hover:text-indigo-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1"
                    >
                      <div class="h-8 w-8 shrink-0 overflow-hidden rounded-md">
                        <AssetThumbnail
                          asset={member}
                          {resolveAssetUrl}
                          variant="tile"
                          maxWidth={96}
                        />
                      </div>
                      <div class="min-w-0 flex-1">
                        <div class="flex items-center gap-2">
                          <span class="truncate text-xs font-medium text-slate-800">
                            {member.title}
                          </span>
                          <span
                            class="rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase {memberOfficeMeta
                              ? memberOfficeMeta.pillClasses
                              : 'bg-white text-slate-500 ring-1 ring-slate-200/80'}"
                          >
                            {formatAssetBadgeLabel(member)}
                          </span>
                          {#if member.isMissing}
                            <span
                              class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-1.5 py-0.5 text-[10px] font-medium text-amber-800"
                            >
                              <AlertTriangle class="h-2.5 w-2.5" />
                              <span>Missing file</span>
                            </span>
                          {/if}
                        </div>
                      </div>
                    </button>
                  </li>
                {/each}
              {/if}
            </ul>
          {/if}
        </li>
      {/if}
    {/each}
  </ul>
</div>

{#if dragGrouping.draggedAssetId && dragGrouping.dragPosition}
  <div
    data-testid="asset-drag-preview"
    class="pointer-events-none fixed left-0 top-0 z-50 flex max-w-xs items-center gap-2 rounded-xl border border-indigo-300 bg-white/95 px-3 py-2 shadow-lg ring-1 ring-indigo-200/70 backdrop-blur-xs will-change-transform"
    style="transform: translate3d({dragGrouping.dragPosition.x + 14}px, {dragGrouping.dragPosition.y + 14}px, 0);"
  >
    <Layers class="h-4 w-4 shrink-0 text-indigo-600" />
    <div class="min-w-0">
      <p class="truncate text-xs font-semibold text-slate-900">
        {dragGrouping.draggedLabel}
      </p>
      <p class="text-[10px] font-medium text-indigo-600">
        {#if dragGrouping.dropTarget?.kind === 'asset'}
          Drop to combine into a new Asset Group
        {:else if dragGrouping.dropTarget?.kind === 'group'}
          Drop to add to Asset Group
        {:else}
          Drag onto an Asset or Asset Group
        {/if}
      </p>
    </div>
  </div>
{/if}
