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
  import { useVaultStore } from '$lib/context/appContext';
  import type { AssetKind, InboxItem } from '$lib/types';
  import { formatBytes } from '$lib/utils/format';

  const vaultStore = useVaultStore();

  let collapsedFolders = $state<Record<string, boolean>>({});

  interface InboxFolderGroup {
    key: string;
    subfolder: string | null;
    items: InboxItem[];
  }

  const groups = $derived.by((): InboxFolderGroup[] => {
    const map = new Map<string, InboxFolderGroup>();
    for (const item of vaultStore.filteredInboxItems) {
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

  function handleQueueKeydown(event: KeyboardEvent) {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') {
      return;
    }
    if (visibleItems.length === 0) {
      return;
    }
    event.preventDefault();
    const activePath = vaultStore.activeInboxItem?.relativePath ?? null;
    const currentIndex = activePath
      ? visibleItems.findIndex((item) => item.relativePath === activePath)
      : -1;

    let nextIndex: number;
    if (event.key === 'ArrowDown') {
      nextIndex = currentIndex < 0 ? 0 : Math.min(visibleItems.length - 1, currentIndex + 1);
    } else {
      nextIndex = currentIndex <= 0 ? 0 : currentIndex - 1;
    }
    const target = visibleItems[nextIndex];
    if (target) {
      vaultStore.selectInboxItem(target.relativePath);
    }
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
      <section class="py-1">
        {#if group.subfolder !== null}
          <button
            type="button"
            aria-expanded={!isCollapsed}
            onclick={() => toggleFolder(group.key)}
            class="flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left text-xs font-semibold text-slate-600 transition hover:bg-slate-50 hover:text-slate-900"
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
        {/if}

        {#if !isCollapsed}
          <ul class="space-y-0.5 px-1.5 py-0.5">
            {#each group.items as item (item.relativePath)}
              {@const isActive = vaultStore.activeInboxItem?.relativePath === item.relativePath}
              <li>
                <button
                  type="button"
                  aria-current={isActive ? 'true' : undefined}
                  onclick={() => vaultStore.selectInboxItem(item.relativePath)}
                  class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-xs transition {isActive
                    ? 'bg-emerald-50 font-semibold text-emerald-950 ring-1 ring-emerald-200'
                    : 'text-slate-700 hover:bg-slate-50 hover:text-slate-900'}"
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
                  <span class="shrink-0 text-[11px] font-normal text-slate-400">
                    {formatBytes(item.sizeBytes)}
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
