<script lang="ts">
  import {
    BookOpen,
    Eye,
    File,
    FileAudio,
    FileText,
    GripVertical,
    Image,
    Layers,
    Library,
    Plus,
    Search,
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
  import { focusTrap } from '$lib/utils/focusTrap';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import { portalPopover } from '$lib/utils/popoverPosition';
  import type { TimetableDndController } from '$lib/utils/timetableDnd.svelte';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';
  import type { TimetableSlotOption } from './TimetableItemChip.svelte';

  interface Props {
    themes: Theme[];
    tags: Tag[];
    themesById: ReadonlyMap<string, Theme>;
    dnd: TimetableDndController;
    refreshKey?: unknown;
    availableSlots?: TimetableSlotOption[];
    scheduledDaysByItemKey?: ReadonlyMap<string, string[]>;
    queryLibraryItems: (input: TimetableLibraryInput) => Promise<TimetableItemTarget[]>;
    onInspectItem?: (target: TimetableItemTarget) => void;
    onAddToUnscheduledTray: (itemKind: TimetableItemKind, itemId: string) => Promise<void>;
    onAddToSlot?: (
      weekRowId: string,
      weekday: number,
      itemKind: TimetableItemKind,
      itemId: string
    ) => Promise<void>;
    onClose: () => void;
  }

  let {
    themes,
    tags,
    themesById,
    dnd,
    refreshKey,
    availableSlots = [],
    scheduledDaysByItemKey = new Map<string, string[]>(),
    queryLibraryItems,
    onInspectItem,
    onAddToUnscheduledTray,
    onAddToSlot,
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
  let searchInputEl: HTMLInputElement | null = $state(null);
  let items = $state<TimetableItemTarget[]>([]);
  let isLoading = $state(true);
  let loadError = $state<string | null>(null);
  let addingKey = $state<string | null>(null);
  let openScheduleKey = $state<string | null>(null);
  let querySeq = 0;

  const slotsByDay = $derived.by(() => {
    const groups: Array<{
      weekday: number;
      dayLongLabel: string;
      slots: TimetableSlotOption[];
    }> = [];
    const byWeekday = new Map<number, TimetableSlotOption[]>();
    for (const slot of availableSlots) {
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

    openScheduleKey = null;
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
          loadError = err instanceof Error ? err.message : 'Unable to load Vault items.';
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

  async function handleScheduleToSlot(
    item: TimetableItemTarget,
    weekRowId: string,
    weekday: number
  ) {
    if (!onAddToSlot) {
      return;
    }
    const id = targetId(item);
    const key = `${item.itemKind}:${id}`;
    openScheduleKey = null;
    if (addingKey === key) {
      return;
    }
    addingKey = key;
    try {
      await onAddToSlot(weekRowId, weekday, item.itemKind, id);
    } finally {
      if (addingKey === key) {
        addingKey = null;
      }
    }
  }

  function handleSearchKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && searchQuery.length > 0) {
      event.preventDefault();
      event.stopPropagation();
      searchQuery = '';
    }
  }

  function handleDrawerKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && openScheduleKey === null) {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
  id="timetable-vault-drawer"
  aria-label="Timetable Vault"
  data-testid="timetable-library-drawer"
  onkeydown={handleDrawerKeydown}
  class="absolute inset-y-0 right-0 z-30 flex w-80 max-w-[min(20rem,calc(100%-1rem))] shrink-0 flex-col border-l border-slate-200 bg-white shadow-xl @[1140px]/timetable:static @[1140px]/timetable:z-auto @[1140px]/timetable:max-w-none @[1140px]/timetable:border-l @[1140px]/timetable:shadow-none"
>
  <!-- Drawer header -->
  <div class="flex items-center justify-between gap-2 border-b border-slate-200 px-4 py-3">
    <div class="flex items-center gap-2">
      <Library class="h-4 w-4 text-slate-500" aria-hidden="true" />
      <h2 class="text-xs font-semibold text-slate-900">Vault</h2>
      <span
        class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-semibold tabular-nums text-slate-600"
      >
        {items.length}
      </span>
    </div>
    <button
      type="button"
      aria-label="Close Vault drawer"
      onclick={onClose}
      class="rounded-md p-1 text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
    >
      <X class="h-4 w-4" />
    </button>
  </div>

  <!-- Search & filters -->
  <div class="space-y-2.5 border-b border-slate-200 bg-slate-50/60 px-4 py-3">
    <div class="relative">
      <Search
        class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500"
        aria-hidden="true"
      />
      <input
        bind:this={searchInputEl}
        type="search"
        aria-label="Search Vault"
        placeholder="Search Lessons, Assets, Asset Groups…"
        bind:value={searchQuery}
        onkeydown={handleSearchKeydown}
        class="w-full rounded-lg border border-slate-200 bg-white py-1.5 pl-8 text-xs text-slate-800 placeholder:text-slate-500 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/40 [&::-webkit-search-cancel-button]:appearance-none {searchQuery.trim().length > 0
          ? 'pr-8'
          : 'pr-2.5'}"
      />
      {#if searchQuery.trim().length > 0}
        <button
          type="button"
          aria-label="Clear Vault search"
          title="Clear search"
          onclick={() => {
            searchQuery = '';
            searchInputEl?.focus();
          }}
          class="absolute right-1 top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <X class="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      {/if}
    </div>

    <!-- Item type pills -->
    <div class="flex flex-wrap items-center gap-1" role="group" aria-label="Filter Vault item type">
      {#each KIND_TABS as tab (tab.label)}
        <button
          type="button"
          aria-pressed={selectedKind === tab.value}
          onclick={() => (selectedKind = tab.value)}
          class="rounded-md px-2 py-1 text-[11px] font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {selectedKind === tab.value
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
        class="w-full truncate rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-[11px] font-medium text-slate-700 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
      >
        <option value="">All Themes</option>
        {#each themes as theme (theme.id)}
          <option value={theme.id}>{theme.name}</option>
        {/each}
      </select>

      <select
        aria-label="Filter by Tag"
        bind:value={selectedTagId}
        class="w-full truncate rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-[11px] font-medium text-slate-700 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/40"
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
          class="rounded text-[11px] font-medium text-slate-500 transition hover:text-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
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
      <div class="py-8 text-center text-xs text-slate-500">Loading Vault…</div>
    {:else if items.length === 0}
      <div class="py-8 text-center text-xs text-slate-500">
        No matching Lessons, Assets, or Asset Groups.
      </div>
    {:else}
      <p class="mb-2 px-1 text-xs text-slate-600">
        Drag any item onto a Slot or the Unscheduled Tray.
      </p>
      <div role="list" class="space-y-1.5">
        {#each items as item (`${item.itemKind}:${targetId(item)}`)}
          {@const id = targetId(item)}
          {@const title = targetTitle(item)}
          {@const theme = targetPrimaryTheme(item)}
          {@const officeMeta = item.itemKind === 'asset' ? getOfficeFormatMeta(item.asset) : null}
          {@const itemKey = `${item.itemKind}:${id}`}
          {@const scheduledDays = scheduledDaysByItemKey.get(itemKey) ?? []}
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
            class="group flex cursor-grab items-stretch gap-1.5 rounded-xl border border-slate-200/90 bg-white py-2 pl-1.5 pr-2 shadow-2xs transition-colors hover:border-slate-300 hover:bg-slate-50/70 active:cursor-grabbing"
          >
            <span
              aria-hidden="true"
              class="flex shrink-0 items-center text-slate-500 transition group-hover:text-slate-700"
            >
              <GripVertical class="h-3.5 w-3.5" />
            </span>

            <span
              aria-hidden="true"
              class="w-1 shrink-0 rounded-full {theme
                ? getThemeColorOption(theme.color).swatchClass
                : 'bg-slate-300'}"
              title={theme?.name}
            ></span>

            <span class="mt-0.5 shrink-0" aria-hidden="true">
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

            <div class="min-w-0 flex-1">
              <div
                class="truncate text-xs font-medium leading-tight text-slate-800"
                {title}
              >
                {title}
              </div>
              <div class="mt-0.5 flex flex-wrap items-center gap-1.5">
                <span class="text-[11px] font-medium text-slate-500">
                  {targetBadgeLabel(item)}
                </span>
                {#if theme}
                  <span
                    class="truncate rounded px-1 py-0.5 text-[11px] font-medium leading-none {getThemeColorOption(
                      theme.color
                    ).badgeBgClass} {getThemeColorOption(theme.color).badgeTextClass}"
                    title={theme.name}
                  >
                    {theme.name}
                  </span>
                {/if}
                {#if scheduledDays.length > 0}
                  <span
                    data-testid="drawer-scheduled-badge"
                    class="inline-flex items-center rounded border border-emerald-200/80 bg-emerald-50 px-1.5 py-0.5 text-[11px] font-medium leading-none text-emerald-800"
                    title="In week: {scheduledDays.join(', ')}"
                  >
                    In week · {scheduledDays.join(', ')}
                  </span>
                {/if}
              </div>
            </div>

            <div class="flex shrink-0 items-center gap-1 self-center">
              {#if onInspectItem}
                <button
                  type="button"
                  aria-label="Preview {title}"
                  title="Inspect {title}"
                  onclick={() => onInspectItem(item)}
                  class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-slate-200 bg-white text-slate-500 transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                >
                  <Eye class="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              {/if}
              {#if onAddToSlot && slotsByDay.length > 0}
                <button
                  type="button"
                  aria-label="Schedule {title} into a Slot"
                  aria-haspopup="menu"
                  aria-expanded={openScheduleKey === itemKey}
                  data-popover-trigger="drawer-schedule:{item.itemKind}:{id}"
                  title="Schedule into a Slot"
                  disabled={addingKey === itemKey}
                  onclick={() => {
                    openScheduleKey = openScheduleKey === itemKey ? null : itemKey;
                  }}
                  class="flex h-6 shrink-0 items-center rounded-md border border-slate-200 bg-white px-1.5 text-[11px] font-semibold text-slate-600 transition hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
                >
                  Schedule…
                </button>
              {/if}

              <button
                type="button"
                aria-label="Add {title} to Unscheduled Tray"
                title="Add to Unscheduled Tray"
                disabled={addingKey === itemKey}
                onclick={() => void handleQuickAddToTray(item)}
                class="flex h-6 shrink-0 items-center gap-0.5 rounded-md border border-slate-200 bg-slate-50 px-1.5 text-[11px] font-semibold text-slate-600 transition hover:border-slate-300 hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-50"
              >
                <Plus class="h-3 w-3" />
                <span>Tray</span>
              </button>
            </div>

            {#if openScheduleKey === itemKey && onAddToSlot && slotsByDay.length > 0}
              <div
                use:portalPopover={{
                  triggerKey: `drawer-schedule:${item.itemKind}:${id}`,
                  preferAlignRight: true,
                }}
                use:popoverDismiss={{
                  onClose: () => {
                    if (openScheduleKey === itemKey) {
                      openScheduleKey = null;
                    }
                  },
                  triggerKey: `drawer-schedule:${item.itemKind}:${id}`,
                  stopEscapePropagation: true,
                }}
                use:focusTrap={{ trap: false }}
                role="menu"
                aria-label="Schedule {title} into a Slot"
                data-testid="drawer-schedule-menu"
                class="lv-popover-enter origin-top-right fixed z-50 max-h-64 w-60 overflow-y-auto rounded-xl border border-slate-200 bg-white p-1.5 shadow-xl ring-1 ring-slate-900/5"
              >
                {#each slotsByDay as group (group.weekday)}
                  <div
                    class="px-2 pb-0.5 pt-1.5 text-[11px] font-semibold uppercase tracking-wide text-slate-600 first:pt-0.5"
                  >
                    {group.dayLongLabel}
                  </div>
                  {#each group.slots as slotOpt (`${slotOpt.weekRowId}:${slotOpt.weekday}`)}
                    <button
                      type="button"
                      role="menuitem"
                      aria-label="Schedule into {slotOpt.dayLongLabel} {slotOpt.timeLabel} {slotOpt.slotLabel}"
                      onclick={() =>
                        void handleScheduleToSlot(item, slotOpt.weekRowId, slotOpt.weekday)}
                      class="flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs text-slate-700 transition hover:bg-emerald-50 hover:text-emerald-900 focus-visible:bg-emerald-50 focus-visible:text-emerald-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                    >
                      <span class="truncate font-medium">{slotOpt.slotLabel}</span>
                      <span class="shrink-0 tabular-nums text-[11px] text-slate-500">
                        {slotOpt.timeLabel}
                      </span>
                    </button>
                  {/each}
                {/each}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>
</aside>
