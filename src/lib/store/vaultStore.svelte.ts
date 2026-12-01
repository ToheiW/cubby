import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import { createTauriDesktopShellAdapter } from '$lib/adapter/tauriDesktopShell';
import { createTauriVaultClient } from '$lib/adapter/tauriVaultClient';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { getPdfRenderer } from '$lib/pdf/pdfRenderer';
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
  LessonDetail,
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
  VaultSnapshotInput,
  VaultTab,
  ViewMode,
} from '$lib/types';

export type VaultStatus = 'loading' | 'picker' | 'ready';

const WECHAT_AMBER_THRESHOLD_BYTES = 100 * 1024 * 1024;
const WECHAT_RED_THRESHOLD_BYTES = 200 * 1024 * 1024;

function emptyBundleEstimate(): BundleSizeEstimate {
  return {
    totalBytes: 0,
    assetCount: 0,
    missingAssets: [],
  };
}

function formatError(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  if (typeof err === 'string') {
    return err;
  }
  return 'An unexpected error occurred.';
}

export class VaultStore {
  status = $state<VaultStatus>('loading');
  activeVault = $state<VaultInfo | null>(null);
  missingVaultPath = $state<string | null>(null);
  errorMessage = $state<string | null>(null);
  isBusy = $state(false);
  navSelection = $state<NavSelection>({ kind: 'all' });
  activeTab = $state<VaultTab>('lessons');
  viewMode = $state<ViewMode>('grid');
  themes = $state<Theme[]>([]);
  tags = $state<Tag[]>([]);
  scopedAssetTags = $state<Tag[]>([]);
  activeTagId = $state<string | null>(null);
  assetFilterTagIds = $state<string[]>([]);
  assetFilterKind = $state<AssetKind | null>(null);
  assetUnusedOnly = $state(false);
  selectedAssetIds = $state<string[]>([]);
  isRunningBulkAction = $state(false);
  searchQuery = $state('');
  lessons = $state<LessonSummary[]>([]);
  assets = $state<Asset[]>([]);
  activeLesson = $state<LessonDetail | null>(null);
  inspectedAsset = $state<Asset | null>(null);
  inspectedAssetLessons = $state<LessonSummary[]>([]);
  isLoadingInspectedAssetLessons = $state(false);
  assetSaveError = $state<string | null>(null);
  isSavingAsset = $state(false);
  lessonSaveError = $state<string | null>(null);
  isSavingLesson = $state(false);
  isImportingAssets = $state(false);
  pendingTrashOriginals = $state<PendingTrashOriginals | null>(null);
  importMoveNotice = $state<ImportMoveNotice | null>(null);
  isTrashingOriginals = $state(false);
  bundleItems = $state<LessonSummary[]>([]);
  bundleDrawerOpen = $state(false);
  bundleEstimate = $state<BundleSizeEstimate>(emptyBundleEstimate());
  isEstimatingBundle = $state(false);
  isExportingBundle = $state(false);
  lastBundleExport = $state<BundleExportResult | null>(null);
  bundleExportError = $state<string | null>(null);

  private vaultGeneration = 0;
  private syncSeq = 0;
  private activeLessonVersion = 0;
  private inspectorVersion = 0;
  private bundleVersion = 0;
  private inspectRequestId = 0;
  private bundleEstimateRequestId = 0;

  bundleLessonIds = $derived(this.bundleItems.map((lesson) => lesson.id));

  bundleSizeTier = $derived.by<BundleSizeTier>(() => {
    const bytes = this.bundleEstimate.totalBytes;
    if (bytes > WECHAT_RED_THRESHOLD_BYTES) {
      return 'red';
    }
    if (bytes >= WECHAT_AMBER_THRESHOLD_BYTES) {
      return 'amber';
    }
    return 'green';
  });

  activeTheme = $derived.by(() => {
    if (this.navSelection.kind !== 'theme') {
      return null;
    }
    const themeId = this.navSelection.themeId;
    return this.themes.find((theme) => theme.id === themeId) ?? null;
  });

  activeTag = $derived.by(() => {
    if (!this.activeTagId) {
      return null;
    }
    return this.tags.find((tag) => tag.id === this.activeTagId) ?? null;
  });

  hasActiveAssetFilters = $derived(
    this.assetFilterTagIds.length > 0 ||
      this.assetFilterKind !== null ||
      this.assetUnusedOnly
  );

  constructor(
    private readonly vault: VaultClient,
    private readonly shell: DesktopShellAdapter,
    private readonly onVaultReset: () => void = () => getPdfRenderer().clearCache()
  ) {}

  private async syncSnapshot(): Promise<void> {
    if (!this.activeVault) {
      return;
    }
    const generation = this.vaultGeneration;
    const seq = ++this.syncSeq;
    const requestedActiveLessonId = this.activeLesson?.id ?? null;
    const requestedActiveLessonVersion = this.activeLessonVersion;
    const requestedInspectedAssetId = this.inspectedAsset?.id ?? null;
    const requestedInspectorVersion = this.inspectorVersion;
    const requestedBundleIds = this.bundleItems.map((item) => item.id);
    const requestedBundleVersion = this.bundleVersion;

    const input: VaultSnapshotInput = {
      navSelection: this.navSelection,
      activeTagId: this.activeTagId,
      assetFilterTagIds: this.assetFilterTagIds,
      assetFilterKind: this.assetFilterKind,
      assetUnusedOnly: this.assetUnusedOnly,
      searchQuery: this.searchQuery,
      activeLessonId: requestedActiveLessonId,
      inspectedAssetId: requestedInspectedAssetId,
      bundleLessonIds: requestedBundleIds,
    };

    try {
      const snapshot = await this.vault.query({ op: 'getVaultSnapshot', input });
      if (generation !== this.vaultGeneration || seq !== this.syncSeq) {
        return;
      }

      this.activeVault = snapshot.vault;
      this.navSelection = snapshot.effectiveNavSelection;
      this.activeTagId = snapshot.effectiveActiveTagId;
      this.assetFilterTagIds = snapshot.effectiveAssetFilterTagIds;
      this.themes = snapshot.themes;
      this.tags = snapshot.tags;
      this.scopedAssetTags = snapshot.scopedAssetTags;
      this.lessons = snapshot.lessons;
      this.assets = snapshot.assets;

      if (
        this.activeLessonVersion === requestedActiveLessonVersion &&
        (this.activeLesson?.id ?? null) === requestedActiveLessonId
      ) {
        this.activeLesson = snapshot.activeLesson;
      }

      if (
        this.inspectorVersion === requestedInspectorVersion &&
        (this.inspectedAsset?.id ?? null) === requestedInspectedAssetId
      ) {
        if (snapshot.inspectedAsset) {
          this.inspectedAsset = snapshot.inspectedAsset;
          this.inspectedAssetLessons = snapshot.inspectedAssetLessons;
        } else if (requestedInspectedAssetId !== null) {
          this.resetInspectorState();
        }
      }

      if (this.bundleVersion === requestedBundleVersion) {
        this.bundleEstimateRequestId += 1;
        this.bundleItems = snapshot.bundleItems;
        this.bundleEstimate = snapshot.bundleEstimate;
        this.isEstimatingBundle = false;
      } else {
        const refreshedById = new Map(snapshot.bundleItems.map((item) => [item.id, item]));
        const deletedRequestedIds = new Set(
          requestedBundleIds.filter((id) => !refreshedById.has(id))
        );
        this.bundleItems = this.bundleItems
          .filter((item) => !deletedRequestedIds.has(item.id))
          .map((item) => refreshedById.get(item.id) ?? item);
      }
    } catch (err) {
      if (generation !== this.vaultGeneration || seq !== this.syncSeq) {
        return;
      }
      throw err;
    }
  }

  private async safeSyncSnapshot(): Promise<void> {
    try {
      await this.syncSnapshot();
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  private resetBundleState(): void {
    this.bundleEstimateRequestId += 1;
    this.bundleVersion += 1;
    this.bundleItems = [];
    this.bundleDrawerOpen = false;
    this.bundleEstimate = emptyBundleEstimate();
    this.isEstimatingBundle = false;
    this.isExportingBundle = false;
    this.lastBundleExport = null;
    this.bundleExportError = null;
  }

  private resetInspectorState(): void {
    this.inspectRequestId += 1;
    this.inspectorVersion += 1;
    this.inspectedAsset = null;
    this.inspectedAssetLessons = [];
    this.isLoadingInspectedAssetLessons = false;
    this.assetSaveError = null;
    this.isSavingAsset = false;
  }

  private resetForVaultSwitch(): void {
    this.vaultGeneration += 1;
    this.syncSeq += 1;
    this.activeLessonVersion += 1;
    this.activeVault = null;
    this.missingVaultPath = null;
    this.navSelection = { kind: 'all' };
    this.activeTab = 'lessons';
    this.themes = [];
    this.tags = [];
    this.scopedAssetTags = [];
    this.activeTagId = null;
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.selectedAssetIds = [];
    this.isRunningBulkAction = false;
    this.searchQuery = '';
    this.lessons = [];
    this.assets = [];
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.isSavingLesson = false;
    this.isImportingAssets = false;
    this.pendingTrashOriginals = null;
    this.importMoveNotice = null;
    this.isTrashingOriginals = false;
    this.resetInspectorState();
    this.resetBundleState();
    this.onVaultReset();
  }

  async initialize(): Promise<void> {
    this.status = 'loading';
    this.errorMessage = null;
    this.resetForVaultSwitch();
    const generation = this.vaultGeneration;

    try {
      const startup = await this.vault.session({ op: 'startup' });
      if (generation !== this.vaultGeneration) {
        return;
      }
      if (startup.status === 'opened') {
        this.activeVault = startup.vault;
        await this.syncSnapshot();
        if (generation === this.vaultGeneration) {
          this.status = 'ready';
        }
      } else if (startup.status === 'missing') {
        this.resetForVaultSwitch();
        this.missingVaultPath = startup.missingPath;
        this.status = 'picker';
      } else if (startup.status === 'error') {
        this.resetForVaultSwitch();
        this.errorMessage = `Could not open Vault at "${startup.path}": ${startup.message}`;
        this.status = 'picker';
      } else {
        this.resetForVaultSwitch();
        this.status = 'picker';
      }
    } catch (err) {
      if (generation !== this.vaultGeneration) {
        return;
      }
      this.resetForVaultSwitch();
      this.errorMessage = formatError(err);
      this.status = 'picker';
    }
  }

  private async activateVault(vault: VaultInfo): Promise<void> {
    this.resetForVaultSwitch();
    const generation = this.vaultGeneration;
    this.activeVault = vault;
    await this.syncSnapshot();
    if (generation === this.vaultGeneration) {
      this.status = 'ready';
    }
  }

  async createNewVault(): Promise<boolean> {
    this.errorMessage = null;
    this.isBusy = true;

    try {
      const selectedPath = await this.shell.pickFolder({
        title: 'Choose a folder for your new Vault',
      });
      if (!selectedPath) {
        return false;
      }

      const vault = await this.vault.session({ op: 'createVault', path: selectedPath });
      await this.activateVault(vault);
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    } finally {
      this.isBusy = false;
    }
  }

  async openExistingVault(): Promise<boolean> {
    this.errorMessage = null;
    this.isBusy = true;

    try {
      const selectedPath = await this.shell.pickFolder({
        title: 'Open an existing Vault folder',
      });
      if (!selectedPath) {
        return false;
      }

      const vault = await this.vault.session({ op: 'openVault', path: selectedPath });
      await this.activateVault(vault);
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    } finally {
      this.isBusy = false;
    }
  }

  async setAssetFilterTagIds(tagIds: string[]): Promise<void> {
    this.assetFilterTagIds = Array.from(new Set(tagIds));
    await this.safeSyncSnapshot();
  }

  async setActiveTab(tab: VaultTab): Promise<void> {
    this.activeTab = tab;
    if (tab === 'assets' && this.activeLesson) {
      this.activeLesson = null;
      this.activeLessonVersion += 1;
      this.lessonSaveError = null;
      this.pendingTrashOriginals = null;
    }
    await this.safeSyncSnapshot();
  }

  async toggleAssetFilterTag(tagId: string): Promise<void> {
    if (this.assetFilterTagIds.includes(tagId)) {
      this.assetFilterTagIds = this.assetFilterTagIds.filter((id) => id !== tagId);
    } else {
      this.assetFilterTagIds = [...this.assetFilterTagIds, tagId];
    }
    await this.safeSyncSnapshot();
  }

  async setAssetFilterKind(kind: AssetKind | null): Promise<void> {
    this.assetFilterKind = kind;
    await this.safeSyncSnapshot();
  }

  async toggleAssetUnusedOnly(): Promise<void> {
    this.assetUnusedOnly = !this.assetUnusedOnly;
    await this.safeSyncSnapshot();
  }

  async setAssetUnusedOnly(unusedOnly: boolean): Promise<void> {
    this.assetUnusedOnly = unusedOnly;
    await this.safeSyncSnapshot();
  }

  async clearAssetFilters(): Promise<void> {
    if (!this.hasActiveAssetFilters) {
      return;
    }
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    await this.safeSyncSnapshot();
  }

  toggleAssetSelection(assetId: string): void {
    if (this.selectedAssetIds.includes(assetId)) {
      this.selectedAssetIds = this.selectedAssetIds.filter((id) => id !== assetId);
    } else {
      this.selectedAssetIds = [...this.selectedAssetIds, assetId];
    }
  }

  clearSelectedAssets(): void {
    this.selectedAssetIds = [];
  }

  async listAllLessons(): Promise<LessonSummary[]> {
    if (!this.activeVault) {
      return [];
    }
    try {
      return await this.vault.query({
        op: 'listLessons',
        input: { filter: { kind: 'all' } },
      });
    } catch (err) {
      this.errorMessage = formatError(err);
      return [];
    }
  }

  async createLessonFromSelectedAssets(): Promise<LessonDetail | null> {
    if (this.selectedAssetIds.length === 0) {
      return null;
    }
    this.errorMessage = null;
    this.lessonSaveError = null;
    this.isRunningBulkAction = true;
    const generation = this.vaultGeneration;
    try {
      const themeIds =
        this.navSelection.kind === 'theme'
          ? [this.navSelection.themeId]
          : this.navSelection.kind === 'unassigned'
            ? []
            : null;
      const created = await this.vault.mutate({
        op: 'createLessonFromAssets',
        input: { assetIds: this.selectedAssetIds, themeIds },
      });
      if (generation !== this.vaultGeneration) {
        return created;
      }
      this.selectedAssetIds = [];
      this.activeLesson = created;
      this.activeLessonVersion += 1;
      await this.syncSnapshot();
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    } finally {
      this.isRunningBulkAction = false;
    }
  }

  async linkSelectedAssetsToLesson(lessonId: string): Promise<LessonDetail | null> {
    if (this.selectedAssetIds.length === 0) {
      return null;
    }
    this.errorMessage = null;
    this.isRunningBulkAction = true;
    const generation = this.vaultGeneration;
    try {
      const updated = await this.vault.mutate({
        op: 'linkAssetsToLesson',
        lessonId,
        assetIds: this.selectedAssetIds,
      });
      if (generation !== this.vaultGeneration) {
        return updated;
      }
      this.selectedAssetIds = [];
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    } finally {
      this.isRunningBulkAction = false;
    }
  }

  async bulkAddAssetMetadata(tagNames: string[], themeIds: string[]): Promise<boolean> {
    if (this.selectedAssetIds.length === 0) {
      return false;
    }
    const cleanTags = tagNames.map((t) => t.trim()).filter((t) => t.length > 0);
    const cleanThemes = Array.from(new Set(themeIds.filter((id) => id.trim().length > 0)));
    if (cleanTags.length === 0 && cleanThemes.length === 0) {
      return false;
    }

    this.errorMessage = null;
    this.isRunningBulkAction = true;
    try {
      await this.vault.mutate({
        op: 'bulkUpdateAssetMetadata',
        input: {
          assetIds: this.selectedAssetIds,
          tagNames: cleanTags,
          themeIds: cleanThemes,
        },
      });
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    } finally {
      this.isRunningBulkAction = false;
    }
  }

  async createTheme(input: CreateThemeInput): Promise<Theme | null> {
    this.errorMessage = null;
    try {
      const created = await this.vault.mutate({ op: 'createTheme', input });
      await this.syncSnapshot();
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async updateTheme(input: UpdateThemeInput): Promise<Theme | null> {
    this.errorMessage = null;
    try {
      const updated = await this.vault.mutate({ op: 'updateTheme', input });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async reorderThemes(orderedIds: string[]): Promise<boolean> {
    this.errorMessage = null;
    const generation = this.vaultGeneration;
    const previous = this.themes;

    const byId = new Map(previous.map((theme) => [theme.id, theme]));
    const optimistic: Theme[] = [];
    for (const id of orderedIds) {
      const found = byId.get(id);
      if (found && !optimistic.includes(found)) {
        optimistic.push(found);
      }
    }
    for (const theme of previous) {
      if (!optimistic.includes(theme)) {
        optimistic.push(theme);
      }
    }
    this.themes = optimistic.map((theme, idx) => ({ ...theme, sortOrder: idx }));

    try {
      await this.vault.mutate({ op: 'reorderThemes', orderedIds });
      await this.syncSnapshot();
      return true;
    } catch (err) {
      if (generation === this.vaultGeneration) {
        this.themes = previous;
      }
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async deleteTheme(id: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.vault.mutate({ op: 'deleteTheme', id });
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async createNewLesson(): Promise<LessonDetail | null> {
    this.errorMessage = null;
    this.lessonSaveError = null;
    const generation = this.vaultGeneration;
    try {
      const initialThemeIds =
        this.navSelection.kind === 'theme' ? [this.navSelection.themeId] : [];
      const created = await this.vault.mutate({
        op: 'createLesson',
        input: {
          title: 'Untitled Lesson',
          themeIds: initialThemeIds,
        },
      });
      if (generation !== this.vaultGeneration) {
        return created;
      }
      this.activeLesson = created;
      this.activeLessonVersion += 1;
      await this.syncSnapshot();
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async openLesson(id: string): Promise<LessonDetail | null> {
    this.errorMessage = null;
    this.lessonSaveError = null;
    const generation = this.vaultGeneration;
    const version = ++this.activeLessonVersion;
    try {
      const detail = await this.vault.query({ op: 'getLesson', id });
      if (generation === this.vaultGeneration && version === this.activeLessonVersion) {
        this.activeLesson = detail;
      }
      return detail;
    } catch (err) {
      if (generation === this.vaultGeneration && version === this.activeLessonVersion) {
        this.errorMessage = formatError(err);
      }
      return null;
    }
  }

  closeLesson(): void {
    this.activeLesson = null;
    this.activeLessonVersion += 1;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
  }

  async updateLesson(input: UpdateLessonInput): Promise<LessonDetail | null> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      const updated = await this.vault.mutate({ op: 'updateLesson', input });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.lessonSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async setLessonThemes(lessonId: string, themeIds: string[]): Promise<LessonDetail | null> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      const updated = await this.vault.mutate({
        op: 'setLessonThemes',
        lessonId,
        themeIds,
      });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.lessonSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async setLessonCoverAsset(
    lessonId: string,
    assetId: string | null
  ): Promise<LessonDetail | null> {
    this.errorMessage = null;
    try {
      const updated = await this.vault.mutate({
        op: 'setLessonCoverAsset',
        lessonId,
        assetId,
      });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  resolveAssetUrl(relativePath: string): string {
    if (!this.activeVault) {
      return '';
    }
    return this.shell.resolveAssetUrl(this.activeVault.path, relativePath);
  }

  async attachTagToLesson(lessonId: string, name: string): Promise<LessonDetail | null> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      const updated = await this.vault.mutate({
        op: 'attachTagToLesson',
        lessonId,
        name,
      });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.lessonSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async detachTagFromLesson(lessonId: string, tagId: string): Promise<LessonDetail | null> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      const updated = await this.vault.mutate({
        op: 'detachTagFromLesson',
        lessonId,
        tagId,
      });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.lessonSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async selectTagFilter(tagId: string | null): Promise<void> {
    this.activeTagId = tagId;
    this.activeLesson = null;
    this.activeLessonVersion += 1;
    this.lessonSaveError = null;
    await this.safeSyncSnapshot();
  }

  async clearTagFilter(): Promise<void> {
    await this.selectTagFilter(null);
  }

  async setSearchQuery(query: string): Promise<void> {
    this.searchQuery = query;
    if (this.activeLesson) {
      this.activeLesson = null;
      this.activeLessonVersion += 1;
      this.lessonSaveError = null;
      this.pendingTrashOriginals = null;
    }
    await this.safeSyncSnapshot();
  }

  async clearSearch(): Promise<void> {
    if (!this.searchQuery) {
      return;
    }
    this.searchQuery = '';
    await this.safeSyncSnapshot();
  }

  async searchAllLessons(): Promise<void> {
    this.navSelection = { kind: 'all' };
    this.activeTagId = null;
    this.activeLesson = null;
    this.activeLessonVersion += 1;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    await this.safeSyncSnapshot();
  }

  async searchAllAssets(): Promise<void> {
    this.navSelection = { kind: 'all' };
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.activeLesson = null;
    this.activeLessonVersion += 1;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    await this.safeSyncSnapshot();
  }

  async deleteLesson(id: string): Promise<boolean> {
    this.errorMessage = null;
    this.lessonSaveError = null;
    try {
      await this.vault.mutate({ op: 'deleteLesson', id });
      if (this.pendingTrashOriginals?.lessonId === id) {
        this.pendingTrashOriginals = null;
      }
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async addProp(lessonId: string, label: string): Promise<PropItem | null> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      const created = await this.vault.mutate({ op: 'addProp', lessonId, label });
      await this.syncSnapshot();
      return created;
    } catch (err) {
      this.lessonSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async updateProp(id: string, label: string): Promise<PropItem | null> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      const updated = await this.vault.mutate({ op: 'updateProp', id, label });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.lessonSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async reorderProps(lessonId: string, orderedIds: string[]): Promise<boolean> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    const generation = this.vaultGeneration;
    const previousProps =
      this.activeLesson?.id === lessonId ? [...this.activeLesson.props] : null;

    if (this.activeLesson?.id === lessonId) {
      const byId = new Map(this.activeLesson.props.map((prop) => [prop.id, prop]));
      const optimistic: PropItem[] = [];
      for (const id of orderedIds) {
        const found = byId.get(id);
        if (found && !optimistic.includes(found)) {
          optimistic.push(found);
        }
      }
      for (const prop of this.activeLesson.props) {
        if (!optimistic.includes(prop)) {
          optimistic.push(prop);
        }
      }
      this.activeLesson = {
        ...this.activeLesson,
        props: optimistic.map((prop, idx) => ({ ...prop, sortOrder: idx })),
      };
    }

    try {
      await this.vault.mutate({ op: 'reorderProps', lessonId, orderedIds });
      await this.syncSnapshot();
      return true;
    } catch (err) {
      if (
        generation === this.vaultGeneration &&
        this.activeLesson?.id === lessonId &&
        previousProps
      ) {
        this.activeLesson = {
          ...this.activeLesson,
          props: previousProps,
        };
      }
      this.lessonSaveError = formatError(err);
      return false;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async deleteProp(id: string): Promise<boolean> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      await this.vault.mutate({ op: 'deleteProp', id });
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.lessonSaveError = formatError(err);
      return false;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async pickAndImportFileAssets(options: {
    lessonId?: string | null;
    moveOriginals?: boolean;
  } = {}): Promise<ImportAssetsResult | null> {
    this.errorMessage = null;
    const moveOriginals = Boolean(options.moveOriginals);
    try {
      const title = moveOriginals
        ? options.lessonId
          ? 'Choose files to move into this Lesson (originals → Trash)'
          : 'Choose files to move into Vault (originals → Trash)'
        : options.lessonId
          ? 'Choose files to copy into this Lesson'
          : 'Choose files to copy into Vault';
      const selectedPaths = await this.shell.pickFiles({ title });
      if (selectedPaths.length === 0) {
        return null;
      }
      return await this.importFileAssets({
        lessonId: options.lessonId ?? null,
        sourcePaths: selectedPaths,
        moveOriginals,
      });
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async importFileAssets(options: {
    lessonId?: string | null;
    sourcePaths: string[];
    moveOriginals?: boolean;
  }): Promise<ImportAssetsResult | null> {
    if (options.sourcePaths.length === 0) {
      return null;
    }

    const lessonId = options.lessonId ?? null;
    const moveOriginals = Boolean(options.moveOriginals);
    const generation = this.vaultGeneration;

    const themeIds =
      lessonId === null && this.navSelection.kind === 'theme'
        ? [this.navSelection.themeId]
        : [];
    const tagNames =
      lessonId === null
        ? this.assetFilterTagIds
            .map((id) => this.tags.find((t) => t.id === id)?.name)
            .filter((name): name is string => Boolean(name))
        : [];

    this.errorMessage = null;
    this.isImportingAssets = true;
    try {
      const result = await this.vault.mutate({
        op: 'importFileAssets',
        input: {
          sourcePaths: options.sourcePaths,
          themeIds,
          tagNames,
          lessonId,
          moveOriginals,
        },
      });

      await this.syncSnapshot();

      if (generation === this.vaultGeneration) {
        if (moveOriginals) {
          this.pendingTrashOriginals = null;
          this.importMoveNotice = {
            importedCount: result.assets.length,
            trashedCount: result.trashedOriginalCount,
          };
        } else {
          this.importMoveNotice = null;
          if (result.verifiedOriginalPaths.length > 0) {
            this.pendingTrashOriginals = {
              lessonId,
              importedCount: result.assets.length,
              originalPaths: result.verifiedOriginalPaths,
            };
          }
        }
      }

      return result;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    } finally {
      this.isImportingAssets = false;
    }
  }

  dismissImportMoveNotice(): void {
    this.importMoveNotice = null;
  }

  isCommandKeyPressed(): Promise<boolean> {
    return this.shell.isCommandKeyPressed();
  }

  async trashPendingOriginals(): Promise<boolean> {
    const pending = this.pendingTrashOriginals;
    if (!pending || pending.originalPaths.length === 0) {
      return false;
    }

    this.errorMessage = null;
    this.isTrashingOriginals = true;
    try {
      await this.vault.mutate({ op: 'trashOriginalFiles', paths: pending.originalPaths });
      this.pendingTrashOriginals = null;
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    } finally {
      this.isTrashingOriginals = false;
    }
  }

  dismissTrashOriginalsToast(): void {
    this.pendingTrashOriginals = null;
  }

  async listAssetsForPicker(options: ListAssetsOptions): Promise<Asset[]> {
    if (!this.activeVault) {
      return [];
    }
    return this.vault.query({ op: 'listAssets', input: options });
  }

  async listScopedAssetTagsForPicker(filter: NavSelection): Promise<Tag[]> {
    if (!this.activeVault) {
      return [];
    }
    return this.vault.query({ op: 'listScopedAssetTags', filter });
  }

  async linkAssetsToLesson(lessonId: string, assetIds: string[]): Promise<LessonDetail | null> {
    if (assetIds.length === 0) {
      return this.activeLesson?.id === lessonId ? this.activeLesson : null;
    }
    this.errorMessage = null;
    try {
      const updated = await this.vault.mutate({
        op: 'linkAssetsToLesson',
        lessonId,
        assetIds,
      });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async unlinkAssetFromLesson(lessonId: string, assetId: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.vault.mutate({
        op: 'unlinkAssetFromLesson',
        lessonId,
        assetId,
      });
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async createTextAsset(input: CreateTextAssetInput): Promise<Asset | null> {
    this.errorMessage = null;
    try {
      const created = await this.vault.mutate({ op: 'createTextAsset', input });
      await this.syncSnapshot();
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async inspectAsset(asset: Asset): Promise<void> {
    this.assetSaveError = null;
    this.inspectorVersion += 1;
    this.inspectedAsset = asset;
    const generation = this.vaultGeneration;
    const reqId = ++this.inspectRequestId;
    this.isLoadingInspectedAssetLessons = true;
    try {
      const usedIn = await this.vault.query({ op: 'listAssetLessons', assetId: asset.id });
      if (generation === this.vaultGeneration && reqId === this.inspectRequestId) {
        this.inspectedAssetLessons = usedIn;
      }
    } catch (err) {
      if (generation === this.vaultGeneration && reqId === this.inspectRequestId) {
        this.inspectedAssetLessons = [];
        this.assetSaveError = formatError(err);
      }
    } finally {
      if (generation === this.vaultGeneration && reqId === this.inspectRequestId) {
        this.isLoadingInspectedAssetLessons = false;
      }
    }
  }

  closeAssetInspector(): void {
    this.resetInspectorState();
  }

  async jumpToLessonFromInspector(lessonId: string): Promise<void> {
    this.closeAssetInspector();
    this.activeTab = 'lessons';
    await this.openLesson(lessonId);
  }

  async updateAsset(input: UpdateAssetInput): Promise<Asset | null> {
    this.assetSaveError = null;
    this.isSavingAsset = true;
    try {
      const updated = await this.vault.mutate({ op: 'updateAsset', input });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.assetSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingAsset = false;
    }
  }

  async setAssetThemes(assetId: string, themeIds: string[]): Promise<Asset | null> {
    this.assetSaveError = null;
    this.isSavingAsset = true;
    try {
      const updated = await this.vault.mutate({ op: 'setAssetThemes', assetId, themeIds });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.assetSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingAsset = false;
    }
  }

  async attachTagToAsset(assetId: string, name: string): Promise<Asset | null> {
    this.assetSaveError = null;
    this.isSavingAsset = true;
    try {
      const updated = await this.vault.mutate({ op: 'attachTagToAsset', assetId, name });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.assetSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingAsset = false;
    }
  }

  async detachTagFromAsset(assetId: string, tagId: string): Promise<Asset | null> {
    this.assetSaveError = null;
    this.isSavingAsset = true;
    try {
      const updated = await this.vault.mutate({ op: 'detachTagFromAsset', assetId, tagId });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.assetSaveError = formatError(err);
      return null;
    } finally {
      this.isSavingAsset = false;
    }
  }

  async listAssetLessons(assetId: string): Promise<LessonSummary[]> {
    try {
      return await this.vault.query({ op: 'listAssetLessons', assetId });
    } catch (err) {
      this.errorMessage = formatError(err);
      return [];
    }
  }

  clearAssetSaveError(): void {
    this.assetSaveError = null;
  }

  async deleteAsset(assetId: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.vault.mutate({ op: 'deleteAsset', assetId });
      if (this.selectedAssetIds.includes(assetId)) {
        this.selectedAssetIds = this.selectedAssetIds.filter((id) => id !== assetId);
      }
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async openAssetInDefaultApp(assetId: string): Promise<void> {
    this.errorMessage = null;
    try {
      await this.shell.openAssetInDefaultApp(assetId);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async revealAssetInFinder(assetId: string): Promise<void> {
    this.errorMessage = null;
    try {
      await this.shell.revealAssetInFinder(assetId);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  subscribeFileDrop(handler: (event: FileDropEvent) => void): Promise<() => void> {
    return this.shell.onFileDrop(handler);
  }

  async selectNav(selection: NavSelection): Promise<void> {
    this.navSelection = selection;
    this.activeLesson = null;
    this.activeLessonVersion += 1;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    await this.safeSyncSnapshot();
  }

  setViewMode(mode: ViewMode): void {
    this.viewMode = mode;
  }

  clearError(): void {
    this.errorMessage = null;
  }

  clearLessonSaveError(): void {
    this.lessonSaveError = null;
  }

  toggleBundleDrawer(): void {
    this.bundleDrawerOpen = !this.bundleDrawerOpen;
  }

  setBundleDrawerOpen(open: boolean): void {
    this.bundleDrawerOpen = open;
  }

  async refreshBundleEstimate(): Promise<void> {
    const generation = this.vaultGeneration;
    const requestId = ++this.bundleEstimateRequestId;
    if (!this.activeVault || this.bundleItems.length === 0) {
      this.bundleEstimate = emptyBundleEstimate();
      this.isEstimatingBundle = false;
      return;
    }

    this.isEstimatingBundle = true;
    try {
      const estimate = await this.vault.query({
        op: 'estimateBundleSize',
        lessonIds: this.bundleItems.map((item) => item.id),
      });
      if (generation === this.vaultGeneration && requestId === this.bundleEstimateRequestId) {
        this.bundleEstimate = estimate;
      }
    } catch (err) {
      if (generation === this.vaultGeneration && requestId === this.bundleEstimateRequestId) {
        this.bundleExportError = formatError(err);
      }
    } finally {
      if (generation === this.vaultGeneration && requestId === this.bundleEstimateRequestId) {
        this.isEstimatingBundle = false;
      }
    }
  }

  async toggleLessonInBundle(lesson: LessonSummary): Promise<void> {
    this.bundleExportError = null;
    this.lastBundleExport = null;
    this.bundleVersion += 1;
    const exists = this.bundleItems.some((item) => item.id === lesson.id);
    if (exists) {
      this.bundleItems = this.bundleItems.filter((item) => item.id !== lesson.id);
    } else {
      this.bundleItems = [...this.bundleItems, { ...lesson }];
    }
    await this.refreshBundleEstimate();
  }

  async removeLessonFromBundle(lessonId: string): Promise<void> {
    this.bundleExportError = null;
    this.lastBundleExport = null;
    if (!this.bundleItems.some((item) => item.id === lessonId)) {
      return;
    }
    this.bundleVersion += 1;
    this.bundleItems = this.bundleItems.filter((item) => item.id !== lessonId);
    await this.refreshBundleEstimate();
  }

  reorderBundle(orderedIds: string[]): void {
    this.bundleVersion += 1;
    const byId = new Map(this.bundleItems.map((item) => [item.id, item]));
    const next: LessonSummary[] = [];
    for (const id of orderedIds) {
      const found = byId.get(id);
      if (found && !next.includes(found)) {
        next.push(found);
      }
    }
    for (const item of this.bundleItems) {
      if (!next.includes(item)) {
        next.push(item);
      }
    }
    this.bundleItems = next;
  }

  clearBundle(): void {
    this.bundleEstimateRequestId += 1;
    this.bundleVersion += 1;
    this.bundleItems = [];
    this.bundleEstimate = emptyBundleEstimate();
    this.isEstimatingBundle = false;
    this.lastBundleExport = null;
    this.bundleExportError = null;
  }

  async exportBundleZip(): Promise<BundleExportResult | null> {
    if (this.bundleItems.length === 0 || this.isExportingBundle) {
      return null;
    }
    this.bundleExportError = null;
    this.lastBundleExport = null;
    this.isExportingBundle = true;
    try {
      const result = await this.vault.mutate({
        op: 'exportBundleZip',
        lessonIds: this.bundleItems.map((item) => item.id),
      });
      this.lastBundleExport = result;
      return result;
    } catch (err) {
      this.bundleExportError = formatError(err);
      return null;
    } finally {
      this.isExportingBundle = false;
    }
  }

  dismissBundleExportResult(): void {
    this.lastBundleExport = null;
  }

  clearBundleExportError(): void {
    this.bundleExportError = null;
  }
}

export interface VaultStoreDependencies {
  vault?: VaultClient;
  shell?: DesktopShellAdapter;
  onVaultReset?: () => void;
}

export function createVaultStore(deps?: VaultStoreDependencies): VaultStore {
  return new VaultStore(
    deps?.vault ?? createTauriVaultClient(),
    deps?.shell ?? createTauriDesktopShellAdapter(),
    deps?.onVaultReset
  );
}
