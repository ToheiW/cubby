<script lang="ts">
  import { untrack } from 'svelte';
  import { StickyNote, X } from 'lucide-svelte';
  import type { Asset, CreateTextAssetInput, Tag, Theme } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import TagPicker from './TagPicker.svelte';
  import ThemePicker from './ThemePicker.svelte';

  interface Props {
    themes: Theme[];
    allTags: Tag[];
    initialThemeIds: string[];
    initialTagNames: string[];
    lessonId: string | null;
    lessonTitle?: string | null;
    groupId?: string | null;
    groupTitle?: string | null;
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
    groupId = null,
    groupTitle = null,
    onSubmit,
    onClose,
  }: Props = $props();

  let title = $state('');
  let notesMarkdown = $state('');
  let selectedThemeIds = $state<string[]>(untrack(() => [...initialThemeIds]));
  let selectedTagNames = $state<string[]>(untrack(() => [...initialTagNames]));
  let tagInput = $state('');
  let isSubmitting = $state(false);
  let validationError = $state<string | null>(null);
  let titleInputEl: HTMLInputElement | null = $state(null);

  $effect(() => {
    titleInputEl?.focus();
  });

  const selectedTagItems = $derived(selectedTagNames.map((name) => ({ id: name, name })));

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
        themeIds: groupId ? [] : selectedThemeIds,
        tagNames: groupId ? [] : selectedTagNames,
        lessonId,
        groupId,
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
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      onClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-label="New Text Asset"
    class="lv-modal-enter flex max-h-[90vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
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
            {#if groupTitle}
              Will be added to <span class="font-medium text-slate-700">{groupTitle}</span>
            {:else if lessonTitle}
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
            data-autofocus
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

        {#if groupId}
          <p class="rounded-xl border border-indigo-100 bg-indigo-50/60 px-3.5 py-2.5 text-xs text-indigo-800">
            Themes and Tags are managed on this Asset Group.
          </p>
        {:else}
          <!-- Themes -->
          <ThemePicker
            {themes}
            {selectedThemeIds}
            onChange={(nextThemeIds) => {
              selectedThemeIds = nextThemeIds;
            }}
            label="Themes"
            labelLayout="stacked"
            menuLabel="Select Themes"
            emptyMessage="No Themes yet."
          />

          <!-- Tags -->
          <TagPicker
            selectedTags={selectedTagItems}
            {allTags}
            bind:inputValue={tagInput}
            commitOnComma
            label="Tags"
            labelLayout="stacked"
            placeholder="Add tag… (Enter)"
            onAddTag={addTagName}
            onRemoveTag={removeTagName}
          />
        {/if}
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
