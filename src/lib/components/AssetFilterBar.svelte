<script lang="ts">
  import { Hash, Sparkles, X } from 'lucide-svelte';
  import type { AssetFilterKind, Tag } from '$lib/types';
  import {
    ASSET_KIND_FILTER_OPTIONS,
    ASSET_LIBRARY_KIND_FILTER_OPTIONS,
  } from '$lib/utils/assetDisplay';

  interface Props {
    scopedTags: Tag[];
    selectedTagIds: string[];
    selectedKind: AssetFilterKind | null;
    unusedOnly?: boolean;
    showGroupsFilter?: boolean;
    showUnusedToggle?: boolean;
    hasExtraActiveFilters?: boolean;
    embedded?: boolean;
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
    embedded = false,
    onToggleTag,
    onSelectKind,
    onToggleUnused,
    onClearFilters,
  }: Props = $props();

  const kindOptions = $derived(
    showGroupsFilter ? ASSET_LIBRARY_KIND_FILTER_OPTIONS : ASSET_KIND_FILTER_OPTIONS
  );

  const hasActiveFilters = $derived(
    selectedTagIds.length > 0 ||
      selectedKind !== null ||
      (showUnusedToggle && unusedOnly) ||
      hasExtraActiveFilters
  );
</script>

<div
  data-testid="asset-filter-bar"
  class={embedded
    ? 'flex flex-col gap-2'
    : 'flex flex-col gap-2 border-b border-slate-200/80 bg-white/95 px-6 py-2.5'}
>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="flex flex-wrap items-center gap-2">
      <!-- Asset kind pill selector -->
      <div
        role="group"
        aria-label="Asset kind"
        class="inline-flex items-center rounded-lg border border-slate-200 bg-slate-100/80 p-0.5"
      >
        {#each kindOptions as option (option.label)}
          {@const isSelected = selectedKind === option.value}
          <button
            type="button"
            aria-pressed={isSelected}
            onclick={() => void onSelectKind(option.value)}
            class="rounded-md px-2.5 py-1 text-xs font-medium transition {isSelected
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            {option.label}
          </button>
        {/each}
      </div>

      <!-- Unused toggle -->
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
    </div>

    {#if hasActiveFilters}
      <button
        type="button"
        onclick={() => void onClearFilters()}
        class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-slate-500 transition hover:bg-slate-100 hover:text-slate-800"
      >
        <X class="h-3 w-3" />
        <span>Clear filters</span>
      </button>
    {/if}
  </div>

  {#if scopedTags.length > 0}
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Asset Tags">
      {#each scopedTags as tag (tag.id)}
        {@const isSelected = selectedTagIds.includes(tag.id)}
        <button
          type="button"
          aria-pressed={isSelected}
          onclick={() => void onToggleTag(tag.id)}
          class="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-xs font-medium transition {isSelected
            ? 'border-amber-300 bg-amber-50 text-amber-900 shadow-2xs'
            : 'border-slate-200 bg-slate-50 text-slate-600 hover:border-slate-300 hover:bg-slate-100 hover:text-slate-900'}"
        >
          <Hash class="h-3 w-3 shrink-0 {isSelected ? 'text-amber-500' : 'text-slate-400'}" />
          <span>{tag.name}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>
