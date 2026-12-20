<script lang="ts">
  import {
    ChevronDown,
    ChevronRight,
    File,
    FileAudio,
    FileSpreadsheet,
    FileText,
    Folder,
    Image,
  } from 'lucide-svelte';
  import { isTextInputElement } from '$lib/commands/shortcuts';
  import { useInboxStore } from '$lib/context/appContext';
  import type { AssetKind, InboxItem } from '$lib/types';
  import { formatBytes } from '$lib/utils/format';

  const inbox = useInboxStore();

  let collapsedFolders = $state<Record<string, boolean>>({});

  interface InboxFolderGroup {
    key: string;
    subfolder: string | null;
    items: InboxItem[];
  }

  const groups = $derived.by((): InboxFolderGroup[] => {
    const map = new Map<string, InboxFolderGroup>();
    for (const item of inbox.filteredItems) {
      const key = item.subfolder ?? '__root__';
      let group = map.get(key);
      if (!group) {
        group = { key, subfolder: item.subfolder, items: [] };
        map.set(key, group);
      }
      group.items.push(item);
    }
    return Array.from(map.values());
  });

  const visibleItems = $derived.by(() => {
    const result: InboxItem[] = [];
    for (const group of groups) {
      if (group.subfolder !== null && collapsedFolders[group.key]) {
        continue;
      }
      result.push(...group.items);
    }
    return result;
  });

  function toggleFolder(key: string) {
    collapsedFolders = {
      ...collapsedFolders,
      [key]: !collapsedFolders[key],
    };
  }

  function areAllGroupItemsSelected(items: InboxItem[]): boolean {
    return (
      items.length > 0 && items.every((item) => inbox.isItemSelected(item.relativePath))
    );
  }

  function toggleGroupSelection(items: InboxItem[]) {
    inbox.toggleFolderSelected(items.map((item) => item.relativePath));
  }

  function stepInboxSelection(direction: 1 | -1) {
    if (visibleItems.length === 0) {
      return;
    }
    const activePath = inbox.activeItem?.relativePath ?? null;
    const currentIndex = activePath
      ? visibleItems.findIndex((item) => item.relativePath === activePath)
      : -1;

    let nextIndex: number;
    if (direction === 1) {
      nextIndex = currentIndex < 0 ? 0 : Math.min(visibleItems.length - 1, currentIndex + 1);
    } else {
      nextIndex = currentIndex <= 0 ? 0 : currentIndex - 1;
    }
    const target = visibleItems[nextIndex];
    if (target) {
      inbox.selectItem(target.relativePath);
    }
  }

  function handleQueueKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) {
      return;
    }
    if (event.key === 'ArrowDown' || (event.key === 'j' && !event.shiftKey)) {
      if (visibleItems.length === 0) return;
      event.preventDefault();
      stepInboxSelection(1);
    } else if (event.key === 'ArrowUp' || (event.key === 'k' && !event.shiftKey)) {
      if (visibleItems.length === 0) return;
      event.preventDefault();
      stepInboxSelection(-1);
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      event.isComposing ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      event.shiftKey
    ) {
      return;
    }
    if (event.key !== 'j' && event.key !== 'k') {
      return;
    }
    if (
      isTextInputElement(event.target) ||
      isTextInputElement(typeof document !== 'undefined' ? document.activeElement : null)
    ) {
      return;
    }
    if (
      typeof document !== 'undefined' &&
      document.querySelector('[role="dialog"], [role="alertdialog"], [role="menu"]') !== null
    ) {
      return;
    }
    if (visibleItems.length === 0) {
      return;
    }
    event.preventDefault();
    stepInboxSelection(event.key === 'j' ? 1 : -1);
  }

  function kindIconColor(kind: AssetKind): string {
    switch (kind) {
      case 'pdf':
        return 'text-rose-500';
      case 'image':
        return 'text-emerald-500';
      case 'audio':
        return 'text-violet-500';
      case 'office':
        return 'text-sky-600';
      default:
        return 'text-slate-400';
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
  data-testid="inbox-queue"
  aria-label="Inbox queue"
  tabindex="0"
  onkeydown={handleQueueKeydown}
  class="flex w-72 shrink-0 flex-col overflow-y-auto border-r border-slate-200 bg-white focus:outline-none lg:w-80"
>
  <div class="divide-y divide-slate-100">
    {#each groups as group (group.key)}
      {@const isCollapsed = group.subfolder !== null && Boolean(collapsedFolders[group.key])}
      {@const allSelected = areAllGroupItemsSelected(group.items)}
      {@const regionLabel = group.subfolder ?? 'Inbox root'}
      <section aria-label={regionLabel} class="py-1">
        {#if group.subfolder !== null}
          <div class="flex items-center justify-between gap-1 px-2 py-1">
            <button
              type="button"
              aria-expanded={!isCollapsed}
              onclick={() => toggleFolder(group.key)}
              class="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-md px-1 py-0.5 text-left text-xs font-semibold text-slate-600 transition hover:bg-slate-50 hover:text-slate-900"
            >
              <span class="flex min-w-0 items-center gap-1.5">
                {#if isCollapsed}
                  <ChevronRight class="h-3.5 w-3.5 shrink-0 text-slate-400" />
                {:else}
                  <ChevronDown class="h-3.5 w-3.5 shrink-0 text-slate-400" />
                {/if}
                <Folder class="h-3.5 w-3.5 shrink-0 text-amber-500" />
                <span class="truncate" title={group.subfolder}>{group.subfolder}</span>
              </span>
              <span
                class="shrink-0 rounded-full bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold text-slate-500"
              >
                {group.items.length}
              </span>
            </button>
            <button
              type="button"
              onclick={() => toggleGroupSelection(group.items)}
              class="shrink-0 rounded px-1.5 py-0.5 text-[11px] font-medium transition {allSelected
                ? 'bg-emerald-50 text-emerald-700 hover:bg-emerald-100'
                : 'text-slate-500 hover:bg-slate-100 hover:text-slate-800'}"
            >
              {allSelected ? 'Deselect' : 'Select all'}
            </button>
          </div>
        {:else}
          <div class="flex items-center justify-between gap-1 px-3 py-1">
            <span class="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wide text-slate-400">
              <span>Inbox root</span>
              <span
                class="rounded-full bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold text-slate-500"
              >
                {group.items.length}
              </span>
            </span>
            <button
              type="button"
              onclick={() => toggleGroupSelection(group.items)}
              class="shrink-0 rounded px-1.5 py-0.5 text-[11px] font-medium transition {allSelected
                ? 'bg-emerald-50 text-emerald-700 hover:bg-emerald-100'
                : 'text-slate-500 hover:bg-slate-100 hover:text-slate-800'}"
            >
              {allSelected ? 'Deselect' : 'Select all'}
            </button>
          </div>
        {/if}

        {#if !isCollapsed}
          <ul class="space-y-0.5 px-1.5 py-0.5">
            {#each group.items as item (item.relativePath)}
              {@const isActive =
                inbox.selectedItems.length === 0 &&
                inbox.activeItem?.relativePath === item.relativePath}
              {@const isSelected = inbox.isItemSelected(item.relativePath)}
              <li
                class="flex items-center gap-1 rounded-lg pl-2 {isSelected
                  ? 'bg-emerald-50/80 ring-1 ring-emerald-200'
                  : isActive
                    ? 'bg-emerald-50 ring-1 ring-emerald-200'
                    : 'hover:bg-slate-50'}"
              >
                <input
                  type="checkbox"
                  aria-label="Select {item.filename}"
                  checked={isSelected}
                  onchange={() => inbox.toggleItemSelected(item.relativePath)}
                  class="h-3.5 w-3.5 shrink-0 cursor-pointer rounded border-slate-300 text-emerald-600 focus:ring-emerald-500"
                />
                <button
                  type="button"
                  aria-current={isActive ? 'true' : undefined}
                  onclick={() => inbox.selectItem(item.relativePath)}
                  class="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-lg px-2 py-2 text-left text-xs {isActive || isSelected
                    ? 'font-semibold text-emerald-950'
                    : 'text-slate-700 hover:text-slate-900'}"
                >
                  <span class="flex min-w-0 items-center gap-2">
                    {#if item.kind === 'pdf'}
                      <FileText class="h-3.5 w-3.5 shrink-0 {kindIconColor(item.kind)}" />
                    {:else if item.kind === 'image'}
                      <Image class="h-3.5 w-3.5 shrink-0 {kindIconColor(item.kind)}" />
                    {:else if item.kind === 'audio'}
                      <FileAudio class="h-3.5 w-3.5 shrink-0 {kindIconColor(item.kind)}" />
                    {:else if item.kind === 'office'}
                      <FileSpreadsheet class="h-3.5 w-3.5 shrink-0 {kindIconColor(item.kind)}" />
                    {:else}
                      <File class="h-3.5 w-3.5 shrink-0 {kindIconColor(item.kind)}" />
                    {/if}
                    <span class="truncate" title={item.filename}>{item.filename}</span>
                  </span>
                  <span class="flex shrink-0 items-center gap-1.5">
                    {#if item.duplicateMatches && item.duplicateMatches.length > 0}
                      <span
                        data-testid="inbox-duplicate-pill"
                        class="rounded-full bg-amber-100 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800"
                      >
                        Duplicate
                      </span>
                    {/if}
                    <span class="text-[11px] font-normal text-slate-400">
                      {formatBytes(item.sizeBytes)}
                    </span>
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
  </div>
</aside>
