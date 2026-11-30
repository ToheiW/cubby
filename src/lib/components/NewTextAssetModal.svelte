<script lang="ts">
  import { untrack } from 'svelte';
  import { Check, Hash, Plus, StickyNote, X } from 'lucide-svelte';
  import type { Asset, CreateTextAssetInput, Tag, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    themes: Theme[];
    allTags: Tag[];
    initialThemeIds: string[];
    initialTagNames: string[];
    lessonId: string | null;
    lessonTitle?: string | null;
    onSubmit: (input: CreateTextAssetInput) => Promise<Asset | null>;
    onClose: () => void;
  }

  let {
    themes,
    allTags,
    initialThemeIds,
    initialTagNames,
    lessonId,
    lessonTitle = null,
    onSubmit,
    onClose,
  }: Props = $props();

  let title = $state('');
  let notesMarkdown = $state('');
  let selectedThemeIds = $state<string[]>(untrack(() => [...initialThemeIds]));
  let selectedTagNames = $state<string[]>(untrack(() => [...initialTagNames]));
  let tagInput = $state('');
  let themePickerOpen = $state(false);
  let isSubmitting = $state(false);
  let validationError = $state<string | null>(null);
  let titleInputEl: HTMLInputElement | null = $state(null);

  $effect(() => {
    titleInputEl?.focus();
  });

  const selectedThemes = $derived.by(() => {
    const byId = new Map(themes.map((t) => [t.id, t]));
    return selectedThemeIds
      .map((id) => byId.get(id))
      .filter((t): t is Theme => t !== undefined);
  });

  const tagSuggestions = $derived.by(() => {
    const query = tagInput.trim().toLowerCase();
    const chosenLower = new Set(selectedTagNames.map((n) => n.toLowerCase()));
    return allTags
      .filter((t) => !chosenLower.has(t.name.toLowerCase()))
      .filter((t) => (query.length === 0 ? true : t.name.toLowerCase().includes(query)))
      .slice(0, 6);
  });

  function toggleTheme(themeId: string) {
    if (selectedThemeIds.includes(themeId)) {
      selectedThemeIds = selectedThemeIds.filter((id) => id !== themeId);
    } else {
      selectedThemeIds = [...selectedThemeIds, themeId];
    }
  }

  function addTagName(rawName: string) {
    const trimmed = rawName.trim();
    if (!trimmed) {
      return;
    }
    const lower = trimmed.toLowerCase();
    if (!selectedTagNames.some((n) => n.toLowerCase() === lower)) {
      selectedTagNames = [...selectedTagNames, trimmed];
    }
    tagInput = '';
  }

  function removeTagName(name: string) {
    selectedTagNames = selectedTagNames.filter((n) => n !== name);
  }

  function handleTagKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' || event.key === ',') {
      event.preventDefault();
      addTagName(tagInput);
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    }
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const trimmedTitle = title.trim();
    if (!trimmedTitle) {
      validationError = 'Please enter a title for this Text Asset.';
      return;
    }
    if (tagInput.trim().length > 0) {
      addTagName(tagInput);
    }
    validationError = null;
    isSubmitting = true;
    try {
      const created = await onSubmit({
        title: trimmedTitle,
        notesMarkdown,
        themeIds: selectedThemeIds,
        tagNames: selectedTagNames,
        lessonId,
      });
      if (created) {
        onClose();
      }
    } finally {
      isSubmitting = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs"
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
    aria-label="New Text Asset"
    class="flex max-h-[90vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <header class="flex items-center justify-between gap-3 border-b border-slate-200 px-5 py-4">
      <div class="flex items-center gap-2.5">
        <span
          class="flex h-8 w-8 items-center justify-center rounded-xl bg-amber-50 text-amber-600 ring-1 ring-amber-200/70"
        >
          <StickyNote class="h-4 w-4" />
        </span>
        <div>
          <h2 class="text-sm font-semibold text-slate-900">New Text Asset</h2>
          <p class="text-xs text-slate-500">
            {#if lessonTitle}
              Will be linked to <span class="font-medium text-slate-700">{lessonTitle}</span>
            {:else}
              Capture a reusable physical game or activity idea
            {/if}
          </p>
        </div>
      </div>

      <button
        type="button"
        aria-label="Close modal"
        onclick={onClose}
        class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <form onsubmit={handleSubmit} class="flex flex-1 flex-col overflow-y-auto p-5">
      <div class="space-y-4">
        {#if validationError}
          <p role="alert" class="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700">
            {validationError}
          </p>
        {/if}

        <div>
          <label for="new-text-asset-title" class="block text-xs font-semibold text-slate-700">
            Title
          </label>
          <input
            bind:this={titleInputEl}
            id="new-text-asset-title"
            type="text"
            aria-label="Asset title"
            placeholder="e.g. Christmas Freeze Dance"
            bind:value={title}
            class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3.5 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-slate-400 focus:outline-none"
          />
        </div>

        <div>
          <label for="new-text-asset-notes" class="block text-xs font-semibold text-slate-700">
            Notes &amp; Instructions (Markdown)
          </label>
          <textarea
            id="new-text-asset-notes"
            aria-label="Notes & Instructions"
            rows="5"
            placeholder="Write game rules, setup reminders, or classroom instructions…"
            bind:value={notesMarkdown}
            class="mt-1.5 w-full resize-y rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-sm leading-relaxed text-slate-800 placeholder:text-slate-400 focus:border-slate-400 focus:outline-none"
          ></textarea>
        </div>

        <!-- Themes -->
        <div>
          <span class="block text-xs font-semibold text-slate-700">Themes</span>
          <div class="mt-1.5 flex flex-wrap items-center gap-1.5">
            {#each selectedThemes as theme (theme.id)}
              {@const colorOption = getThemeColorOption(theme.color)}
              <span
                class="inline-flex items-center gap-1 rounded-full py-1 pl-2.5 pr-1.5 text-xs font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
              >
                <ThemeIcon icon={theme.icon} class="h-3 w-3 shrink-0" />
                <span>{theme.name}</span>
                <button
                  type="button"
                  aria-label="Remove Theme {theme.name}"
                  onclick={() => toggleTheme(theme.id)}
                  class="rounded-full p-0.5 transition hover:bg-black/10"
                >
                  <X class="h-3 w-3" />
                </button>
              </span>
            {/each}

            <div class="relative">
              <button
                type="button"
                aria-haspopup="menu"
                aria-expanded={themePickerOpen}
                onclick={() => (themePickerOpen = !themePickerOpen)}
                class="inline-flex items-center gap-1 rounded-full border border-dashed border-slate-300 px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-900"
              >
                <Plus class="h-3 w-3" />
                <span>Add Theme</span>
              </button>

              {#if themePickerOpen}
                <div
                  role="menu"
                  aria-label="Select Themes"
                  class="absolute left-0 top-full z-20 mt-1.5 w-52 rounded-xl border border-slate-200 bg-white p-1.5 shadow-lg"
                >
                  {#if themes.length === 0}
                    <p class="px-2.5 py-2 text-xs text-slate-400">No Themes yet.</p>
                  {:else}
                    {#each themes as theme (theme.id)}
                      {@const isSelected = selectedThemeIds.includes(theme.id)}
                      {@const colorOption = getThemeColorOption(theme.color)}
                      <button
                        type="button"
                        role="menuitemcheckbox"
                        aria-checked={isSelected}
                        onclick={() => toggleTheme(theme.id)}
                        class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs font-medium transition hover:bg-slate-100"
                      >
                        <span class="flex min-w-0 items-center gap-2">
                          <ThemeIcon
                            icon={theme.icon}
                            class="h-3.5 w-3.5 shrink-0 {colorOption.iconClass}"
                          />
                          <span class="truncate text-slate-800">{theme.name}</span>
                        </span>
                        {#if isSelected}
                          <Check class="h-3.5 w-3.5 shrink-0 text-emerald-600" />
                        {/if}
                      </button>
                    {/each}
                  {/if}
                </div>
              {/if}
            </div>
          </div>
        </div>

        <!-- Tags -->
        <div>
          <span class="block text-xs font-semibold text-slate-700">Tags</span>
          <div class="mt-1.5 flex flex-wrap items-center gap-1.5">
            {#each selectedTagNames as tagName (tagName)}
              <span
                class="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-slate-50 py-0.5 pl-2 pr-1 text-xs font-medium text-slate-700"
              >
                <Hash class="h-3 w-3 text-slate-400" />
                <span>{tagName}</span>
                <button
                  type="button"
                  aria-label="Remove Tag {tagName}"
                  onclick={() => removeTagName(tagName)}
                  class="rounded p-0.5 text-slate-400 hover:bg-slate-200 hover:text-slate-700"
                >
                  <X class="h-3 w-3" />
                </button>
              </span>
            {/each}

            <input
              type="text"
              placeholder="Add tag… (Enter)"
              bind:value={tagInput}
              onkeydown={handleTagKeydown}
              class="min-w-[130px] flex-1 rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs text-slate-800 placeholder:text-slate-400 focus:border-slate-400 focus:bg-white focus:outline-none"
            />
          </div>

          {#if tagSuggestions.length > 0 && tagInput.trim().length > 0}
            <div class="mt-1.5 flex flex-wrap gap-1">
              {#each tagSuggestions as suggestion (suggestion.id)}
                <button
                  type="button"
                  onclick={() => addTagName(suggestion.name)}
                  class="inline-flex items-center gap-0.5 rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-slate-300 hover:bg-slate-50"
                >
                  <Hash class="h-2.5 w-2.5 text-slate-400" />
                  <span>{suggestion.name}</span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      </div>

      <footer class="mt-6 flex items-center justify-end gap-2 border-t border-slate-100 pt-4">
        <button
          type="button"
          onclick={onClose}
          class="rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isSubmitting || title.trim().length === 0}
          class="rounded-lg bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-50"
        >
          {isSubmitting ? 'Creating…' : 'Create Text Asset'}
        </button>
      </footer>
    </form>
  </div>
</div>
