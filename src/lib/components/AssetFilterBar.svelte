<script lang="ts">
  import { Hash, Sparkles, X } from 'lucide-svelte';
  import type { AssetFilterKind, Tag } from '$lib/types';
  import {
    ASSET_KIND_FILTER_OPTIONS,
    ASSET_LIBRARY_KIND_FILTER_OPTIONS,
  } from '$lib/utils/assetDisplay';
  import KindFilterDropdown from './KindFilterDropdown.svelte';
  import TagFilterPopover from './TagFilterPopover.svelte';

  interface Props {
    scopedTags: Tag[];
    selectedTagIds: string[];
    selectedKind: AssetFilterKind | null;
    unusedOnly?: boolean;
    showGroupsFilter?: boolean;
    showUnusedToggle?: boolean;
    hasExtraActiveFilters?: boolean;
    onToggleTag: (tagId: string) => void | Promise<void>;
    onSelectKind: (kind: AssetFilterKind | null) => void | Promise<void>;
    onToggleUnused?: () => void | Promise<void>;
    onClearFilters: () => void | Promise<void>;
  }

  let {
    scopedTags,
    selectedTagIds,
    selectedKind,
    unusedOnly = false,
    showGroupsFilter = true,
    showUnusedToggle = true,
    hasExtraActiveFilters = false,
    onToggleTag,
    onSelectKind,
    onToggleUnused,
    onClearFilters,
  }: Props = $props();

  const kindOptions = $derived(
    showGroupsFilter ? ASSET_LIBRARY_KIND_FILTER_OPTIONS : ASSET_KIND_FILTER_OPTIONS
  );

  const activeSelectedTags = $derived.by(() => {
    const byId = new Map(scopedTags.map((tag) => [tag.id, tag]));
    return selectedTagIds
      .map((id) => byId.get(id))
      .filter((tag): tag is Tag => tag !== undefined);
  });

  const hasActiveFilters = $derived(
    selectedTagIds.length > 0 ||
      selectedKind !== null ||
      (showUnusedToggle && unusedOnly) ||
      hasExtraActiveFilters
  );
</script>

<div data-testid="asset-filter-bar" class="flex flex-wrap items-center gap-1.5">
  <KindFilterDropdown
    options={kindOptions}
    selectedValue={selectedKind}
    allValue={null}
    menuLabel="Asset kind"
    onSelect={onSelectKind}
  />

  <TagFilterPopover
    tags={scopedTags}
    {selectedTagIds}
    menuLabel="Asset Tags"
    closeOnSelect={false}
    {onToggleTag}
  />

  {#if showUnusedToggle}
    <button
      type="button"
      aria-pressed={unusedOnly}
      onclick={() => void onToggleUnused?.()}
      class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition {unusedOnly
        ? 'border-emerald-300 bg-emerald-50 text-emerald-800 shadow-2xs'
        : 'border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
    >
      <Sparkles class="h-3 w-3 {unusedOnly ? 'text-emerald-600' : 'text-slate-400'}" />
      <span>Unused</span>
    </button>
  {/if}

  {#each activeSelectedTags as tag (tag.id)}
    <span
      data-testid="active-asset-tag-{tag.id}"
      class="inline-flex items-center gap-1 rounded-md border border-amber-300 bg-amber-50 py-0.5 pl-2 pr-1 text-xs font-medium text-amber-900"
    >
      <Hash class="h-3 w-3 shrink-0 text-amber-500" />
      <span class="max-w-[140px] truncate">{tag.name}</span>
      <button
        type="button"
        aria-label="Remove Tag filter {tag.name}"
        onclick={() => void onToggleTag(tag.id)}
        class="rounded p-0.5 text-amber-700 transition hover:bg-amber-200/70 hover:text-amber-950"
      >
        <X class="h-3 w-3" />
      </button>
    </span>
  {/each}

  {#if hasActiveFilters}
    <button
      type="button"
      aria-label="Clear filters"
      title="Clear filters"
      onclick={() => void onClearFilters()}
      class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-slate-500 transition hover:bg-slate-200/60 hover:text-slate-800"
    >
      <X class="h-3 w-3" />
      <span>Clear</span>
    </button>
  {/if}
</div>
