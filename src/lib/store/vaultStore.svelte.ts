import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
// TEMPORARY SHIM — delete in Ticket 07
import { adaptLegacyVaultAdapter, isLegacyVaultAdapter } from '$lib/adapter/legacyVaultAdapterShim';
import { createTauriDesktopShellAdapter } from '$lib/adapter/tauriDesktopShell';
import { createTauriVaultClient } from '$lib/adapter/tauriVaultClient';
// TEMPORARY SHIM — delete in Ticket 07
import type { VaultAdapter } from '$lib/adapter/vaultAdapter';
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
  ViewMode,
  VaultTab,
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
  private lessonsRequestId = 0;
  private assetsRequestId = 0;
  private inspectRequestId = 0;
  private scopedAssetTagsRequestId = 0;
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
    private readonly shell: DesktopShellAdapter
  ) {}

  private async loadVaultData(): Promise<void> {
    const scopedTagsReqId = ++this.scopedAssetTagsRequestId;
    const [themes, tags, scopedAssetTags] = await Promise.all([
      this.vault.query({ op: 'listThemes' }),
      this.vault.query({ op: 'listTags' }),
      this.vault.query({ op: 'listScopedAssetTags', filter: this.navSelection }),
    ]);
    this.themes = themes;
    this.tags = tags;
    if (scopedTagsReqId === this.scopedAssetTagsRequestId) {
      this.scopedAssetTags = scopedAssetTags;
    }
    if (this.activeTagId && !tags.some((t) => t.id === this.activeTagId)) {
      this.activeTagId = null;
    }
    if (this.assetFilterTagIds.length > 0) {
      const validIds = new Set(tags.map((t) => t.id));
      const nextAssetTags = this.assetFilterTagIds.filter((id) => validIds.has(id));
      if (nextAssetTags.length !== this.assetFilterTagIds.length) {
        this.assetFilterTagIds = nextAssetTags;
      }
    }
    const lessonsReqId = ++this.lessonsRequestId;
    const assetsReqId = ++this.assetsRequestId;
    const [fetchedLessons, fetchedAssets] = await Promise.all([
      this.vault.query({
        op: 'listLessons',
        input: {
          filter: this.navSelection,
          tagId: this.activeTagId,
          searchQuery: this.searchQuery,
        },
      }),
      this.vault.query({
        op: 'listAssets',
        input: {
          filter: this.navSelection,
          tagIds: this.assetFilterTagIds,
          kind: this.assetFilterKind,
          unusedOnly: this.assetUnusedOnly,
          searchQuery: this.searchQuery,
        },
      }),
    ]);
    if (lessonsReqId === this.lessonsRequestId) {
      this.lessons = fetchedLessons;
    }
    if (assetsReqId === this.assetsRequestId) {
      this.assets = fetchedAssets;
    }
  }

  private resetBundleState(): void {
    this.bundleEstimateRequestId += 1;
    this.bundleItems = [];
    this.bundleDrawerOpen = false;
    this.bundleEstimate = emptyBundleEstimate();
    this.isEstimatingBundle = false;
    this.isExportingBundle = false;
    this.lastBundleExport = null;
    this.bundleExportError = null;
  }

  private syncBundleItemSummary(updated: LessonSummary): void {
    if (!this.bundleItems.some((item) => item.id === updated.id)) {
      return;
    }
    this.bundleItems = this.bundleItems.map((item) =>
      item.id === updated.id
        ? {
            ...item,
            title: updated.title,
            coverAssetId: updated.coverAssetId,
            coverAsset: updated.coverAsset,
            themeIds: [...updated.themeIds],
            tags: [...updated.tags],
            updatedAt: updated.updatedAt,
          }
        : item
    );
  }

  private resetInspectorState(): void {
    this.inspectRequestId += 1;
    this.inspectedAsset = null;
    this.inspectedAssetLessons = [];
    this.isLoadingInspectedAssetLessons = false;
    this.assetSaveError = null;
    this.isSavingAsset = false;
  }

  private syncAssetInState(updated: Asset): void {
    if (this.inspectedAsset?.id === updated.id) {
      this.inspectedAsset = updated;
    }
    this.assets = this.assets.map((asset) => (asset.id === updated.id ? updated : asset));
    if (this.activeLesson) {
      const hasAsset = this.activeLesson.assets.some((a) => a.id === updated.id);
      if (hasAsset) {
        this.activeLesson = {
          ...this.activeLesson,
          assets: this.activeLesson.assets.map((a) => (a.id === updated.id ? updated : a)),
          coverAsset:
            this.activeLesson.coverAsset?.id === updated.id
              ? updated
              : this.activeLesson.coverAsset,
        };
      }
    }
    this.lessons = this.lessons.map((lesson) =>
      lesson.coverAsset?.id === updated.id ? { ...lesson, coverAsset: updated } : lesson
    );
    this.bundleItems = this.bundleItems.map((item) =>
      item.coverAsset?.id === updated.id ? { ...item, coverAsset: updated } : item
    );
  }

  async initialize(): Promise<void> {
    this.status = 'loading';
    this.errorMessage = null;
    this.missingVaultPath = null;
    this.searchQuery = '';
    this.scopedAssetTags = [];
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.selectedAssetIds = [];
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.assetFilterTagIds = [];
    this.pendingTrashOriginals = null;
    this.resetInspectorState();
    this.importMoveNotice = null;
    this.resetBundleState();

    try {
      const startup = await this.vault.session({ op: 'startup' });
      if (startup.status === 'opened') {
        this.activeVault = startup.vault;
        this.activeTagId = null;
        await this.loadVaultData();
        this.status = 'ready';
      } else if (startup.status === 'missing') {
        this.activeVault = null;
        this.themes = [];
        this.tags = [];
        this.activeTagId = null;
        this.lessons = [];
        this.missingVaultPath = startup.missingPath;
        this.status = 'picker';
      } else if (startup.status === 'error') {
        this.activeVault = null;
        this.themes = [];
        this.tags = [];
        this.activeTagId = null;
        this.lessons = [];
        this.missingVaultPath = null;
        this.errorMessage = `Could not open Vault at "${startup.path}": ${startup.message}`;
        this.status = 'picker';
      } else {
        this.activeVault = null;
        this.themes = [];
        this.tags = [];
        this.activeTagId = null;
        this.lessons = [];
        this.status = 'picker';
      }
    } catch (err) {
      this.activeVault = null;
      this.themes = [];
      this.tags = [];
      this.activeTagId = null;
      this.lessons = [];
      this.errorMessage = formatError(err);
      this.status = 'picker';
    }
  }

  private async activateVault(vault: VaultInfo): Promise<void> {
    getPdfRenderer().clearCache();
    this.activeVault = vault;
    this.missingVaultPath = null;
    this.navSelection = { kind: 'all' };
    this.activeTab = 'lessons';
    this.activeTagId = null;
    this.assetFilterTagIds = [];
    this.searchQuery = '';
    this.scopedAssetTags = [];
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.selectedAssetIds = [];
    this.activeLesson = null;
    this.assets = [];
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    this.resetInspectorState();
    this.importMoveNotice = null;
    this.resetBundleState();
    await this.loadVaultData();
    this.status = 'ready';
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

  async refreshThemes(): Promise<void> {
    if (!this.activeVault) {
      this.themes = [];
      return;
    }
    try {
      this.themes = await this.vault.query({ op: 'listThemes' });
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async refreshLessons(): Promise<void> {
    if (!this.activeVault) {
      this.lessons = [];
      return;
    }
    const requestId = ++this.lessonsRequestId;
    try {
      const fetched = await this.vault.query({
        op: 'listLessons',
        input: {
          filter: this.navSelection,
          tagId: this.activeTagId,
          searchQuery: this.searchQuery,
        },
      });
      if (requestId === this.lessonsRequestId) {
        this.lessons = fetched;
      }
    } catch (err) {
      if (requestId === this.lessonsRequestId) {
        this.errorMessage = formatError(err);
      }
    }
  }

  async refreshScopedAssetTags(): Promise<void> {
    if (!this.activeVault) {
      this.scopedAssetTags = [];
      return;
    }
    const requestId = ++this.scopedAssetTagsRequestId;
    try {
      const fetched = await this.vault.query({
        op: 'listScopedAssetTags',
        filter: this.navSelection,
      });
      if (requestId === this.scopedAssetTagsRequestId) {
        this.scopedAssetTags = fetched;
      }
    } catch (err) {
      if (requestId === this.scopedAssetTagsRequestId) {
        this.errorMessage = formatError(err);
      }
    }
  }

  async refreshAssets(): Promise<void> {
    if (!this.activeVault) {
      this.assets = [];
      return;
    }
    const requestId = ++this.assetsRequestId;
    try {
      const fetched = await this.vault.query({
        op: 'listAssets',
        input: {
          filter: this.navSelection,
          tagIds: this.assetFilterTagIds,
          kind: this.assetFilterKind,
          unusedOnly: this.assetUnusedOnly,
          searchQuery: this.searchQuery,
        },
      });
      if (requestId === this.assetsRequestId) {
        this.assets = fetched;
      }
    } catch (err) {
      if (requestId === this.assetsRequestId) {
        this.errorMessage = formatError(err);
      }
    }
  }

  async setAssetFilterTagIds(tagIds: string[]): Promise<void> {
    this.assetFilterTagIds = Array.from(new Set(tagIds));
    await this.refreshAssets();
  }

  async setActiveTab(tab: VaultTab): Promise<void> {
    this.activeTab = tab;
    if (tab === 'assets' && this.activeLesson) {
      this.activeLesson = null;
      this.lessonSaveError = null;
      this.pendingTrashOriginals = null;
    }
    if (tab === 'assets') {
      await Promise.all([this.refreshScopedAssetTags(), this.refreshAssets()]);
    } else {
      await this.refreshLessons();
    }
  }

  async toggleAssetFilterTag(tagId: string): Promise<void> {
    if (this.assetFilterTagIds.includes(tagId)) {
      this.assetFilterTagIds = this.assetFilterTagIds.filter((id) => id !== tagId);
    } else {
      this.assetFilterTagIds = [...this.assetFilterTagIds, tagId];
    }
    await this.refreshAssets();
  }

  async setAssetFilterKind(kind: AssetKind | null): Promise<void> {
    this.assetFilterKind = kind;
    await this.refreshAssets();
  }

  async toggleAssetUnusedOnly(): Promise<void> {
    this.assetUnusedOnly = !this.assetUnusedOnly;
    await this.refreshAssets();
  }

  async setAssetUnusedOnly(unusedOnly: boolean): Promise<void> {
    this.assetUnusedOnly = unusedOnly;
    await this.refreshAssets();
  }

  async clearAssetFilters(): Promise<void> {
    if (!this.hasActiveAssetFilters) {
      return;
    }
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    await this.refreshAssets();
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
      this.selectedAssetIds = [];
      this.activeLesson = created;
      await this.loadVaultData();
      if (this.activeVault) {
        const allLessons = await this.vault.query({
          op: 'listLessons',
          input: { filter: { kind: 'all' } },
        });
        this.activeVault = {
          ...this.activeVault,
          lessonCount: allLessons.length,
        };
      }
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
    try {
      const updated = await this.vault.mutate({
        op: 'linkAssetsToLesson',
        lessonId,
        assetIds: this.selectedAssetIds,
      });
      this.selectedAssetIds = [];
      if (this.activeLesson?.id === updated.id) {
        this.activeLesson = updated;
      }
      this.syncBundleItemSummary(updated);
      if (this.bundleItems.some((item) => item.id === lessonId)) {
        await this.refreshBundleEstimate();
      }
      await this.loadVaultData();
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
      await this.loadVaultData();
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
      this.themes = [...this.themes, created].sort((a, b) => a.sortOrder - b.sortOrder);
      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          themeCount: this.themes.length,
        };
      }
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
      this.themes = this.themes.map((theme) => (theme.id === updated.id ? updated : theme));
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async reorderThemes(orderedIds: string[]): Promise<boolean> {
    this.errorMessage = null;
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
      this.themes = await this.vault.mutate({ op: 'reorderThemes', orderedIds });
      return true;
    } catch (err) {
      this.themes = previous;
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async deleteTheme(id: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.vault.mutate({ op: 'deleteTheme', id });
      this.themes = this.themes.filter((theme) => theme.id !== id);
      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          themeCount: this.themes.length,
        };
      }
      if (this.navSelection.kind === 'theme' && this.navSelection.themeId === id) {
        this.navSelection = { kind: 'all' };
      }
      if (this.activeLesson) {
        this.activeLesson = {
          ...this.activeLesson,
          themeIds: this.activeLesson.themeIds.filter((themeId) => themeId !== id),
        };
      }
      if (this.inspectedAsset) {
        this.inspectedAsset = {
          ...this.inspectedAsset,
          themeIds: this.inspectedAsset.themeIds.filter((themeId) => themeId !== id),
        };
      }
      await Promise.all([
        this.refreshLessons(),
        this.refreshScopedAssetTags(),
        this.refreshAssets(),
      ]);
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async createNewLesson(): Promise<LessonDetail | null> {
    this.errorMessage = null;
    this.lessonSaveError = null;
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
      this.activeLesson = created;
      await this.loadVaultData();
      if (this.activeVault) {
        const allLessons = await this.vault.query({
          op: 'listLessons',
          input: { filter: { kind: 'all' } },
        });
        this.activeVault = {
          ...this.activeVault,
          lessonCount: allLessons.length,
        };
      }
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async openLesson(id: string): Promise<LessonDetail | null> {
    this.errorMessage = null;
    this.lessonSaveError = null;
    try {
      const detail = await this.vault.query({ op: 'getLesson', id });
      this.activeLesson = detail;
      return detail;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  closeLesson(): void {
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
  }

  async updateLesson(input: UpdateLessonInput): Promise<LessonDetail | null> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      const updated = await this.vault.mutate({ op: 'updateLesson', input });
      if (this.activeLesson?.id === updated.id) {
        this.activeLesson = updated;
      }
      this.syncBundleItemSummary(updated);
      this.lessons = this.lessons.map((lesson) =>
        lesson.id === updated.id
          ? {
              ...lesson,
              title: updated.title,
              aimsMarkdown: updated.aimsMarkdown,
              coverAssetId: updated.coverAssetId,
              coverAsset: updated.coverAsset,
              themeIds: updated.themeIds,
              tags: updated.tags,
              updatedAt: updated.updatedAt,
            }
          : lesson
      );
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
      if (this.activeLesson?.id === updated.id) {
        this.activeLesson = updated;
      }
      await this.loadVaultData();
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
      if (this.activeLesson?.id === updated.id) {
        this.activeLesson = updated;
      }
      this.syncBundleItemSummary(updated);
      this.lessons = this.lessons.map((lesson) =>
        lesson.id === updated.id
          ? {
              ...lesson,
              coverAssetId: updated.coverAssetId,
              coverAsset: updated.coverAsset,
              updatedAt: updated.updatedAt,
            }
          : lesson
      );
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
      if (this.activeLesson?.id === updated.id) {
        this.activeLesson = updated;
      }
      await this.loadVaultData();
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
      if (this.activeLesson?.id === updated.id) {
        this.activeLesson = updated;
      }
      await this.loadVaultData();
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
    this.lessonSaveError = null;
    await this.refreshLessons();
  }

  async clearTagFilter(): Promise<void> {
    await this.selectTagFilter(null);
  }

  async setSearchQuery(query: string): Promise<void> {
    this.searchQuery = query;
    if (this.activeLesson) {
      this.activeLesson = null;
      this.lessonSaveError = null;
      this.pendingTrashOriginals = null;
    }
    await Promise.all([this.refreshLessons(), this.refreshAssets()]);
  }

  async clearSearch(): Promise<void> {
    if (!this.searchQuery) {
      return;
    }
    this.searchQuery = '';
    await Promise.all([this.refreshLessons(), this.refreshAssets()]);
  }

  async searchAllLessons(): Promise<void> {
    this.navSelection = { kind: 'all' };
    this.activeTagId = null;
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    await Promise.all([
      this.refreshLessons(),
      this.refreshScopedAssetTags(),
      this.refreshAssets(),
    ]);
  }

  async searchAllAssets(): Promise<void> {
    this.navSelection = { kind: 'all' };
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    await Promise.all([
      this.refreshScopedAssetTags(),
      this.refreshAssets(),
      this.refreshLessons(),
    ]);
  }

  async deleteLesson(id: string): Promise<boolean> {
    this.errorMessage = null;
    this.lessonSaveError = null;
    try {
      await this.vault.mutate({ op: 'deleteLesson', id });
      if (this.activeLesson?.id === id) {
        this.activeLesson = null;
      }
      if (this.pendingTrashOriginals?.lessonId === id) {
        this.pendingTrashOriginals = null;
      }
      if (this.bundleItems.some((item) => item.id === id)) {
        this.bundleItems = this.bundleItems.filter((item) => item.id !== id);
        await this.refreshBundleEstimate();
      }
      await this.loadVaultData();
      if (this.inspectedAsset) {
        this.inspectedAssetLessons = this.inspectedAssetLessons.filter((l) => l.id !== id);
        const refreshedAsset = this.assets.find((a) => a.id === this.inspectedAsset!.id);
        if (refreshedAsset) {
          this.inspectedAsset = refreshedAsset;
        }
      }
      if (this.activeVault) {
        const allLessons = await this.vault.query({
          op: 'listLessons',
          input: { filter: { kind: 'all' } },
        });
        this.activeVault = {
          ...this.activeVault,
          lessonCount: allLessons.length,
        };
      }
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
      if (this.activeLesson?.id === lessonId) {
        this.activeLesson = {
          ...this.activeLesson,
          props: [...this.activeLesson.props, created].sort((a, b) => a.sortOrder - b.sortOrder),
        };
      }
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
      if (this.activeLesson?.id === updated.lessonId) {
        this.activeLesson = {
          ...this.activeLesson,
          props: this.activeLesson.props.map((prop) => (prop.id === updated.id ? updated : prop)),
        };
      }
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
      const reordered = await this.vault.mutate({ op: 'reorderProps', lessonId, orderedIds });
      if (this.activeLesson?.id === lessonId) {
        this.activeLesson = {
          ...this.activeLesson,
          props: reordered,
        };
      }
      return true;
    } catch (err) {
      if (this.activeLesson?.id === lessonId && previousProps) {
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
      if (this.activeLesson) {
        this.activeLesson = {
          ...this.activeLesson,
          props: this.activeLesson.props.filter((prop) => prop.id !== id),
        };
      }
      return true;
    } catch (err) {
      this.lessonSaveError = formatError(err);
      return false;
    } finally {
      this.isSavingLesson = false;
    }
  }

  async pickAndImportAssets(
    lessonId: string,
    moveOriginals = false
  ): Promise<ImportAssetsResult | null> {
    return this.pickAndImportFileAssets({ lessonId, moveOriginals });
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

  async importAssets(
    lessonId: string,
    sourcePaths: string[],
    moveOriginals = false
  ): Promise<ImportAssetsResult | null> {
    return this.importFileAssets({ lessonId, sourcePaths, moveOriginals });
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

      if (lessonId) {
        if (this.activeLesson?.id === lessonId) {
          const refreshed = await this.vault.query({ op: 'getLesson', id: lessonId });
          this.activeLesson = refreshed;
          this.syncBundleItemSummary(refreshed);
          this.lessons = this.lessons.map((lesson) =>
            lesson.id === refreshed.id
              ? {
                  ...lesson,
                  coverAssetId: refreshed.coverAssetId,
                  coverAsset: refreshed.coverAsset,
                  updatedAt: refreshed.updatedAt,
                }
              : lesson
          );
        } else {
          await this.refreshLessons();
        }
        if (this.bundleItems.some((item) => item.id === lessonId)) {
          await this.refreshBundleEstimate();
        }
      }

      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          assetCount: this.activeVault.assetCount + result.assets.length,
        };
      }
      const [refreshedTags] = await Promise.all([
        this.vault.query({ op: 'listTags' }),
        this.refreshScopedAssetTags(),
        this.refreshAssets(),
        this.refreshThemes(),
      ]);
      this.tags = refreshedTags;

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
      if (this.activeLesson?.id === lessonId) {
        this.activeLesson = updated;
      }
      this.syncBundleItemSummary(updated);
      this.lessons = this.lessons.map((lesson) =>
        lesson.id === updated.id
          ? {
              ...lesson,
              coverAssetId: updated.coverAssetId,
              coverAsset: updated.coverAsset,
              updatedAt: updated.updatedAt,
            }
          : lesson
      );
      await Promise.all([this.refreshAssets(), this.refreshThemes()]);
      if (this.bundleItems.some((item) => item.id === lessonId)) {
        await this.refreshBundleEstimate();
      }
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async unlinkAssetFromLesson(lessonId: string, assetId: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      const updated = await this.vault.mutate({
        op: 'unlinkAssetFromLesson',
        lessonId,
        assetId,
      });
      if (this.activeLesson?.id === lessonId) {
        this.activeLesson = updated;
      }
      this.syncBundleItemSummary(updated);
      this.lessons = this.lessons.map((lesson) =>
        lesson.id === updated.id
          ? {
              ...lesson,
              coverAssetId: updated.coverAssetId,
              coverAsset: updated.coverAsset,
              updatedAt: updated.updatedAt,
            }
          : lesson
      );
      await this.refreshAssets();
      if (this.inspectedAsset?.id === assetId) {
        const refreshedAsset = this.assets.find((a) => a.id === assetId);
        if (refreshedAsset) {
          this.inspectedAsset = refreshedAsset;
        }
        this.inspectedAssetLessons = await this.listAssetLessons(assetId);
      }
      if (this.bundleItems.some((item) => item.id === lessonId)) {
        await this.refreshBundleEstimate();
      }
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
      if (input.lessonId && this.activeLesson?.id === input.lessonId) {
        const refreshed = await this.vault.query({ op: 'getLesson', id: input.lessonId });
        this.activeLesson = refreshed;
        this.syncBundleItemSummary(refreshed);
      }
      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          assetCount: this.activeVault.assetCount + 1,
        };
      }
      await this.loadVaultData();
      if (input.lessonId && this.bundleItems.some((item) => item.id === input.lessonId)) {
        await this.refreshBundleEstimate();
      }
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async inspectAsset(asset: Asset): Promise<void> {
    this.assetSaveError = null;
    this.inspectedAsset = asset;
    const reqId = ++this.inspectRequestId;
    this.isLoadingInspectedAssetLessons = true;
    try {
      const usedIn = await this.vault.query({ op: 'listAssetLessons', assetId: asset.id });
      if (reqId === this.inspectRequestId) {
        this.inspectedAssetLessons = usedIn;
      }
    } catch (err) {
      if (reqId === this.inspectRequestId) {
        this.inspectedAssetLessons = [];
        this.assetSaveError = formatError(err);
      }
    } finally {
      if (reqId === this.inspectRequestId) {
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
      this.syncAssetInState(updated);
      if (this.bundleItems.length > 0) {
        await this.refreshBundleEstimate();
      }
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
      this.syncAssetInState(updated);
      await Promise.all([
        this.refreshAssets(),
        this.refreshThemes(),
        this.refreshScopedAssetTags(),
      ]);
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
      this.syncAssetInState(updated);
      await this.loadVaultData();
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
      this.syncAssetInState(updated);
      await this.loadVaultData();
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
      if (this.inspectedAsset?.id === assetId) {
        this.closeAssetInspector();
      }
      if (this.activeLesson) {
        const hadAsset = this.activeLesson.assets.some((a) => a.id === assetId);
        if (hadAsset) {
          const refreshed = await this.vault.query({ op: 'getLesson', id: this.activeLesson.id });
          this.activeLesson = refreshed;
          this.lessons = this.lessons.map((lesson) =>
            lesson.id === refreshed.id
              ? {
                  ...lesson,
                  coverAssetId: refreshed.coverAssetId,
                  coverAsset: refreshed.coverAsset,
                  updatedAt: refreshed.updatedAt,
                }
              : lesson
          );
        }
      }
      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          assetCount: Math.max(0, this.activeVault.assetCount - 1),
        };
      }
      await this.loadVaultData();
      if (this.bundleItems.length > 0) {
        if (this.activeLesson) {
          this.syncBundleItemSummary(this.activeLesson);
        }
        await this.refreshBundleEstimate();
      }
      await Promise.all([
        this.refreshScopedAssetTags(),
        this.refreshAssets(),
        this.refreshThemes(),
      ]);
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
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    await Promise.all([
      this.refreshLessons(),
      this.refreshScopedAssetTags(),
      this.refreshAssets(),
    ]);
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
      if (requestId === this.bundleEstimateRequestId) {
        this.bundleEstimate = estimate;
      }
    } catch (err) {
      if (requestId === this.bundleEstimateRequestId) {
        this.bundleExportError = formatError(err);
      }
    } finally {
      if (requestId === this.bundleEstimateRequestId) {
        this.isEstimatingBundle = false;
      }
    }
  }

  async toggleLessonInBundle(lesson: LessonSummary): Promise<void> {
    this.bundleExportError = null;
    this.lastBundleExport = null;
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
    this.bundleItems = this.bundleItems.filter((item) => item.id !== lessonId);
    await this.refreshBundleEstimate();
  }

  reorderBundle(orderedIds: string[]): void {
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

export interface VaultStoreDeps {
  vault?: VaultClient;
  shell?: DesktopShellAdapter;
}

export function createVaultStore(deps?: VaultStoreDeps): VaultStore;
export function createVaultStore(vault: VaultClient, shell: DesktopShellAdapter): VaultStore;
// TEMPORARY SHIM — delete in Ticket 07
export function createVaultStore(legacyAdapter: VaultAdapter): VaultStore;
export function createVaultStore(
  depsOrVaultOrAdapter?: VaultStoreDeps | VaultClient | VaultAdapter,
  shell?: DesktopShellAdapter
): VaultStore {
  if (shell !== undefined) {
    return new VaultStore(depsOrVaultOrAdapter as VaultClient, shell);
  }
  // TEMPORARY SHIM — delete in Ticket 07
  if (isLegacyVaultAdapter(depsOrVaultOrAdapter)) {
    const adapted = adaptLegacyVaultAdapter(depsOrVaultOrAdapter);
    return new VaultStore(adapted.vault, adapted.shell);
  }
  const deps = depsOrVaultOrAdapter as VaultStoreDeps | undefined;
  return new VaultStore(
    deps?.vault ?? createTauriVaultClient(),
    deps?.shell ?? createTauriDesktopShellAdapter()
  );
}
