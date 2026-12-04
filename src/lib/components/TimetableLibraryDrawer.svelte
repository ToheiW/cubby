<script lang="ts">
  import {
    BookOpen,
    File,
    FileAudio,
    FileText,
    GripVertical,
    Image,
    Layers,
    Library,
    Plus,
    Search,
    StickyNote,
    X,
  } from 'lucide-svelte';
  import type {
    Tag,
    Theme,
    TimetableItemKind,
    TimetableItemTarget,
    TimetableLibraryInput,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatAssetBadgeLabel, getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import type { TimetableDndController } from '$lib/utils/timetableDnd.svelte';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  interface Props {
    themes: Theme[];
    tags: Tag[];
    themesById: ReadonlyMap<string, Theme>;
    dnd: TimetableDndController;
    refreshKey?: unknown;
    queryLibraryItems: (input: TimetableLibraryInput) => Promise<TimetableItemTarget[]>;
    onAddToUnscheduledTray: (itemKind: TimetableItemKind, itemId: string) => Promise<void>;
    onClose: () => void;
  }

  let {
    themes,
    tags,
    themesById,
    dnd,
    refreshKey,
    queryLibraryItems,
    onAddToUnscheduledTray,
    onClose,
  }: Props = $props();

  const KIND_TABS: ReadonlyArray<{ value: TimetableItemKind | null; label: string }> = [
    { value: null, label: 'All' },
    { value: 'lesson', label: 'Lessons' },
    { value: 'asset', label: 'Assets' },
    { value: 'assetGroup', label: 'Asset Groups' },
  ];

  let selectedKind = $state<TimetableItemKind | null>(null);
  let selectedThemeId = $state('');
  let selectedTagId = $state('');
  let searchQuery = $state('');
  let items = $state<TimetableItemTarget[]>([]);
  let isLoading = $state(true);
  let loadError = $state<string | null>(null);
  let addingKey = $state<string | null>(null);
  let querySeq = 0;

  const hasFilters = $derived(
    selectedKind !== null ||
      selectedThemeId.length > 0 ||
      selectedTagId.length > 0 ||
      searchQuery.trim().length > 0
  );

  $effect(() => {
    void refreshKey;
    const validThemeId =
      selectedThemeId && themes.some((theme) => theme.id === selectedThemeId)
        ? selectedThemeId
        : '';
    const validTagId =
      selectedTagId && tags.some((tag) => tag.id === selectedTagId) ? selectedTagId : '';
    if (validThemeId !== selectedThemeId) {
      selectedThemeId = validThemeId;
    }
    if (validTagId !== selectedTagId) {
      selectedTagId = validTagId;
    }

    const seq = ++querySeq;
    const input: TimetableLibraryInput = {
      itemKind: selectedKind,
      themeId: validThemeId || null,
      tagId: validTagId || null,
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
          loadError = err instanceof Error ? err.message : 'Unable to load Library items.';
          items = [];
          isLoading = false;
        }
      });
  });

  function clearFilters() {
    selectedKind = null;
    selectedThemeId = '';
    selectedTagId = '';
    searchQuery = '';
  }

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

  function targetBadgeLabel(target: TimetableItemTarget): string {
    switch (target.itemKind) {
      case 'lesson':
        return target.propCount > 0
          ? `Lesson · ${target.propCount} ${target.propCount === 1 ? 'prop' : 'props'}`
          : 'Lesson';
      case 'asset':
        return formatAssetBadgeLabel(target.asset);
      case 'assetGroup': {
        const count = target.group.assets.length;
        return `Asset Group · ${count} ${count === 1 ? 'file' : 'files'}`;
      }
    }
  }

  async function handleQuickAddToTray(item: TimetableItemTarget) {
    const id = targetId(item);
    const key = `${item.itemKind}:${id}`;
    if (addingKey === key) {
      return;
    }
    addingKey = key;
    try {
      await onAddToUnscheduledTray(item.itemKind, id);
    } finally {
      if (addingKey === key) {
        addingKey = null;
      }
    }
  }
</script>

<aside
  aria-label="Timetable Library"
  data-testid="timetable-library-drawer"
  class="flex w-80 shrink-0 flex-col border-l border-slate-200 bg-white"
>
  <!-- Drawer header -->
  <div class="flex items-center justify-between gap-2 border-b border-slate-200 px-4 py-3">
    <div class="flex items-center gap-2">
      <Library class="h-4 w-4 text-slate-500" aria-hidden="true" />
      <h2 class="text-xs font-semibold text-slate-900">Library</h2>
      <span
        class="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-semibold tabular-nums text-slate-600"
      >
        {items.length}
      </span>
    </div>
    <button
      type="button"
      aria-label="Close Library drawer"
      onclick={onClose}
      class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
    >
      <X class="h-4 w-4" />
    </button>
  </div>

  <!-- Search & filters -->
  <div class="space-y-2.5 border-b border-slate-200 bg-slate-50/60 px-4 py-3">
    <div class="relative">
      <Search
        class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400"
        aria-hidden="true"
      />
      <input
        type="text"
        aria-label="Search Library"
        placeholder="Search Lessons, Assets, Asset Groups…"
        bind:value={searchQuery}
        class="w-full rounded-lg border border-slate-200 bg-white py-1.5 pl-8 pr-2.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-slate-400 focus:outline-none"
      />
    </div>

    <!-- Item type pills -->
    <div class="flex flex-wrap items-center gap-1" role="group" aria-label="Filter Library item type">
      {#each KIND_TABS as tab (tab.label)}
        <button
          type="button"
          aria-pressed={selectedKind === tab.value}
          onclick={() => (selectedKind = tab.value)}
          class="rounded-md px-2 py-1 text-[11px] font-medium transition {selectedKind === tab.value
            ? 'bg-slate-900 text-white'
            : 'bg-white text-slate-600 ring-1 ring-slate-200 hover:bg-slate-100 hover:text-slate-900'}"
        >
          {tab.label}
        </button>
      {/each}
    </div>

    <!-- Theme & Tag selectors -->
    <div class="grid grid-cols-2 gap-2">
      <select
        aria-label="Filter by Theme"
        bind:value={selectedThemeId}
        class="w-full truncate rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-[11px] font-medium text-slate-700 focus:border-slate-400 focus:outline-none"
      >
        <option value="">All Themes</option>
        {#each themes as theme (theme.id)}
          <option value={theme.id}>{theme.name}</option>
        {/each}
      </select>

      <select
        aria-label="Filter by Tag"
        bind:value={selectedTagId}
        class="w-full truncate rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-[11px] font-medium text-slate-700 focus:border-slate-400 focus:outline-none"
      >
        <option value="">All Tags</option>
        {#each tags as tag (tag.id)}
          <option value={tag.id}>{tag.name}</option>
        {/each}
      </select>
    </div>

    {#if hasFilters}
      <div class="flex justify-end">
        <button
          type="button"
          onclick={clearFilters}
          class="text-[11px] font-medium text-slate-500 transition hover:text-slate-800"
        >
          Clear filters
        </button>
      </div>
    {/if}
  </div>

  <!-- Draggable item list -->
  <div class="min-h-0 flex-1 overflow-y-auto p-3">
    {#if loadError}
      <div class="rounded-lg bg-rose-50 px-3 py-2 text-xs text-rose-700">{loadError}</div>
    {:else if isLoading && items.length === 0}
      <div class="py-8 text-center text-xs text-slate-400">Loading Library…</div>
    {:else if items.length === 0}
      <div class="py-8 text-center text-xs text-slate-400">
        No matching Lessons, Assets, or Asset Groups.
      </div>
    {:else}
      <p class="mb-2 px-1 text-[11px] text-slate-400">
        Drag any item onto a Slot or the Unscheduled Tray.
      </p>
      <div role="list" class="space-y-1.5">
        {#each items as item (`${item.itemKind}:${targetId(item)}`)}
          {@const id = targetId(item)}
          {@const title = targetTitle(item)}
          {@const theme = targetPrimaryTheme(item)}
          {@const officeMeta = item.itemKind === 'asset' ? getOfficeFormatMeta(item.asset) : null}
          {@const itemKey = `${item.itemKind}:${id}`}
          <div
            role="listitem"
            data-testid="timetable-library-item"
            data-item-kind={item.itemKind}
            data-item-id={id}
            data-asset-kind={item.itemKind === 'asset' ? item.asset.kind : undefined}
            data-theme-color={theme?.color ?? undefined}
            draggable="true"
            ondragstart={(event) => dnd.startLibraryDrag(event, item.itemKind, id)}
            ondragend={() => dnd.endDrag()}
            class="group flex cursor-grab items-stretch gap-1.5 rounded-xl border border-slate-200/90 bg-white py-2 pl-1.5 pr-2 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50/70 active:cursor-grabbing"
          >
            <span
              aria-hidden="true"
              class="flex shrink-0 items-center text-slate-300 transition group-hover:text-slate-400"
            >
              <GripVertical class="h-3.5 w-3.5" />
            </span>

            <span
              aria-hidden="true"
              class="w-1 shrink-0 rounded-full {theme
                ? getThemeColorOption(theme.color).swatchClass
                : 'bg-slate-200'}"
              title={theme?.name}
            ></span>

            <span class="mt-0.5 shrink-0" aria-hidden="true">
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

            <div class="min-w-0 flex-1">
              <div class="truncate text-xs font-medium leading-tight text-slate-800">
                {title}
              </div>
              <div class="mt-0.5 flex flex-wrap items-center gap-1.5">
                <span class="text-[10px] font-medium text-slate-400">
                  {targetBadgeLabel(item)}
                </span>
                {#if theme}
                  <span
                    class="rounded px-1 py-0.5 text-[10px] font-medium leading-none {getThemeColorOption(
                      theme.color
                    ).badgeBgClass} {getThemeColorOption(theme.color).badgeTextClass}"
                  >
                    {theme.name}
                  </span>
                {/if}
              </div>
            </div>

            <button
              type="button"
              aria-label="Add {title} to Unscheduled Tray"
              title="Add to Unscheduled Tray"
              disabled={addingKey === itemKey}
              onclick={() => void handleQuickAddToTray(item)}
              class="flex h-6 shrink-0 items-center gap-0.5 self-center rounded-md border border-slate-200 bg-slate-50 px-1.5 text-[10px] font-semibold text-slate-600 transition hover:border-amber-300 hover:bg-amber-50 hover:text-amber-800 disabled:opacity-50"
            >
              <Plus class="h-3 w-3" />
              <span>Tray</span>
            </button>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</aside>
