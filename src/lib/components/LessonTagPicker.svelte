<script lang="ts">
  import { Hash, Plus, X } from 'lucide-svelte';
  import type { Tag } from '$lib/types';

  interface Props {
    attachedTags: Tag[];
    allTags: Tag[];
    onAttachTag: (name: string) => Promise<void> | void;
    onDetachTag: (tagId: string) => Promise<void> | void;
  }

  let { attachedTags, allTags, onAttachTag, onDetachTag }: Props = $props();

  let inputValue = $state('');
  let isOpen = $state(false);
  let highlightedIndex = $state(-1);

  const attachedIds = $derived(new Set(attachedTags.map((tag) => tag.id)));
  const trimmedQuery = $derived(inputValue.trim());

  const suggestions = $derived.by(() => {
    const query = trimmedQuery.toLowerCase();
    return allTags.filter((tag) => {
      if (attachedIds.has(tag.id)) {
        return false;
      }
      if (!query) {
        return true;
      }
      return tag.name.toLowerCase().includes(query);
    });
  });

  const hasExactMatchInAllTags = $derived.by(() => {
    if (!trimmedQuery) {
      return false;
    }
    const lower = trimmedQuery.toLowerCase();
    return allTags.some((tag) => tag.name.toLowerCase() === lower);
  });

  const showCreateOption = $derived(trimmedQuery.length > 0 && !hasExactMatchInAllTags);
  const showDropdown = $derived(isOpen && (suggestions.length > 0 || showCreateOption));

  async function commitTag(name: string) {
    const normalized = name.trim();
    if (!normalized) {
      return;
    }
    inputValue = '';
    highlightedIndex = -1;
    isOpen = false;
    await onAttachTag(normalized);
  }

  function handleInput(event: Event) {
    inputValue = (event.currentTarget as HTMLInputElement).value;
    isOpen = true;
    highlightedIndex = -1;
  }

  function handleKeydown(event: KeyboardEvent) {
    const totalItems = suggestions.length + (showCreateOption ? 1 : 0);

    if (event.key === 'ArrowDown') {
      if (totalItems > 0) {
        event.preventDefault();
        isOpen = true;
        highlightedIndex = (highlightedIndex + 1) % totalItems;
      }
      return;
    }

    if (event.key === 'ArrowUp') {
      if (totalItems > 0) {
        event.preventDefault();
        isOpen = true;
        highlightedIndex = highlightedIndex <= 0 ? totalItems - 1 : highlightedIndex - 1;
      }
      return;
    }

    if (event.key === 'Escape') {
      isOpen = false;
      highlightedIndex = -1;
      return;
    }

    if (event.key === 'Enter') {
      event.preventDefault();
      if (highlightedIndex >= 0 && highlightedIndex < suggestions.length) {
        void commitTag(suggestions[highlightedIndex].name);
      } else if (trimmedQuery) {
        void commitTag(trimmedQuery);
      }
    }
  }

  function handleBlur(event: FocusEvent) {
    const current = event.currentTarget as HTMLElement;
    const related = event.relatedTarget as Node | null;
    if (related && current.contains(related)) {
      return;
    }
    isOpen = false;
    highlightedIndex = -1;
  }
</script>

<div class="flex flex-wrap items-center gap-2" onfocusout={handleBlur}>
  <span class="text-xs font-medium text-slate-400">Tags:</span>

  {#each attachedTags as tag (tag.id)}
    <span
      class="inline-flex items-center gap-1 rounded-md border border-amber-200/90 bg-amber-50/90 py-0.5 pl-2 pr-1 text-xs font-medium text-amber-800"
    >
      <Hash class="h-3 w-3 shrink-0 text-amber-500" />
      <span>{tag.name}</span>
      <button
        type="button"
        aria-label="Remove Tag {tag.name}"
        onclick={() => void onDetachTag(tag.id)}
        class="rounded p-0.5 text-amber-600 transition hover:bg-amber-200/60 hover:text-amber-900"
      >
        <X class="h-3 w-3" />
      </button>
    </span>
  {/each}

  <div class="relative">
    <input
      type="text"
      role="combobox"
      aria-label="Add Tag"
      aria-autocomplete="list"
      aria-expanded={showDropdown}
      aria-controls="lesson-tag-suggestions"
      value={inputValue}
      onfocus={() => (isOpen = true)}
      oninput={handleInput}
      onkeydown={handleKeydown}
      placeholder="Add tag…"
      class="w-36 rounded-md border border-dashed border-slate-300 bg-transparent px-2.5 py-0.5 text-xs text-slate-700 placeholder:text-slate-400 transition focus:w-44 focus:border-amber-400 focus:bg-white focus:outline-none focus:ring-2 focus:ring-amber-400/20"
    />

    {#if showDropdown}
      <div
        id="lesson-tag-suggestions"
        role="listbox"
        aria-label="Tag suggestions"
        class="absolute left-0 top-full z-20 mt-1.5 max-h-52 w-56 overflow-y-auto rounded-xl border border-slate-200 bg-white p-1 shadow-lg"
      >
        {#each suggestions as tag, idx (tag.id)}
          <button
            type="button"
            role="option"
            aria-selected={highlightedIndex === idx}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => void commitTag(tag.name)}
            class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium transition {highlightedIndex ===
            idx
              ? 'bg-amber-50 text-amber-900'
              : 'text-slate-700 hover:bg-slate-100'}"
          >
            <Hash class="h-3 w-3 shrink-0 text-amber-500" />
            <span class="truncate">{tag.name}</span>
          </button>
        {/each}

        {#if showCreateOption}
          {@const createIdx = suggestions.length}
          <button
            type="button"
            role="option"
            aria-selected={highlightedIndex === createIdx}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => void commitTag(trimmedQuery)}
            class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium transition {highlightedIndex ===
            createIdx
              ? 'bg-amber-50 text-amber-900'
              : 'text-slate-700 hover:bg-slate-100'}"
          >
            <Plus class="h-3 w-3 shrink-0 text-emerald-600" />
            <span class="truncate">Create "{trimmedQuery}"</span>
          </button>
        {/if}
      </div>
    {/if}
  </div>
</div>
