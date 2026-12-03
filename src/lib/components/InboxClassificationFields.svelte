<script module lang="ts">
  export const NEW_GROUP_SENTINEL = '__new__';
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Check, Plus } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type { AssetGroup, LessonSummary } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    mode: 'single' | 'batch';
    selectedThemeIds: string[];
    selectedTagNames: string[];
    selectedLessonId: string;
    selectedGroupChoice: string;
    newGroupTitle: string;
    resetKey?: string;
    onSelectionChange?: (themeIds: string[], tagNames: string[]) => void;
    leadingFields?: Snippet;
  }

  let {
    mode,
    selectedThemeIds = $bindable<string[]>([]),
    selectedTagNames = $bindable<string[]>([]),
    selectedLessonId = $bindable(''),
    selectedGroupChoice = $bindable(''),
    newGroupTitle = $bindable(''),
    resetKey = '',
    onSelectionChange,
    leadingFields,
  }: Props = $props();

  const vaultStore = useVaultStore();

  let newTagInput = $state('');
  let availableLessons = $state<LessonSummary[]>([]);
  let availableGroups = $state<AssetGroup[]>([]);
  let lastResetSignature = $state('');

  const isAddingToExistingGroup = $derived(
    selectedGroupChoice !== '' && selectedGroupChoice !== NEW_GROUP_SENTINEL
  );
  const isCreatingNewGroup = $derived(selectedGroupChoice === NEW_GROUP_SENTINEL);

  const themesAriaLabel = $derived(mode === 'batch' ? 'Batch triage Themes' : 'Triage Themes');
  const tagsAriaLabel = $derived(mode === 'batch' ? 'Batch triage Tags' : 'Triage Tags');
  const lessonSelectId = $derived(
    mode === 'batch' ? 'batch-inbox-lesson-select' : 'inbox-lesson-select'
  );
  const groupSelectId = $derived(
    mode === 'batch' ? 'batch-inbox-group-select' : 'inbox-group-select'
  );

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

  // Clear pending inline tag draft when the active item or Vault changes
  $effect(() => {
    const signature = `${vaultStore.vaultGeneration}:${resetKey}`;
    if (signature === lastResetSignature) {
      return;
    }
    lastResetSignature = signature;
    newTagInput = '';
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
    onSelectionChange?.(selectedThemeIds, selectedTagNames);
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
    onSelectionChange?.(selectedThemeIds, selectedTagNames);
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
      onSelectionChange?.(selectedThemeIds, selectedTagNames);
    }
    newTagInput = '';
  }

  function handleNewTagKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.metaKey && !event.ctrlKey) {
      event.preventDefault();
      addInlineTag();
    }
  }
</script>

<!-- Themes & Tags chips -->
<div class="grid grid-cols-1 {mode === 'batch' ? 'gap-4' : 'gap-3'} md:grid-cols-2">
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
      <div class="flex flex-wrap gap-1.5" role="group" aria-label={themesAriaLabel}>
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
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label={tagsAriaLabel}>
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

<!-- Destination selectors (Lesson & Asset Group) -->
{#if mode === 'single'}
  <div class="grid grid-cols-1 gap-2.5 md:grid-cols-2">
    <div class="flex flex-col gap-2">
      {@render leadingFields?.()}
    </div>

    <div class="flex flex-col gap-2">
      <div class="flex items-center gap-2">
        <label for={lessonSelectId} class="w-20 shrink-0 text-xs font-medium text-slate-600">
          Lesson
        </label>
        <select
          id={lessonSelectId}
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
        <label for={groupSelectId} class="w-20 shrink-0 text-xs font-medium text-slate-600">
          Asset Group
        </label>
        <select
          id={groupSelectId}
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
{:else}
  <div class="grid grid-cols-1 gap-3 border-t border-slate-100 pt-4 md:grid-cols-2">
    <div class="flex flex-col gap-2">
      <label for={groupSelectId} class="text-xs font-medium text-slate-600">
        Group into Asset Group
      </label>
      <select
        id={groupSelectId}
        aria-label="Asset Group"
        bind:value={selectedGroupChoice}
        class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-emerald-400 focus:outline-none"
      >
        <option value="">Standalone (no group)</option>
        <option value={NEW_GROUP_SENTINEL}>+ Create new Asset Group…</option>
        {#each availableGroups as group (group.id)}
          <option value={group.id}>{group.title}</option>
        {/each}
      </select>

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

    <div class="flex flex-col gap-2">
      <label for={lessonSelectId} class="text-xs font-medium text-slate-600">
        Link to Lesson
      </label>
      <select
        id={lessonSelectId}
        aria-label="Link to Lesson"
        bind:value={selectedLessonId}
        class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-emerald-400 focus:outline-none"
      >
        <option value="">None</option>
        {#each availableLessons as lesson (lesson.id)}
          <option value={lesson.id}>{lesson.title}</option>
        {/each}
      </select>
    </div>
  </div>
{/if}
