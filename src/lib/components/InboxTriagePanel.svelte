<script lang="ts">
  import { Check, FolderInput, Plus, Send, Trash2 } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type { AssetGroup, InboxItem, LessonSummary } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    item: InboxItem;
  }

  let { item }: Props = $props();

  const vaultStore = useVaultStore();

  const NEW_GROUP_SENTINEL = '__new__';

  let title = $state('');
  let notesMarkdown = $state('');
  let selectedThemeIds = $state<string[]>([]);
  let selectedTagNames = $state<string[]>([]);
  let newTagInput = $state('');
  let selectedLessonId = $state('');
  let selectedGroupChoice = $state('');
  let newGroupTitle = $state('');

  let availableLessons = $state<LessonSummary[]>([]);
  let availableGroups = $state<AssetGroup[]>([]);

  let lastItemPath = $state<string | null>(null);
  let lastVaultGeneration = $state<number>(-1);

  const isAddingToExistingGroup = $derived(
    selectedGroupChoice !== '' && selectedGroupChoice !== NEW_GROUP_SENTINEL
  );
  const isCreatingNewGroup = $derived(selectedGroupChoice === NEW_GROUP_SENTINEL);
  const existingGroupId = $derived(isAddingToExistingGroup ? selectedGroupChoice : null);
  const trimmedNewGroupTitle = $derived(isCreatingNewGroup ? newGroupTitle.trim() : '');

  // Merge existing Vault tags with any newly staged tag names (preserving case-insensitive uniqueness)
  const allTagOptions = $derived.by(() => {
    const names: string[] = [];
    const seen = new Set<string>();
    for (const tag of vaultStore.tags) {
      const key = tag.name.toLowerCase();
      if (!seen.has(key)) {
        seen.add(key);
        names.push(tag.name);
      }
    }
    for (const staged of selectedTagNames) {
      const key = staged.toLowerCase();
      if (!seen.has(key)) {
        seen.add(key);
        names.push(staged);
      }
    }
    return names;
  });

  const canFile = $derived.by(() => {
    if (vaultStore.isTriagingInbox) {
      return false;
    }
    if (isCreatingNewGroup) {
      return trimmedNewGroupTitle.length > 0;
    }
    if (existingGroupId !== null) {
      return true;
    }
    return (
      selectedThemeIds.length > 0 ||
      selectedTagNames.length > 0 ||
      selectedLessonId !== ''
    );
  });

  // Reset form fields when active Inbox item or Vault changes
  $effect(() => {
    const currentPath = item.relativePath;
    const currentGen = vaultStore.vaultGeneration;
    if (currentPath === lastItemPath && currentGen === lastVaultGeneration) {
      return;
    }

    lastItemPath = currentPath;
    lastVaultGeneration = currentGen;

    title = item.titleSuggestion;
    notesMarkdown = '';
    newTagInput = '';
    selectedLessonId = '';
    selectedGroupChoice = '';
    newGroupTitle = '';

    if (vaultStore.inboxKeepSelectionForNext) {
      const validThemeIds = new Set(vaultStore.themes.map((t) => t.id));
      selectedThemeIds = vaultStore.inboxStickyThemeIds.filter((id) => validThemeIds.has(id));
      selectedTagNames = [...vaultStore.inboxStickyTagNames];
    } else {
      selectedThemeIds = [];
      selectedTagNames = [];
    }
  });

  // Load all Lessons and Asset Groups for optional pickers whenever Vault or counts change
  $effect(() => {
    const _gen = vaultStore.vaultGeneration;
    const _assetCount = vaultStore.activeVault?.assetCount ?? 0;
    const _lessonCount = vaultStore.activeVault?.lessonCount ?? 0;
    void _gen;
    void _assetCount;
    void _lessonCount;

    let cancelled = false;
    void Promise.all([
      vaultStore.listAllLessons(),
      vaultStore.listAllAssetGroups(),
    ]).then(([lessons, groups]) => {
      if (!cancelled) {
        availableLessons = lessons;
        availableGroups = groups;
      }
    });

    return () => {
      cancelled = true;
    };
  });

  function toggleTheme(themeId: string) {
    if (isAddingToExistingGroup) {
      return;
    }
    if (selectedThemeIds.includes(themeId)) {
      selectedThemeIds = selectedThemeIds.filter((id) => id !== themeId);
    } else {
      selectedThemeIds = [...selectedThemeIds, themeId];
    }
    if (vaultStore.inboxKeepSelectionForNext) {
      vaultStore.saveInboxStickySelection(selectedThemeIds, selectedTagNames);
    }
  }

  function isTagSelected(tagName: string): boolean {
    const lower = tagName.toLowerCase();
    return selectedTagNames.some((t) => t.toLowerCase() === lower);
  }

  function toggleTag(tagName: string) {
    if (isAddingToExistingGroup) {
      return;
    }
    const lower = tagName.toLowerCase();
    if (isTagSelected(tagName)) {
      selectedTagNames = selectedTagNames.filter((t) => t.toLowerCase() !== lower);
    } else {
      selectedTagNames = [...selectedTagNames, tagName];
    }
    if (vaultStore.inboxKeepSelectionForNext) {
      vaultStore.saveInboxStickySelection(selectedThemeIds, selectedTagNames);
    }
  }

  function addInlineTag() {
    if (isAddingToExistingGroup) {
      return;
    }
    const trimmed = newTagInput.trim();
    if (!trimmed) {
      return;
    }
    const existingVaultTag = vaultStore.tags.find(
      (t) => t.name.toLowerCase() === trimmed.toLowerCase()
    );
    const canonicalName = existingVaultTag ? existingVaultTag.name : trimmed;
    if (!isTagSelected(canonicalName)) {
      selectedTagNames = [...selectedTagNames, canonicalName];
      if (vaultStore.inboxKeepSelectionForNext) {
        vaultStore.saveInboxStickySelection(selectedThemeIds, selectedTagNames);
      }
    }
    newTagInput = '';
  }

  function handleNewTagKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.metaKey && !event.ctrlKey) {
      event.preventDefault();
      addInlineTag();
    }
  }

  function handleKeepSelectionToggle(event: Event) {
    const checked = (event.currentTarget as HTMLInputElement).checked;
    vaultStore.setInboxKeepSelectionForNext(checked);
    if (checked) {
      vaultStore.saveInboxStickySelection(selectedThemeIds, selectedTagNames);
    }
  }

  async function handleFileAndNext() {
    if (!canFile) {
      return;
    }
    if (vaultStore.inboxKeepSelectionForNext && !isAddingToExistingGroup) {
      vaultStore.saveInboxStickySelection(selectedThemeIds, selectedTagNames);
    }

    const trimmedTitle = title.trim();
    await vaultStore.fileInboxItems({
      relativePaths: [item.relativePath],
      title: trimmedTitle.length > 0 ? trimmedTitle : undefined,
      notesMarkdown: notesMarkdown.length > 0 ? notesMarkdown : undefined,
      themeIds: isAddingToExistingGroup ? [] : selectedThemeIds,
      tagNames: isAddingToExistingGroup ? [] : selectedTagNames,
      lessonId: selectedLessonId || undefined,
      groupId: existingGroupId ?? undefined,
      createGroupTitle: isCreatingNewGroup ? trimmedNewGroupTitle : undefined,
      allowUnassigned: false,
    });
  }

  async function handleMoveToUnassigned() {
    if (vaultStore.isTriagingInbox) {
      return;
    }
    const trimmedTitle = title.trim();
    await vaultStore.fileInboxItems({
      relativePaths: [item.relativePath],
      title: trimmedTitle.length > 0 ? trimmedTitle : undefined,
      notesMarkdown: notesMarkdown.length > 0 ? notesMarkdown : undefined,
      themeIds: [],
      tagNames: [],
      allowUnassigned: true,
    });
  }

  async function handleTrash() {
    if (vaultStore.isTriagingInbox) {
      return;
    }
    await vaultStore.trashInboxItems([item.relativePath]);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      if (canFile) {
        event.preventDefault();
        void handleFileAndNext();
      }
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  data-testid="inbox-triage-panel"
  class="shrink-0 border-t border-slate-200 bg-white px-6 py-4 shadow-[0_-2px_10px_rgba(15,23,42,0.04)]"
>
  <div class="mx-auto flex max-w-4xl flex-col gap-3">
    <!-- Themes & Tags chips -->
    <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
      <div>
        <div class="mb-1.5 flex items-center justify-between">
          <span class="text-[11px] font-semibold uppercase tracking-wide text-slate-500">
            Themes
          </span>
          {#if isAddingToExistingGroup}
            <span class="text-[11px] text-amber-600">Owned by selected Asset Group</span>
          {/if}
        </div>
        {#if vaultStore.themes.length === 0}
          <p class="text-xs text-slate-400">No Themes created yet.</p>
        {:else}
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Triage Themes">
            {#each vaultStore.themes as theme (theme.id)}
              {@const active = selectedThemeIds.includes(theme.id)}
              {@const palette = getThemeColorOption(theme.color)}
              <button
                type="button"
                aria-pressed={active}
                disabled={isAddingToExistingGroup}
                onclick={() => toggleTheme(theme.id)}
                class="inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium transition disabled:cursor-not-allowed disabled:opacity-45 {active
                  ? `${palette.badgeBgClass} border-emerald-400 ${palette.badgeTextClass} ring-1 ring-emerald-500/30`
                  : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
              >
                <ThemeIcon icon={theme.icon} class="h-3.5 w-3.5" />
                <span>{theme.name}</span>
                {#if active}
                  <Check class="h-3 w-3" />
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <div>
        <div class="mb-1.5 flex items-center justify-between">
          <span class="text-[11px] font-semibold uppercase tracking-wide text-slate-500">
            Tags
          </span>
          {#if isAddingToExistingGroup}
            <span class="text-[11px] text-amber-600">Owned by selected Asset Group</span>
          {/if}
        </div>
        <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Triage Tags">
          {#each allTagOptions as tagName (tagName.toLowerCase())}
            {@const active = isTagSelected(tagName)}
            <button
              type="button"
              aria-pressed={active}
              disabled={isAddingToExistingGroup}
              onclick={() => toggleTag(tagName)}
              class="inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs font-medium transition disabled:cursor-not-allowed disabled:opacity-45 {active
                ? 'border-emerald-300 bg-emerald-50 text-emerald-800'
                : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
            >
              <span>{tagName}</span>
              {#if active}
                <Check class="h-3 w-3" />
              {/if}
            </button>
          {/each}

          <div class="inline-flex items-center gap-1">
            <input
              type="text"
              aria-label="New tag name"
              placeholder="New tag…"
              disabled={isAddingToExistingGroup}
              bind:value={newTagInput}
              onkeydown={handleNewTagKeydown}
              class="w-28 rounded-full border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs text-slate-800 placeholder:text-slate-400 focus:border-emerald-400 focus:bg-white focus:outline-none disabled:opacity-45"
            />
            <button
              type="button"
              aria-label="Add tag"
              disabled={isAddingToExistingGroup || newTagInput.trim().length === 0}
              onclick={addInlineTag}
              class="inline-flex items-center gap-0.5 rounded-full border border-slate-200 bg-white px-2 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-40"
            >
              <Plus class="h-3 w-3" />
              <span>Add</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Optional title, notes, Lesson & Asset Group selectors -->
    <div class="grid grid-cols-1 gap-2.5 md:grid-cols-2">
      <div class="flex flex-col gap-2">
        <input
          type="text"
          aria-label="Asset title"
          placeholder="Asset title…"
          bind:value={title}
          class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-400 focus:outline-none"
        />
        <textarea
          aria-label="Asset notes"
          rows="1"
          placeholder="Optional notes…"
          bind:value={notesMarkdown}
          class="w-full resize-none rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-400 focus:outline-none"
        ></textarea>
      </div>

      <div class="flex flex-col gap-2">
        <div class="flex items-center gap-2">
          <label for="inbox-lesson-select" class="w-20 shrink-0 text-xs font-medium text-slate-600">
            Lesson
          </label>
          <select
            id="inbox-lesson-select"
            aria-label="Link to Lesson"
            bind:value={selectedLessonId}
            class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-emerald-400 focus:outline-none"
          >
            <option value="">None</option>
            {#each availableLessons as lesson (lesson.id)}
              <option value={lesson.id}>{lesson.title}</option>
            {/each}
          </select>
        </div>

        <div class="flex items-center gap-2">
          <label for="inbox-group-select" class="w-20 shrink-0 text-xs font-medium text-slate-600">
            Asset Group
          </label>
          <select
            id="inbox-group-select"
            aria-label="Asset Group"
            bind:value={selectedGroupChoice}
            class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-emerald-400 focus:outline-none"
          >
            <option value="">Standalone (no group)</option>
            <option value={NEW_GROUP_SENTINEL}>+ Create new Asset Group…</option>
            {#each availableGroups as group (group.id)}
              <option value={group.id}>{group.title}</option>
            {/each}
          </select>
        </div>

        {#if isCreatingNewGroup}
          <input
            type="text"
            aria-label="New Asset Group title"
            placeholder="New Asset Group title…"
            bind:value={newGroupTitle}
            class="w-full rounded-lg border border-emerald-300 bg-emerald-50/40 px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-500 focus:bg-white focus:outline-none"
          />
        {/if}
      </div>
    </div>

    <!-- Bottom action bar -->
    <div class="flex flex-wrap items-center justify-between gap-3 border-t border-slate-100 pt-2.5">
      <label class="inline-flex cursor-pointer items-center gap-2 text-xs text-slate-600">
        <input
          type="checkbox"
          checked={vaultStore.inboxKeepSelectionForNext}
          onchange={handleKeepSelectionToggle}
          class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-500"
        />
        <span>Keep selection for next</span>
      </label>

      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          disabled={vaultStore.isTriagingInbox}
          onclick={() => void handleTrash()}
          class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-white px-3 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <Trash2 class="h-3.5 w-3.5" />
          <span>Trash</span>
        </button>

        <button
          type="button"
          disabled={vaultStore.isTriagingInbox}
          onclick={() => void handleMoveToUnassigned()}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <FolderInput class="h-3.5 w-3.5 text-slate-400" />
          <span>Move to Unassigned</span>
        </button>

        <button
          type="button"
          disabled={!canFile}
          onclick={() => void handleFileAndNext()}
          class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-emerald-700 disabled:cursor-not-allowed disabled:bg-slate-200 disabled:text-slate-400"
        >
          <Send class="h-3.5 w-3.5" />
          <span>File & Next</span>
          <kbd
            class="ml-0.5 rounded bg-black/15 px-1 py-0.5 text-[10px] font-medium text-white/90"
          >
            ⌘↵
          </kbd>
        </button>
      </div>
    </div>
  </div>
</div>
