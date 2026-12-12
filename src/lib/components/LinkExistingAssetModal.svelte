<script lang="ts">
  import { Check, Layers, Link2, Search, X } from 'lucide-svelte';
  import type {
    AssetFilterKind,
    AssetLibraryItem,
    AssetLibraryItemIds,
    AssetPickerInput,
    AssetPickerResult,
    NavSelection,
    Tag,
    Theme,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { formatBytes } from '$lib/utils/format';
  import AssetFilterBar from './AssetFilterBar.svelte';
  import AssetThumbnail from './AssetThumbnail.svelte';

  interface Props {
    themes: Theme[];
    defaultThemeId: string | null;
    linkedAssetIds: string[];
    linkedGroupIds?: string[];
    includeGroups?: boolean;
    title?: string;
    confirmVerb?: string;
    submittingLabel?: string;
    selectionHint?: string;
    resolveAssetUrl: (relativePath: string) => string;
    onQueryPicker: (input: AssetPickerInput) => Promise<AssetPickerResult>;
    onConfirm: (items: AssetLibraryItemIds) => Promise<boolean>;
    onClose: () => void;
  }

  let {
    themes,
    defaultThemeId,
    linkedAssetIds,
    linkedGroupIds = [],
    includeGroups = true,
    title = 'Link Existing Assets',
    confirmVerb = 'Link',
    submittingLabel = 'Linking…',
    selectionHint = 'Select one or more Assets or Groups to link',
    resolveAssetUrl,
    onQueryPicker,
    onConfirm,
    onClose,
  }: Props = $props();

  function resolveInitialScopeKey(themeId: string | null, availableThemes: Theme[]): string {
    if (themeId && availableThemes.some((theme) => theme.id === themeId)) {
      return `theme:${themeId}`;
    }
    return 'all';
  }

  function sameStringArray(a: string[], b: string[]): boolean {
    return a.length === b.length && a.every((value, idx) => value === b[idx]);
  }

  function buildPickerRequestKey(input: AssetPickerInput): string {
    const filter = input.filter ?? { kind: 'all' };
    const filterKey = filter.kind === 'theme' ? `theme:${filter.themeId}` : filter.kind;
    return JSON.stringify([
      filterKey,
      input.tagIds ?? [],
      input.kind ?? null,
      input.searchQuery ?? '',
      input.includeGroups ?? true,
    ]);
  }

  let userSelectedScopeKey = $state<string | null>(null);
  let selectedTagIds = $state<string[]>([]);
  let selectedKind = $state<AssetFilterKind | null>(null);
  let searchQuery = $state('');
  let libraryItems = $state<AssetLibraryItem[]>([]);
  let scopedTags = $state<Tag[]>([]);
  let selectedAssetIds = $state<string[]>([]);
  let selectedGroupIds = $state<string[]>([]);
  let isLoading = $state(false);
  let isSubmitting = $state(false);
  let loadError = $state<string | null>(null);

  let pickerRequestId = 0;
  let skipRequestKey: string | null = null;

  const linkedAssetSet = $derived(new Set(linkedAssetIds));
  const linkedGroupSet = $derived(new Set(linkedGroupIds));
  const totalSelectedCount = $derived(selectedAssetIds.length + selectedGroupIds.length);
  const themeById = $derived(new Map(themes.map((t) => [t.id, t])));
  const scopeKey = $derived(userSelectedScopeKey ?? resolveInitialScopeKey(defaultThemeId, themes));

  const currentFilter = $derived.by<NavSelection>(() => {
    if (scopeKey === 'all') {
      return { kind: 'all' };
    }
    if (scopeKey === 'unassigned') {
      return { kind: 'unassigned' };
    }
    if (scopeKey.startsWith('theme:')) {
      return { kind: 'theme', themeId: scopeKey.slice('theme:'.length) };
    }
    return { kind: 'all' };
  });

  // Load scoped Tags, server-pruned Tag selections, and matching items in one transactional query
  $effect(() => {
    const input: AssetPickerInput = {
      filter: currentFilter,
      tagIds: [...selectedTagIds],
      kind: selectedKind,
      searchQuery,
      includeGroups,
    };
    const requestKey = buildPickerRequestKey(input);

    if (skipRequestKey === requestKey) {
      skipRequestKey = null;
      return;
    }
    skipRequestKey = null;

    const reqId = ++pickerRequestId;
    isLoading = true;
    loadError = null;
    void onQueryPicker(input)
      .then((result) => {
        if (reqId !== pickerRequestId) {
          return;
        }
        scopedTags = result.scopedTags;
        libraryItems = result.items;
        isLoading = false;
        if (!sameStringArray(selectedTagIds, result.effectiveTagIds)) {
          skipRequestKey = buildPickerRequestKey({
            ...input,
            tagIds: result.effectiveTagIds,
          });
          selectedTagIds = result.effectiveTagIds;
        }
      })
      .catch((err) => {
        if (reqId === pickerRequestId) {
          loadError = err instanceof Error ? err.message : String(err);
          isLoading = false;
        }
      });
  });

  function toggleTag(tagId: string) {
    if (selectedTagIds.includes(tagId)) {
      selectedTagIds = selectedTagIds.filter((id) => id !== tagId);
    } else {
      selectedTagIds = [...selectedTagIds, tagId];
    }
  }

  function toggleAssetSelection(assetId: string) {
    if (linkedAssetSet.has(assetId) || isSubmitting) {
      return;
    }
    if (selectedAssetIds.includes(assetId)) {
      selectedAssetIds = selectedAssetIds.filter((id) => id !== assetId);
    } else {
      selectedAssetIds = [...selectedAssetIds, assetId];
    }
  }

  function toggleGroupSelection(groupId: string) {
    if (linkedGroupSet.has(groupId) || isSubmitting) {
      return;
    }
    if (selectedGroupIds.includes(groupId)) {
      selectedGroupIds = selectedGroupIds.filter((id) => id !== groupId);
    } else {
      selectedGroupIds = [...selectedGroupIds, groupId];
    }
  }

  function clearFilters() {
    selectedTagIds = [];
    selectedKind = null;
    searchQuery = '';
  }

  async function handleConfirm() {
    if (totalSelectedCount === 0 || isSubmitting) {
      return;
    }
    isSubmitting = true;
    try {
      const ok = await onConfirm({
        assetIds: [...selectedAssetIds],
        assetGroupIds: [...selectedGroupIds],
      });
      if (ok) {
        onClose();
      }
    } finally {
      isSubmitting = false;
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) {
      return;
    }
    if (event.key === 'Escape' && !isSubmitting) {
      event.preventDefault();
      onClose();
    }
  }

  const confirmLabel = $derived.by(() => {
    if (isSubmitting) {
      return submittingLabel;
    }
    if (totalSelectedCount === 0) {
      return `${confirmVerb} Assets`;
    }
    if (selectedGroupIds.length === 0) {
      return selectedAssetIds.length === 1
        ? `${confirmVerb} 1 Asset`
        : `${confirmVerb} ${selectedAssetIds.length} Assets`;
    }
    if (selectedAssetIds.length === 0) {
      return selectedGroupIds.length === 1
        ? `${confirmVerb} 1 Group`
        : `${confirmVerb} ${selectedGroupIds.length} Groups`;
    }
    return `${confirmVerb} ${totalSelectedCount} Items`;
  });
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="link-existing-asset-modal-title"
    class="lv-modal-enter flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <div class="flex items-center justify-between border-b border-slate-100 px-5 py-4">
      <div class="flex items-center gap-2">
        <Link2 class="h-4 w-4 text-slate-500" />
        <h2
          id="link-existing-asset-modal-title"
          class="text-base font-semibold text-slate-900"
        >
          {title}
        </h2>
      </div>
      <button
        type="button"
        aria-label="Close"
        disabled={isSubmitting}
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600 disabled:opacity-40"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <!-- Filters toolbar -->
    <div class="space-y-3 border-b border-slate-100 bg-slate-50/70 px-5 py-3.5">
      <div class="flex flex-col gap-2.5 sm:flex-row sm:items-center">
        <!-- Theme scope selector -->
        <select
          aria-label="Theme scope"
          value={scopeKey}
          onchange={(e) => (userSelectedScopeKey = e.currentTarget.value)}
          class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-800 focus:border-slate-400 focus:outline-none"
        >
          <option value="all">All Themes</option>
          <option value="unassigned">No Theme</option>
          {#each themes as theme (theme.id)}
            <option value={`theme:${theme.id}`}>{theme.name}</option>
          {/each}
        </select>

        <!-- Search input -->
        <div class="relative flex flex-1 items-center">
          <Search
            class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-slate-400"
            aria-hidden="true"
          />
          <input
            type="search"
            aria-label="Search Assets"
            placeholder="Search Assets, filenames, notes, or Tags…"
            bind:value={searchQuery}
            class="w-full rounded-lg border border-slate-200 bg-white py-1.5 pl-8 pr-7 text-xs text-slate-900 placeholder:text-slate-400 focus:border-slate-400 focus:outline-none"
          />
          {#if searchQuery.length > 0}
            <button
              type="button"
              aria-label="Clear search"
              onclick={() => (searchQuery = '')}
              class="absolute right-1.5 rounded p-0.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          {/if}
        </div>
      </div>

      <AssetFilterBar
        {scopedTags}
        {selectedTagIds}
        {selectedKind}
        showGroupsFilter={includeGroups}
        showUnusedToggle={false}
        hasExtraActiveFilters={searchQuery.trim().length > 0}
        onToggleTag={toggleTag}
        onSelectKind={(kind) => {
          selectedKind = kind;
        }}
        onClearFilters={clearFilters}
      />
    </div>

    <!-- Asset list -->
    <div class="min-h-[240px] flex-1 overflow-y-auto px-5 py-3">
      {#if loadError}
        <div
          role="alert"
          class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-700"
        >
          {loadError}
        </div>
      {:else if isLoading && libraryItems.length === 0}
        <div class="flex h-48 items-center justify-center text-xs text-slate-400">
          Loading Assets…
        </div>
      {:else if libraryItems.length === 0}
        <div class="flex h-48 flex-col items-center justify-center text-center">
          <p class="text-sm font-medium text-slate-700">No matching Assets found</p>
          <p class="mt-1 text-xs text-slate-400">
            Try switching to All Themes or clearing your active filters.
          </p>
          {#if scopeKey !== 'all'}
            <button
              type="button"
              onclick={() => (userSelectedScopeKey = 'all')}
              class="mt-3 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
            >
              Show All Themes
            </button>
          {/if}
        </div>
      {:else}
        <ul class="space-y-2">
          {#each libraryItems as item (item.itemKind === 'asset' ? `asset:${item.asset.id}` : `group:${item.group.id}`)}
            {#if item.itemKind === 'asset'}
              {@const asset = item.asset}
              {@const displayName = asset.title || asset.filename || 'Asset'}
              {@const isAlreadyLinked = linkedAssetSet.has(asset.id)}
              {@const isSelected = selectedAssetIds.includes(asset.id)}
              <li data-testid="link-asset-row-{asset.id}">
                <label
                  class="flex items-center gap-3 rounded-xl border p-2.5 transition {isAlreadyLinked
                    ? 'cursor-default border-slate-200/70 bg-slate-50/80 opacity-80'
                    : isSelected
                      ? 'cursor-pointer border-emerald-300 bg-emerald-50/50'
                      : 'cursor-pointer border-slate-200 bg-white hover:border-slate-300 hover:bg-slate-50/50'}"
                >
                  <input
                    type="checkbox"
                    checked={isAlreadyLinked || isSelected}
                    disabled={isAlreadyLinked || isSubmitting}
                    aria-label={isAlreadyLinked
                      ? `${displayName} (already linked)`
                      : `Select ${displayName}`}
                    onchange={() => toggleAssetSelection(asset.id)}
                    class="h-4 w-4 shrink-0 rounded border-slate-300 text-emerald-600 focus:ring-emerald-500 disabled:cursor-not-allowed disabled:opacity-60"
                  />

                  <div class="h-10 w-10 shrink-0 overflow-hidden rounded-lg">
                    <AssetThumbnail {asset} {resolveAssetUrl} variant="tile" maxWidth={120} />
                  </div>

                  <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-2">
                      <span class="truncate text-sm font-medium text-slate-900" title={displayName}>
                        {displayName}
                      </span>
                      {#if isAlreadyLinked}
                        <span
                          class="inline-flex shrink-0 items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 ring-1 ring-emerald-200/80"
                        >
                          <Check class="h-3 w-3" />
                          <span>Already linked</span>
                        </span>
                      {/if}
                    </div>

                    <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
                      {#if asset.kind === 'text'}
                        <span>Text Asset</span>
                      {:else}
                        <span>{formatBytes(asset.sizeBytes)}</span>
                      {/if}

                      {#each asset.themeIds as themeId (themeId)}
                        {@const theme = themeById.get(themeId)}
                        {#if theme}
                          {@const colorOption = getThemeColorOption(theme.color)}
                          <span
                            class="rounded-full px-1.5 py-0.2 text-[10px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                          >
                            {theme.name}
                          </span>
                        {/if}
                      {/each}

                      {#each asset.tags as tag (tag.id)}
                        <span
                          class="rounded bg-slate-100 px-1.5 py-0.2 text-[10px] font-medium text-slate-600"
                        >
                          #{tag.name}
                        </span>
                      {/each}
                    </div>
                  </div>
                </label>
              </li>
            {:else}
              {@const group = item.group}
              {@const isAlreadyLinked = linkedGroupSet.has(group.id)}
              {@const isSelected = selectedGroupIds.includes(group.id)}
              <li data-testid="link-asset-group-row-{group.id}">
                <label
                  class="flex items-center gap-3 rounded-xl border p-2.5 transition {isAlreadyLinked
                    ? 'cursor-default border-slate-200/70 bg-slate-50/80 opacity-80'
                    : isSelected
                      ? 'cursor-pointer border-indigo-300 bg-indigo-50/50'
                      : 'cursor-pointer border-slate-200 bg-white hover:border-indigo-200 hover:bg-indigo-50/20'}"
                >
                  <input
                    type="checkbox"
                    checked={isAlreadyLinked || isSelected}
                    disabled={isAlreadyLinked || isSubmitting}
                    aria-label={isAlreadyLinked
                      ? `${group.title} (already linked)`
                      : `Select ${group.title}`}
                    onchange={() => toggleGroupSelection(group.id)}
                    class="h-4 w-4 shrink-0 rounded border-slate-300 text-indigo-600 focus:ring-indigo-500 disabled:cursor-not-allowed disabled:opacity-60"
                  />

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
                      <Layers class="h-4 w-4" />
                    {/if}
                  </div>

                  <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-2">
                      <span
                        class="inline-flex shrink-0 items-center gap-1 rounded bg-indigo-50 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-indigo-700 ring-1 ring-indigo-200/70"
                      >
                        <Layers class="h-2.5 w-2.5" />
                        <span>GROUP · {group.assets.length}</span>
                      </span>
                      <span class="truncate text-sm font-medium text-slate-900" title={group.title}>
                        {group.title}
                      </span>
                      {#if isAlreadyLinked}
                        <span
                          class="inline-flex shrink-0 items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 ring-1 ring-emerald-200/80"
                        >
                          <Check class="h-3 w-3" />
                          <span>Already linked</span>
                        </span>
                      {/if}
                    </div>

                    {#if group.searchMatchHint}
                      <p class="mt-0.5 truncate text-[11px] font-medium text-indigo-600">
                        Matches: {group.searchMatchHint}
                      </p>
                    {/if}

                    <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
                      <span>
                        {group.assets.length} {group.assets.length === 1 ? 'item' : 'items'}
                      </span>

                      {#each group.themeIds as themeId (themeId)}
                        {@const theme = themeById.get(themeId)}
                        {#if theme}
                          {@const colorOption = getThemeColorOption(theme.color)}
                          <span
                            class="rounded-full px-1.5 py-0.2 text-[10px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                          >
                            {theme.name}
                          </span>
                        {/if}
                      {/each}

                      {#each group.tags as tag (tag.id)}
                        <span
                          class="rounded bg-slate-100 px-1.5 py-0.2 text-[10px] font-medium text-slate-600"
                        >
                          #{tag.name}
                        </span>
                      {/each}
                    </div>
                  </div>
                </label>
              </li>
            {/if}
          {/each}
        </ul>
      {/if}
    </div>

    <!-- Footer -->
    <div class="flex items-center justify-between border-t border-slate-100 bg-slate-50/70 px-5 py-3.5">
      <span class="text-xs text-slate-500">
        {#if totalSelectedCount > 0}
          <span class="font-semibold text-slate-800">{totalSelectedCount}</span>
          {totalSelectedCount === 1 ? 'item' : 'items'} selected
        {:else}
          {selectionHint}
        {/if}
      </span>

      <div class="flex items-center gap-2">
        <button
          type="button"
          onclick={onClose}
          disabled={isSubmitting}
          class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-200/70 disabled:opacity-50"
        >
          Cancel
        </button>
        <button
          type="button"
          onclick={() => void handleConfirm()}
          disabled={totalSelectedCount === 0 || isSubmitting}
          class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <Link2 class="h-3.5 w-3.5" />
          <span>{confirmLabel}</span>
        </button>
      </div>
    </div>
  </div>
</div>
