<script lang="ts">
  import {
    FolderOpen,
    FolderPlus,
    Hash,
    Inbox,
    LayoutGrid,
    List,
    Package,
    Plus,
    Search,
    StickyNote,
    X,
  } from 'lucide-svelte';
  import {
    useAssetImport,
    useBundleQueue,
    useVaultStore,
  } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import type { InboxFilterKind } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import {
    getActiveScopeLabel,
    getSectionHeading,
    isAssetScopedFilter,
    isLessonScopedFilter,
  } from '$lib/utils/vaultScope';
  import AddFilesSplitButton from './AddFilesSplitButton.svelte';
  import AssetFilterBar from './AssetFilterBar.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  const vaultStore = useVaultStore();
  const bundle = useBundleQueue();
  const assetImport = useAssetImport();
  const shellModals = useShellModals();

  const isInboxView = $derived(!vaultStore.activeLesson && vaultStore.navSelection.kind === 'inbox');
  const isTimetableContext = $derived(vaultStore.navSelection.kind === 'timetable');
  const isTimetableView = $derived(!vaultStore.activeLesson && isTimetableContext);
  const isNonLibraryLessonDetail = $derived(
    Boolean(vaultStore.activeLesson) &&
      (vaultStore.navSelection.kind === 'timetable' || vaultStore.navSelection.kind === 'inbox')
  );
  const INBOX_FILTER_PILLS: Array<{ value: InboxFilterKind; label: string }> = [
    { value: 'all', label: 'All' },
    { value: 'pdf', label: 'PDF' },
    { value: 'office', label: 'Office' },
    { value: 'image', label: 'Image' },
    { value: 'audio', label: 'Audio' },
    { value: 'other', label: 'Other' },
  ];

  const sectionHeading = $derived(
    getSectionHeading(vaultStore.navSelection, vaultStore.activeTheme)
  );
  const trimmedSearch = $derived(vaultStore.searchQuery.trim());
  const hasActiveSearch = $derived(trimmedSearch.length > 0);
  const isScopedFilter = $derived(
    vaultStore.activeTab === 'assets'
      ? isAssetScopedFilter(vaultStore.navSelection, vaultStore.hasActiveAssetFilters)
      : isLessonScopedFilter(vaultStore.navSelection, vaultStore.activeTag)
  );
  const activeScopeLabel = $derived(getActiveScopeLabel(vaultStore));

  function handleSearchInput(event: Event) {
    const value = (event.currentTarget as HTMLInputElement).value;
    void vaultStore.setSearchQuery(value);
  }

  function handleSearchKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && vaultStore.searchQuery.length > 0) {
      event.preventDefault();
      void vaultStore.clearSearch();
    }
  }

  function handleInboxSearchInput(event: Event) {
    const value = (event.currentTarget as HTMLInputElement).value;
    vaultStore.setInboxSearchQuery(value);
  }

  function handleInboxSearchKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && vaultStore.inboxSearchQuery.length > 0) {
      event.preventDefault();
      vaultStore.clearInboxSearch();
    }
  }

  function openNewTextAssetFromAssetsTab() {
    const initialThemeIds =
      vaultStore.navSelection.kind === 'theme' ? [vaultStore.navSelection.themeId] : [];
    const tagNameById = new Map(vaultStore.tags.map((t) => [t.id, t.name]));
    const initialTagNames = vaultStore.assetFilterTagIds
      .map((id) => tagNameById.get(id))
      .filter((name): name is string => Boolean(name));
    shellModals.openNewTextAsset({
      themeIds: initialThemeIds,
      tagNames: initialTagNames,
      lessonId: null,
      lessonTitle: null,
    });
  }
</script>

<!-- Top bar -->
{#if isTimetableView}
  <!-- TimetableWorkspace renders its own dedicated week navigation and controls header -->
{:else if isInboxView}
  <header
    class="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-slate-200 bg-white px-6"
  >
    <div class="flex min-w-0 items-center gap-2.5">
      <span
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
      >
        <Inbox class="h-4 w-4" />
      </span>
      <h1 class="truncate text-base font-semibold tracking-tight text-slate-900">
        {sectionHeading}
      </h1>
      <span class="hidden text-xs text-slate-400 sm:inline">
        {#if vaultStore.hasActiveInboxFilters}
          ({vaultStore.filteredInboxItems.length} of {vaultStore.inboxItems.length})
        {:else}
          ({vaultStore.inboxItems.length} {vaultStore.inboxItems.length === 1 ? 'file' : 'files'})
        {/if}
      </span>
    </div>

    <div class="flex shrink-0 items-center gap-2.5">
      <!-- Inbox search input (filename & subfolder path) -->
      <div class="relative flex w-56 items-center sm:w-72">
        <Search
          class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-slate-400"
          aria-hidden="true"
        />
        <input
          type="search"
          aria-label="Search Inbox"
          placeholder="Search filenames or folders…"
          value={vaultStore.inboxSearchQuery}
          oninput={handleInboxSearchInput}
          onkeydown={handleInboxSearchKeydown}
          class="w-full rounded-lg border border-slate-200 bg-slate-50 py-1.5 pl-8 pr-7 text-xs text-slate-900 placeholder:text-slate-400 transition focus:border-slate-400 focus:bg-white focus:outline-none"
        />
        {#if vaultStore.inboxSearchQuery.length > 0}
          <button
            type="button"
            aria-label="Clear Inbox search"
            title="Clear search"
            onclick={() => vaultStore.clearInboxSearch()}
            class="absolute right-1.5 rounded p-0.5 text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        {/if}
      </div>

      <button
        type="button"
        onclick={() => void vaultStore.openInboxFolderInFinder()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
      >
        <FolderOpen class="h-3.5 w-3.5 text-slate-400" />
        <span>Open Folder in Finder</span>
      </button>

      <button
        type="button"
        disabled={vaultStore.isAddingToInbox}
        onclick={() => void vaultStore.pickAndAddFilesToInbox()}
        class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:opacity-60"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>Add Files…</span>
      </button>
    </div>
  </header>

  <div
    class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-white/80 px-6 py-2"
  >
    <div role="group" aria-label="Filter Inbox by file type" class="flex flex-wrap items-center gap-1.5">
      {#each INBOX_FILTER_PILLS as pill (pill.value)}
        {@const active = vaultStore.inboxFilterKind === pill.value}
        <button
          type="button"
          aria-pressed={active}
          onclick={() => vaultStore.setInboxFilterKind(pill.value)}
          class="rounded-md px-2.5 py-1 text-xs font-medium transition {active
            ? 'bg-slate-900 text-white shadow-2xs'
            : 'bg-slate-100 text-slate-600 hover:bg-slate-200/80 hover:text-slate-900'}"
        >
          {pill.label}
        </button>
      {/each}
    </div>

    {#if vaultStore.hasActiveInboxFilters}
      <button
        type="button"
        onclick={() => vaultStore.clearInboxFilters()}
        class="text-xs font-medium text-slate-500 transition hover:text-slate-900"
      >
        Clear filters
      </button>
    {/if}
  </div>
{:else}
<header
  class="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-slate-200 bg-white px-6"
>
  <div class="flex min-w-0 items-center gap-2.5">
    {#if vaultStore.activeTheme}
      {@const activeColor = getThemeColorOption(vaultStore.activeTheme.color)}
      <span
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg {activeColor.badgeBgClass} {activeColor.badgeTextClass}"
      >
        <ThemeIcon icon={vaultStore.activeTheme.icon} class="h-4 w-4" />
      </span>
    {/if}
    <h1 class="truncate text-base font-semibold tracking-tight text-slate-900">
      {sectionHeading}
    </h1>

    {#if !isNonLibraryLessonDetail}
      <!-- Lessons | Assets segmented tab switcher -->
      <div
        role="tablist"
        aria-label="Vault view"
        class="inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-slate-100/80 p-0.5"
      >
        <button
          type="button"
          role="tab"
          aria-selected={vaultStore.activeTab === 'lessons'}
          onclick={() => void vaultStore.setActiveTab('lessons')}
          class="rounded-md px-2.5 py-1 text-xs font-semibold transition {vaultStore.activeTab ===
          'lessons'
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-500 hover:text-slate-800'}"
        >
          Lessons
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={vaultStore.activeTab === 'assets'}
          onclick={() => void vaultStore.setActiveTab('assets')}
          class="rounded-md px-2.5 py-1 text-xs font-semibold transition {vaultStore.activeTab ===
          'assets'
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-500 hover:text-slate-800'}"
        >
          Assets
        </button>
      </div>

      <span class="hidden text-xs text-slate-400 sm:inline">
        {#if vaultStore.activeTab === 'assets'}
          ({vaultStore.assetLibraryItems.length} {vaultStore.assetLibraryItems.length === 1 ? 'Asset' : 'Assets'})
        {:else}
          ({vaultStore.lessons.length} {vaultStore.lessons.length === 1 ? 'Lesson' : 'Lessons'})
        {/if}
      </span>

      {#if vaultStore.activeTab === 'lessons' && vaultStore.activeTag}
        <span
          data-testid="active-tag-filter"
          class="inline-flex items-center gap-1 rounded-md border border-amber-300 bg-amber-50 py-0.5 pl-2 pr-1 text-xs font-medium text-amber-900"
        >
          <Hash class="h-3 w-3 shrink-0 text-amber-500" />
          <span class="max-w-[160px] truncate">{vaultStore.activeTag.name}</span>
          <button
            type="button"
            aria-label="Clear Tag filter"
            onclick={() => void vaultStore.clearTagFilter()}
            class="rounded p-0.5 text-amber-700 transition hover:bg-amber-200/70 hover:text-amber-950"
          >
            <X class="h-3 w-3" />
          </button>
        </span>
      {/if}
    {/if}
  </div>

  <div class="flex shrink-0 items-center gap-2.5">
    {#if !isNonLibraryLessonDetail}
      <!-- Instant search input -->
      <div class="relative flex w-56 items-center sm:w-72">
        <Search
          class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-slate-400"
          aria-hidden="true"
        />
        <input
          type="search"
          aria-label={vaultStore.activeTab === 'assets' ? 'Search Assets' : 'Search Lessons'}
          placeholder={vaultStore.activeTab === 'assets'
            ? 'Search Assets, filenames, notes, Tags…'
            : 'Search Lessons, notes, Props, Tags, Assets…'}
          value={vaultStore.searchQuery}
          oninput={handleSearchInput}
          onkeydown={handleSearchKeydown}
          class="w-full rounded-lg border border-slate-200 bg-slate-50 py-1.5 pl-8 pr-7 text-xs text-slate-900 placeholder:text-slate-400 transition focus:border-slate-400 focus:bg-white focus:outline-none"
        />
        {#if vaultStore.searchQuery.length > 0}
          <button
            type="button"
            aria-label="Clear search"
            title="Clear search"
            onclick={() => void vaultStore.clearSearch()}
            class="absolute right-1.5 rounded p-0.5 text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        {/if}
      </div>
    {/if}

    {#if !vaultStore.activeLesson}
      <!-- Grid / List view toggle -->
      <div
        role="group"
        aria-label="View mode"
        class="inline-flex items-center rounded-lg border border-slate-200 bg-slate-50 p-0.5"
      >
        <button
          type="button"
          aria-label="Grid view"
          aria-pressed={vaultStore.viewMode === 'grid'}
          onclick={() => vaultStore.setViewMode('grid')}
          class="rounded-md p-1.5 transition {vaultStore.viewMode === 'grid'
            ? 'bg-white text-slate-900 shadow-xs'
            : 'text-slate-400 hover:text-slate-700'}"
        >
          <LayoutGrid class="h-4 w-4" />
        </button>
        <button
          type="button"
          aria-label="List view"
          aria-pressed={vaultStore.viewMode === 'list'}
          onclick={() => vaultStore.setViewMode('list')}
          class="rounded-md p-1.5 transition {vaultStore.viewMode === 'list'
            ? 'bg-white text-slate-900 shadow-xs'
            : 'text-slate-400 hover:text-slate-700'}"
        >
          <List class="h-4 w-4" />
        </button>
      </div>
    {/if}

    {#if !vaultStore.activeLesson && vaultStore.activeTab === 'assets'}
      <AddFilesSplitButton
        variant="primary"
        disabled={assetImport.isImporting}
        onPickFiles={(moveOriginals) =>
          assetImport.pickAndImport({ lessonId: null, moveOriginals })}
      />
      <button
        type="button"
        onclick={openNewTextAssetFromAssetsTab}
        class="inline-flex items-center gap-1.5 rounded-lg border border-amber-200 bg-amber-50/80 px-3 py-1.5 text-xs font-semibold text-amber-900 shadow-2xs transition hover:border-amber-300 hover:bg-amber-50"
      >
        <StickyNote class="h-3.5 w-3.5 text-amber-600" />
        <span>New Text Asset</span>
      </button>
      <button
        type="button"
        onclick={() => void vaultStore.createNewAssetGroup()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-indigo-200 bg-indigo-50/80 px-3 py-1.5 text-xs font-semibold text-indigo-900 shadow-2xs transition hover:border-indigo-300 hover:bg-indigo-50"
      >
        <FolderPlus class="h-3.5 w-3.5 text-indigo-600" />
        <span>New Group</span>
      </button>
    {:else}
      <button
        type="button"
        onclick={() => void vaultStore.createNewLesson()}
        class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>New Lesson</span>
      </button>
    {/if}

    {#if !isTimetableContext}
      <!-- Collapsible Weekly Bundle toggle with live count badge -->
      <button
        type="button"
        aria-label="Toggle Bundle drawer"
        aria-expanded={bundle.drawerOpen}
        onclick={() => bundle.toggleDrawer()}
        class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-semibold transition {bundle.drawerOpen
          ? 'border-emerald-300 bg-emerald-50 text-emerald-800'
          : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
      >
        <Package
          class="h-3.5 w-3.5 {bundle.items.length > 0 ? 'text-emerald-600' : 'text-slate-400'}"
        />
        <span>Bundle</span>
        <span
          data-testid="bundle-count-badge"
          class="inline-flex min-w-[18px] items-center justify-center rounded-full px-1.5 py-0.2 text-[10px] font-bold {bundle
            .items.length > 0
            ? 'bg-emerald-500 text-white'
            : 'bg-slate-100 text-slate-500'}"
        >
          {bundle.items.length}
        </span>
      </button>
    {/if}
  </div>
</header>

{#if !vaultStore.activeLesson && hasActiveSearch && isScopedFilter}
  <div
    data-testid="search-scope-banner"
    class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50/90 px-6 py-2 text-xs text-slate-600"
  >
    <span>
      Searching for <span class="font-semibold text-slate-900">"{trimmedSearch}"</span> in
      <span class="font-semibold text-slate-900">{activeScopeLabel}</span>
    </span>
    {#if vaultStore.activeTab === 'assets'}
      <button
        type="button"
        onclick={() => void vaultStore.searchAllAssets()}
        class="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs font-semibold text-slate-800 shadow-2xs transition hover:bg-slate-100"
      >
        Search All Assets
      </button>
    {:else}
      <button
        type="button"
        onclick={() => void vaultStore.searchAllLessons()}
        class="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs font-semibold text-slate-800 shadow-2xs transition hover:bg-slate-100"
      >
        Search All Lessons
      </button>
    {/if}
  </div>
{/if}

{#if !vaultStore.activeLesson && vaultStore.activeTab === 'assets'}
  <AssetFilterBar
    scopedTags={vaultStore.scopedAssetTags}
    selectedTagIds={vaultStore.assetFilterTagIds}
    selectedKind={vaultStore.assetFilterKind}
    unusedOnly={vaultStore.assetUnusedOnly}
    onToggleTag={(tagId) => vaultStore.toggleAssetFilterTag(tagId)}
    onSelectKind={(kind) => vaultStore.setAssetFilterKind(kind)}
    onToggleUnused={() => vaultStore.toggleAssetUnusedOnly()}
    onClearFilters={() => vaultStore.clearAssetFilters()}
  />
{/if}
{/if}
