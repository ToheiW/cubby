<script lang="ts">
  import { Check, ChevronDown, Hash, Search, X } from 'lucide-svelte';
  import type { Tag } from '$lib/types';
  import { popoverDismiss, type PopoverDismissReason } from '$lib/utils/popoverDismiss';

  interface Props {
    tags: Tag[];
    selectedTagIds: string[];
    menuLabel?: string;
    closeOnSelect?: boolean;
    onToggleTag: (tagId: string) => void | Promise<void>;
  }

  let {
    tags,
    selectedTagIds,
    menuLabel = 'Asset Tags',
    closeOnSelect = false,
    onToggleTag,
  }: Props = $props();

  const uid = $props.id();
  const triggerKey = `tag-filter-${uid}`;
  let isOpen = $state(false);
  let tagQuery = $state('');
  let triggerEl: HTMLButtonElement | null = $state(null);
  let searchInputEl: HTMLInputElement | null = $state(null);

  const shouldRender = $derived(tags.length > 0 || selectedTagIds.length > 0);
  const selectedCount = $derived(selectedTagIds.length);
  const filteredTags = $derived.by(() => {
    const query = tagQuery.trim().toLowerCase();
    if (!query) {
      return tags;
    }
    return tags.filter((tag) => tag.name.toLowerCase().includes(query));
  });

  $effect(() => {
    if (isOpen) {
      queueMicrotask(() => {
        searchInputEl?.focus();
      });
    } else {
      tagQuery = '';
    }
  });

  function handleDismiss(reason: PopoverDismissReason) {
    isOpen = false;
    tagQuery = '';
    if (reason === 'escape') {
      triggerEl?.focus();
    }
  }

  function handleToggle(tagId: string) {
    void onToggleTag(tagId);
    if (closeOnSelect) {
      isOpen = false;
      tagQuery = '';
      triggerEl?.focus();
    }
  }
</script>

{#if shouldRender}
  <div class="relative inline-flex shrink-0">
    <button
      bind:this={triggerEl}
      type="button"
      data-popover-trigger={triggerKey}
      aria-haspopup="menu"
      aria-expanded={isOpen}
      onclick={() => (isOpen = !isOpen)}
      class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition {selectedCount >
      0
        ? 'border-amber-300 bg-amber-50 text-amber-900 shadow-2xs hover:border-amber-400'
        : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
    >
      <Hash class="h-3 w-3 shrink-0 {selectedCount > 0 ? 'text-amber-600' : 'text-slate-400'}" />
      <span>Tags</span>
      {#if selectedCount > 0}
        <span
          data-testid="tag-filter-count"
          class="inline-flex min-w-[16px] items-center justify-center rounded-full bg-amber-500 px-1 text-[10px] font-bold text-white"
        >
          {selectedCount}
        </span>
      {/if}
      <ChevronDown class="h-3.5 w-3.5 {selectedCount > 0 ? 'text-amber-700' : 'text-slate-400'}" />
    </button>

    {#if isOpen}
      <div
        use:popoverDismiss={{
          onClose: handleDismiss,
          triggerKey,
          stopEscapePropagation: true,
        }}
        class="lv-popover-enter origin-top-left absolute left-0 top-full z-30 mt-1.5 w-60 rounded-xl border border-slate-200 bg-white p-2 shadow-lg ring-1 ring-slate-900/5"
      >
        <div class="relative mb-1.5 flex items-center">
          <Search
            class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-slate-400"
            aria-hidden="true"
          />
          <input
            bind:this={searchInputEl}
            type="search"
            aria-label="Filter tags"
            placeholder="Filter tags…"
            bind:value={tagQuery}
            class="w-full rounded-lg border border-slate-200 bg-slate-50 py-1 pl-8 pr-6 text-xs text-slate-900 placeholder:text-slate-400 transition focus:border-slate-400 focus:bg-white focus:outline-none"
          />
          {#if tagQuery.length > 0}
            <button
              type="button"
              aria-label="Clear tag filter search"
              onclick={() => {
                tagQuery = '';
                searchInputEl?.focus();
              }}
              class="absolute right-1.5 rounded p-0.5 text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700"
            >
              <X class="h-3 w-3" />
            </button>
          {/if}
        </div>

        <div role="menu" aria-label={menuLabel} class="max-h-56 overflow-y-auto">
          {#if filteredTags.length === 0}
            <p class="px-2.5 py-2 text-xs text-slate-400">No matching Tags</p>
          {:else}
            {#each filteredTags as tag (tag.id)}
              {@const isSelected = selectedTagIds.includes(tag.id)}
              <button
                type="button"
                role="menuitemcheckbox"
                aria-checked={isSelected}
                onclick={() => handleToggle(tag.id)}
                class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition {isSelected
                  ? 'bg-amber-50 font-semibold text-amber-950'
                  : 'font-medium text-slate-700 hover:bg-slate-50 hover:text-slate-900'}"
              >
                <span class="flex min-w-0 items-center gap-1.5">
                  <Hash
                    class="h-3 w-3 shrink-0 {isSelected ? 'text-amber-500' : 'text-slate-400'}"
                  />
                  <span class="truncate">{tag.name}</span>
                </span>
                {#if isSelected}
                  <Check class="h-3.5 w-3.5 shrink-0 text-amber-600" aria-hidden="true" />
                {/if}
              </button>
            {/each}
          {/if}
        </div>
      </div>
    {/if}
  </div>
{/if}
