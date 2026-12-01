<script lang="ts">
  import { onMount } from 'svelte';
  import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
  // TEMPORARY SHIM — delete in Ticket 07
  import type { VaultAdapter } from '$lib/adapter/vaultAdapter';
  import type { VaultClient } from '$lib/adapter/vaultClient';
  import AppShell from '$lib/components/AppShell.svelte';
  import VaultPicker from '$lib/components/VaultPicker.svelte';
  import { createVaultStore } from '$lib/store/vaultStore.svelte';

  interface Props {
    vault?: VaultClient;
    shell?: DesktopShellAdapter;
    /** TEMPORARY SHIM — delete in Ticket 07 once App.test.ts migrates onto { vault, shell }. */
    adapter?: VaultAdapter;
  }

  let { vault, shell, adapter }: Props = $props();

  const vaultStore = (() =>
    adapter ? createVaultStore(adapter) : createVaultStore({ vault, shell }))();

  onMount(() => {
    void vaultStore.initialize();
  });
</script>

{#if vaultStore.status === 'loading'}
  <div class="flex h-full min-h-screen items-center justify-center bg-[#1e232a] text-sm text-slate-400">
    Opening Vault…
  </div>
{:else if vaultStore.status === 'ready' && vaultStore.activeVault}
  <AppShell
    vault={vaultStore.activeVault}
    themes={vaultStore.themes}
    tags={vaultStore.tags}
    scopedAssetTags={vaultStore.scopedAssetTags}
    lessons={vaultStore.lessons}
    assets={vaultStore.assets}
    activeTheme={vaultStore.activeTheme}
    activeTag={vaultStore.activeTag}
    assetFilterTagIds={vaultStore.assetFilterTagIds}
    assetFilterKind={vaultStore.assetFilterKind}
    assetUnusedOnly={vaultStore.assetUnusedOnly}
    selectedAssetIds={vaultStore.selectedAssetIds}
    isRunningBulkAction={vaultStore.isRunningBulkAction}
    activeLesson={vaultStore.activeLesson}
    inspectedAsset={vaultStore.inspectedAsset}
    inspectedAssetLessons={vaultStore.inspectedAssetLessons}
    isLoadingInspectedAssetLessons={vaultStore.isLoadingInspectedAssetLessons}
    assetSaveError={vaultStore.assetSaveError}
    isSavingAsset={vaultStore.isSavingAsset}
    navSelection={vaultStore.navSelection}
    activeTab={vaultStore.activeTab}
    viewMode={vaultStore.viewMode}
    searchQuery={vaultStore.searchQuery}
    errorMessage={vaultStore.errorMessage}
    lessonSaveError={vaultStore.lessonSaveError}
    isSavingLesson={vaultStore.isSavingLesson}
    isImportingAssets={vaultStore.isImportingAssets}
    pendingTrashOriginals={vaultStore.pendingTrashOriginals}
    importMoveNotice={vaultStore.importMoveNotice}
    isTrashingOriginals={vaultStore.isTrashingOriginals}
    isBusy={vaultStore.isBusy}
    onSelectNav={(selection) => vaultStore.selectNav(selection)}
    onSelectTab={(tab) => vaultStore.setActiveTab(tab)}
    onSelectTag={(tagId) => vaultStore.selectTagFilter(tagId)}
    onClearTagFilter={() => vaultStore.clearTagFilter()}
    onToggleAssetFilterTag={(tagId) => vaultStore.toggleAssetFilterTag(tagId)}
    onSelectAssetFilterKind={(kind) => vaultStore.setAssetFilterKind(kind)}
    onToggleAssetUnusedOnly={() => vaultStore.toggleAssetUnusedOnly()}
    onClearAssetFilters={() => vaultStore.clearAssetFilters()}
    onToggleAssetSelection={(assetId) => vaultStore.toggleAssetSelection(assetId)}
    onClearAssetSelection={() => vaultStore.clearSelectedAssets()}
    onCreateLessonFromSelectedAssets={() => vaultStore.createLessonFromSelectedAssets()}
    onLinkSelectedAssetsToLesson={(lessonId) => vaultStore.linkSelectedAssetsToLesson(lessonId)}
    onBulkAddAssetMetadata={(tagNames, themeIds) =>
      vaultStore.bulkAddAssetMetadata(tagNames, themeIds)}
    onListAllLessons={() => vaultStore.listAllLessons()}
    onSearchChange={(query) => vaultStore.setSearchQuery(query)}
    onClearSearch={() => vaultStore.clearSearch()}
    onSearchAllLessons={() => vaultStore.searchAllLessons()}
    onSearchAllAssets={() => vaultStore.searchAllAssets()}
    onSetViewMode={(mode) => vaultStore.setViewMode(mode)}
    onOpenVault={() => vaultStore.openExistingVault()}
    onCreateVault={() => vaultStore.createNewVault()}
    onCreateTheme={(input) => vaultStore.createTheme(input)}
    onUpdateTheme={(input) => vaultStore.updateTheme(input)}
    onReorderThemes={(orderedIds) => vaultStore.reorderThemes(orderedIds)}
    onDeleteTheme={(id) => vaultStore.deleteTheme(id)}
    onCreateLesson={() => vaultStore.createNewLesson()}
    onOpenLesson={(id) => vaultStore.openLesson(id)}
    onCloseLesson={() => vaultStore.closeLesson()}
    onUpdateLesson={(input) => vaultStore.updateLesson(input)}
    onSetLessonThemes={(lessonId, themeIds) => vaultStore.setLessonThemes(lessonId, themeIds)}
    onAttachTag={(lessonId, name) => vaultStore.attachTagToLesson(lessonId, name)}
    onDetachTag={(lessonId, tagId) => vaultStore.detachTagFromLesson(lessonId, tagId)}
    onDeleteLesson={(id) => vaultStore.deleteLesson(id)}
    onAddProp={(lessonId, label) => vaultStore.addProp(lessonId, label)}
    onUpdateProp={(id, label) => vaultStore.updateProp(id, label)}
    onReorderProps={(lessonId, orderedIds) => vaultStore.reorderProps(lessonId, orderedIds)}
    onDeleteProp={(id) => vaultStore.deleteProp(id)}
    onPickAndImportAssets={(lessonId, moveOriginals) =>
      vaultStore.pickAndImportFileAssets({ lessonId, moveOriginals })}
    onImportAssets={(lessonId, sourcePaths, moveOriginals) =>
      vaultStore.importFileAssets({ lessonId, sourcePaths, moveOriginals })}
    onPickAndImportStandaloneAssets={(moveOriginals) =>
      vaultStore.pickAndImportFileAssets({ lessonId: null, moveOriginals })}
    onImportStandaloneAssets={(sourcePaths, moveOriginals) =>
      vaultStore.importFileAssets({ lessonId: null, sourcePaths, moveOriginals })}
    onListAssetsForPicker={(options) => vaultStore.listAssetsForPicker(options)}
    onListScopedAssetTagsForPicker={(filter) => vaultStore.listScopedAssetTagsForPicker(filter)}
    onLinkAssets={(lessonId, assetIds) => vaultStore.linkAssetsToLesson(lessonId, assetIds)}
    onSetLessonCoverAsset={(lessonId, assetId) => vaultStore.setLessonCoverAsset(lessonId, assetId)}
    onTrashPendingOriginals={() => vaultStore.trashPendingOriginals()}
    onDismissTrashOriginalsToast={() => vaultStore.dismissTrashOriginalsToast()}
    onDismissImportMoveNotice={() => vaultStore.dismissImportMoveNotice()}
    onUnlinkAsset={(lessonId, assetId) => vaultStore.unlinkAssetFromLesson(lessonId, assetId)}
    onCreateTextAsset={(input) => vaultStore.createTextAsset(input)}
    onInspectAsset={(asset) => vaultStore.inspectAsset(asset)}
    onCloseAssetInspector={() => vaultStore.closeAssetInspector()}
    onJumpToLessonFromInspector={(lessonId) => vaultStore.jumpToLessonFromInspector(lessonId)}
    onUpdateAsset={(input) => vaultStore.updateAsset(input)}
    onSetAssetThemes={(assetId, themeIds) => vaultStore.setAssetThemes(assetId, themeIds)}
    onAttachTagToAsset={(assetId, name) => vaultStore.attachTagToAsset(assetId, name)}
    onDetachTagFromAsset={(assetId, tagId) => vaultStore.detachTagFromAsset(assetId, tagId)}
    onListAssetLessons={(assetId) => vaultStore.listAssetLessons(assetId)}
    onDeleteAsset={(assetId) => vaultStore.deleteAsset(assetId)}
    onDismissAssetSaveError={() => vaultStore.clearAssetSaveError()}
    onOpenAssetInDefaultApp={(assetId) => vaultStore.openAssetInDefaultApp(assetId)}
    onRevealAssetInFinder={(assetId) => vaultStore.revealAssetInFinder(assetId)}
    onSubscribeFileDrop={(handler) => vaultStore.subscribeFileDrop(handler)}
    onIsCommandKeyPressed={() => vaultStore.isCommandKeyPressed()}
    resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
    bundleItems={vaultStore.bundleItems}
    bundleLessonIds={vaultStore.bundleLessonIds}
    bundleDrawerOpen={vaultStore.bundleDrawerOpen}
    bundleEstimate={vaultStore.bundleEstimate}
    bundleSizeTier={vaultStore.bundleSizeTier}
    isEstimatingBundle={vaultStore.isEstimatingBundle}
    isExportingBundle={vaultStore.isExportingBundle}
    lastBundleExport={vaultStore.lastBundleExport}
    bundleExportError={vaultStore.bundleExportError}
    onToggleBundleDrawer={() => vaultStore.toggleBundleDrawer()}
    onCloseBundleDrawer={() => vaultStore.setBundleDrawerOpen(false)}
    onToggleLessonInBundle={(lesson) => vaultStore.toggleLessonInBundle(lesson)}
    onRemoveLessonFromBundle={(lessonId) => vaultStore.removeLessonFromBundle(lessonId)}
    onReorderBundle={(orderedIds) => vaultStore.reorderBundle(orderedIds)}
    onClearBundle={() => vaultStore.clearBundle()}
    onExportBundleZip={() => vaultStore.exportBundleZip()}
    onDismissBundleExportResult={() => vaultStore.dismissBundleExportResult()}
    onClearBundleExportError={() => vaultStore.clearBundleExportError()}
    onDismissError={() => vaultStore.clearError()}
    onDismissLessonSaveError={() => vaultStore.clearLessonSaveError()}
  />
{:else}
  <VaultPicker
    missingVaultPath={vaultStore.missingVaultPath}
    errorMessage={vaultStore.errorMessage}
    isBusy={vaultStore.isBusy}
    onCreateVault={() => void vaultStore.createNewVault()}
    onOpenVault={() => void vaultStore.openExistingVault()}
    onDismissError={() => vaultStore.clearError()}
  />
{/if}
