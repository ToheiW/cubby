import type {
  DesktopShellAdapter,
  QuickLookMode,
  ShareAnchorRect,
  ShareOutcome,
} from '$lib/adapter/desktopShell';
import { createTauriDesktopShellAdapter } from '$lib/adapter/tauriDesktopShell';
import { createTauriVaultClient } from '$lib/adapter/tauriVaultClient';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { AssetImport } from '$lib/store/assetImport.svelte';
import { AssetInspector } from '$lib/store/assetInspector.svelte';
import { BundleQueue } from '$lib/store/bundleQueue.svelte';
import { CalendarStore } from '$lib/store/calendar.svelte';
import { TimetableStore } from '$lib/store/timetable.svelte';
import {
  formatError,
  reconcileListByKey,
  reorderByIds,
  structuralEqual,
} from '$lib/store/storeUtils';
import {
  formatCopySuccessToast,
  formatShareSkippedToast,
  shareTargetKey,
} from '$lib/utils/shareFeedback';
import type {
  Asset,
  AssetFilterKind,
  AssetGroup,
  AssetLibraryItem,
  AssetPickerInput,
  AssetPickerResult,
  CommandPaletteSearchInput,
  CommandPaletteSearchResult,
  CreateTextAssetInput,
  CreateThemeInput,
  CreatePrintProfileInput,
  FileInboxItemsInput,
  FileInboxItemsResult,
  InboxFilterKind,
  InboxIntakeResult,
  InboxItem,
  LessonDetail,
  LessonSummary,
  NavSelection,
  PrintProfile,
  PropItem,
  ResolvePrintBatchInput,
  ResolvedVaultPrintBatch,
  Tag,
  Theme,
  UpdateAssetPrintSettingsInput,
  UpdateLessonInput,
  UpdatePrintProfileInput,
  UpdateThemeInput,
  VaultInfo,
  VaultSnapshotInput,
  VaultTab,
  ViewMode,
  WarmInboxToast,
} from '$lib/types';

export type VaultStatus = 'loading' | 'picker' | 'ready';

export interface ShareToast {
  id: number;
  tone: 'success' | 'error';
  title: string;
  detail: string | null;
}

export class VaultStore {
  status = $state<VaultStatus>('loading');
  activeVault = $state<VaultInfo | null>(null);
  missingVaultPath = $state<string | null>(null);
  errorMessage = $state<string | null>(null);
  isBusy = $state(false);
  navSelection = $state<NavSelection>({ kind: 'all' });
  activeTab = $state<VaultTab>('assets');
  viewMode = $state<ViewMode>('grid');
  themes = $state<Theme[]>([]);
  printProfiles = $state<PrintProfile[]>([]);
  tags = $state<Tag[]>([]);
  scopedAssetTags = $state<Tag[]>([]);
  activeTagId = $state<string | null>(null);
  assetFilterTagIds = $state<string[]>([]);
  assetFilterKind = $state<AssetFilterKind | null>(null);
  assetUnusedOnly = $state(false);
  selectedAssetIds = $state<string[]>([]);
  selectedAssetGroupIds = $state<string[]>([]);
  isRunningBulkAction = $state(false);
  searchQuery = $state('');
  lessons = $state<LessonSummary[]>([]);
  assets = $state<Asset[]>([]);
  assetLibraryItems = $state<AssetLibraryItem[]>([]);
  inboxItems = $state<InboxItem[]>([]);
  inboxSearchQuery = $state('');
  inboxFilterKind = $state<InboxFilterKind>('all');
  activeInboxPath = $state<string | null>(null);
  selectedInboxPaths = $state<string[]>([]);
  isTriagingInbox = $state(false);
  inboxKeepSelectionForNext = $state(false);
  inboxStickyThemeIds = $state<string[]>([]);
  inboxStickyTagNames = $state<string[]>([]);
  isAddingToInbox = $state(false);
  pendingDockDropPaths = $state<string[]>([]);
  warmInboxToast = $state<WarmInboxToast | null>(null);
  shareToast = $state<ShareToast | null>(null);
  copiedTargetKey = $state<string | null>(null);
  private shareToastTimer: ReturnType<typeof setTimeout> | null = null;
  private copiedTargetTimer: ReturnType<typeof setTimeout> | null = null;
  private shareToastSeq = 0;
  activeLesson = $state<LessonDetail | null>(null);
  lessonSaveError = $state<string | null>(null);
  private lastFailedLessonSave: (() => Promise<unknown>) | null = null;
  isSavingLesson = $state(false);
  readonly bundle: BundleQueue;
  readonly import: AssetImport;

  readonly inspector: AssetInspector;
  readonly timetable: TimetableStore;
  readonly calendar: CalendarStore;

  private _vaultGeneration = $state(0);
  private syncSeq = 0;
  private activeLessonId: string | null = null;

  get vaultGeneration(): number {
    return this._vaultGeneration;
  }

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

  filteredInboxItems = $derived.by(() => {
    const query = this.inboxSearchQuery.trim().toLowerCase();
    const kind = this.inboxFilterKind;
    return this.inboxItems.filter((item) => {
      if (kind !== 'all' && item.kind !== kind) {
        return false;
      }
      if (query.length > 0) {
        const matchesFilename = item.filename.toLowerCase().includes(query);
        const matchesSubfolder = (item.subfolder ?? '').toLowerCase().includes(query);
        const matchesRelPath = item.relativePath.toLowerCase().includes(query);
        if (!matchesFilename && !matchesSubfolder && !matchesRelPath) {
          return false;
        }
      }
      return true;
    });
  });

  hasActiveInboxFilters = $derived(
    this.inboxSearchQuery.trim().length > 0 || this.inboxFilterKind !== 'all'
  );

  activeInboxItem = $derived.by(() => {
    const visible = this.filteredInboxItems;
    if (visible.length === 0) {
      return null;
    }
    if (this.activeInboxPath) {
      const match = visible.find((item) => item.relativePath === this.activeInboxPath);
      if (match) {
        return match;
      }
    }
    return visible[0];
  });

  selectedInboxItems = $derived.by(() => {
    if (this.selectedInboxPaths.length === 0) {
      return [];
    }
    const selectedSet = new Set(this.selectedInboxPaths);
    return this.filteredInboxItems.filter((item) => selectedSet.has(item.relativePath));
  });

  constructor(
    private readonly vault: VaultClient,
    private readonly shell: DesktopShellAdapter
  ) {
    this.bundle = new BundleQueue({
      vault: this.vault,
      shell: this.shell,
      syncSnapshot: () => this.syncSnapshot(),
      getVaultGeneration: () => this.vaultGeneration,
    });
    this.import = new AssetImport({
      vault: this.vault,
      shell: this.shell,
      getStandaloneImportDefaults: () => ({
        themeIds: this.navSelection.kind === 'theme' ? [this.navSelection.themeId] : [],
        tagNames: this.assetFilterTagIds
          .map((id) => this.tags.find((t) => t.id === id)?.name)
          .filter((name): name is string => Boolean(name)),
      }),
      syncSnapshot: () => this.syncSnapshot(),
      setError: (message) => {
        this.errorMessage = message;
      },
    });
    this.inspector = new AssetInspector({
      vault: this.vault,
      syncSnapshot: () => this.syncSnapshot(),
      onJumpToLesson: async (lessonId) => {
        this.activeTab = 'lessons';
        await this.openLesson(lessonId);
      },
    });
    this.timetable = new TimetableStore({
      vault: this.vault,
      shell: this.shell,
      syncSnapshot: () => this.safeSyncSnapshot(),
      getVaultGeneration: () => this.vaultGeneration,
    });
    this.calendar = new CalendarStore({
      vault: this.vault,
      syncSnapshot: () => this.safeSyncSnapshot(),
      getVaultGeneration: () => this.vaultGeneration,
      openCalendarNav: () => this.selectNav({ kind: 'calendar' }),
      openTimetableForDate: async (isoDate) => {
        this.navSelection = { kind: 'timetable' };
        this.clearActiveLessonState();
        await this.timetable.goToWeek(isoDate);
      },
    });
  }

  async openCalendarForEvent(eventId: string): Promise<void> {
    await this.calendar.openEvent(eventId);
  }

  async openTimetableForDate(isoDate: string): Promise<void> {
    await this.calendar.openTimetableForDate(isoDate);
  }

  private async syncSnapshot(options?: { external?: boolean }): Promise<void> {
    if (!this.activeVault) {
      return;
    }
    const generation = this.vaultGeneration;
    const seq = ++this.syncSeq;
    const requestedActiveLessonId = this.activeLessonId;
    const requestedInspectedAssetId = this.inspector.requestedAssetId;
    const requestedInspectedAssetGroupId = this.inspector.requestedGroupId;
    const requestedBundleIds = this.bundle.getSnapshotInputIds();

    const input: VaultSnapshotInput = {
      navSelection: this.navSelection,
      activeTagId: this.activeTagId,
      assetFilterTagIds: this.assetFilterTagIds,
      assetFilterKind: this.assetFilterKind,
      assetUnusedOnly: this.assetUnusedOnly,
      searchQuery: this.searchQuery,
      activeLessonId: requestedActiveLessonId,
      inspectedAssetId: requestedInspectedAssetId,
      inspectedAssetGroupId: requestedInspectedAssetGroupId,
      bundleLessonIds: requestedBundleIds,
      timetableWeekStart:
        this.navSelection.kind === 'timetable'
          ? this.timetable.getSnapshotInputWeekStart()
          : null,
    };

    try {
      const snapshot = await this.vault.query({ op: 'getVaultSnapshot', input });
      if (generation !== this.vaultGeneration || seq !== this.syncSeq) {
        return;
      }

      if (!structuralEqual(this.activeVault, snapshot.vault)) {
        this.activeVault = snapshot.vault;
      }
      if (!structuralEqual(this.navSelection, snapshot.effectiveNavSelection)) {
        this.navSelection = snapshot.effectiveNavSelection;
      }
      if (this.activeTagId !== snapshot.effectiveActiveTagId) {
        this.activeTagId = snapshot.effectiveActiveTagId;
      }
      if (!structuralEqual(this.assetFilterTagIds, snapshot.effectiveAssetFilterTagIds)) {
        this.assetFilterTagIds = snapshot.effectiveAssetFilterTagIds;
      }
      this.themes = reconcileListByKey(this.themes, snapshot.themes, (t) => t.id);
      this.printProfiles = reconcileListByKey(
        this.printProfiles,
        snapshot.printProfiles,
        (p) => p.id
      );
      this.tags = reconcileListByKey(this.tags, snapshot.tags, (t) => t.id);
      this.scopedAssetTags = reconcileListByKey(
        this.scopedAssetTags,
        snapshot.scopedAssetTags,
        (t) => t.id
      );
      this.lessons = reconcileListByKey(this.lessons, snapshot.lessons, (l) => l.id);
      this.assets = reconcileListByKey(this.assets, snapshot.assets, (a) => a.id);
      this.assetLibraryItems = reconcileListByKey(
        this.assetLibraryItems,
        snapshot.assetLibraryItems,
        (item) => (item.itemKind === 'asset' ? `asset:${item.asset.id}` : `group:${item.group.id}`)
      );

      const prevActivePath = this.activeInboxPath ?? this.activeInboxItem?.relativePath ?? null;
      const prevVisible = this.filteredInboxItems;
      this.inboxItems = reconcileListByKey(
        this.inboxItems,
        snapshot.inboxItems,
        (item) => item.relativePath
      );

      if (this.selectedInboxPaths.length > 0) {
        const existingPaths = new Set(snapshot.inboxItems.map((item) => item.relativePath));
        const pruned = this.selectedInboxPaths.filter((p) => existingPaths.has(p));
        if (pruned.length !== this.selectedInboxPaths.length) {
          this.selectedInboxPaths = pruned;
        }
      }

      if (prevActivePath !== null) {
        const nextVisible = this.filteredInboxItems;
        if (!nextVisible.some((item) => item.relativePath === prevActivePath)) {
          this.activeInboxPath = this.resolveNextInboxSelection(
            prevActivePath,
            prevVisible,
            nextVisible
          );
        }
      }

      if (this.activeLessonId === requestedActiveLessonId) {
        this.activeLesson = snapshot.activeLesson;
        if (snapshot.activeLesson === null) {
          this.activeLessonId = null;
        }
      }

      this.inspector.applySnapshot(
        requestedInspectedAssetId,
        snapshot.inspectedAsset,
        snapshot.inspectedAssetLessons,
        requestedInspectedAssetGroupId,
        snapshot.inspectedAssetGroup,
        snapshot.inspectedAssetGroupLessons
      );

      this.bundle.applySnapshot(
        requestedBundleIds,
        snapshot.bundleItems,
        snapshot.bundleEstimate
      );

      this.timetable.applySnapshot(snapshot.timetable, options);
      this.calendar.applySnapshot(snapshot.calendarEvents, snapshot.calendarTodos, options);
    } catch (err) {
      if (generation !== this.vaultGeneration || seq !== this.syncSeq) {
        return;
      }
      throw err;
    }
  }

  private async safeSyncSnapshot(options?: { external?: boolean }): Promise<void> {
    try {
      await this.syncSnapshot(options);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async refreshSnapshot(): Promise<void> {
    if (this.status !== 'ready' || !this.activeVault) {
      return;
    }
    await this.safeSyncSnapshot({ external: true });
  }

  subscribeToInboxChanges(): () => void {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    void this.shell
      .onInboxChanged(() => {
        if (disposed || this.status !== 'ready' || !this.activeVault) {
          return;
        }
        void this.refreshSnapshot();
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Fallback to Vault-open and window-focus rescans if event listener setup fails
      });

    return () => {
      disposed = true;
      unlisten?.();
      unlisten = null;
    };
  }

  subscribeToVaultChanges(): () => void {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    void this.shell
      .onVaultChanged(() => {
        if (disposed || this.status !== 'ready' || !this.activeVault) {
          return;
        }
        void this.refreshSnapshot();
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Fallback to Vault-open and window-focus refreshes if event listener setup fails
      });

    return () => {
      disposed = true;
      unlisten?.();
      unlisten = null;
    };
  }

  private resolveNextInboxSelection(
    removedPath: string,
    prevVisible: InboxItem[],
    nextVisible: InboxItem[]
  ): string | null {
    if (nextVisible.length === 0) {
      return null;
    }
    const prevIndex = prevVisible.findIndex((item) => item.relativePath === removedPath);
    if (prevIndex < 0) {
      return nextVisible[0].relativePath;
    }
    const remaining = new Set(nextVisible.map((item) => item.relativePath));
    for (let i = prevIndex + 1; i < prevVisible.length; i += 1) {
      const candidate = prevVisible[i].relativePath;
      if (remaining.has(candidate)) {
        return candidate;
      }
    }
    for (let i = prevIndex - 1; i >= 0; i -= 1) {
      const candidate = prevVisible[i].relativePath;
      if (remaining.has(candidate)) {
        return candidate;
      }
    }
    return nextVisible[0].relativePath;
  }

  private clearActiveLessonState(): void {
    this.activeLesson = null;
    this.activeLessonId = null;
    this.lessonSaveError = null;
    this.lastFailedLessonSave = null;
  }

  private async runLessonSave<T>(
    action: () => Promise<T>,
    fallback: T,
    onError?: () => void
  ): Promise<T> {
    const originLessonId = this.activeLessonId;
    const originGeneration = this.vaultGeneration;
    this.lessonSaveError = null;
    this.lastFailedLessonSave = null;
    this.isSavingLesson = true;
    try {
      const result = await action();
      await this.syncSnapshot();
      return result;
    } catch (err) {
      onError?.();
      if (this.activeLessonId === originLessonId && this.vaultGeneration === originGeneration) {
        this.lastFailedLessonSave = () => this.runLessonSave(action, fallback, onError);
        this.lessonSaveError = formatError(err);
      }
      return fallback;
    } finally {
      this.isSavingLesson = false;
    }
  }

  private resetForVaultSwitch(): void {
    this._vaultGeneration += 1;
    this.syncSeq += 1;
    this.activeLessonId = null;
    this.activeVault = null;
    this.missingVaultPath = null;
    this.navSelection = { kind: 'all' };
    this.activeTab = 'assets';
    this.themes = [];
    this.printProfiles = [];
    this.tags = [];
    this.scopedAssetTags = [];
    this.activeTagId = null;
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.selectedAssetIds = [];
    this.selectedAssetGroupIds = [];
    this.isRunningBulkAction = false;
    this.searchQuery = '';
    this.lessons = [];
    this.assets = [];
    this.assetLibraryItems = [];
    this.inboxItems = [];
    this.inboxSearchQuery = '';
    this.inboxFilterKind = 'all';
    this.activeInboxPath = null;
    this.selectedInboxPaths = [];
    this.isTriagingInbox = false;
    this.inboxKeepSelectionForNext = false;
    this.inboxStickyThemeIds = [];
    this.inboxStickyTagNames = [];
    this.isAddingToInbox = false;
    this.warmInboxToast = null;
    this.clearShareFeedback();
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.lastFailedLessonSave = null;
    this.isSavingLesson = false;
    this.import.reset();
    this.inspector.reset();
    this.bundle.reset();
    this.timetable.reset();
    this.calendar.reset();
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

    await this.drainColdLaunchDockDrops();
  }

  private async drainColdLaunchDockDrops(): Promise<void> {
    const generation = this.vaultGeneration;
    let coldPaths: string[] = [];
    try {
      coldPaths = await this.shell.takePendingDockDrops();
    } catch {
      coldPaths = [];
    }
    if (generation !== this.vaultGeneration) {
      return;
    }

    const combined = [...this.pendingDockDropPaths, ...coldPaths].filter(
      (path) => path.trim().length > 0
    );
    if (combined.length === 0) {
      return;
    }

    if (this.status === 'ready' && this.activeVault) {
      this.pendingDockDropPaths = [];
      await this.addToInbox(combined, { source: 'cold-dock' });
    } else {
      this.pendingDockDropPaths = combined;
    }
  }

  private async activateVault(vault: VaultInfo): Promise<void> {
    this.resetForVaultSwitch();
    const generation = this.vaultGeneration;
    this.activeVault = vault;
    await this.syncSnapshot();
    if (generation === this.vaultGeneration) {
      this.status = 'ready';
      if (this.pendingDockDropPaths.length > 0) {
        const queued = [...this.pendingDockDropPaths];
        this.pendingDockDropPaths = [];
        await this.addToInbox(queued, { source: 'queued-dock' });
      }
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
    if (tab === 'assets' && (this.activeLesson || this.activeLessonId)) {
      this.clearActiveLessonState();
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

  async setAssetFilterKind(kind: AssetFilterKind | null): Promise<void> {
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

  toggleAssetGroupSelection(groupId: string): void {
    if (this.selectedAssetGroupIds.includes(groupId)) {
      this.selectedAssetGroupIds = this.selectedAssetGroupIds.filter((id) => id !== groupId);
    } else {
      this.selectedAssetGroupIds = [...this.selectedAssetGroupIds, groupId];
    }
  }

  clearSelectedAssets(): void {
    this.selectedAssetIds = [];
    this.selectedAssetGroupIds = [];
  }

  async createAssetGroupFromAssets(assetIds: string[]): Promise<AssetGroup | null> {
    const uniqueIds = Array.from(new Set(assetIds));
    if (uniqueIds.length < 2) {
      return null;
    }
    this.errorMessage = null;
    const generation = this.vaultGeneration;
    try {
      const created = await this.vault.mutate({
        op: 'createAssetGroup',
        input: {
          assetIds: uniqueIds,
        },
      });
      if (generation !== this.vaultGeneration) {
        return created;
      }
      const groupedSet = new Set(uniqueIds);
      if (this.selectedAssetIds.some((id) => groupedSet.has(id))) {
        this.selectedAssetIds = this.selectedAssetIds.filter((id) => !groupedSet.has(id));
      }
      await this.inspector.openGroup(created, { focusTitle: true });
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async createAssetGroupFromSelected(): Promise<AssetGroup | null> {
    if (this.selectedAssetIds.length < 2 || this.selectedAssetGroupIds.length > 0) {
      return null;
    }
    this.isRunningBulkAction = true;
    try {
      return await this.createAssetGroupFromAssets([...this.selectedAssetIds]);
    } finally {
      this.isRunningBulkAction = false;
    }
  }

  async createNewAssetGroup(): Promise<AssetGroup | null> {
    this.errorMessage = null;
    const generation = this.vaultGeneration;
    try {
      const themeIds =
        this.navSelection.kind === 'theme' ? [this.navSelection.themeId] : [];
      const tagNameById = new Map(this.tags.map((t) => [t.id, t.name]));
      const tagNames = this.assetFilterTagIds
        .map((id) => tagNameById.get(id))
        .filter((name): name is string => Boolean(name));

      const created = await this.vault.mutate({
        op: 'createAssetGroup',
        input: {
          themeIds,
          tagNames,
        },
      });
      if (generation !== this.vaultGeneration) {
        return created;
      }
      await this.inspector.openGroup(created, { focusTitle: true });
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async listAllAssetGroups(): Promise<AssetGroup[]> {
    if (!this.activeVault) {
      return [];
    }
    try {
      return await this.vault.query({
        op: 'listAssetGroups',
        input: { filter: { kind: 'all' } },
      });
    } catch (err) {
      this.errorMessage = formatError(err);
      return [];
    }
  }

  async addSelectedAssetsToGroup(groupId: string): Promise<AssetGroup | null> {
    if (this.selectedAssetIds.length === 0 || this.selectedAssetGroupIds.length > 0) {
      return null;
    }
    this.isRunningBulkAction = true;
    try {
      return await this.addAssetsToGroup(groupId, [...this.selectedAssetIds]);
    } finally {
      this.isRunningBulkAction = false;
    }
  }

  async addAssetsToGroup(groupId: string, assetIds: string[]): Promise<AssetGroup | null> {
    if (assetIds.length === 0) {
      return null;
    }
    this.errorMessage = null;
    const generation = this.vaultGeneration;
    try {
      const updated = await this.vault.mutate({
        op: 'addAssetsToGroup',
        groupId,
        assetIds,
      });
      if (generation !== this.vaultGeneration) {
        return updated;
      }
      const addedSet = new Set(assetIds);
      if (this.selectedAssetIds.some((id) => addedSet.has(id))) {
        this.selectedAssetIds = this.selectedAssetIds.filter((id) => !addedSet.has(id));
      }
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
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
    if (this.selectedAssetIds.length === 0 && this.selectedAssetGroupIds.length === 0) {
      return null;
    }
    this.errorMessage = null;
    this.lessonSaveError = null;
    this.lastFailedLessonSave = null;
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
        input: {
          assetIds: this.selectedAssetIds,
          assetGroupIds: this.selectedAssetGroupIds,
          themeIds,
        },
      });
      if (generation !== this.vaultGeneration) {
        return created;
      }
      this.selectedAssetIds = [];
      this.selectedAssetGroupIds = [];
      this.activeLesson = created;
      this.activeLessonId = created.id;
      await this.syncSnapshot();
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    } finally {
      this.isRunningBulkAction = false;
    }
  }

  private async linkItemsToLesson(
    lessonId: string,
    items: { assetIds: string[]; assetGroupIds: string[] }
  ): Promise<LessonDetail | null> {
    let updated: LessonDetail | null = null;
    if (items.assetIds.length > 0) {
      updated = await this.vault.mutate({
        op: 'linkAssetsToLesson',
        lessonId,
        assetIds: items.assetIds,
      });
    }
    if (items.assetGroupIds.length > 0) {
      updated = await this.vault.mutate({
        op: 'linkAssetGroupsToLesson',
        lessonId,
        groupIds: items.assetGroupIds,
      });
    }
    return updated;
  }

  async linkSelectedAssetsToLesson(lessonId: string): Promise<LessonDetail | null> {
    if (this.selectedAssetIds.length === 0 && this.selectedAssetGroupIds.length === 0) {
      return null;
    }
    this.errorMessage = null;
    this.isRunningBulkAction = true;
    const generation = this.vaultGeneration;
    try {
      const updated = await this.linkItemsToLesson(lessonId, {
        assetIds: this.selectedAssetIds,
        assetGroupIds: this.selectedAssetGroupIds,
      });
      if (generation !== this.vaultGeneration) {
        return updated;
      }
      this.selectedAssetIds = [];
      this.selectedAssetGroupIds = [];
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
    if (this.selectedAssetIds.length === 0 && this.selectedAssetGroupIds.length === 0) {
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
          ...(this.selectedAssetGroupIds.length > 0
            ? { assetGroupIds: this.selectedAssetGroupIds }
            : {}),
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

    this.themes = reorderByIds(previous, orderedIds).map((theme, idx) => ({
      ...theme,
      sortOrder: idx,
    }));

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

  async createPrintProfile(input: CreatePrintProfileInput): Promise<PrintProfile | null> {
    this.errorMessage = null;
    try {
      const created = await this.vault.mutate({ op: 'createPrintProfile', input });
      await this.syncSnapshot();
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async updatePrintProfile(input: UpdatePrintProfileInput): Promise<PrintProfile | null> {
    this.errorMessage = null;
    try {
      const updated = await this.vault.mutate({ op: 'updatePrintProfile', input });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async deletePrintProfile(id: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.vault.mutate({ op: 'deletePrintProfile', id });
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async updateAssetPrintSettings(input: UpdateAssetPrintSettingsInput): Promise<Asset | null> {
    this.errorMessage = null;
    try {
      const updated = await this.vault.mutate({ op: 'updateAssetPrintSettings', input });
      await this.syncSnapshot();
      return updated;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async createNewLesson(): Promise<LessonDetail | null> {
    this.errorMessage = null;
    this.lessonSaveError = null;
    this.lastFailedLessonSave = null;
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
      this.activeLessonId = created.id;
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
    this.lastFailedLessonSave = null;
    if (!this.activeVault) {
      return null;
    }
    const generation = this.vaultGeneration;
    this.activeLessonId = id;
    try {
      await this.syncSnapshot();
      if (generation !== this.vaultGeneration || this.activeLesson?.id !== id) {
        return null;
      }
      return this.activeLesson;
    } catch (err) {
      if (generation === this.vaultGeneration) {
        if (this.activeLessonId === id) {
          this.activeLessonId = this.activeLesson?.id ?? null;
        }
        this.errorMessage = formatError(err);
      }
      return null;
    }
  }

  closeLesson(): void {
    this.clearActiveLessonState();
  }

  updateLesson(input: UpdateLessonInput): Promise<LessonDetail | null> {
    return this.runLessonSave(
      () => this.vault.mutate({ op: 'updateLesson', input }),
      null
    );
  }

  setLessonThemes(lessonId: string, themeIds: string[]): Promise<LessonDetail | null> {
    return this.runLessonSave(
      () =>
        this.vault.mutate({
          op: 'setLessonThemes',
          lessonId,
          themeIds,
        }),
      null
    );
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

  attachTagToLesson(lessonId: string, name: string): Promise<LessonDetail | null> {
    return this.runLessonSave(
      () =>
        this.vault.mutate({
          op: 'attachTagToLesson',
          lessonId,
          name,
        }),
      null
    );
  }

  detachTagFromLesson(lessonId: string, tagId: string): Promise<LessonDetail | null> {
    return this.runLessonSave(
      () =>
        this.vault.mutate({
          op: 'detachTagFromLesson',
          lessonId,
          tagId,
        }),
      null
    );
  }

  async selectTagFilter(tagId: string | null): Promise<void> {
    this.activeTagId = tagId;
    this.clearActiveLessonState();
    await this.safeSyncSnapshot();
  }

  async clearTagFilter(): Promise<void> {
    await this.selectTagFilter(null);
  }

  async setSearchQuery(query: string): Promise<void> {
    this.searchQuery = query;
    if (this.activeLesson || this.activeLessonId) {
      this.clearActiveLessonState();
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
    this.clearActiveLessonState();
    await this.safeSyncSnapshot();
  }

  async searchAllAssets(): Promise<void> {
    this.navSelection = { kind: 'all' };
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.clearActiveLessonState();
    await this.safeSyncSnapshot();
  }

  async deleteLesson(id: string): Promise<boolean> {
    this.errorMessage = null;
    this.lessonSaveError = null;
    this.lastFailedLessonSave = null;
    try {
      await this.vault.mutate({ op: 'deleteLesson', id });
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  addProp(lessonId: string, label: string): Promise<PropItem | null> {
    return this.runLessonSave(
      () => this.vault.mutate({ op: 'addProp', lessonId, label }),
      null
    );
  }

  updateProp(id: string, label: string): Promise<PropItem | null> {
    return this.runLessonSave(
      () => this.vault.mutate({ op: 'updateProp', id, label }),
      null
    );
  }

  reorderProps(lessonId: string, orderedIds: string[]): Promise<boolean> {
    const generation = this.vaultGeneration;
    const previousProps =
      this.activeLesson?.id === lessonId ? [...this.activeLesson.props] : null;

    if (this.activeLesson?.id === lessonId) {
      this.activeLesson = {
        ...this.activeLesson,
        props: reorderByIds(this.activeLesson.props, orderedIds).map((prop, idx) => ({
          ...prop,
          sortOrder: idx,
        })),
      };
    }

    return this.runLessonSave(
      async () => {
        await this.vault.mutate({ op: 'reorderProps', lessonId, orderedIds });
        return true;
      },
      false,
      () => {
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
      }
    );
  }

  deleteProp(id: string): Promise<boolean> {
    return this.runLessonSave(async () => {
      await this.vault.mutate({ op: 'deleteProp', id });
      return true;
    }, false);
  }

  async queryAssetPicker(input: AssetPickerInput = {}): Promise<AssetPickerResult> {
    if (!this.activeVault) {
      return { scopedTags: [], effectiveTagIds: [], items: [] };
    }
    return this.vault.query({ op: 'getAssetPickerItems', input });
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

  async linkLibraryItemsToLesson(
    lessonId: string,
    assetIds: string[],
    groupIds: string[]
  ): Promise<LessonDetail | null> {
    if (assetIds.length === 0 && groupIds.length === 0) {
      return this.activeLesson?.id === lessonId ? this.activeLesson : null;
    }
    this.errorMessage = null;
    try {
      const updated = await this.linkItemsToLesson(lessonId, {
        assetIds,
        assetGroupIds: groupIds,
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

  async unlinkAssetGroupFromLesson(lessonId: string, groupId: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.vault.mutate({
        op: 'unlinkAssetGroupFromLesson',
        lessonId,
        groupId,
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

  async listAssetLessons(assetId: string): Promise<LessonSummary[]> {
    try {
      return await this.vault.query({ op: 'listAssetLessons', assetId });
    } catch (err) {
      this.errorMessage = formatError(err);
      return [];
    }
  }

  async listAssetGroupLessons(groupId: string): Promise<LessonSummary[]> {
    try {
      return await this.vault.query({ op: 'listAssetGroupLessons', groupId });
    } catch (err) {
      this.errorMessage = formatError(err);
      return [];
    }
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

  async ungroupAssetGroup(groupId: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.vault.mutate({ op: 'ungroupAssetGroup', groupId });
      if (this.selectedAssetGroupIds.includes(groupId)) {
        this.selectedAssetGroupIds = this.selectedAssetGroupIds.filter((id) => id !== groupId);
      }
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async deleteAssetGroup(groupId: string, deleteAssets: boolean): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.vault.mutate({ op: 'deleteAssetGroup', groupId, deleteAssets });
      if (this.selectedAssetGroupIds.includes(groupId)) {
        this.selectedAssetGroupIds = this.selectedAssetGroupIds.filter((id) => id !== groupId);
      }
      await this.syncSnapshot();
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async openAssetQuickLook(assetId: string, mode: QuickLookMode = 'open'): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.shell.openAssetQuickLook(assetId, mode);
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async closeAssetQuickLook(): Promise<void> {
    try {
      await this.shell.closeAssetQuickLook();
    } catch {
      // Best-effort panel dismissal should never block navigation or drawer close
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

  private clearShareFeedback(): void {
    if (this.shareToastTimer !== null) {
      clearTimeout(this.shareToastTimer);
      this.shareToastTimer = null;
    }
    if (this.copiedTargetTimer !== null) {
      clearTimeout(this.copiedTargetTimer);
      this.copiedTargetTimer = null;
    }
    this.shareToast = null;
    this.copiedTargetKey = null;
  }

  private showShareToast(tone: 'success' | 'error', title: string, detail: string | null): void {
    if (this.shareToastTimer !== null) {
      clearTimeout(this.shareToastTimer);
      this.shareToastTimer = null;
    }
    const id = ++this.shareToastSeq;
    this.shareToast = { id, tone, title, detail };
    const durationMs = tone === 'success' ? 3500 : 5000;
    this.shareToastTimer = setTimeout(() => {
      if (this.shareToast?.id === id) {
        this.shareToast = null;
      }
      this.shareToastTimer = null;
    }, durationMs);
  }

  private markCopiedTarget(key: string): void {
    if (this.copiedTargetTimer !== null) {
      clearTimeout(this.copiedTargetTimer);
      this.copiedTargetTimer = null;
    }
    this.copiedTargetKey = key;
    this.copiedTargetTimer = setTimeout(() => {
      if (this.copiedTargetKey === key) {
        this.copiedTargetKey = null;
      }
      this.copiedTargetTimer = null;
    }, 1800);
  }

  dismissShareToast(): void {
    if (this.shareToastTimer !== null) {
      clearTimeout(this.shareToastTimer);
      this.shareToastTimer = null;
    }
    this.shareToast = null;
  }

  isCopiedTarget(key: string): boolean {
    return this.copiedTargetKey === key;
  }

  private handleCopyOutcome(targetKey: string, outcome: ShareOutcome): void {
    this.markCopiedTarget(targetKey);
    const toast = formatCopySuccessToast(outcome);
    this.showShareToast('success', toast.title, toast.detail);
  }

  private handleShareOutcome(outcome: ShareOutcome): void {
    const skippedToast = formatShareSkippedToast(outcome);
    if (skippedToast) {
      this.showShareToast('success', skippedToast.title, skippedToast.detail);
    }
  }

  async copyAssetToClipboard(assetId: string): Promise<boolean> {
    try {
      const outcome = await this.shell.copyAssetToClipboard(assetId);
      this.handleCopyOutcome(shareTargetKey('asset', assetId), outcome);
      return true;
    } catch (err) {
      this.showShareToast('error', 'Could not copy Asset.', formatError(err));
      return false;
    }
  }

  async shareAsset(assetId: string, anchor: ShareAnchorRect): Promise<boolean> {
    try {
      const outcome = await this.shell.shareAsset(assetId, anchor);
      this.handleShareOutcome(outcome);
      return true;
    } catch (err) {
      this.showShareToast('error', 'Could not open Share Sheet.', formatError(err));
      return false;
    }
  }

  async copyAssetGroupToClipboard(groupId: string): Promise<boolean> {
    try {
      const outcome = await this.shell.copyAssetGroupToClipboard(groupId);
      this.handleCopyOutcome(shareTargetKey('group', groupId), outcome);
      return true;
    } catch (err) {
      this.showShareToast('error', 'Could not copy Asset Group.', formatError(err));
      return false;
    }
  }

  async shareAssetGroup(groupId: string, anchor: ShareAnchorRect): Promise<boolean> {
    try {
      const outcome = await this.shell.shareAssetGroup(groupId, anchor);
      this.handleShareOutcome(outcome);
      return true;
    } catch (err) {
      this.showShareToast('error', 'Could not open Share Sheet.', formatError(err));
      return false;
    }
  }

  resolveInboxItemUrl(relativePath: string): string {
    if (!relativePath) {
      return '';
    }
    return this.resolveAssetUrl(`inbox/${relativePath}`);
  }

  setInboxSearchQuery(query: string): void {
    this.inboxSearchQuery = query;
  }

  clearInboxSearch(): void {
    this.inboxSearchQuery = '';
  }

  setInboxFilterKind(kind: InboxFilterKind): void {
    this.inboxFilterKind = kind;
  }

  clearInboxFilters(): void {
    this.inboxSearchQuery = '';
    this.inboxFilterKind = 'all';
  }

  selectInboxItem(relativePath: string | null): void {
    this.activeInboxPath = relativePath;
  }

  isInboxItemSelected(relativePath: string): boolean {
    return this.selectedInboxPaths.includes(relativePath);
  }

  toggleInboxItemSelected(relativePath: string): void {
    if (this.selectedInboxPaths.includes(relativePath)) {
      this.selectedInboxPaths = this.selectedInboxPaths.filter((p) => p !== relativePath);
    } else {
      this.selectedInboxPaths = [...this.selectedInboxPaths, relativePath];
    }
  }

  toggleInboxFolderSelected(relativePaths: string[]): void {
    if (relativePaths.length === 0) {
      return;
    }
    const selectedSet = new Set(this.selectedInboxPaths);
    const allSelected = relativePaths.every((p) => selectedSet.has(p));
    if (allSelected) {
      const toRemove = new Set(relativePaths);
      this.selectedInboxPaths = this.selectedInboxPaths.filter((p) => !toRemove.has(p));
    } else {
      const next = [...this.selectedInboxPaths];
      for (const path of relativePaths) {
        if (!selectedSet.has(path)) {
          selectedSet.add(path);
          next.push(path);
        }
      }
      this.selectedInboxPaths = next;
    }
  }

  clearInboxSelection(): void {
    this.selectedInboxPaths = [];
  }

  setInboxKeepSelectionForNext(enabled: boolean): void {
    this.inboxKeepSelectionForNext = enabled;
    if (!enabled) {
      this.inboxStickyThemeIds = [];
      this.inboxStickyTagNames = [];
    }
  }

  saveInboxStickySelection(themeIds: string[], tagNames: string[]): void {
    if (!this.inboxKeepSelectionForNext) {
      this.inboxStickyThemeIds = [];
      this.inboxStickyTagNames = [];
      return;
    }
    this.inboxStickyThemeIds = [...themeIds];
    this.inboxStickyTagNames = [...tagNames];
  }

  private computeNextInboxPath(removedPaths: string[]): string | null {
    const removedSet = new Set(removedPaths);
    const visible = this.filteredInboxItems;
    if (visible.length === 0) {
      return null;
    }
    const anchorPath = this.activeInboxItem?.relativePath ?? removedPaths[0] ?? null;
    const anchorIndex = anchorPath
      ? visible.findIndex((item) => item.relativePath === anchorPath)
      : 0;
    const remaining = visible.filter((item) => !removedSet.has(item.relativePath));
    if (remaining.length === 0) {
      return null;
    }
    const clampedIndex = Math.min(Math.max(0, anchorIndex), remaining.length - 1);
    return remaining[clampedIndex]?.relativePath ?? null;
  }

  async fileInboxItems(input: FileInboxItemsInput): Promise<FileInboxItemsResult | null> {
    if (input.relativePaths.length === 0) {
      return null;
    }
    this.errorMessage = null;
    this.isTriagingInbox = true;
    const nextPath = this.computeNextInboxPath(input.relativePaths);
    try {
      const result = await this.vault.mutate({ op: 'fileInboxItems', input });
      this.activeInboxPath = nextPath;
      if (this.selectedInboxPaths.length > 0) {
        this.selectedInboxPaths = [];
      }
      await this.syncSnapshot();
      if (this.filteredInboxItems.length === 0) {
        void this.closeAssetQuickLook();
      }
      return result;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    } finally {
      this.isTriagingInbox = false;
    }
  }

  async trashInboxItems(relativePaths: string[]): Promise<number | null> {
    if (relativePaths.length === 0) {
      return 0;
    }
    this.errorMessage = null;
    this.isTriagingInbox = true;
    const nextPath = this.computeNextInboxPath(relativePaths);
    try {
      const count = await this.vault.mutate({ op: 'trashInboxItems', relativePaths });
      this.activeInboxPath = nextPath;
      if (this.selectedInboxPaths.length > 0) {
        this.selectedInboxPaths = [];
      }
      await this.syncSnapshot();
      if (this.filteredInboxItems.length === 0) {
        void this.closeAssetQuickLook();
      }
      return count;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    } finally {
      this.isTriagingInbox = false;
    }
  }

  async openInboxFolderInFinder(): Promise<void> {
    this.errorMessage = null;
    try {
      await this.shell.openInboxFolderInFinder();
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async openInboxFileInDefaultApp(relativePath: string): Promise<void> {
    this.errorMessage = null;
    try {
      await this.shell.openInboxFileInDefaultApp(relativePath);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async revealInboxFileInFinder(relativePath: string): Promise<void> {
    this.errorMessage = null;
    try {
      await this.shell.revealInboxFileInFinder(relativePath);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async openInboxQuickLook(relativePath: string, mode: QuickLookMode = 'open'): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.shell.openInboxQuickLook(relativePath, mode);
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async addToInbox(
    sourcePaths: string[],
    options: { source?: 'in-app' | 'warm-dock' | 'cold-dock' | 'queued-dock' } = {}
  ): Promise<InboxIntakeResult | null> {
    const filtered = sourcePaths.filter((path) => path.trim().length > 0);
    if (filtered.length === 0 || !this.activeVault) {
      return null;
    }

    const source = options.source ?? 'in-app';
    const generation = this.vaultGeneration;
    this.errorMessage = null;
    this.isAddingToInbox = true;
    try {
      const result = await this.vault.mutate({
        op: 'addToInbox',
        input: { sourcePaths: filtered },
      });

      if (generation !== this.vaultGeneration) {
        return result;
      }

      if (source === 'cold-dock' || source === 'queued-dock') {
        this.clearActiveLessonState();
        this.navSelection = { kind: 'inbox' };
      }

      await this.syncSnapshot();

      if (generation !== this.vaultGeneration) {
        return result;
      }

      if (result.verifiedOriginalPaths.length > 0) {
        this.import.setPendingTrashOriginals({
          lessonId: null,
          importedCount: result.addedCount,
          originalPaths: result.verifiedOriginalPaths,
        });
      }

      if (source === 'warm-dock' && (result.addedCount > 0 || result.skippedCount > 0)) {
        this.warmInboxToast = {
          addedCount: result.addedCount,
          skippedCount: result.skippedCount,
        };
      }

      return result;
    } catch (err) {
      if (generation === this.vaultGeneration) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.vaultGeneration) {
        this.isAddingToInbox = false;
      }
    }
  }

  async pickAndAddFilesToInbox(): Promise<InboxIntakeResult | null> {
    this.errorMessage = null;
    try {
      const selectedPaths = await this.shell.pickFiles({
        title: 'Choose files to add to Inbox',
      });
      if (selectedPaths.length === 0) {
        return null;
      }
      return await this.addToInbox(selectedPaths, { source: 'in-app' });
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async handleDockFilesDropped(paths: string[], coldLaunch: boolean): Promise<void> {
    const filtered = paths.filter((path) => path.trim().length > 0);
    if (filtered.length === 0) {
      return;
    }

    if (this.status === 'ready' && this.activeVault) {
      await this.addToInbox(filtered, { source: coldLaunch ? 'cold-dock' : 'warm-dock' });
    } else {
      this.pendingDockDropPaths = [...this.pendingDockDropPaths, ...filtered];
    }
  }

  dismissWarmInboxToast(): void {
    this.warmInboxToast = null;
  }

  async openInboxFromWarmToast(): Promise<void> {
    this.warmInboxToast = null;
    await this.selectNav({ kind: 'inbox' });
  }
  async selectNav(selection: NavSelection): Promise<void> {
    this.navSelection = selection;
    if (selection.kind === 'all' || selection.kind === 'theme') {
      this.activeTab = 'assets';
    }
    this.clearActiveLessonState();
    await this.safeSyncSnapshot();
  }

  async openInboxItem(relativePath: string): Promise<void> {
    this.inspector.close();
    this.clearActiveLessonState();
    this.navSelection = { kind: 'inbox' };
    this.activeInboxPath = relativePath;
    this.selectedInboxPaths = [];
    await this.safeSyncSnapshot();
    const stillVisible = this.filteredInboxItems.some((item) => item.relativePath === relativePath);
    if (!stillVisible) {
      this.clearInboxFilters();
    }
    this.activeInboxPath = relativePath;
  }

  async openTagFilter(tagId: string): Promise<void> {
    this.inspector.close();
    this.clearActiveLessonState();
    this.navSelection = { kind: 'all' };
    this.activeTab = 'assets';
    this.activeTagId = tagId;
    this.assetFilterTagIds = [tagId];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.searchQuery = '';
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
    this.lastFailedLessonSave = null;
  }

  async retryLastLessonSave(): Promise<void> {
    const retry = this.lastFailedLessonSave;
    this.lastFailedLessonSave = null;
    if (retry) {
      await retry();
      return;
    }
    this.lessonSaveError = null;
    if (this.activeLesson) {
      await this.openLesson(this.activeLesson.id);
    }
  }

  async resolvePrintBatch(input: ResolvePrintBatchInput): Promise<ResolvedVaultPrintBatch> {
    return await this.vault.query({
      op: 'resolvePrintBatch',
      input,
    });
  }

  async searchCommandPalette(
    input: CommandPaletteSearchInput
  ): Promise<CommandPaletteSearchResult> {
    return await this.vault.query({
      op: 'searchCommandPalette',
      input,
    });
  }
}

export interface VaultStoreDependencies {
  vault?: VaultClient;
  shell?: DesktopShellAdapter;
}

export function createVaultStore(deps?: VaultStoreDependencies): VaultStore {
  return new VaultStore(
    deps?.vault ?? createTauriVaultClient(),
    deps?.shell ?? createTauriDesktopShellAdapter()
  );
}
