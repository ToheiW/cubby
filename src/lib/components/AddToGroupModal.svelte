<script lang="ts">
  import { Layers, Search, X } from 'lucide-svelte';
  import type { AssetGroup, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    selectedCount: number;
    groups: AssetGroup[];
    themes: Theme[];
    isSubmitting?: boolean;
    onSelectGroup: (groupId: string) => void | Promise<void>;
    onClose: () => void;
  }

  let {
    selectedCount,
    groups,
    themes,
    isSubmitting = false,
    onSelectGroup,
    onClose,
  }: Props = $props();

  let query = $state('');

  const themeById = $derived(new Map(themes.map((t) => [t.id, t])));

  const filteredGroups = $derived.by(() => {
    const trimmed = query.trim().toLowerCase();
    if (!trimmed) {
      return groups;
    }
    return groups.filter((group) => {
      if (group.title.toLowerCase().includes(trimmed)) {
        return true;
      }
      if (group.tags.some((tag) => tag.name.toLowerCase().includes(trimmed))) {
        return true;
      }
      return group.themeIds.some((tid) =>
        themeById.get(tid)?.name.toLowerCase().includes(trimmed)
      );
    });
  });

  function getGroupThemes(group: AssetGroup): Theme[] {
    return group.themeIds
      .map((id) => themeById.get(id))
      .filter((t): t is Theme => t !== undefined);
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      onClose();
    }
  }}
>
  <div
    role="dialog"
    aria-modal="true"
    aria-label="Add to Group"
    class="lv-modal-enter flex max-h-[80vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <div class="flex items-center justify-between border-b border-slate-200 px-5 py-4">
      <div>
        <h2 class="text-base font-semibold text-slate-900">Add to Group</h2>
        <p class="mt-0.5 text-xs text-slate-500">
          Move {selectedCount} selected {selectedCount === 1 ? 'Asset' : 'Assets'} into an existing
          Asset Group.
        </p>
      </div>
      <button
        type="button"
        aria-label="Close dialog"
        onclick={onClose}
        class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <div class="border-b border-slate-100 px-5 py-3">
      <div class="relative flex items-center">
        <Search class="pointer-events-none absolute left-3 h-4 w-4 text-slate-400" />
        <input
          type="search"
          aria-label="Search Asset Groups"
          placeholder="Search Asset Groups by title, Theme, or Tag…"
          bind:value={query}
          class="w-full rounded-xl border border-slate-200 bg-slate-50 py-2 pl-9 pr-3 text-sm text-slate-900 placeholder:text-slate-400 transition focus:border-slate-400 focus:bg-white focus:outline-none"
        />
      </div>
    </div>

    <div class="flex-1 overflow-y-auto p-3">
      {#if filteredGroups.length === 0}
        <div class="flex flex-col items-center justify-center py-10 text-center">
          <Layers class="h-7 w-7 text-slate-300" />
          <p class="mt-2 text-sm font-medium text-slate-700">
            {groups.length === 0 ? 'No Asset Groups in this Vault yet' : 'No matching Asset Groups'}
          </p>
          <p class="mt-1 text-xs text-slate-500">
            {groups.length === 0
              ? 'Use New Group or select 2+ Assets and click Group to create one.'
              : 'Try a different search keyword.'}
          </p>
        </div>
      {:else}
        <ul class="space-y-1.5">
          {#each filteredGroups as group (group.id)}
            {@const groupThemes = getGroupThemes(group)}
            <li>
              <button
                type="button"
                disabled={isSubmitting}
                onclick={() => void onSelectGroup(group.id)}
                class="flex w-full items-center justify-between gap-3 rounded-xl border border-slate-200/80 bg-white px-3.5 py-2.5 text-left transition hover:border-indigo-300 hover:bg-indigo-50/40 disabled:opacity-60"
              >
                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-2">
                    <span class="truncate text-sm font-semibold text-slate-900">{group.title}</span>
                    <span
                      class="shrink-0 rounded-full bg-indigo-50 px-2 py-0.5 text-[10px] font-semibold text-indigo-700"
                    >
                      {group.assets.length} {group.assets.length === 1 ? 'item' : 'items'}
                    </span>
                  </div>
                  {#if groupThemes.length > 0}
                    <div class="mt-1 flex flex-wrap gap-1">
                      {#each groupThemes as theme (theme.id)}
                        {@const colorOption = getThemeColorOption(theme.color)}
                        <span
                          class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                        >
                          <ThemeIcon icon={theme.icon} class="h-2.5 w-2.5 shrink-0" />
                          <span>{theme.name}</span>
                        </span>
                      {/each}
                    </div>
                  {:else}
                    <div class="mt-1 text-[11px] text-slate-400">No Theme</div>
                  {/if}
                </div>
                <span class="shrink-0 text-xs font-semibold text-indigo-700">Add</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>

    <div class="flex justify-end border-t border-slate-100 bg-slate-50/70 px-5 py-3">
      <button
        type="button"
        onclick={onClose}
        class="rounded-xl border border-slate-200 bg-white px-4 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
      >
        Cancel
      </button>
    </div>
  </div>
</div>
