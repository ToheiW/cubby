<script lang="ts">
  import {
    CalendarDays,
    FolderOpen,
    Hash,
    Inbox,
    LayoutGrid,
    List,
    Package,
    Plus,
    Search,
    X,
  } from 'lucide-svelte';
  import {
    useAssetImport,
    useBundleQueue,
    useTimetableStore,
    useInboxStore,
    useLessonEditor,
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
  import KindFilterDropdown from './KindFilterDropdown.svelte';
  import TagFilterPopover from './TagFilterPopover.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  const vaultStore = useVaultStore();
  const inbox = useInboxStore();
  const lessonEditor = useLessonEditor();
  const bundle = useBundleQueue();
  const assetImport = useAssetImport();
  const timetable = useTimetableStore();
  const shellModals = useShellModals();

  let lessonsTabEl: HTMLButtonElement | null = $state(null);
  let assetsTabEl: HTMLButtonElement | null = $state(null);

  const isInboxView = $derived(!lessonEditor.activeLesson && vaultStore.navSelection.kind === 'inbox');
  const isTimetableContext = $derived(vaultStore.navSelection.kind === 'timetable');
  const isTimetableView = $derived(!lessonEditor.activeLesson && isTimetableContext);
  const isCalendarView = $derived(
    !lessonEditor.activeLesson && vaultStore.navSelection.kind === 'calendar'
  );
  const isClassroomView = $derived(
    !lessonEditor.activeLesson && vaultStore.navSelection.kind === 'classroom'
  );
  const isTimetableLessonDetail = $derived(Boolean(lessonEditor.activeLesson) && isTimetableContext);
  const INBOX_FILTER_OPTIONS: ReadonlyArray<{ value: InboxFilterKind; label: string }> = [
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
  const showToolbarDivider = $derived(
    vaultStore.activeTab === 'assets' ||
      vaultStore.tags.length > 0 ||
      Boolean(vaultStore.activeTag)
  );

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
    inbox.setSearchQuery(value);
  }

  function handleInboxSearchKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && inbox.searchQuery.length > 0) {
      event.preventDefault();
      inbox.clearSearch();
    }
  }

  function handleTabKeydown(event: KeyboardEvent) {
    if (
      event.key === 'ArrowRight' ||
      event.key === 'ArrowLeft' ||
      event.key === 'Home' ||
      event.key === 'End'
    ) {
      event.preventDefault();
      let nextTab: 'lessons' | 'assets';
      if (event.key === 'Home') {
        nextTab = 'assets';
      } else if (event.key === 'End') {
        nextTab = 'lessons';
      } else {
        nextTab = vaultStore.activeTab === 'lessons' ? 'assets' : 'lessons';
      }
      void vaultStore.setActiveTab(nextTab);
      if (nextTab === 'lessons') {
        lessonsTabEl?.focus();
      } else {
        assetsTabEl?.focus();
      }
    }
  }

  function handleToggleLessonTag(tagId: string) {
    if (vaultStore.activeTagId === tagId) {
      void vaultStore.clearTagFilter();
    } else {
      void vaultStore.selectTagFilter(tagId);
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
{#if isTimetableView || isCalendarView || isClassroomView}
  <!-- TimetableWorkspace, CalendarWorkspace, and ClassroomWorkspace render their own dedicated 56px headers -->
{:else if isInboxView}
  <!-- Row 1: Inbox identity & primary actions -->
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
      <span class="hidden text-xs tabular-nums text-slate-600 sm:inline">
        {#if inbox.hasActiveFilters}
          ({inbox.filteredItems.length} of {inbox.items.length})
        {:else}
          ({inbox.items.length} {inbox.items.length === 1 ? 'file' : 'files'})
        {/if}
      </span>
    </div>

    <div class="flex shrink-0 items-center gap-2">
      <button
        type="button"
        onclick={() => void inbox.openFolderInFinder()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
      >
        <FolderOpen class="h-3.5 w-3.5 text-slate-400" />
        <span>Open Folder in Finder</span>
      </button>

      <button
        type="button"
        disabled={inbox.isAdding}
        onclick={() => void inbox.pickAndAddFiles()}
        class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:opacity-60"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>Add Files…</span>
      </button>
    </div>
  </header>

  <!-- Row 2: Inbox search & Type filter toolbar -->
  <div
    data-testid="inbox-toolbar"
    class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50/70 px-6 py-2"
  >
    <div class="flex min-w-0 flex-1 flex-wrap items-center gap-2">
      <div class="relative flex w-56 items-center sm:w-64">
        <Search
          class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-slate-400"
          aria-hidden="true"
        />
        <input
          type="search"
          aria-label="Search Inbox"
          placeholder="Search filenames or folders…"
          value={inbox.searchQuery}
          oninput={handleInboxSearchInput}
          onkeydown={handleInboxSearchKeydown}
          class="w-full rounded-lg border border-slate-200 bg-white py-1 pl-8 pr-7 text-xs text-slate-900 placeholder:text-slate-500 transition focus:border-slate-500 focus:outline-none focus:ring-2 focus:ring-slate-900/10"
        />
        {#if inbox.searchQuery.length > 0}
          <button
            type="button"
            aria-label="Clear Inbox search"
            title="Clear search"
            onclick={() => inbox.clearSearch()}
            class="absolute right-1.5 rounded p-0.5 text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        {/if}
      </div>

      <div class="hidden h-4 w-px bg-slate-200 sm:block" aria-hidden="true"></div>

      <KindFilterDropdown
        options={INBOX_FILTER_OPTIONS}
        selectedValue={inbox.filterKind}
        allValue="all"
        menuLabel="Filter Inbox by file type"
        onSelect={(kind) => inbox.setFilterKind(kind)}
      />

      {#if inbox.hasActiveFilters}
        <button
          type="button"
          onclick={() => inbox.clearFilters()}
          class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-slate-500 transition hover:bg-slate-200/60 hover:text-slate-800"
        >
          <X class="h-3 w-3" />
          <span>Clear filters</span>
        </button>
      {/if}
    </div>
  </div>
{:else}
  <!-- Row 1: Vault identity & primary actions -->
  <header
    class="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-slate-200 bg-white px-6"
  >
    <div class="flex min-w-0 items-center gap-2">
      {#if isTimetableLessonDetail && lessonEditor.activeLesson}
        <span
          class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
        >
          <CalendarDays class="h-4 w-4" aria-hidden="true" />
        </span>
        <button
          type="button"
          data-testid="timetable-lesson-detail-context"
          onclick={() => lessonEditor.close()}
          class="max-w-[220px] shrink-0 truncate rounded-md px-1.5 py-1 text-sm font-semibold tracking-tight text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          Timetable · {timetable.weekDateRangeLabel}
        </button>
        <span aria-hidden="true" class="shrink-0 text-sm text-slate-300">/</span>
        <h1 class="min-w-0 truncate text-sm font-semibold tracking-tight text-slate-900">
          {lessonEditor.activeLesson.title || 'Untitled Lesson'}
        </h1>
      {:else if lessonEditor.activeLesson}
        {#if vaultStore.activeTheme}
          {@const activeColor = getThemeColorOption(vaultStore.activeTheme.color)}
          <span
            class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg {activeColor.badgeBgClass} {activeColor.badgeTextClass}"
          >
            <ThemeIcon icon={vaultStore.activeTheme.icon} class="h-4 w-4" />
          </span>
        {/if}
        <button
          type="button"
          onclick={() => lessonEditor.close()}
          class="max-w-[180px] shrink-0 truncate rounded-md px-1.5 py-1 text-sm font-semibold tracking-tight text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
        >
          {sectionHeading}
        </button>
        <span aria-hidden="true" class="shrink-0 text-sm text-slate-300">/</span>
        <h1 class="min-w-0 truncate text-sm font-semibold tracking-tight text-slate-900">
          {lessonEditor.activeLesson.title || 'Untitled Lesson'}
        </h1>
      {:else}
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

        <!-- Assets | Lessons segmented tab switcher -->
        <div
          role="tablist"
          aria-label="Vault view"
          class="inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-slate-100/80 p-0.5"
        >
          <button
            bind:this={assetsTabEl}
            type="button"
            role="tab"
            aria-selected={vaultStore.activeTab === 'assets'}
            tabindex={vaultStore.activeTab === 'assets' ? 0 : -1}
            onclick={() => void vaultStore.setActiveTab('assets')}
            onkeydown={handleTabKeydown}
            class="rounded-md px-2.5 py-1 text-xs font-semibold focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {vaultStore.activeTab ===
            'assets'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            Assets
          </button>
          <button
            bind:this={lessonsTabEl}
            type="button"
            role="tab"
            aria-selected={vaultStore.activeTab === 'lessons'}
            tabindex={vaultStore.activeTab === 'lessons' ? 0 : -1}
            onclick={() => void vaultStore.setActiveTab('lessons')}
            onkeydown={handleTabKeydown}
            class="rounded-md px-2.5 py-1 text-xs font-semibold focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {vaultStore.activeTab ===
            'lessons'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            Lessons
          </button>
        </div>

        <span class="hidden text-xs tabular-nums text-slate-600 sm:inline">
          {#if vaultStore.activeTab === 'assets'}
            ({vaultStore.assetLibraryItems.length} {vaultStore.assetLibraryItems.length === 1 ? 'Asset' : 'Assets'})
          {:else}
            ({vaultStore.lessons.length} {vaultStore.lessons.length === 1 ? 'Lesson' : 'Lessons'})
          {/if}
        </span>
      {/if}
    </div>

    <div class="flex shrink-0 items-center gap-2">
      {#if !lessonEditor.activeLesson}
        {#if vaultStore.activeTab === 'assets'}
          <AddFilesSplitButton
            variant="primary"
            disabled={assetImport.isImporting}
            onPickFiles={(moveOriginals) =>
              assetImport.pickAndImport({ lessonId: null, moveOriginals })}
            extraItems={[
              {
                label: 'New Text Asset',
                description: 'Create a text-only Asset or activity idea.',
                icon: 'text',
                onSelect: openNewTextAssetFromAssetsTab,
              },
              {
                label: 'New Asset Group',
                description: 'Create an empty Asset Group.',
                icon: 'group',
                onSelect: () => void vaultStore.createNewAssetGroup(),
              },
            ]}
          />
        {:else}
          <button
            type="button"
            onclick={() => void lessonEditor.create()}
            class="lv-press inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs hover:bg-slate-800"
          >
            <Plus class="h-3.5 w-3.5" />
            <span>New Lesson</span>
          </button>
        {/if}
      {/if}

      {#if !isTimetableContext}
        <!-- Collapsible Weekly Bundle toggle with live count badge (hidden when 0) -->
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
          {#if bundle.items.length > 0}
            <span
              data-testid="bundle-count-badge"
              class="inline-flex min-w-[18px] items-center justify-center rounded-full bg-emerald-700 px-1.5 py-0.5 text-[10px] font-bold tabular-nums text-white"
            >
              {bundle.items.length}
            </span>
          {/if}
        </button>
      {/if}
    </div>
  </header>

  <!-- Row 2: Browse, Filter & View toolbar (consistent across Lessons & Assets) -->
  {#if !lessonEditor.activeLesson}
    <div
      data-testid="vault-toolbar"
      class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50/70 px-6 py-2"
    >
      <div class="flex min-w-0 flex-1 flex-wrap items-center gap-2">
        <!-- Instant search input -->
        <div class="relative flex w-56 items-center sm:w-64">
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
            class="w-full rounded-lg border border-slate-200 bg-white py-1 pl-8 pr-7 text-xs text-slate-900 placeholder:text-slate-500 transition focus:border-slate-500 focus:outline-none focus:ring-2 focus:ring-slate-900/10"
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

        {#if showToolbarDivider}
          <div class="hidden h-4 w-px bg-slate-200 sm:block" aria-hidden="true"></div>
        {/if}

        {#if vaultStore.activeTab === 'assets'}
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
        {:else}
          <TagFilterPopover
            tags={vaultStore.tags}
            selectedTagIds={vaultStore.activeTagId ? [vaultStore.activeTagId] : []}
            menuLabel="Lesson Tags"
            closeOnSelect={true}
            onToggleTag={handleToggleLessonTag}
          />

          {#if vaultStore.activeTag}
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

      <!-- Grid / List view toggle -->
      <div
        role="group"
        aria-label="View mode"
        class="inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-white p-0.5"
      >
        <button
          type="button"
          aria-label="Grid view"
          aria-pressed={vaultStore.viewMode === 'grid'}
          onclick={() => vaultStore.setViewMode('grid')}
          class="rounded-md p-1 transition {vaultStore.viewMode === 'grid'
            ? 'bg-slate-100 text-slate-900 shadow-2xs'
            : 'text-slate-500 hover:text-slate-700'}"
        >
          <LayoutGrid class="h-4 w-4" />
        </button>
        <button
          type="button"
          aria-label="List view"
          aria-pressed={vaultStore.viewMode === 'list'}
          onclick={() => vaultStore.setViewMode('list')}
          class="rounded-md p-1 transition {vaultStore.viewMode === 'list'
            ? 'bg-slate-100 text-slate-900 shadow-2xs'
            : 'text-slate-500 hover:text-slate-700'}"
        >
          <List class="h-4 w-4" />
        </button>
      </div>
    </div>
  {/if}

  <!-- Row 3 (conditional): Scoped search banner -->
  {#if !lessonEditor.activeLesson && hasActiveSearch && isScopedFilter}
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
{/if}
