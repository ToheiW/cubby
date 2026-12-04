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
    StickyNote,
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
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  interface Props {
    slotLabel: string;
    themesById: ReadonlyMap<string, Theme>;
    alignRight?: boolean;
    openUpward?: boolean;
    queryLibraryItems: (input: TimetableLibraryInput) => Promise<TimetableItemTarget[]>;
    onSelect: (itemKind: TimetableItemKind, itemId: string) => Promise<void> | void;
    onClose: () => void;
  }

  let {
    slotLabel,
    themesById,
    alignRight = false,
    openUpward = false,
    queryLibraryItems,
    onSelect,
    onClose,
  }: Props = $props();

  const KIND_TABS: ReadonlyArray<{ value: TimetableItemKind | null; label: string }> = [
    { value: null, label: 'All' },
    { value: 'lesson', label: 'Lessons' },
    { value: 'asset', label: 'Assets' },
    { value: 'assetGroup', label: 'Groups' },
  ];

  let searchQuery = $state('');
  let selectedKind = $state<TimetableItemKind | null>(null);
  let items = $state<TimetableItemTarget[]>([]);
  let isLoading = $state(true);
  let isSelecting = $state(false);
  let loadError = $state<string | null>(null);
  let searchInputEl: HTMLInputElement | null = $state(null);
  let popoverEl: HTMLDivElement | null = $state(null);
  let querySeq = 0;

  onMount(() => {
    searchInputEl?.focus();

    function handlePointerDown(event: MouseEvent) {
      if (popoverEl && !popoverEl.contains(event.target as Node)) {
        onClose();
      }
    }

    function handleKeydown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
      }
    }

    document.addEventListener('mousedown', handlePointerDown);
    document.addEventListener('keydown', handleKeydown);
    return () => {
      document.removeEventListener('mousedown', handlePointerDown);
      document.removeEventListener('keydown', handleKeydown);
    };
  });

  $effect(() => {
    const seq = ++querySeq;
    const input: TimetableLibraryInput = {
      itemKind: selectedKind,
      searchQuery: searchQuery.trim() || null,
    };
    isLoading = true;
    loadError = null;
    void queryLibraryItems(input)
      .then((results) => {
        if (seq === querySeq) {
          items = results;
          isLoading = false;
        }
      })
      .catch((err) => {
        if (seq === querySeq) {
          loadError = err instanceof Error ? err.message : 'Unable to load Vault items.';
          items = [];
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
          ? `Lesson · ${target.propCount} ${target.propCount === 1 ? 'prop' : 'props'}`
          : 'Lesson';
      case 'asset':
        return formatAssetBadgeLabel(target.asset);
      case 'assetGroup': {
        const count = target.group.assets.length;
        return `Group · ${count} ${count === 1 ? 'file' : 'files'}`;
      }
    }
  }

  async function handleChoose(target: TimetableItemTarget) {
    if (isSelecting) {
      return;
    }
    isSelecting = true;
    try {
      await onSelect(target.itemKind, targetId(target));
      onClose();
    } finally {
      isSelecting = false;
    }
  }
</script>

<div
  bind:this={popoverEl}
  role="dialog"
  aria-label="Add item to {slotLabel}"
  data-testid="slot-picker-popover"
  class="absolute {alignRight ? 'right-0' : 'left-0'} {openUpward
    ? 'bottom-full mb-1.5'
    : 'top-full mt-1.5'} z-30 w-72 rounded-xl border border-slate-200 bg-white p-2.5 shadow-xl ring-1 ring-slate-900/5"
>
  <div class="flex items-center justify-between gap-2 pb-2">
    <span class="truncate text-[11px] font-semibold text-slate-600">Add to {slotLabel}</span>
    <button
      type="button"
      aria-label="Close picker"
      onclick={onClose}
      class="rounded p-0.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
    >
      <X class="h-3.5 w-3.5" />
    </button>
  </div>

  <!-- Search box -->
  <div class="relative">
    <Search
      class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400"
      aria-hidden="true"
    />
    <input
      bind:this={searchInputEl}
      type="text"
      aria-label="Search Lessons, Assets, and Asset Groups"
      placeholder="Search Lessons, Assets, Groups…"
      bind:value={searchQuery}
      class="w-full rounded-lg border border-slate-200 bg-slate-50 py-1.5 pl-8 pr-2.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-slate-400 focus:bg-white focus:outline-none"
    />
  </div>

  <!-- Kind filter pills -->
  <div class="mt-2 flex items-center gap-1" role="group" aria-label="Filter item type">
    {#each KIND_TABS as tab (tab.label)}
      <button
        type="button"
        aria-pressed={selectedKind === tab.value}
        onclick={() => (selectedKind = tab.value)}
        class="rounded-md px-2 py-0.5 text-[11px] font-medium transition {selectedKind === tab.value
          ? 'bg-slate-900 text-white'
          : 'bg-slate-100 text-slate-600 hover:bg-slate-200/70 hover:text-slate-900'}"
      >
        {tab.label}
      </button>
    {/each}
  </div>

  <!-- Results -->
  <div class="mt-2 max-h-56 overflow-y-auto">
    {#if loadError}
      <div class="rounded-lg bg-rose-50 px-2.5 py-2 text-xs text-rose-700">{loadError}</div>
    {:else if isLoading && items.length === 0}
      <div class="py-4 text-center text-xs text-slate-400">Searching…</div>
    {:else if items.length === 0}
      <div class="py-4 text-center text-xs text-slate-400">No matching items in Vault.</div>
    {:else}
      <div class="space-y-1">
        {#each items as item (`${item.itemKind}:${targetId(item)}`)}
          {@const theme = targetPrimaryTheme(item)}
          {@const officeMeta = item.itemKind === 'asset' ? getOfficeFormatMeta(item.asset) : null}
          <button
            type="button"
            disabled={isSelecting}
            onclick={() => void handleChoose(item)}
            class="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left transition hover:bg-slate-100 disabled:opacity-50"
          >
            <span
              aria-hidden="true"
              class="h-5 w-1 shrink-0 rounded-full {theme
                ? getThemeColorOption(theme.color).swatchClass
                : 'bg-slate-200'}"
            ></span>

            <span class="shrink-0" aria-hidden="true">
              {#if item.itemKind === 'lesson'}
                <BookOpen class="h-3.5 w-3.5 text-indigo-600" />
              {:else if item.itemKind === 'assetGroup'}
                <Layers class="h-3.5 w-3.5 text-amber-600" />
              {:else if item.asset.kind === 'audio'}
                <FileAudio class="h-3.5 w-3.5 text-violet-600" />
              {:else if item.asset.kind === 'pdf'}
                <FileText class="h-3.5 w-3.5 text-rose-600" />
              {:else if item.asset.kind === 'image'}
                <Image class="h-3.5 w-3.5 text-emerald-600" />
              {:else if item.asset.kind === 'office' && officeMeta}
                <OfficeFormatIcon format={officeMeta.format} class="h-3.5 w-3.5 text-blue-600" />
              {:else if item.asset.kind === 'text'}
                <StickyNote class="h-3.5 w-3.5 text-amber-600" />
              {:else}
                <File class="h-3.5 w-3.5 text-slate-500" />
              {/if}
            </span>

            <span class="min-w-0 flex-1">
              <span class="block truncate text-xs font-medium text-slate-800">
                {targetTitle(item)}
              </span>
              <span class="block truncate text-[10px] text-slate-400">
                {targetMetaLabel(item)}
              </span>
            </span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
</div>
