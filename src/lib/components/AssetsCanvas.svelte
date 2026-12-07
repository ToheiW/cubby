<script lang="ts">
  import { Layers, Plus, Search, StickyNote, Upload, X } from 'lucide-svelte';
  import {
    useAssetImport,
    useAssetInspector,
    useVaultStore,
  } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import type { Asset, AssetGroup, LessonSummary } from '$lib/types';
  import {
    getActiveScopeLabel,
    getSectionHeading,
    isAssetScopedFilter,
  } from '$lib/utils/vaultScope';
  import AddToGroupModal from './AddToGroupModal.svelte';
  import AddToLessonModal from './AddToLessonModal.svelte';
  import AssetGrid from './AssetGrid.svelte';
  import AssetList from './AssetList.svelte';
  import AssetSelectionBar from './AssetSelectionBar.svelte';
  import BulkAssetMetaModal from './BulkAssetMetaModal.svelte';
  import DeleteAssetDialog from './DeleteAssetDialog.svelte';
  import DeleteAssetGroupDialog from './DeleteAssetGroupDialog.svelte';
  import FileDropOverlay from './FileDropOverlay.svelte';

  const vaultStore = useVaultStore();
  const assetImport = useAssetImport();
  const inspector = useAssetInspector();
  const shellModals = useShellModals();

  let addToLessonModalOpen = $state(false);
  let pickerLessons = $state<LessonSummary[]>([]);
  let addToGroupModalOpen = $state(false);
  let pickerGroups = $state<AssetGroup[]>([]);
  let bulkMetaModalOpen = $state(false);
  let deletingAsset = $state<Asset | null>(null);
  let deletingAssetLessons = $state<LessonSummary[]>([]);
  let isLoadingDeletingAssetLessons = $state(false);
  let deletingGroup = $state<AssetGroup | null>(null);
  let deletingGroupLessons = $state<LessonSummary[]>([]);
  let isLoadingDeletingGroupLessons = $state(false);

  const sectionHeading = $derived(
    getSectionHeading(vaultStore.navSelection, vaultStore.activeTheme)
  );
  const trimmedSearch = $derived(vaultStore.searchQuery.trim());
  const hasActiveSearch = $derived(trimmedSearch.length > 0);
  const isScopedFilter = $derived(
    isAssetScopedFilter(vaultStore.navSelection, vaultStore.hasActiveAssetFilters)
  );
  const activeScopeLabel = $derived(getActiveScopeLabel(vaultStore, 'assets'));
  const totalSelectedCount = $derived(
    vaultStore.selectedAssetIds.length + vaultStore.selectedAssetGroupIds.length
  );

  function openNewTextAsset() {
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

  async function openAddToGroupModal() {
    pickerGroups = await vaultStore.listAllAssetGroups();
    addToGroupModalOpen = true;
  }

  async function handleAddToExistingGroup(groupId: string) {
    const updated = await vaultStore.addSelectedAssetsToGroup(groupId);
    if (updated) {
      addToGroupModalOpen = false;
    }
  }

  async function openAddToLessonModal() {
    pickerLessons = await vaultStore.listAllLessons();
    addToLessonModalOpen = true;
  }

  async function handleLinkToExistingLesson(lessonId: string) {
    const updated = await vaultStore.linkSelectedAssetsToLesson(lessonId);
    if (updated) {
      addToLessonModalOpen = false;
    }
  }

  async function handleBulkAddMetadata(tagNames: string[], themeIds: string[]) {
    const ok = await vaultStore.bulkAddAssetMetadata(tagNames, themeIds);
    if (ok) {
      bulkMetaModalOpen = false;
    }
  }

  async function requestDeleteAssetFromList(asset: Asset) {
    deletingAsset = asset;
    deletingAssetLessons = [];
    isLoadingDeletingAssetLessons = true;
    try {
      deletingAssetLessons = await vaultStore.listAssetLessons(asset.id);
    } finally {
      isLoadingDeletingAssetLessons = false;
    }
  }

  async function handleConfirmDeleteAsset() {
    if (!deletingAsset) {
      return;
    }
    const deleted = await vaultStore.deleteAsset(deletingAsset.id);
    if (deleted) {
      deletingAsset = null;
      deletingAssetLessons = [];
    }
  }

  async function requestDeleteGroupFromList(group: AssetGroup) {
    deletingGroup = group;
    deletingGroupLessons = [];
    isLoadingDeletingGroupLessons = true;
    try {
      deletingGroupLessons = await vaultStore.listAssetGroupLessons(group.id);
    } finally {
      isLoadingDeletingGroupLessons = false;
    }
  }

  async function handleConfirmDeleteGroup(deleteAssets: boolean) {
    if (!deletingGroup) {
      return;
    }
    const ok = await vaultStore.deleteAssetGroup(deletingGroup.id, deleteAssets);
    if (ok) {
      deletingGroup = null;
      deletingGroupLessons = [];
    }
  }
</script>

{#if !inspector.group}
  <FileDropOverlay
    scopeLabel={sectionHeading}
    onDropFiles={(paths, moveOriginals) =>
      assetImport.importFiles({ lessonId: null, sourcePaths: paths, moveOriginals })}
  />
{/if}

{#if vaultStore.assetLibraryItems.length > 0}
  {#if vaultStore.viewMode === 'grid'}
    <AssetGrid
      items={vaultStore.assetLibraryItems}
      themes={vaultStore.themes}
      activeTagIds={vaultStore.assetFilterTagIds}
      selectedAssetIds={vaultStore.selectedAssetIds}
      selectedGroupIds={vaultStore.selectedAssetGroupIds}
      onToggleAssetSelection={(assetId) => vaultStore.toggleAssetSelection(assetId)}
      onToggleGroupSelection={(groupId) => vaultStore.toggleAssetGroupSelection(groupId)}
      onSelectTag={(tagId) => void vaultStore.toggleAssetFilterTag(tagId)}
      resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
      onInspectAsset={(asset) => void inspector.open(asset)}
      onInspectGroup={(group) => void inspector.openGroup(group)}
      onRequestDeleteAsset={(asset) => void requestDeleteAssetFromList(asset)}
      onRequestDeleteGroup={(group) => void requestDeleteGroupFromList(group)}
      onDropAssetOntoGroup={(assetId, groupId) => void vaultStore.addAssetsToGroup(groupId, [assetId])}
      onDropAssetOntoAsset={(sourceAssetId, targetAssetId) =>
        void vaultStore.createAssetGroupFromAssets([targetAssetId, sourceAssetId])}
    />
  {:else}
    <AssetList
      items={vaultStore.assetLibraryItems}
      themes={vaultStore.themes}
      activeTagIds={vaultStore.assetFilterTagIds}
      selectedAssetIds={vaultStore.selectedAssetIds}
      selectedGroupIds={vaultStore.selectedAssetGroupIds}
      onToggleAssetSelection={(assetId) => vaultStore.toggleAssetSelection(assetId)}
      onToggleGroupSelection={(groupId) => vaultStore.toggleAssetGroupSelection(groupId)}
      onSelectTag={(tagId) => void vaultStore.toggleAssetFilterTag(tagId)}
      resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
      onInspectAsset={(asset) => void inspector.open(asset)}
      onInspectGroup={(group) => void inspector.openGroup(group)}
      onRequestDeleteAsset={(asset) => void requestDeleteAssetFromList(asset)}
      onRequestDeleteGroup={(group) => void requestDeleteGroupFromList(group)}
      onDropAssetOntoGroup={(assetId, groupId) => void vaultStore.addAssetsToGroup(groupId, [assetId])}
      onDropAssetOntoAsset={(sourceAssetId, targetAssetId) =>
        void vaultStore.createAssetGroupFromAssets([targetAssetId, sourceAssetId])}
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
      {#if hasActiveSearch && isScopedFilter}
        <h2 class="text-lg font-semibold text-slate-900">
          No matching Assets in {activeScopeLabel}
        </h2>
        <p class="mt-1.5 text-sm text-slate-500">
          No Assets matching "{trimmedSearch}" were found in {activeScopeLabel}. Try broadening
          your search across All Assets.
        </p>
      {:else if hasActiveSearch}
        <h2 class="text-lg font-semibold text-slate-900">No matching Assets in your Vault</h2>
        <p class="mt-1.5 text-sm text-slate-500">
          No Assets matching "{trimmedSearch}" were found across titles, filenames, notes, or Tags.
        </p>
      {:else if vaultStore.hasActiveAssetFilters}
        <h2 class="text-lg font-semibold text-slate-900">
          No matching Assets in {sectionHeading}
        </h2>
        <p class="mt-1.5 text-sm text-slate-500">
          No Assets match the active filters in {sectionHeading}.
        </p>
      {:else if vaultStore.navSelection.kind === 'unassigned'}
        <h2 class="text-lg font-semibold text-slate-900">No Assets without a Theme</h2>
        <p class="mt-1.5 text-sm text-slate-500">
          Every Asset in your Vault is currently organized under a Theme.
        </p>
      {:else}
        <h2 class="text-lg font-semibold text-slate-900">No Assets in {sectionHeading} yet</h2>
        <p class="mt-1.5 text-sm text-slate-500">
          Import files inside a Lesson or add standalone Assets to build your reusable teaching
          Vault.
        </p>
      {/if}

      {#if hasActiveSearch || vaultStore.hasActiveAssetFilters}
        <div class="mt-5 flex flex-wrap items-center justify-center gap-2.5">
          {#if hasActiveSearch && isScopedFilter}
            <button
              type="button"
              onclick={() => void vaultStore.searchAllAssets()}
              class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-slate-800"
            >
              <Layers class="h-3.5 w-3.5" />
              Search All Assets
            </button>
          {/if}
          {#if hasActiveSearch}
            <button
              type="button"
              onclick={() => void vaultStore.clearSearch()}
              class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
            >
              <X class="h-3.5 w-3.5" />
              Clear Search
            </button>
          {:else if vaultStore.hasActiveAssetFilters}
            <button
              type="button"
              onclick={() => void vaultStore.clearAssetFilters()}
              class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
            >
              <X class="h-3.5 w-3.5" />
              Clear Filters
            </button>
          {/if}
        </div>
      {:else}
        <div class="mt-5 flex flex-wrap items-center justify-center gap-2.5">
          <button
            type="button"
            disabled={assetImport.isImporting}
            onclick={() => void assetImport.pickAndImport({ lessonId: null, moveOriginals: false })}
            class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-slate-800 disabled:opacity-60"
          >
            <Plus class="h-3.5 w-3.5" />
            <span>Add Files…</span>
          </button>
          <button
            type="button"
            onclick={openNewTextAsset}
            class="inline-flex items-center gap-1.5 rounded-xl border border-amber-200 bg-amber-50/70 px-4 py-2 text-xs font-semibold text-amber-900 shadow-xs transition hover:border-amber-300 hover:bg-amber-50"
          >
            <StickyNote class="h-3.5 w-3.5 text-amber-600" />
            <span>New Text Asset</span>
          </button>
        </div>
        <p class="mt-3 inline-flex items-center gap-1.5 text-xs text-slate-500">
          <Upload class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
          <span>Or drag and drop files anywhere onto this canvas to import them.</span>
        </p>
      {/if}
    </div>
  </div>
{/if}

<AssetSelectionBar
  selectedCount={totalSelectedCount}
  selectedGroupCount={vaultStore.selectedAssetGroupIds.length}
  canGroup={vaultStore.selectedAssetIds.length >= 2 && vaultStore.selectedAssetGroupIds.length === 0}
  canAddToGroup={vaultStore.selectedAssetIds.length >= 1 &&
    vaultStore.selectedAssetGroupIds.length === 0}
  isBusy={vaultStore.isRunningBulkAction}
  onCreateGroup={() => void vaultStore.createAssetGroupFromSelected()}
  onOpenAddToGroup={() => void openAddToGroupModal()}
  onCreateLesson={() => void vaultStore.createLessonFromSelectedAssets()}
  onOpenAddToLesson={() => void openAddToLessonModal()}
  onOpenBulkMeta={() => (bulkMetaModalOpen = true)}
  onClearSelection={() => vaultStore.clearSelectedAssets()}
/>

{#if addToGroupModalOpen && vaultStore.selectedAssetIds.length > 0}
  <AddToGroupModal
    selectedCount={vaultStore.selectedAssetIds.length}
    groups={pickerGroups}
    themes={vaultStore.themes}
    isSubmitting={vaultStore.isRunningBulkAction}
    onSelectGroup={handleAddToExistingGroup}
    onClose={() => (addToGroupModalOpen = false)}
  />
{/if}

{#if addToLessonModalOpen && vaultStore.selectedAssetIds.length + vaultStore.selectedAssetGroupIds.length > 0}
  <AddToLessonModal
    selectedCount={vaultStore.selectedAssetIds.length + vaultStore.selectedAssetGroupIds.length}
    lessons={pickerLessons}
    themes={vaultStore.themes}
    isSubmitting={vaultStore.isRunningBulkAction}
    onSelectLesson={handleLinkToExistingLesson}
    onClose={() => (addToLessonModalOpen = false)}
  />
{/if}

{#if bulkMetaModalOpen && totalSelectedCount > 0}
  <BulkAssetMetaModal
    selectedCount={totalSelectedCount}
    selectedGroupCount={vaultStore.selectedAssetGroupIds.length}
    allTags={vaultStore.tags}
    themes={vaultStore.themes}
    isSubmitting={vaultStore.isRunningBulkAction}
    onApply={handleBulkAddMetadata}
    onClose={() => (bulkMetaModalOpen = false)}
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

{#if deletingGroup}
  <DeleteAssetGroupDialog
    group={deletingGroup}
    affectedLessons={deletingGroupLessons}
    isLoadingLessons={isLoadingDeletingGroupLessons}
    onUngroupAndKeep={() => handleConfirmDeleteGroup(false)}
    onDeleteGroupAndAssets={() => handleConfirmDeleteGroup(true)}
    onClose={() => {
      deletingGroup = null;
      deletingGroupLessons = [];
    }}
  />
{/if}
