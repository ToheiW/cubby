<script lang="ts">
  import {
    BookOpen,
    CheckCircle2,
    ChevronDown,
    FolderOpen,
    FolderPlus,
    Hash,
    Inbox,
    Layers,
    LayoutGrid,
    List,
    Package,
    Pencil,
    Plus,
    Search,
    StickyNote,
    Trash2,
    X,
  } from 'lucide-svelte';
  import type {
    Asset,
    AssetKind,
    BundleExportResult,
    BundleSizeEstimate,
    BundleSizeTier,
    CreateTextAssetInput,
    CreateThemeInput,
    FileDropEvent,
    ImportAssetsResult,
    ImportMoveNotice,
    LessonDetail as LessonDetailModel,
    LessonSummary,
    ListAssetsOptions,
    NavSelection,
    PendingTrashOriginals,
    PropItem,
    Tag,
    Theme,
    UpdateAssetInput,
    UpdateLessonInput,
    UpdateThemeInput,
    VaultInfo,
    ViewMode,
    WorkspaceTab,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import AddFilesSplitButton from './AddFilesSplitButton.svelte';
  import AddToLessonModal from './AddToLessonModal.svelte';
  import AssetFilterBar from './AssetFilterBar.svelte';
  import AssetGrid from './AssetGrid.svelte';
  import AssetInspectorDrawer from './AssetInspectorDrawer.svelte';
  import AssetList from './AssetList.svelte';
  import AssetSelectionBar from './AssetSelectionBar.svelte';
  import BulkAssetMetaModal from './BulkAssetMetaModal.svelte';
  import BundleDrawer from './BundleDrawer.svelte';
  import DeleteAssetDialog from './DeleteAssetDialog.svelte';
  import DeleteThemeDialog from './DeleteThemeDialog.svelte';
  import FileDropOverlay from './FileDropOverlay.svelte';
  import LessonDetail from './LessonDetail.svelte';
  import LessonGrid from './LessonGrid.svelte';
  import LessonList from './LessonList.svelte';
  import NewTextAssetModal from './NewTextAssetModal.svelte';
  import ThemeIcon from './ThemeIcon.svelte';
  import ThemeModal from './ThemeModal.svelte';
  import TrashOriginalsToast from './TrashOriginalsToast.svelte';

  interface Props {
    vault: VaultInfo;
    themes: Theme[];
    tags: Tag[];
    scopedAssetTags: Tag[];
    lessons: LessonSummary[];
    assets: Asset[];
    activeTheme: Theme | null;
    activeTag: Tag | null;
    assetFilterTagIds: string[];
    assetFilterKind: AssetKind | null;
    assetUnusedOnly: boolean;
    selectedAssetIds: string[];
    isRunningBulkAction: boolean;
    activeLesson: LessonDetailModel | null;
    inspectedAsset: Asset | null;
    inspectedAssetLessons: LessonSummary[];
    isLoadingInspectedAssetLessons: boolean;
    assetSaveError: string | null;
    isSavingAsset: boolean;
    navSelection: NavSelection;
    activeTab: WorkspaceTab;
    viewMode: ViewMode;
    searchQuery: string;
    errorMessage: string | null;
    lessonSaveError: string | null;
    isSavingLesson: boolean;
    isImportingAssets: boolean;
    pendingTrashOriginals: PendingTrashOriginals | null;
    importMoveNotice: ImportMoveNotice | null;
    isTrashingOriginals: boolean;
    isBusy: boolean;
    onSelectNav: (selection: NavSelection) => void | Promise<void>;
    onSelectTab: (tab: WorkspaceTab) => void | Promise<void>;
    onSelectTag: (tagId: string) => void | Promise<void>;
    onClearTagFilter: () => void | Promise<void>;
    onToggleAssetFilterTag: (tagId: string) => void | Promise<void>;
    onSelectAssetFilterKind: (kind: AssetKind | null) => void | Promise<void>;
    onToggleAssetUnusedOnly: () => void | Promise<void>;
    onClearAssetFilters: () => void | Promise<void>;
    onToggleAssetSelection: (assetId: string) => void;
    onClearAssetSelection: () => void;
    onCreateLessonFromSelectedAssets: () => Promise<LessonDetailModel | null>;
    onLinkSelectedAssetsToLesson: (lessonId: string) => Promise<LessonDetailModel | null>;
    onBulkAddAssetMetadata: (tagNames: string[], themeIds: string[]) => Promise<boolean>;
    onListAllLessons: () => Promise<LessonSummary[]>;
    onSearchChange: (query: string) => void | Promise<void>;
    onClearSearch: () => void | Promise<void>;
    onSearchAllLessons: () => void | Promise<void>;
    onSearchAllAssets: () => void | Promise<void>;
    onSetViewMode: (mode: ViewMode) => void;
    onOpenVault: () => Promise<boolean>;
    onCreateVault: () => Promise<boolean>;
    onCreateTheme: (input: CreateThemeInput) => Promise<Theme | null>;
    onUpdateTheme: (input: UpdateThemeInput) => Promise<Theme | null>;
    onReorderThemes: (orderedIds: string[]) => Promise<boolean>;
    onDeleteTheme: (id: string) => Promise<boolean>;
    onCreateLesson: () => Promise<LessonDetailModel | null>;
    onOpenLesson: (id: string) => Promise<LessonDetailModel | null>;
    onCloseLesson: () => void;
    onUpdateLesson: (input: UpdateLessonInput) => Promise<LessonDetailModel | null>;
    onSetLessonThemes: (lessonId: string, themeIds: string[]) => Promise<LessonDetailModel | null>;
    onAttachTag: (lessonId: string, name: string) => Promise<LessonDetailModel | null>;
    onDetachTag: (lessonId: string, tagId: string) => Promise<LessonDetailModel | null>;
    onDeleteLesson: (id: string) => Promise<boolean>;
    onAddProp: (lessonId: string, label: string) => Promise<PropItem | null>;
    onUpdateProp: (id: string, label: string) => Promise<PropItem | null>;
    onReorderProps: (lessonId: string, orderedIds: string[]) => Promise<boolean>;
    onDeleteProp: (id: string) => Promise<boolean>;
    onPickAndImportAssets: (
      lessonId: string,
      moveOriginals?: boolean
    ) => Promise<ImportAssetsResult | null>;
    onImportAssets: (
      lessonId: string,
      sourcePaths: string[],
      moveOriginals?: boolean
    ) => Promise<ImportAssetsResult | null>;
    onPickAndImportStandaloneAssets: (
      moveOriginals?: boolean
    ) => Promise<ImportAssetsResult | null>;
    onImportStandaloneAssets: (
      sourcePaths: string[],
      moveOriginals?: boolean
    ) => Promise<ImportAssetsResult | null>;
    onListAssetsForPicker: (options: ListAssetsOptions) => Promise<Asset[]>;
    onListScopedAssetTagsForPicker: (filter: NavSelection) => Promise<Tag[]>;
    onLinkAssets: (lessonId: string, assetIds: string[]) => Promise<LessonDetailModel | null>;
    onSetLessonCoverAsset: (
      lessonId: string,
      assetId: string | null
    ) => Promise<LessonDetailModel | null>;
    onTrashPendingOriginals: () => Promise<boolean>;
    onDismissTrashOriginalsToast: () => void;
    onDismissImportMoveNotice: () => void;
    onUnlinkAsset: (lessonId: string, assetId: string) => Promise<boolean>;
    onCreateTextAsset: (input: CreateTextAssetInput) => Promise<Asset | null>;
    onInspectAsset: (asset: Asset) => Promise<void>;
    onCloseAssetInspector: () => void;
    onJumpToLessonFromInspector: (lessonId: string) => Promise<void>;
    onUpdateAsset: (input: UpdateAssetInput) => Promise<Asset | null>;
    onSetAssetThemes: (assetId: string, themeIds: string[]) => Promise<Asset | null>;
    onAttachTagToAsset: (assetId: string, name: string) => Promise<Asset | null>;
    onDetachTagFromAsset: (assetId: string, tagId: string) => Promise<Asset | null>;
    onListAssetLessons: (assetId: string) => Promise<LessonSummary[]>;
    onDeleteAsset: (assetId: string) => Promise<boolean>;
    onDismissAssetSaveError: () => void;
    onOpenAssetInDefaultApp: (assetId: string) => Promise<void>;
    onRevealAssetInFinder: (assetId: string) => Promise<void>;
    onSubscribeFileDrop: (handler: (event: FileDropEvent) => void) => Promise<() => void>;
    onIsCommandKeyPressed: () => Promise<boolean>;
    resolveAssetUrl: (relativePath: string) => string;
    bundleItems: LessonSummary[];
    bundleLessonIds: string[];
    bundleDrawerOpen: boolean;
    bundleEstimate: BundleSizeEstimate;
    bundleSizeTier: BundleSizeTier;
    isEstimatingBundle: boolean;
    isExportingBundle: boolean;
    lastBundleExport: BundleExportResult | null;
    bundleExportError: string | null;
    onToggleBundleDrawer: () => void;
    onCloseBundleDrawer: () => void;
    onToggleLessonInBundle: (lesson: LessonSummary) => void | Promise<void>;
    onRemoveLessonFromBundle: (lessonId: string) => void | Promise<void>;
    onReorderBundle: (orderedIds: string[]) => void;
    onClearBundle: () => void;
    onExportBundleZip: () => Promise<BundleExportResult | null>;
    onDismissBundleExportResult: () => void;
    onClearBundleExportError: () => void;
    onDismissError: () => void;
    onDismissLessonSaveError: () => void;
  }

  let {
    vault,
    themes,
    tags,
    scopedAssetTags,
    lessons,
    assets,
    activeTheme,
    activeTag,
    assetFilterTagIds,
    assetFilterKind,
    assetUnusedOnly,
    selectedAssetIds,
    isRunningBulkAction,
    activeLesson,
    inspectedAsset,
    inspectedAssetLessons,
    isLoadingInspectedAssetLessons,
    assetSaveError,
    isSavingAsset,
    navSelection,
    activeTab,
    viewMode,
    searchQuery,
    errorMessage,
    lessonSaveError,
    isSavingLesson,
    isImportingAssets,
    pendingTrashOriginals,
    importMoveNotice,
    isTrashingOriginals,
    isBusy,
    onSelectNav,
    onSelectTab,
    onSelectTag,
    onClearTagFilter,
    onToggleAssetFilterTag,
    onSelectAssetFilterKind,
    onToggleAssetUnusedOnly,
    onClearAssetFilters,
    onToggleAssetSelection,
    onClearAssetSelection,
    onCreateLessonFromSelectedAssets,
    onLinkSelectedAssetsToLesson,
    onBulkAddAssetMetadata,
    onListAllLessons,
    onSearchChange,
    onClearSearch,
    onSearchAllLessons,
    onSearchAllAssets,
    onSetViewMode,
    onOpenVault,
    onCreateVault,
    onCreateTheme,
    onUpdateTheme,
    onReorderThemes,
    onDeleteTheme,
    onCreateLesson,
    onOpenLesson,
    onCloseLesson,
    onUpdateLesson,
    onSetLessonThemes,
    onAttachTag,
    onDetachTag,
    onDeleteLesson,
    onAddProp,
    onUpdateProp,
    onReorderProps,
    onDeleteProp,
    onPickAndImportAssets,
    onImportAssets,
    onPickAndImportStandaloneAssets,
    onImportStandaloneAssets,
    onListAssetsForPicker,
    onListScopedAssetTagsForPicker,
    onLinkAssets,
    onSetLessonCoverAsset,
    onTrashPendingOriginals,
    onDismissTrashOriginalsToast,
    onDismissImportMoveNotice,
    onUnlinkAsset,
    onCreateTextAsset,
    onInspectAsset,
    onCloseAssetInspector,
    onJumpToLessonFromInspector,
    onUpdateAsset,
    onSetAssetThemes,
    onAttachTagToAsset,
    onDetachTagFromAsset,
    onListAssetLessons,
    onDeleteAsset,
    onDismissAssetSaveError,
    onOpenAssetInDefaultApp,
    onRevealAssetInFinder,
    onSubscribeFileDrop,
    onIsCommandKeyPressed,
    resolveAssetUrl,
    bundleItems,
    bundleLessonIds,
    bundleDrawerOpen,
    bundleEstimate,
    bundleSizeTier,
    isEstimatingBundle,
    isExportingBundle,
    lastBundleExport,
    bundleExportError,
    onToggleBundleDrawer,
    onCloseBundleDrawer,
    onToggleLessonInBundle,
    onRemoveLessonFromBundle,
    onReorderBundle,
    onClearBundle,
    onExportBundleZip,
    onDismissBundleExportResult,
    onClearBundleExportError,
    onDismissError,
    onDismissLessonSaveError,
  }: Props = $props();

  let switcherOpen = $state(false);
  let themeModalMode = $state<'create' | 'edit' | null>(null);
  let editingTheme = $state<Theme | null>(null);
  let deletingTheme = $state<Theme | null>(null);
  let draggedThemeId = $state<string | null>(null);
  let dragOverThemeId = $state<string | null>(null);
  let addToLessonModalOpen = $state(false);
  let pickerLessons = $state<LessonSummary[]>([]);
  let bulkMetaModalOpen = $state(false);
  let newTextAssetContext = $state<{
    themeIds: string[];
    tagNames: string[];
    lessonId: string | null;
    lessonTitle: string | null;
  } | null>(null);
  let deletingAsset = $state<Asset | null>(null);
  let deletingAssetLessons = $state<LessonSummary[]>([]);
  let isLoadingDeletingAssetLessons = $state(false);

  async function openAddToLessonModal() {
    pickerLessons = await onListAllLessons();
    addToLessonModalOpen = true;
  }

  async function handleLinkToExistingLesson(lessonId: string) {
    const updated = await onLinkSelectedAssetsToLesson(lessonId);
    if (updated) {
      addToLessonModalOpen = false;
    }
  }

  async function handleBulkAddMetadata(tagNames: string[], themeIds: string[]) {
    const ok = await onBulkAddAssetMetadata(tagNames, themeIds);
    if (ok) {
      bulkMetaModalOpen = false;
    }
  }

  function openNewTextAssetFromAssetsTab() {
    const initialThemeIds = navSelection.kind === 'theme' ? [navSelection.themeId] : [];
    const tagNameById = new Map(tags.map((t) => [t.id, t.name]));
    const initialTagNames = assetFilterTagIds
      .map((id) => tagNameById.get(id))
      .filter((name): name is string => Boolean(name));
    if (activeTag && !initialTagNames.includes(activeTag.name)) {
      initialTagNames.push(activeTag.name);
    }
    newTextAssetContext = {
      themeIds: initialThemeIds,
      tagNames: initialTagNames,
      lessonId: null,
      lessonTitle: null,
    };
  }

  function openNewTextAssetFromLesson() {
    if (!activeLesson) {
      return;
    }
    newTextAssetContext = {
      themeIds: [...activeLesson.themeIds],
      tagNames: [],
      lessonId: activeLesson.id,
      lessonTitle: activeLesson.title,
    };
  }

  async function requestDeleteAssetFromList(asset: Asset) {
    deletingAsset = asset;
    deletingAssetLessons = [];
    isLoadingDeletingAssetLessons = true;
    try {
      deletingAssetLessons = await onListAssetLessons(asset.id);
    } finally {
      isLoadingDeletingAssetLessons = false;
    }
  }

  async function handleConfirmDeleteAsset() {
    if (!deletingAsset) {
      return;
    }
    const deleted = await onDeleteAsset(deletingAsset.id);
    if (deleted) {
      deletingAsset = null;
      deletingAssetLessons = [];
    }
  }

  const sectionHeading = $derived(
    navSelection.kind === 'all'
      ? 'All'
      : navSelection.kind === 'unassigned'
        ? 'Unassigned'
        : (activeTheme?.name ?? 'Theme')
  );

  const trimmedSearch = $derived(searchQuery.trim());
  const hasActiveSearch = $derived(trimmedSearch.length > 0);
  const hasActiveAssetFilters = $derived(
    assetFilterTagIds.length > 0 || assetFilterKind !== null || assetUnusedOnly
  );
  const isLessonScopedFilter = $derived(navSelection.kind !== 'all' || activeTag !== null);
  const isAssetScopedFilter = $derived(navSelection.kind !== 'all' || hasActiveAssetFilters);
  const isScopedFilter = $derived(
    activeTab === 'assets' ? isAssetScopedFilter : isLessonScopedFilter
  );

  function formatAssetKindLabel(kind: AssetKind): string {
    switch (kind) {
      case 'pdf':
        return 'PDF';
      case 'image':
        return 'Image';
      case 'audio':
        return 'Audio';
      case 'text':
        return 'Text';
      case 'other':
        return 'Other';
    }
  }

  const activeScopeLabel = $derived.by(() => {
    if (activeTab === 'assets') {
      const parts: string[] = [];
      if (navSelection.kind !== 'all') {
        parts.push(sectionHeading);
      }
      for (const tagId of assetFilterTagIds) {
        const tag =
          scopedAssetTags.find((t) => t.id === tagId) ?? tags.find((t) => t.id === tagId);
        if (tag) {
          parts.push(`#${tag.name}`);
        }
      }
      if (assetFilterKind) {
        parts.push(formatAssetKindLabel(assetFilterKind));
      }
      if (assetUnusedOnly) {
        parts.push('Unused');
      }
      return parts.length > 0 ? parts.join(' · ') : sectionHeading;
    }
    if (navSelection.kind !== 'all' && activeTag) {
      return `${sectionHeading} · #${activeTag.name}`;
    }
    if (activeTag) {
      return `#${activeTag.name}`;
    }
    return sectionHeading;
  });

  function handleSearchInput(event: Event) {
    const value = (event.currentTarget as HTMLInputElement).value;
    void onSearchChange(value);
  }

  function handleSearchKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && searchQuery.length > 0) {
      event.preventDefault();
      void onClearSearch();
    }
  }

  async function handleOpenVault() {
    switcherOpen = false;
    await onOpenVault();
  }

  async function handleCreateVault() {
    switcherOpen = false;
    await onCreateVault();
  }

  function openCreateThemeModal() {
    editingTheme = null;
    themeModalMode = 'create';
  }

  function openEditThemeModal(theme: Theme) {
    editingTheme = theme;
    themeModalMode = 'edit';
  }

  function closeThemeModal() {
    themeModalMode = null;
    editingTheme = null;
  }

  async function handleThemeModalSubmit(values: { name: string; icon: string; color: string }) {
    if (themeModalMode === 'edit' && editingTheme) {
      const updated = await onUpdateTheme({
        id: editingTheme.id,
        name: values.name,
        icon: values.icon,
        color: values.color,
      });
      if (updated) {
        closeThemeModal();
      }
    } else {
      const created = await onCreateTheme(values);
      if (created) {
        closeThemeModal();
      }
    }
  }

  async function handleConfirmDeleteTheme() {
    if (!deletingTheme) {
      return;
    }
    const deleted = await onDeleteTheme(deletingTheme.id);
    if (deleted) {
      deletingTheme = null;
    }
  }

  function handleDragStart(event: DragEvent, themeId: string) {
    draggedThemeId = themeId;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', themeId);
    }
  }

  function handleDragOver(event: DragEvent, targetThemeId: string) {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    if (dragOverThemeId !== targetThemeId) {
      dragOverThemeId = targetThemeId;
    }
  }

  async function handleDrop(event: DragEvent, targetThemeId: string) {
    event.preventDefault();
    const sourceId = draggedThemeId ?? event.dataTransfer?.getData('text/plain') ?? null;
    draggedThemeId = null;
    dragOverThemeId = null;

    if (!sourceId || sourceId === targetThemeId) {
      return;
    }

    const ids = themes.map((t) => t.id);
    const fromIndex = ids.indexOf(sourceId);
    const toIndex = ids.indexOf(targetThemeId);
    if (fromIndex === -1 || toIndex === -1) {
      return;
    }

    const nextIds = [...ids];
    const [moved] = nextIds.splice(fromIndex, 1);
    nextIds.splice(toIndex, 0, moved);
    await onReorderThemes(nextIds);
  }

  function handleDragEnd() {
    draggedThemeId = null;
    dragOverThemeId = null;
  }
</script>

<div class="flex h-full min-h-screen w-full overflow-hidden bg-[#f5f6f8] text-slate-900">
  <!-- Dark charcoal macOS sidebar -->
  <aside class="flex w-64 shrink-0 flex-col bg-[#1e232a] text-slate-200 select-none">
    <!-- Vault switcher header -->
    <div class="relative border-b border-white/10 p-3">
      <button
        type="button"
        aria-label="Switch Vault"
        aria-haspopup="menu"
        aria-expanded={switcherOpen}
        disabled={isBusy}
        onclick={() => (switcherOpen = !switcherOpen)}
        class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left transition hover:bg-white/10 disabled:opacity-60"
      >
        <div class="flex min-w-0 items-center gap-2.5">
          <div
            class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md bg-emerald-500/20 text-emerald-400"
          >
            <BookOpen class="h-4 w-4" />
          </div>
          <div class="min-w-0">
            <div class="truncate text-sm font-semibold text-white">{vault.name}</div>
            <div class="truncate text-[11px] text-slate-400">Vault</div>
          </div>
        </div>
        <ChevronDown class="h-4 w-4 shrink-0 text-slate-400" />
      </button>

      {#if switcherOpen}
        <div
          role="menu"
          class="absolute left-3 right-3 top-full z-20 mt-1.5 rounded-xl border border-white/10 bg-[#252b34] p-1.5 shadow-xl"
        >
          <div class="border-b border-white/10 px-2.5 py-1.5">
            <div class="text-[10px] font-semibold uppercase tracking-wider text-slate-400">
              Current Vault
            </div>
            <div class="mt-0.5 truncate font-mono text-[11px] text-slate-300" title={vault.path}>
              {vault.path}
            </div>
          </div>
          <div class="mt-1 space-y-0.5">
            <button
              type="button"
              role="menuitem"
              onclick={handleOpenVault}
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium text-slate-200 transition hover:bg-white/10 hover:text-white"
            >
              <FolderOpen class="h-3.5 w-3.5 text-slate-400" />
              Open Existing Vault…
            </button>
            <button
              type="button"
              role="menuitem"
              onclick={handleCreateVault}
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium text-slate-200 transition hover:bg-white/10 hover:text-white"
            >
              <FolderPlus class="h-3.5 w-3.5 text-slate-400" />
              Create New Vault…
            </button>
          </div>
        </div>
      {/if}
    </div>

    <!-- Primary navigation -->
    <nav aria-label="Vault navigation" class="flex-1 overflow-y-auto px-2.5 py-3">
      <div class="space-y-0.5">
        <button
          type="button"
          aria-current={navSelection.kind === 'all' ? 'page' : undefined}
          onclick={() => onSelectNav({ kind: 'all' })}
          class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium transition {navSelection.kind ===
          'all'
            ? 'bg-white/10 text-white'
            : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
        >
          <Layers class="h-4 w-4 text-slate-400" />
          <span>All</span>
        </button>

        <button
          type="button"
          aria-current={navSelection.kind === 'unassigned' ? 'page' : undefined}
          onclick={() => onSelectNav({ kind: 'unassigned' })}
          class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium transition {navSelection.kind ===
          'unassigned'
            ? 'bg-white/10 text-white'
            : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
        >
          <Inbox class="h-4 w-4 text-slate-400" />
          <span>Unassigned</span>
        </button>
      </div>

      <!-- Themes section -->
      <div class="mt-6">
        <div class="flex items-center justify-between px-2.5">
          <span class="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            Themes
          </span>
          <button
            type="button"
            aria-label="New Theme"
            title="New Theme"
            onclick={openCreateThemeModal}
            class="rounded-md p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
          >
            <Plus class="h-3.5 w-3.5" />
          </button>
        </div>

        {#if themes.length === 0}
          <p class="mt-2 px-2.5 text-xs text-slate-500">No Themes yet</p>
        {:else}
          <ul class="mt-1.5 space-y-0.5">
            {#each themes as theme (theme.id)}
              {@const isActive =
                navSelection.kind === 'theme' && navSelection.themeId === theme.id}
              {@const colorOption = getThemeColorOption(theme.color)}
              <li
                data-testid="sidebar-theme-item"
                draggable="true"
                ondragstart={(e) => handleDragStart(e, theme.id)}
                ondragover={(e) => handleDragOver(e, theme.id)}
                ondrop={(e) => void handleDrop(e, theme.id)}
                ondragend={handleDragEnd}
                class="group relative flex items-center rounded-lg transition {isActive
                  ? 'bg-white/10 text-white'
                  : 'text-slate-300 hover:bg-white/5 hover:text-white'} {dragOverThemeId ===
                  theme.id && draggedThemeId !== theme.id
                  ? 'ring-2 ring-emerald-400/70'
                  : ''} {draggedThemeId === theme.id ? 'opacity-50' : ''}"
              >
                <button
                  type="button"
                  aria-current={isActive ? 'page' : undefined}
                  onclick={() => onSelectNav({ kind: 'theme', themeId: theme.id })}
                  class="flex min-w-0 flex-1 items-center gap-2.5 px-2.5 py-2 text-left text-sm font-medium"
                >
                  <ThemeIcon icon={theme.icon} class="h-4 w-4 shrink-0 {colorOption.iconClass}" />
                  <span class="truncate">{theme.name}</span>
                </button>

                <div
                  class="flex shrink-0 items-center gap-0.5 pr-1.5 opacity-0 transition group-focus-within:opacity-100 group-hover:opacity-100"
                >
                  <button
                    type="button"
                    aria-label="Edit Theme {theme.name}"
                    title="Edit Theme"
                    onclick={() => openEditThemeModal(theme)}
                    class="rounded p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
                  >
                    <Pencil class="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    aria-label="Delete Theme {theme.name}"
                    title="Delete Theme"
                    onclick={() => (deletingTheme = theme)}
                    class="rounded p-1 text-slate-400 transition hover:bg-rose-500/20 hover:text-rose-300"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                  </button>
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    </nav>
  </aside>

  <!-- Main light content area -->
  <div class="flex min-w-0 flex-1 flex-col">
    <!-- Top bar -->
    <header
      class="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-slate-200 bg-white px-6"
    >
      <div class="flex min-w-0 items-center gap-2.5">
        {#if activeTheme}
          {@const activeColor = getThemeColorOption(activeTheme.color)}
          <span
            class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg {activeColor.badgeBgClass} {activeColor.badgeTextClass}"
          >
            <ThemeIcon icon={activeTheme.icon} class="h-4 w-4" />
          </span>
        {/if}
        <h1 class="truncate text-base font-semibold tracking-tight text-slate-900">
          {sectionHeading}
        </h1>

        <!-- Lessons | Assets segmented tab switcher -->
        <div
          role="tablist"
          aria-label="Workspace view"
          class="inline-flex shrink-0 items-center rounded-lg border border-slate-200 bg-slate-100/80 p-0.5"
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'lessons'}
            onclick={() => void onSelectTab('lessons')}
            class="rounded-md px-2.5 py-1 text-xs font-semibold transition {activeTab === 'lessons'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-500 hover:text-slate-800'}"
          >
            Lessons
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === 'assets'}
            onclick={() => void onSelectTab('assets')}
            class="rounded-md px-2.5 py-1 text-xs font-semibold transition {activeTab === 'assets'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-500 hover:text-slate-800'}"
          >
            Assets
          </button>
        </div>

        <span class="hidden text-xs text-slate-400 sm:inline">
          {#if activeTab === 'assets'}
            ({assets.length} {assets.length === 1 ? 'Asset' : 'Assets'})
          {:else}
            ({lessons.length} {lessons.length === 1 ? 'Lesson' : 'Lessons'})
          {/if}
        </span>

        {#if activeTab === 'lessons' && activeTag}
          <span
            data-testid="active-tag-filter"
            class="inline-flex items-center gap-1 rounded-md border border-amber-300 bg-amber-50 py-0.5 pl-2 pr-1 text-xs font-medium text-amber-900"
          >
            <Hash class="h-3 w-3 shrink-0 text-amber-500" />
            <span class="max-w-[160px] truncate">{activeTag.name}</span>
            <button
              type="button"
              aria-label="Clear Tag filter"
              onclick={() => void onClearTagFilter()}
              class="rounded p-0.5 text-amber-700 transition hover:bg-amber-200/70 hover:text-amber-950"
            >
              <X class="h-3 w-3" />
            </button>
          </span>
        {/if}
      </div>

      <div class="flex shrink-0 items-center gap-2.5">
        <!-- Instant search input -->
        <div class="relative flex w-56 items-center sm:w-72">
          <Search
            class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-slate-400"
            aria-hidden="true"
          />
          <input
            type="search"
            aria-label={activeTab === 'assets' ? 'Search Assets' : 'Search Lessons'}
            placeholder={activeTab === 'assets'
              ? 'Search Assets, filenames, notes, Tags…'
              : 'Search Lessons, notes, Props, Tags, Assets…'}
            value={searchQuery}
            oninput={handleSearchInput}
            onkeydown={handleSearchKeydown}
            class="w-full rounded-lg border border-slate-200 bg-slate-50 py-1.5 pl-8 pr-7 text-xs text-slate-900 placeholder:text-slate-400 transition focus:border-slate-400 focus:bg-white focus:outline-none"
          />
          {#if searchQuery.length > 0}
            <button
              type="button"
              aria-label="Clear search"
              title="Clear search"
              onclick={() => void onClearSearch()}
              class="absolute right-1.5 rounded p-0.5 text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          {/if}
        </div>

        {#if !activeLesson}
          <!-- Grid / List view toggle -->
          <div
            role="group"
            aria-label="View mode"
            class="inline-flex items-center rounded-lg border border-slate-200 bg-slate-50 p-0.5"
          >
            <button
              type="button"
              aria-label="Grid view"
              aria-pressed={viewMode === 'grid'}
              onclick={() => onSetViewMode('grid')}
              class="rounded-md p-1.5 transition {viewMode === 'grid'
                ? 'bg-white text-slate-900 shadow-xs'
                : 'text-slate-400 hover:text-slate-700'}"
            >
              <LayoutGrid class="h-4 w-4" />
            </button>
            <button
              type="button"
              aria-label="List view"
              aria-pressed={viewMode === 'list'}
              onclick={() => onSetViewMode('list')}
              class="rounded-md p-1.5 transition {viewMode === 'list'
                ? 'bg-white text-slate-900 shadow-xs'
                : 'text-slate-400 hover:text-slate-700'}"
            >
              <List class="h-4 w-4" />
            </button>
          </div>
        {/if}

        {#if !activeLesson && activeTab === 'assets'}
          <AddFilesSplitButton
            variant="primary"
            disabled={isImportingAssets}
            onPickFiles={(moveOriginals) => onPickAndImportStandaloneAssets(moveOriginals)}
          />
          <button
            type="button"
            onclick={openNewTextAssetFromAssetsTab}
            class="inline-flex items-center gap-1.5 rounded-lg border border-amber-200 bg-amber-50/80 px-3 py-1.5 text-xs font-semibold text-amber-900 shadow-2xs transition hover:border-amber-300 hover:bg-amber-50"
          >
            <StickyNote class="h-3.5 w-3.5 text-amber-600" />
            <span>New Text Asset</span>
          </button>
        {:else}
          <button
            type="button"
            onclick={() => void onCreateLesson()}
            class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800"
          >
            <Plus class="h-3.5 w-3.5" />
            <span>New Lesson</span>
          </button>
        {/if}

        <!-- Collapsible Weekly Bundle toggle with live count badge -->
        <button
          type="button"
          aria-label="Toggle Bundle drawer"
          aria-expanded={bundleDrawerOpen}
          onclick={onToggleBundleDrawer}
          class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-semibold transition {bundleDrawerOpen
            ? 'border-emerald-300 bg-emerald-50 text-emerald-800'
            : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'}"
        >
          <Package class="h-3.5 w-3.5 {bundleItems.length > 0 ? 'text-emerald-600' : 'text-slate-400'}" />
          <span>Bundle</span>
          <span
            data-testid="bundle-count-badge"
            class="inline-flex min-w-[18px] items-center justify-center rounded-full px-1.5 py-0.2 text-[10px] font-bold {bundleItems.length >
            0
              ? 'bg-emerald-500 text-white'
              : 'bg-slate-100 text-slate-500'}"
          >
            {bundleItems.length}
          </span>
        </button>
      </div>
    </header>

    {#if !activeLesson && hasActiveSearch && isScopedFilter}
      <div
        data-testid="search-scope-banner"
        class="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50/90 px-6 py-2 text-xs text-slate-600"
      >
        <span>
          Searching for <span class="font-semibold text-slate-900">"{trimmedSearch}"</span> in
          <span class="font-semibold text-slate-900">{activeScopeLabel}</span>
        </span>
        {#if activeTab === 'assets'}
          <button
            type="button"
            onclick={() => void onSearchAllAssets()}
            class="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs font-semibold text-slate-800 shadow-2xs transition hover:bg-slate-100"
          >
            Search All Assets
          </button>
        {:else}
          <button
            type="button"
            onclick={() => void onSearchAllLessons()}
            class="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs font-semibold text-slate-800 shadow-2xs transition hover:bg-slate-100"
          >
            Search All Lessons
          </button>
        {/if}
      </div>
    {/if}

    {#if !activeLesson && activeTab === 'assets'}
      <AssetFilterBar
        scopedTags={scopedAssetTags}
        selectedTagIds={assetFilterTagIds}
        selectedKind={assetFilterKind}
        unusedOnly={assetUnusedOnly}
        onToggleTag={onToggleAssetFilterTag}
        onSelectKind={onSelectAssetFilterKind}
        onToggleUnused={onToggleAssetUnusedOnly}
        onClearFilters={onClearAssetFilters}
      />
    {/if}

    {#if errorMessage}
      <div
        role="alert"
        class="mx-6 mt-4 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-800"
      >
        <span>{errorMessage}</span>
        <button
          type="button"
          onclick={onDismissError}
          class="text-xs font-medium text-rose-700 hover:text-rose-900"
        >
          Dismiss
        </button>
      </div>
    {/if}

    <!-- Main scrollable canvas + collapsible right-side Bundle drawer -->
    <div class="flex min-h-0 flex-1 overflow-hidden">
      <main class="min-w-0 flex-1 overflow-y-auto p-6">
        {#if activeLesson}
          <LessonDetail
            lesson={activeLesson}
            {themes}
            {tags}
            backLabel={sectionHeading}
            isSaving={isSavingLesson}
            {isImportingAssets}
            saveError={lessonSaveError}
            isInBundle={bundleLessonIds.includes(activeLesson.id)}
            onToggleInBundle={() => onToggleLessonInBundle(activeLesson)}
            onBack={onCloseLesson}
            {onUpdateLesson}
            {onSetLessonThemes}
            {onAttachTag}
            {onDetachTag}
            {onDeleteLesson}
            {onAddProp}
            {onUpdateProp}
            {onReorderProps}
            {onDeleteProp}
            {onPickAndImportAssets}
            {onImportAssets}
            {onListAssetsForPicker}
            {onListScopedAssetTagsForPicker}
            {onLinkAssets}
            onOpenNewTextAssetForLesson={openNewTextAssetFromLesson}
            onInspectAsset={(asset) => void onInspectAsset(asset)}
            {onSetLessonCoverAsset}
            {onUnlinkAsset}
            {onOpenAssetInDefaultApp}
            {onRevealAssetInFinder}
            {onSubscribeFileDrop}
            {onIsCommandKeyPressed}
            {resolveAssetUrl}
            onDismissSaveError={onDismissLessonSaveError}
          />
        {:else if activeTab === 'assets'}
          <FileDropOverlay
            scopeLabel={sectionHeading}
            {onSubscribeFileDrop}
            {onIsCommandKeyPressed}
            onDropFiles={(paths, moveOriginals) => onImportStandaloneAssets(paths, moveOriginals)}
          />
          {#if assets.length > 0}
            {#if viewMode === 'grid'}
              <AssetGrid
                {assets}
                {themes}
                {selectedAssetIds}
                {onToggleAssetSelection}
                {resolveAssetUrl}
                onInspectAsset={(asset) => void onInspectAsset(asset)}
                onRequestDeleteAsset={(asset) => void requestDeleteAssetFromList(asset)}
              />
            {:else}
              <AssetList
                {assets}
                {themes}
                {selectedAssetIds}
                {onToggleAssetSelection}
                {resolveAssetUrl}
                onInspectAsset={(asset) => void onInspectAsset(asset)}
                onRequestDeleteAsset={(asset) => void requestDeleteAssetFromList(asset)}
              />
            {/if}
          {:else}
            <div class="flex h-full min-h-[360px] flex-col items-center justify-center p-4">
              <div class="max-w-md text-center">
                <div
                  class="mx-auto mb-4 flex h-14 w-14 items-center justify-center rounded-2xl bg-white text-slate-400 shadow-sm ring-1 ring-slate-200"
                >
                  {#if hasActiveSearch}
                    <Search class="h-7 w-7" />
                  {:else}
                    <Layers class="h-7 w-7" />
                  {/if}
                </div>
                {#if hasActiveSearch && isAssetScopedFilter}
                  <h2 class="text-lg font-semibold text-slate-900">
                    No matching Assets in {activeScopeLabel}
                  </h2>
                  <p class="mt-1.5 text-sm text-slate-500">
                    No Assets matching "{trimmedSearch}" were found in {activeScopeLabel}. Try
                    broadening your search across All Assets.
                  </p>
                {:else if hasActiveSearch}
                  <h2 class="text-lg font-semibold text-slate-900">
                    No matching Assets in your Vault
                  </h2>
                  <p class="mt-1.5 text-sm text-slate-500">
                    No Assets matching "{trimmedSearch}" were found across titles, filenames, notes,
                    or Tags.
                  </p>
                {:else if hasActiveAssetFilters}
                  <h2 class="text-lg font-semibold text-slate-900">
                    No matching Assets in {sectionHeading}
                  </h2>
                  <p class="mt-1.5 text-sm text-slate-500">
                    No Assets match the active filters in {sectionHeading}.
                  </p>
                {:else if navSelection.kind === 'unassigned'}
                  <h2 class="text-lg font-semibold text-slate-900">No unassigned Assets</h2>
                  <p class="mt-1.5 text-sm text-slate-500">
                    Every Asset in your Vault is currently organized under a Theme.
                  </p>
                {:else}
                  <h2 class="text-lg font-semibold text-slate-900">
                    No Assets in {sectionHeading} yet
                  </h2>
                  <p class="mt-1.5 text-sm text-slate-500">
                    Import files inside a Lesson or add standalone Assets to build your reusable
                    teaching library.
                  </p>
                {/if}

                {#if hasActiveSearch || hasActiveAssetFilters}
                  <div class="mt-5 flex flex-wrap items-center justify-center gap-2.5">
                    {#if hasActiveSearch && isAssetScopedFilter}
                      <button
                        type="button"
                        onclick={() => void onSearchAllAssets()}
                        class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-slate-800"
                      >
                        <Layers class="h-3.5 w-3.5" />
                        Search All Assets
                      </button>
                    {/if}
                    {#if hasActiveSearch}
                      <button
                        type="button"
                        onclick={() => void onClearSearch()}
                        class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
                      >
                        <X class="h-3.5 w-3.5" />
                        Clear Search
                      </button>
                    {:else if hasActiveAssetFilters}
                      <button
                        type="button"
                        onclick={() => void onClearAssetFilters()}
                        class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
                      >
                        <X class="h-3.5 w-3.5" />
                        Clear Filters
                      </button>
                    {/if}
                  </div>
                {/if}
              </div>
            </div>
          {/if}

          <AssetSelectionBar
            selectedCount={selectedAssetIds.length}
            isBusy={isRunningBulkAction}
            onCreateLesson={() => void onCreateLessonFromSelectedAssets()}
            onOpenAddToLesson={() => void openAddToLessonModal()}
            onOpenBulkMeta={() => (bulkMetaModalOpen = true)}
            onClearSelection={onClearAssetSelection}
          />
        {:else if lessons.length > 0}
          {#if viewMode === 'grid'}
            <LessonGrid
              {lessons}
              {themes}
              {resolveAssetUrl}
              {bundleLessonIds}
              activeTagId={activeTag?.id ?? null}
              onOpenLesson={(id) => void onOpenLesson(id)}
              onSelectTag={(tagId) => void onSelectTag(tagId)}
              {onToggleLessonInBundle}
            />
          {:else}
            <LessonList
              {lessons}
              {themes}
              {bundleLessonIds}
              activeTagId={activeTag?.id ?? null}
              onOpenLesson={(id) => void onOpenLesson(id)}
              onSelectTag={(tagId) => void onSelectTag(tagId)}
              {onToggleLessonInBundle}
            />
          {/if}
        {:else}
        <!-- Clean empty state canvas -->
        <div class="flex h-full min-h-[360px] flex-col items-center justify-center p-4">
          <div class="max-w-md text-center">
            <div
              class="mx-auto mb-4 flex h-14 w-14 items-center justify-center rounded-2xl bg-white text-slate-400 shadow-sm ring-1 ring-slate-200"
            >
              {#if hasActiveSearch}
                <Search class="h-7 w-7" />
              {:else}
                <BookOpen class="h-7 w-7" />
              {/if}
            </div>
            {#if hasActiveSearch && isScopedFilter}
              <h2 class="text-lg font-semibold text-slate-900">
                No matching Lessons in {activeScopeLabel}
              </h2>
              <p class="mt-1.5 text-sm text-slate-500">
                No Lessons matching "{trimmedSearch}" were found in {activeScopeLabel}. Try
                broadening your search across All Lessons.
              </p>
            {:else if hasActiveSearch}
              <h2 class="text-lg font-semibold text-slate-900">
                No matching Lessons in your Vault
              </h2>
              <p class="mt-1.5 text-sm text-slate-500">
                No Lessons matching "{trimmedSearch}" were found across titles, notes, Props, Tags,
                or Assets.
              </p>
            {:else if activeTag}
              <h2 class="text-lg font-semibold text-slate-900">
                No Lessons tagged with #{activeTag.name}
              </h2>
              <p class="mt-1.5 text-sm text-slate-500">
                There are no matching Lessons in {sectionHeading} with this Tag.
              </p>
            {:else if vault.lessonCount === 0 && navSelection.kind === 'all'}
              <h2 class="text-lg font-semibold text-slate-900">Your Vault is empty</h2>
              <p class="mt-1.5 text-sm text-slate-500">
                This Vault is stored locally in <span class="font-medium text-slate-700"
                  >{vault.name}</span
                >. Create your first Theme and Lesson to start organizing teaching notes, Props, and
                Assets.
              </p>
            {:else if navSelection.kind === 'unassigned'}
              <h2 class="text-lg font-semibold text-slate-900">Nothing here yet</h2>
              <p class="mt-1.5 text-sm text-slate-500">
                Every Lesson is currently organized under a Theme, or create a quick draft Lesson
                here.
              </p>
            {:else}
              <h2 class="text-lg font-semibold text-slate-900">
                No Lessons in {sectionHeading} yet
              </h2>
              <p class="mt-1.5 text-sm text-slate-500">
                Create a new Lesson to automatically link it to {sectionHeading}.
              </p>
            {/if}

            <div class="mt-5 flex flex-wrap items-center justify-center gap-2.5">
              {#if hasActiveSearch}
                {#if isScopedFilter}
                  <button
                    type="button"
                    onclick={() => void onSearchAllLessons()}
                    class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-slate-800"
                  >
                    <Layers class="h-3.5 w-3.5" />
                    Search All Lessons
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => void onClearSearch()}
                  class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
                >
                  <X class="h-3.5 w-3.5" />
                  Clear Search
                </button>
              {:else if activeTag}
                <button
                  type="button"
                  onclick={() => void onClearTagFilter()}
                  class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
                >
                  <X class="h-3.5 w-3.5" />
                  Clear Tag Filter
                </button>
              {:else}
                {#if themes.length === 0}
                  <button
                    type="button"
                    onclick={openCreateThemeModal}
                    class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
                  >
                    <Plus class="h-3.5 w-3.5" />
                    Create First Theme
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => void onCreateLesson()}
                  class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-slate-800"
                >
                  <Plus class="h-3.5 w-3.5" />
                  Create First Lesson
                </button>
              {/if}
            </div>
          </div>
        </div>
      {/if}
      </main>

      {#if bundleDrawerOpen}
        <BundleDrawer
          items={bundleItems}
          estimate={bundleEstimate}
          sizeTier={bundleSizeTier}
          isEstimating={isEstimatingBundle}
          isExporting={isExportingBundle}
          lastExport={lastBundleExport}
          exportError={bundleExportError}
          {resolveAssetUrl}
          onReorder={onReorderBundle}
          onRemove={onRemoveLessonFromBundle}
          onClearAll={onClearBundle}
          onExport={onExportBundleZip}
          onClose={onCloseBundleDrawer}
          onDismissExportResult={onDismissBundleExportResult}
          onClearExportError={onClearBundleExportError}
        />
      {/if}
    </div>
  </div>
</div>

{#if themeModalMode}
  <ThemeModal
    mode={themeModalMode}
    theme={editingTheme}
    onSubmit={handleThemeModalSubmit}
    onClose={closeThemeModal}
  />
{/if}

{#if deletingTheme}
  <DeleteThemeDialog
    theme={deletingTheme}
    onConfirm={handleConfirmDeleteTheme}
    onClose={() => (deletingTheme = null)}
  />
{/if}

{#if pendingTrashOriginals}
  <TrashOriginalsToast
    pending={pendingTrashOriginals}
    isTrashing={isTrashingOriginals}
    onTrashOriginals={onTrashPendingOriginals}
    onDismiss={onDismissTrashOriginalsToast}
  />
{:else if importMoveNotice}
  <div
    role="status"
    aria-live="polite"
    data-testid="import-move-toast"
    class="fixed bottom-5 right-5 z-40 flex max-w-md items-center gap-3 rounded-2xl border border-amber-500/30 bg-slate-900 px-4 py-3 text-white shadow-xl"
  >
    <CheckCircle2 class="h-5 w-5 shrink-0 text-amber-400" />
    <div class="min-w-0 flex-1">
      <p class="text-xs font-medium text-white">
        Moved {importMoveNotice.importedCount}
        {importMoveNotice.importedCount === 1 ? 'file' : 'files'} into your Vault.
      </p>
      <p class="mt-0.5 text-[11px] text-slate-400">
        {#if importMoveNotice.trashedCount > 0}
          {importMoveNotice.trashedCount}
          {importMoveNotice.trashedCount === 1 ? 'original was' : 'originals were'} moved to macOS
          Trash.
        {:else}
          Files were already inside your Vault and left untouched.
        {/if}
      </p>
    </div>
    <button
      type="button"
      aria-label="Dismiss move confirmation"
      title="Dismiss"
      onclick={onDismissImportMoveNotice}
      class="rounded-lg p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
    >
      <X class="h-4 w-4" />
    </button>
  </div>
{/if}

{#if addToLessonModalOpen && selectedAssetIds.length > 0}
  <AddToLessonModal
    selectedCount={selectedAssetIds.length}
    lessons={pickerLessons}
    {themes}
    isSubmitting={isRunningBulkAction}
    onSelectLesson={handleLinkToExistingLesson}
    onClose={() => (addToLessonModalOpen = false)}
  />
{/if}

{#if bulkMetaModalOpen && selectedAssetIds.length > 0}
  <BulkAssetMetaModal
    selectedCount={selectedAssetIds.length}
    allTags={tags}
    {themes}
    isSubmitting={isRunningBulkAction}
    onApply={handleBulkAddMetadata}
    onClose={() => (bulkMetaModalOpen = false)}
  />
{/if}

{#if newTextAssetContext}
  <NewTextAssetModal
    {themes}
    allTags={tags}
    initialThemeIds={newTextAssetContext.themeIds}
    initialTagNames={newTextAssetContext.tagNames}
    lessonId={newTextAssetContext.lessonId}
    lessonTitle={newTextAssetContext.lessonTitle}
    onSubmit={onCreateTextAsset}
    onClose={() => (newTextAssetContext = null)}
  />
{/if}

{#if inspectedAsset}
  {@const isLinkedToActiveLesson =
    activeLesson !== null && activeLesson.assets.some((a) => a.id === inspectedAsset.id)}
  {@const isCoverInActiveLesson =
    activeLesson !== null && activeLesson.coverAsset?.id === inspectedAsset.id}
  <AssetInspectorDrawer
    asset={inspectedAsset}
    {themes}
    allTags={tags}
    usedInLessons={inspectedAssetLessons}
    isLoadingLessons={isLoadingInspectedAssetLessons}
    isSaving={isSavingAsset}
    saveError={assetSaveError}
    {isCoverInActiveLesson}
    canSetAsCoverInActiveLesson={isLinkedToActiveLesson}
    {resolveAssetUrl}
    {onUpdateAsset}
    {onSetAssetThemes}
    onAttachTag={onAttachTagToAsset}
    onDetachTag={onDetachTagFromAsset}
    onSetAsCover={activeLesson
      ? async (assetId) => {
          await onSetLessonCoverAsset(activeLesson.id, assetId);
        }
      : undefined}
    onOpenInDefaultApp={onOpenAssetInDefaultApp}
    onRevealInFinder={onRevealAssetInFinder}
    onJumpToLesson={onJumpToLessonFromInspector}
    {onDeleteAsset}
    onDismissSaveError={onDismissAssetSaveError}
    onClose={onCloseAssetInspector}
  />
{/if}

{#if deletingAsset}
  <DeleteAssetDialog
    asset={deletingAsset}
    affectedLessons={deletingAssetLessons}
    isLoadingLessons={isLoadingDeletingAssetLessons}
    onConfirm={handleConfirmDeleteAsset}
    onClose={() => {
      deletingAsset = null;
      deletingAssetLessons = [];
    }}
  />
{/if}
