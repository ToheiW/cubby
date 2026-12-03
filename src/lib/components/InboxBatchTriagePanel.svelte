<script lang="ts">
  import { Check, CheckSquare, FolderInput, Plus, Send, Trash2, X } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type { AssetGroup, InboxItem, LessonSummary } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    items: InboxItem[];
  }

  let { items }: Props = $props();

  const vaultStore = useVaultStore();

  const NEW_GROUP_SENTINEL = '__new__';

  let selectedThemeIds = $state<string[]>([]);
  let selectedTagNames = $state<string[]>([]);
  let newTagInput = $state('');
  let selectedLessonId = $state('');
  let selectedGroupChoice = $state('');
  let newGroupTitle = $state('');

  let availableLessons = $state<LessonSummary[]>([]);
  let availableGroups = $state<AssetGroup[]>([]);

  let lastVaultGeneration = $state<number>(-1);

  const isAddingToExistingGroup = $derived(
    selectedGroupChoice !== '' && selectedGroupChoice !== NEW_GROUP_SENTINEL
  );
  const isCreatingNewGroup = $derived(selectedGroupChoice === NEW_GROUP_SENTINEL);
  const existingGroupId = $derived(isAddingToExistingGroup ? selectedGroupChoice : null);
  const trimmedNewGroupTitle = $derived(isCreatingNewGroup ? newGroupTitle.trim() : '');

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
    if (vaultStore.isTriagingInbox || items.length === 0) {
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

  // Reset staged batch form fields on Vault switch
  $effect(() => {
    const currentGen = vaultStore.vaultGeneration;
    if (currentGen === lastVaultGeneration) {
      return;
    }
    lastVaultGeneration = currentGen;
    selectedThemeIds = [];
    selectedTagNames = [];
    newTagInput = '';
    selectedLessonId = '';
    selectedGroupChoice = '';
    newGroupTitle = '';
  });

  // Load Lessons and Asset Groups for optional pickers whenever Vault or counts change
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
    }
    newTagInput = '';
  }

  function handleNewTagKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.metaKey && !event.ctrlKey) {
      event.preventDefault();
      addInlineTag();
    }
  }

  async function handleBatchFile() {
    if (!canFile) {
      return;
    }
    await vaultStore.fileInboxItems({
      relativePaths: items.map((item) => item.relativePath),
      themeIds: isAddingToExistingGroup ? [] : selectedThemeIds,
      tagNames: isAddingToExistingGroup ? [] : selectedTagNames,
      lessonId: selectedLessonId || undefined,
      groupId: existingGroupId ?? undefined,
      createGroupTitle: isCreatingNewGroup ? trimmedNewGroupTitle : undefined,
      allowUnassigned: false,
    });
  }

  async function handleBatchMoveToUnassigned() {
    if (vaultStore.isTriagingInbox || items.length === 0) {
      return;
    }
    await vaultStore.fileInboxItems({
      relativePaths: items.map((item) => item.relativePath),
      themeIds: [],
      tagNames: [],
      allowUnassigned: true,
    });
  }

  async function handleBatchTrash() {
    if (vaultStore.isTriagingInbox || items.length === 0) {
      return;
    }
    await vaultStore.trashInboxItems(items.map((item) => item.relativePath));
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      if (canFile) {
        event.preventDefault();
        void handleBatchFile();
      }
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<section
  data-testid="inbox-batch-triage-panel"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[#f5f6f8]"
>
  <!-- Batch header -->
  <div
    class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 bg-white px-6 py-4"
  >
    <div class="flex items-center gap-2.5">
      <span
        class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
      >
        <CheckSquare class="h-4 w-4" />
      </span>
      <div>
        <h2 class="text-sm font-semibold text-slate-900">
          {items.length} {items.length === 1 ? 'item' : 'items'} selected
        </h2>
        <p class="text-xs text-slate-500">
          File, group, link to a Lesson, move to Unassigned, or trash all selected files at once.
        </p>
      </div>
    </div>

    <button
      type="button"
      onclick={() => vaultStore.clearInboxSelection()}
      class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
    >
      <X class="h-3.5 w-3.5 text-slate-400" />
      <span>Clear selection</span>
    </button>
  </div>

  <!-- Main scrollable batch workspace -->
  <div class="min-h-0 flex-1 overflow-y-auto p-6">
    <div class="mx-auto flex max-w-3xl flex-col gap-5">
      <!-- Compact summary of checked filenames -->
      <div class="rounded-xl border border-slate-200 bg-white p-4 shadow-2xs">
        <div class="mb-2 text-[11px] font-semibold uppercase tracking-wide text-slate-500">
          Selected files
        </div>
        <ul class="flex max-h-40 flex-wrap gap-1.5 overflow-y-auto">
          {#each items as item (item.relativePath)}
            <li
              class="inline-flex max-w-full items-center gap-1.5 rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-xs text-slate-700"
            >
              <span class="truncate font-medium" title={item.relativePath}>{item.filename}</span>
              {#if item.subfolder}
                <span class="truncate text-[11px] text-slate-400">({item.subfolder})</span>
              {/if}
              <button
                type="button"
                aria-label="Remove {item.filename} from selection"
                onclick={() => vaultStore.toggleInboxItemSelected(item.relativePath)}
                class="rounded p-0.5 text-slate-400 transition hover:bg-slate-200 hover:text-slate-700"
              >
                <X class="h-3 w-3" />
              </button>
            </li>
          {/each}
        </ul>
      </div>

      <!-- Bulk classification & destination controls -->
      <div class="flex flex-col gap-4 rounded-xl border border-slate-200 bg-white p-5 shadow-2xs">
        <!-- Themes & Tags -->
        <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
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
              <div class="flex flex-wrap gap-1.5" role="group" aria-label="Batch triage Themes">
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
            <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Batch triage Tags">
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

        <!-- Asset Group & Lesson selectors -->
        <div class="grid grid-cols-1 gap-3 border-t border-slate-100 pt-4 md:grid-cols-2">
          <div class="flex flex-col gap-2">
            <label for="batch-inbox-group-select" class="text-xs font-medium text-slate-600">
              Group into Asset Group
            </label>
            <select
              id="batch-inbox-group-select"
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
            <label for="batch-inbox-lesson-select" class="text-xs font-medium text-slate-600">
              Link to Lesson
            </label>
            <select
              id="batch-inbox-lesson-select"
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
      </div>
    </div>
  </div>

  <!-- Bottom action bar -->
  <div
    class="shrink-0 border-t border-slate-200 bg-white px-6 py-4 shadow-[0_-2px_10px_rgba(15,23,42,0.04)]"
  >
    <div class="mx-auto flex max-w-3xl flex-wrap items-center justify-end gap-2">
      <button
        type="button"
        disabled={vaultStore.isTriagingInbox || items.length === 0}
        onclick={() => void handleBatchTrash()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-white px-3 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 disabled:cursor-not-allowed disabled:opacity-50"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>Trash</span>
      </button>

      <button
        type="button"
        disabled={vaultStore.isTriagingInbox || items.length === 0}
        onclick={() => void handleBatchMoveToUnassigned()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50"
      >
        <FolderInput class="h-3.5 w-3.5 text-slate-400" />
        <span>Move to Unassigned</span>
      </button>

      <button
        type="button"
        disabled={!canFile}
        onclick={() => void handleBatchFile()}
        class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-emerald-700 disabled:cursor-not-allowed disabled:bg-slate-200 disabled:text-slate-400"
      >
        <Send class="h-3.5 w-3.5" />
        <span>File {items.length} {items.length === 1 ? 'item' : 'items'}</span>
        <kbd
          class="ml-0.5 rounded bg-black/15 px-1 py-0.5 text-[10px] font-medium text-white/90"
        >
          ⌘↵
        </kbd>
      </button>
    </div>
  </div>
</section>
