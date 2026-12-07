<script lang="ts">
  import { Check, Hash, Plus, X } from 'lucide-svelte';
  import type { Tag, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    selectedCount: number;
    selectedGroupCount?: number;
    allTags: Tag[];
    themes: Theme[];
    isSubmitting?: boolean;
    onApply: (tagNames: string[], themeIds: string[]) => void | Promise<void>;
    onClose: () => void;
  }

  let {
    selectedCount,
    selectedGroupCount = 0,
    allTags,
    themes,
    isSubmitting = false,
    onApply,
    onClose,
  }: Props = $props();

  const targetNoun = $derived.by(() => {
    if (selectedGroupCount === 0) {
      return selectedCount === 1 ? 'Asset' : 'Assets';
    }
    if (selectedGroupCount === selectedCount) {
      return selectedCount === 1 ? 'Group' : 'Groups';
    }
    return 'items';
  });

  let tagInput = $state('');
  let pendingTagNames = $state<string[]>([]);
  let selectedThemeIds = $state<string[]>([]);

  const filteredTagSuggestions = $derived.by(() => {
    const trimmed = tagInput.trim().toLowerCase();
    return allTags
      .filter((tag) => {
        if (pendingTagNames.some((n) => n.toLowerCase() === tag.name.toLowerCase())) {
          return false;
        }
        return trimmed.length === 0 || tag.name.toLowerCase().includes(trimmed);
      })
      .slice(0, 8);
  });

  const canSubmit = $derived(
    pendingTagNames.length > 0 || tagInput.trim().length > 0 || selectedThemeIds.length > 0
  );

  function addTagName(raw: string) {
    const trimmed = raw.trim();
    if (!trimmed) {
      return;
    }
    if (!pendingTagNames.some((n) => n.toLowerCase() === trimmed.toLowerCase())) {
      pendingTagNames = [...pendingTagNames, trimmed];
    }
    tagInput = '';
  }

  function removePendingTag(name: string) {
    pendingTagNames = pendingTagNames.filter((n) => n !== name);
  }

  function toggleTheme(themeId: string) {
    if (selectedThemeIds.includes(themeId)) {
      selectedThemeIds = selectedThemeIds.filter((id) => id !== themeId);
    } else {
      selectedThemeIds = [...selectedThemeIds, themeId];
    }
  }

  function handleTagInputKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      addTagName(tagInput);
    }
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const finalTags = [...pendingTagNames];
    const extra = tagInput.trim();
    if (extra && !finalTags.some((n) => n.toLowerCase() === extra.toLowerCase())) {
      finalTags.push(extra);
    }
    if (finalTags.length === 0 && selectedThemeIds.length === 0) {
      return;
    }
    await onApply(finalTags, selectedThemeIds);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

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
    aria-label="Add Tags & Themes"
    class="lv-modal-enter w-full max-w-lg overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <form
      onsubmit={(e) => void handleSubmit(e)}
      class="flex flex-col"
    >
    <div class="flex items-center justify-between border-b border-slate-200 px-5 py-4">
      <div>
        <h2 class="text-base font-semibold text-slate-900">Add Tags &amp; Themes</h2>
        <p class="mt-0.5 text-xs text-slate-500">
          Attach Tags or Themes to all {selectedCount} selected {targetNoun} at once.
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

    <div class="space-y-5 p-5">
      <!-- Tags section -->
      <div>
        <label for="bulk-tag-input" class="block text-xs font-semibold uppercase tracking-wider text-slate-500">
          Add Tags
        </label>
        <div class="mt-2 flex items-center gap-2">
          <input
            id="bulk-tag-input"
            type="text"
            placeholder="Type a Tag name and press Enter…"
            bind:value={tagInput}
            onkeydown={handleTagInputKeydown}
            class="flex-1 rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 transition focus:border-slate-400 focus:bg-white focus:outline-none"
          />
          <button
            type="button"
            disabled={!tagInput.trim()}
            onclick={() => addTagName(tagInput)}
            class="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
          >
            <Plus class="h-3.5 w-3.5" />
            <span>Add</span>
          </button>
        </div>

        {#if pendingTagNames.length > 0}
          <div class="mt-2.5 flex flex-wrap gap-1.5">
            {#each pendingTagNames as name (name)}
              <span
                class="inline-flex items-center gap-1 rounded-md border border-amber-300 bg-amber-50 py-0.5 pl-2 pr-1 text-xs font-medium text-amber-900"
              >
                <Hash class="h-3 w-3 text-amber-500" />
                <span>{name}</span>
                <button
                  type="button"
                  aria-label="Remove Tag {name}"
                  onclick={() => removePendingTag(name)}
                  class="rounded p-0.5 text-amber-700 transition hover:bg-amber-200/70"
                >
                  <X class="h-3 w-3" />
                </button>
              </span>
            {/each}
          </div>
        {/if}

        {#if filteredTagSuggestions.length > 0}
          <div class="mt-2.5">
            <div class="text-[11px] font-medium text-slate-400">Existing Tags</div>
            <div class="mt-1.5 flex flex-wrap gap-1.5">
              {#each filteredTagSuggestions as tag (tag.id)}
                <button
                  type="button"
                  onclick={() => addTagName(tag.name)}
                  class="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-100"
                >
                  <Hash class="h-3 w-3 text-slate-400" />
                  <span>{tag.name}</span>
                </button>
              {/each}
            </div>
          </div>
        {/if}
      </div>

      <!-- Themes section -->
      <div>
        <div class="text-xs font-semibold uppercase tracking-wider text-slate-500">
          Add Themes
        </div>
        {#if themes.length === 0}
          <p class="mt-2 text-xs text-slate-400">No Themes created yet.</p>
        {:else}
          <div class="mt-2 flex flex-wrap gap-2">
            {#each themes as theme (theme.id)}
              {@const isSelected = selectedThemeIds.includes(theme.id)}
              {@const colorOption = getThemeColorOption(theme.color)}
              <button
                type="button"
                aria-pressed={isSelected}
                onclick={() => toggleTheme(theme.id)}
                class="inline-flex items-center gap-1.5 rounded-full border px-3 py-1.5 text-xs font-medium transition {isSelected
                  ? `${colorOption.badgeBgClass} ${colorOption.badgeTextClass} border-current ring-1 ring-current/30`
                  : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
              >
                <ThemeIcon icon={theme.icon} class="h-3.5 w-3.5 shrink-0" />
                <span>{theme.name}</span>
                {#if isSelected}
                  <Check class="h-3.5 w-3.5 shrink-0" />
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>
    </div>

    <div class="flex items-center justify-end gap-2 border-t border-slate-100 bg-slate-50/70 px-5 py-3">
      <button
        type="button"
        onclick={onClose}
        class="rounded-xl border border-slate-200 bg-white px-4 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
      >
        Cancel
      </button>
      <button
        type="submit"
        disabled={!canSubmit || isSubmitting}
        class="rounded-xl bg-slate-900 px-4 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-slate-800 disabled:opacity-50"
      >
        Apply to {selectedCount} {targetNoun}
      </button>
    </div>
    </form>
  </div>
</div>
