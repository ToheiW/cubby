<script lang="ts">
  import { onMount } from 'svelte';
  import {
    BookOpen,
    File,
    FileAudio,
    FileText,
    Image,
    Layers,
    Search,
    X,
  } from 'lucide-svelte';
  import type {
    Theme,
    TimetableItemKind,
    TimetableItemTarget,
    TimetableLibraryInput,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatAssetBadgeLabel, getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  interface Props {
    slotLabel: string;
    themes?: Theme[];
    themesById: ReadonlyMap<string, Theme>;
    alignRight?: boolean;
    openUpward?: boolean;
    triggerKey?: string;
    queryLibraryItems: (input: TimetableLibraryInput) => Promise<TimetableItemTarget[]>;
    onSelect: (itemKind: TimetableItemKind, itemId: string) => Promise<boolean>;
    onClose: () => void;
  }

  let {
    slotLabel,
    themes = [],
    themesById,
    alignRight = false,
    openUpward = false,
    triggerKey,
    queryLibraryItems,
    onSelect,
    onClose,
  }: Props = $props();

  const KIND_TABS: ReadonlyArray<{ value: TimetableItemKind | null; label: string }> = [
    { value: null, label: 'All' },
    { value: 'lesson', label: 'Lessons' },
    { value: 'asset', label: 'Assets' },
    { value: 'assetGroup', label: 'Asset Groups' },
  ];

  let searchQuery = $state('');
  let selectedKind = $state<TimetableItemKind | null>(null);
  let selectedThemeId = $state('');
  let keepOpen = $state(false);
  let addedKeys = $state<Record<string, number>>({});
  let items = $state<TimetableItemTarget[]>([]);
  let isLoading = $state(true);
  let isSelecting = $state(false);
  let loadError = $state<string | null>(null);
  let selectError = $state<string | null>(null);
  let activeIndex = $state(-1);
  let searchInputEl: HTMLInputElement | null = $state(null);
  let querySeq = 0;

  onMount(() => {
    searchInputEl?.focus();
  });

  $effect(() => {
    const validThemeId =
      selectedThemeId && themes.some((theme) => theme.id === selectedThemeId)
        ? selectedThemeId
        : '';
    if (validThemeId !== selectedThemeId) {
      selectedThemeId = validThemeId;
    }

    const seq = ++querySeq;
    const input: TimetableLibraryInput = {
      itemKind: selectedKind,
      themeId: validThemeId || null,
      searchQuery: searchQuery.trim() || null,
    };
    isLoading = true;
    loadError = null;
    void queryLibraryItems(input)
      .then((results) => {
        if (seq === querySeq) {
          items = results;
          activeIndex = -1;
          isLoading = false;
        }
      })
      .catch((err) => {
        if (seq === querySeq) {
          loadError = err instanceof Error ? err.message : 'Unable to load Vault items.';
          items = [];
          activeIndex = -1;
          isLoading = false;
        }
      });
  });

  function targetId(target: TimetableItemTarget): string {
    switch (target.itemKind) {
      case 'lesson':
        return target.lesson.id;
      case 'asset':
        return target.asset.id;
      case 'assetGroup':
        return target.group.id;
    }
  }

  function targetTitle(target: TimetableItemTarget): string {
    switch (target.itemKind) {
      case 'lesson':
        return target.lesson.title;
      case 'asset':
        return target.asset.title || target.asset.filename || 'Asset';
      case 'assetGroup':
        return target.group.title;
    }
  }

  function targetPrimaryTheme(target: TimetableItemTarget): Theme | null {
    const ids =
      target.itemKind === 'lesson'
        ? target.lesson.themeIds
        : target.itemKind === 'asset'
          ? target.asset.themeIds
          : target.group.themeIds;
    for (const id of ids) {
      const found = themesById.get(id);
      if (found) {
        return found;
      }
    }
    return null;
  }

  function targetMetaLabel(target: TimetableItemTarget): string {
    switch (target.itemKind) {
      case 'lesson':
        return target.propCount > 0
          ? `Lesson · ${target.propCount} ${target.propCount === 1 ? 'Prop' : 'Props'}`
          : 'Lesson';
      case 'asset':
        return formatAssetBadgeLabel(target.asset);
      case 'assetGroup': {
        const count = target.group.assets.length;
        return `Asset Group · ${count} ${count === 1 ? 'Asset' : 'Assets'}`;
      }
    }
  }

  async function handleChoose(target: TimetableItemTarget, keepOpenOverride = false) {
    if (isSelecting) {
      return;
    }
    selectError = null;
    isSelecting = true;
    try {
      const id = targetId(target);
      const added = await onSelect(target.itemKind, id);
      if (added) {
        const key = `${target.itemKind}:${id}`;
        addedKeys = {
          ...addedKeys,
          [key]: (addedKeys[key] ?? 0) + 1,
        };
        if (!keepOpen && !keepOpenOverride) {
          onClose();
        }
      } else {
        selectError = 'Could not add item. Please try again.';
      }
    } finally {
      isSelecting = false;
    }
  }
  function handleShouldIgnoreEscape(event: KeyboardEvent): boolean {
    if (event.target === searchInputEl && searchQuery.trim().length > 0) {
      event.preventDefault();
      event.stopPropagation();
      searchQuery = '';
      return true;
    }
    return false;
  }

  function handleKeydown(event: KeyboardEvent) {
    if (isLoading || items.length === 0) {
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      activeIndex = activeIndex < items.length - 1 ? activeIndex + 1 : 0;
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      activeIndex = activeIndex > 0 ? activeIndex - 1 : items.length - 1;
    } else if (event.key === 'Enter' && event.target === searchInputEl) {
      event.preventDefault();
      const chosen = items[activeIndex >= 0 ? activeIndex : 0];
      if (chosen) {
        void handleChoose(chosen, event.metaKey || event.shiftKey);
      }
    }
  }
</script>

<div
  use:portalPopover={{ triggerKey, preferUpward: openUpward, preferAlignRight: alignRight }}
  use:popoverDismiss={{ onClose, triggerKey, shouldIgnoreEscape: handleShouldIgnoreEscape }}
  use:focusTrap={{ trap: false }}
  onkeydown={handleKeydown}
  role="dialog"
  tabindex="-1"
  aria-label="Add item to {slotLabel}"
  data-testid="slot-picker-popover"
  class="{openUpward ? 'lv-popover-up-enter' : 'lv-popover-enter'} {openUpward ? (alignRight ? 'origin-bottom-right' : 'origin-bottom-left') : (alignRight ? 'origin-top-right' : 'origin-top-left')} fixed z-50 max-h-[calc(100vh-16px)] w-72 overflow-y-auto rounded-xl border border-slate-200 bg-white p-2.5 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <span class="truncate text-[11px] font-semibold text-slate-600" title="Add to {slotLabel}">
      Add to {slotLabel}
    </span>
    <button
      type="button"
      aria-label="Close picker"
      onclick={onClose}
      class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <!-- Search box -->
  <div class="relative">
    <Search
      class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500"
      aria-hidden="true"
    />
    <input
      bind:this={searchInputEl}
      data-autofocus
      type="search"
      aria-label="Search Lessons, Assets, and Asset Groups"
      placeholder="Search Lessons, Assets, Asset Groups…"
      bind:value={searchQuery}
      class="w-full rounded-lg border border-slate-200 bg-slate-50 py-1.5 pl-8 text-xs text-slate-800 placeholder:text-slate-500 focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/40 [&::-webkit-search-cancel-button]:appearance-none {searchQuery.trim().length > 0
        ? 'pr-8'
        : 'pr-2.5'}"
    />
    {#if searchQuery.trim().length > 0}
      <button
        type="button"
        aria-label="Clear search"
        title="Clear search"
        onclick={() => {
          searchQuery = '';
          searchInputEl?.focus();
        }}
        class="absolute right-1 top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-200/70 hover:text-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <X class="h-3.5 w-3.5" aria-hidden="true" />
      </button>
    {/if}
  </div>

  <!-- Kind filter pills -->
  <div class="mt-2 flex items-center gap-1" role="group" aria-label="Filter item type">
    {#each KIND_TABS as tab (tab.label)}
      <button
        type="button"
        aria-pressed={selectedKind === tab.value}
        onclick={() => (selectedKind = tab.value)}
        class="rounded-md px-2 py-0.5 text-[11px] font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {selectedKind === tab.value
          ? 'bg-slate-900 text-white'
          : 'bg-slate-100 text-slate-600 hover:bg-slate-200/70 hover:text-slate-900'}"
      >
        {tab.label}
      </button>
    {/each}
  </div>

  {#if themes.length > 0}
    <div class="mt-2">
      <select
        aria-label="Filter by Theme"
        bind:value={selectedThemeId}
        class="w-full truncate rounded-lg border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-700 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
      >
        <option value="">All Themes</option>
        {#each themes as theme (theme.id)}
          <option value={theme.id}>{theme.name}</option>
        {/each}
      </select>
    </div>
  {/if}

  {#if selectError}
    <p role="alert" class="mt-2 rounded-md bg-rose-50 px-2 py-1 text-[11px] text-rose-700">
      {selectError}
    </p>
  {/if}

  <!-- Results -->
  <div class="mt-2 max-h-56 overflow-y-auto">
    {#if loadError}
      <div class="rounded-lg bg-rose-50 px-2.5 py-2 text-xs text-rose-700">{loadError}</div>
    {:else if isLoading && items.length === 0}
      <div class="py-4 text-center text-xs text-slate-500">Searching…</div>
    {:else if items.length === 0}
      <div class="py-4 text-center text-xs text-slate-500">No matching items in Vault.</div>
    {:else}
      <div class="space-y-1">
        {#each items as item, idx (`${item.itemKind}:${targetId(item)}`)}
          {@const itemKey = `${item.itemKind}:${targetId(item)}`}
          {@const theme = targetPrimaryTheme(item)}
          {@const officeMeta = item.itemKind === 'asset' ? getOfficeFormatMeta(item.asset) : null}
          {@const isActive = idx === activeIndex}
          {@const addedCount = addedKeys[itemKey] ?? 0}
          <button
            type="button"
            disabled={isSelecting}
            data-active={isActive ? 'true' : 'false'}
            onmouseenter={() => (activeIndex = idx)}
            onclick={(event) => void handleChoose(item, event.metaKey || event.shiftKey)}
            class="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50 {isActive
              ? 'bg-emerald-50 ring-1 ring-inset ring-emerald-500/40'
              : 'hover:bg-slate-100'}"
          >
            <span
              aria-hidden="true"
              class="h-5 w-1 shrink-0 rounded-full {theme
                ? getThemeColorOption(theme.color).swatchClass
                : 'bg-slate-300'}"
            ></span>

            <span class="shrink-0" aria-hidden="true">
              {#if item.itemKind === 'lesson'}
                <BookOpen class="h-3.5 w-3.5 text-indigo-600" />
              {:else if item.itemKind === 'assetGroup'}
                <Layers class="h-3.5 w-3.5 text-violet-600" />
              {:else if item.asset.kind === 'audio'}
                <FileAudio class="h-3.5 w-3.5 text-sky-600" />
              {:else if item.asset.kind === 'pdf'}
                <FileText class="h-3.5 w-3.5 text-sky-600" />
              {:else if item.asset.kind === 'image'}
                <Image class="h-3.5 w-3.5 text-sky-600" />
              {:else if item.asset.kind === 'office' && officeMeta}
                <OfficeFormatIcon format={officeMeta.format} class="h-3.5 w-3.5 text-sky-600" />
              {:else if item.asset.kind === 'text'}
                <FileText class="h-3.5 w-3.5 text-teal-600" />
              {:else}
                <File class="h-3.5 w-3.5 text-sky-600" />
              {/if}
            </span>

            <span class="min-w-0 flex-1">
              <span
                class="block truncate text-xs font-medium text-slate-800"
                title={targetTitle(item)}
              >
                {targetTitle(item)}
              </span>
              <span
                class="block truncate text-[11px] text-slate-500"
                title={targetMetaLabel(item)}
              >
                {targetMetaLabel(item)}
              </span>
            </span>

            {#if addedCount > 0}
              <span
                data-testid="slot-picker-added-pill"
                class="shrink-0 rounded-full border border-emerald-200 bg-emerald-50 px-1.5 py-0.5 text-[11px] font-semibold leading-none text-emerald-800"
              >
                Added
              </span>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </div>

  <!-- Multi-add footer -->
  <div class="mt-2 flex items-center justify-between gap-2 border-t border-slate-100 pt-2">
    <label
      class="inline-flex cursor-pointer select-none items-center gap-1.5 text-[11px] font-medium text-slate-600"
    >
      <input
        type="checkbox"
        aria-label="Keep picker open after adding"
        bind:checked={keepOpen}
        class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-2 focus:ring-emerald-600/40"
      />
      <span>Keep open</span>
    </label>
    <span class="text-[11px] text-slate-500">⇧/⌘ click</span>
  </div>
</div>
