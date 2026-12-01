<script lang="ts">
  import { onMount } from 'svelte';
  import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
  import { createTauriDesktopShellAdapter } from '$lib/adapter/tauriDesktopShell';
  import type { VaultClient } from '$lib/adapter/vaultClient';
  import AppShell from '$lib/components/AppShell.svelte';
  import VaultPicker from '$lib/components/VaultPicker.svelte';
  import { createVaultStore } from '$lib/store/vaultStore.svelte';

  interface Props {
    vault?: VaultClient;
    shell?: DesktopShellAdapter;
  }

  let { vault, shell }: Props = $props();

  const effectiveShell = (() => shell ?? createTauriDesktopShellAdapter())();
  const vaultStore = (() => createVaultStore({ vault, shell: effectiveShell }))();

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
    inspectedAsset={vaultStore.inspector.asset}
    inspectedAssetLessons={vaultStore.inspector.lessons}
    isLoadingInspectedAssetLessons={vaultStore.inspector.isLoadingLessons}
    assetSaveError={vaultStore.inspector.saveError}
    isSavingAsset={vaultStore.inspector.isSaving}
    navSelection={vaultStore.navSelection}
    activeTab={vaultStore.activeTab}
    viewMode={vaultStore.viewMode}
    searchQuery={vaultStore.searchQuery}
    errorMessage={vaultStore.errorMessage}
    lessonSaveError={vaultStore.lessonSaveError}
    isSavingLesson={vaultStore.isSavingLesson}
    isImportingAssets={vaultStore.import.isImporting}
    pendingTrashOriginals={vaultStore.import.pendingTrashOriginals}
    importMoveNotice={vaultStore.import.moveNotice}
    isTrashingOriginals={vaultStore.import.isTrashingOriginals}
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
      vaultStore.import.pickAndImport({ lessonId, moveOriginals })}
    onImportAssets={(lessonId, sourcePaths, moveOriginals) =>
      vaultStore.import.importFiles({ lessonId, sourcePaths, moveOriginals })}
    onPickAndImportStandaloneAssets={(moveOriginals) =>
      vaultStore.import.pickAndImport({ lessonId: null, moveOriginals })}
    onImportStandaloneAssets={(sourcePaths, moveOriginals) =>
      vaultStore.import.importFiles({ lessonId: null, sourcePaths, moveOriginals })}
    onListAssetsForPicker={(options) => vaultStore.listAssetsForPicker(options)}
    onListScopedAssetTagsForPicker={(filter) => vaultStore.listScopedAssetTagsForPicker(filter)}
    onLinkAssets={(lessonId, assetIds) => vaultStore.linkAssetsToLesson(lessonId, assetIds)}
    onSetLessonCoverAsset={(lessonId, assetId) => vaultStore.setLessonCoverAsset(lessonId, assetId)}
    onTrashPendingOriginals={() => vaultStore.import.trashPendingOriginals()}
    onDismissTrashOriginalsToast={() => vaultStore.import.dismissTrashToast()}
    onDismissImportMoveNotice={() => vaultStore.import.dismissMoveNotice()}
    onUnlinkAsset={(lessonId, assetId) => vaultStore.unlinkAssetFromLesson(lessonId, assetId)}
    onCreateTextAsset={(input) => vaultStore.createTextAsset(input)}
    onInspectAsset={(asset) => vaultStore.inspector.open(asset)}
    onCloseAssetInspector={() => vaultStore.inspector.close()}
    onJumpToLessonFromInspector={(lessonId) => vaultStore.inspector.jumpToLesson(lessonId)}
    onUpdateAsset={(input) => vaultStore.inspector.updateAsset(input)}
    onSetAssetThemes={(assetId, themeIds) => vaultStore.inspector.setThemes(assetId, themeIds)}
    onAttachTagToAsset={(assetId, name) => vaultStore.inspector.attachTag(assetId, name)}
    onDetachTagFromAsset={(assetId, tagId) => vaultStore.inspector.detachTag(assetId, tagId)}
    onListAssetLessons={(assetId) => vaultStore.listAssetLessons(assetId)}
    onDeleteAsset={(assetId) => vaultStore.deleteAsset(assetId)}
    onDismissAssetSaveError={() => vaultStore.inspector.clearSaveError()}
    onOpenAssetInDefaultApp={(assetId) => vaultStore.openAssetInDefaultApp(assetId)}
    onRevealAssetInFinder={(assetId) => vaultStore.revealAssetInFinder(assetId)}
    onSubscribeFileDrop={(handler) => effectiveShell.onFileDrop(handler)}
    onIsCommandKeyPressed={() => effectiveShell.isCommandKeyPressed()}
    resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
    bundleItems={vaultStore.bundle.items}
    bundleLessonIds={vaultStore.bundle.lessonIds}
    bundleDrawerOpen={vaultStore.bundle.drawerOpen}
    bundleEstimate={vaultStore.bundle.estimate}
    bundleSizeTier={vaultStore.bundle.sizeTier}
    isEstimatingBundle={vaultStore.bundle.isEstimating}
    isExportingBundle={vaultStore.bundle.isExporting}
    lastBundleExport={vaultStore.bundle.lastExport}
    bundleExportError={vaultStore.bundle.exportError}
    onToggleBundleDrawer={() => vaultStore.bundle.toggleDrawer()}
    onCloseBundleDrawer={() => vaultStore.bundle.setDrawerOpen(false)}
    onToggleLessonInBundle={(lesson) => vaultStore.bundle.toggleLesson(lesson)}
    onRemoveLessonFromBundle={(lessonId) => vaultStore.bundle.removeLesson(lessonId)}
    onReorderBundle={(orderedIds) => vaultStore.bundle.reorder(orderedIds)}
    onClearBundle={() => vaultStore.bundle.clear()}
    onExportBundleZip={() => vaultStore.bundle.exportZip()}
    onDismissBundleExportResult={() => vaultStore.bundle.dismissExportResult()}
    onClearBundleExportError={() => vaultStore.bundle.clearExportError()}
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
