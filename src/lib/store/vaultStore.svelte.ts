import type { DesktopShellAdapter, QuickLookMode } from '$lib/adapter/desktopShell';
import { createTauriDesktopShellAdapter } from '$lib/adapter/tauriDesktopShell';
import { createTauriVaultClient } from '$lib/adapter/tauriVaultClient';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { AssetImport } from '$lib/store/assetImport.svelte';
import { AssetInspector } from '$lib/store/assetInspector.svelte';
import { AssetReplacement } from '$lib/store/assetReplacement.svelte';
import { AssetSelection } from '$lib/store/assetSelection.svelte';
import { BundleQueue } from '$lib/store/bundleQueue.svelte';
import { CalendarStore } from '$lib/store/calendar.svelte';
import { ClassroomStore } from '$lib/store/classroom.svelte';
import { InboxStore } from '$lib/store/inbox.svelte';
import { LessonEditor } from '$lib/store/lessonEditor.svelte';
import { Sharing } from '$lib/store/sharing.svelte';
import { TimetableStore } from '$lib/store/timetable.svelte';
import {
  formatError,
  reconcileListByKey,
  reorderByIds,
  structuralEqual,
} from '$lib/store/storeUtils';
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
  LessonSummary,
  NavSelection,
  PrintProfile,
  ResolvePrintBatchInput,
  ResolvedVaultPrintBatch,
  Tag,
  Theme,
  UpdateAssetPrintSettingsInput,
  UpdatePrintProfileInput,
  UpdateThemeInput,
  VaultInfo,
  VaultSnapshot,
  VaultSnapshotInput,
  VaultTab,
  ViewMode,
} from '$lib/types';

export type VaultStatus = 'loading' | 'picker' | 'ready';

interface AssetMediaSignature {
  relativePath: string | null;
  filename: string | null;
  sizeBytes: number;
  mimeType: string;
  kind: Asset['kind'];
  isMissing: boolean;
  updatedAt: string;
}

function collectHydratedSnapshotAssets(snapshot: VaultSnapshot): Map<string, Asset> {
  const byId = new Map<string, Asset>();
  const addAsset = (asset: Asset | null | undefined) => {
    if (asset && asset.kind !== 'text') {
      byId.set(asset.id, asset);
    }
  };
  const addGroup = (group: AssetGroup | null | undefined) => {
    if (!group) {
      return;
    }
    addAsset(group.coverAsset);
    for (const member of group.assets) {
      addAsset(member);
    }
  };

  for (const asset of snapshot.assets) {
    addAsset(asset);
  }
  for (const item of snapshot.assetLibraryItems) {
    if (item.itemKind === 'asset') {
      addAsset(item.asset);
    } else {
      addGroup(item.group);
    }
  }
  for (const lesson of snapshot.lessons) {
    addAsset(lesson.coverAsset);
  }
  for (const lesson of snapshot.bundleItems) {
    addAsset(lesson.coverAsset);
  }
  if (snapshot.activeLesson) {
    addAsset(snapshot.activeLesson.coverAsset);
    for (const asset of snapshot.activeLesson.assets) {
      addAsset(asset);
    }
    for (const group of snapshot.activeLesson.assetGroups) {
      addGroup(group);
    }
  }
  addAsset(snapshot.inspectedAsset);
  addGroup(snapshot.inspectedAssetGroup);

  if (snapshot.timetable) {
    const collectPlaced = (items: Array<{ target: { itemKind: string; asset?: Asset; group?: AssetGroup; lesson?: LessonSummary } }>) => {
      for (const placed of items) {
        if (placed.target.itemKind === 'asset') {
          addAsset(placed.target.asset);
        } else if (placed.target.itemKind === 'assetGroup') {
          addGroup(placed.target.group);
        } else if (placed.target.itemKind === 'lesson') {
          addAsset(placed.target.lesson?.coverAsset);
        }
      }
    };
    collectPlaced(snapshot.timetable.week.unscheduledItems);
    for (const row of snapshot.timetable.week.rows) {
      for (const slot of row.slots) {
        collectPlaced(slot.items);
      }
    }
  }

  return byId;
}

export class VaultStore {
  status = $state<VaultStatus>('loading');
  activeVault = $state<VaultInfo | null>(null);
  missingVaultPath = $state<string | null>(null);
  errorMessage = $state<string | null>(null);
  isBusy = $state(false);
  navSelection = $state<NavSelection>({ kind: 'timetable' });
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
  searchQuery = $state('');
  lessons = $state<LessonSummary[]>([]);
  assets = $state<Asset[]>([]);
  assetLibraryItems = $state<AssetLibraryItem[]>([]);
  readonly inbox: InboxStore;
  pendingDockDropPaths = $state<string[]>([]);
  readonly assetSelection: AssetSelection;
  readonly lessonEditor: LessonEditor;
  readonly bundle: BundleQueue;
  readonly import: AssetImport;
  readonly replacement: AssetReplacement;
  readonly sharing: Sharing;
  readonly inspector: AssetInspector;
  readonly timetable: TimetableStore;
  readonly calendar: CalendarStore;
  readonly classroom: ClassroomStore;

  private _vaultGeneration = $state(0);
  private _assetMediaRevision = $state(0);
  private assetFileRevisions = $state<Record<string, number>>({});
  private readonly knownAssetMediaSignatures = new Map<string, AssetMediaSignature>();
  private readonly pendingInvalidatedAssetIds = new Set<string>();
  private syncSeq = 0;

  get vaultGeneration(): number {
    return this._vaultGeneration;
  }

  get assetMediaRevision(): number {
    return this._assetMediaRevision;
  }

  getAssetFileRevision(assetId: string): number {
    return this.assetFileRevisions[assetId] ?? 0;
  }

  consumeInvalidatedAssetIds(): string[] {
    const ids = Array.from(this.pendingInvalidatedAssetIds);
    this.pendingInvalidatedAssetIds.clear();
    return ids;
  }

  private bumpAssetFileRevisions(assetIds: Iterable<string>): void {
    let nextMap: Record<string, number> | null = null;
    for (const assetId of assetIds) {
      if (!assetId) {
        continue;
      }
      if (nextMap === null) {
        nextMap = { ...this.assetFileRevisions };
      }
      nextMap[assetId] = (nextMap[assetId] ?? 0) + 1;
      this.pendingInvalidatedAssetIds.add(assetId);
    }
    if (nextMap !== null) {
      this.assetFileRevisions = nextMap;
      this._assetMediaRevision += 1;
    }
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

  constructor(
    private readonly vault: VaultClient,
    private readonly shell: DesktopShellAdapter
  ) {
    this.lessonEditor = new LessonEditor({
      vault: this.vault,
      getDefaultThemeIds: () => {
        if (this.navSelection.kind === 'theme') {
          return [this.navSelection.themeId];
        }
        return this.navSelection.kind === 'unassigned' ? [] : null;
      },
      hasActiveVault: () => Boolean(this.activeVault),
      getVaultGeneration: () => this.vaultGeneration,
      syncSnapshot: () => this.syncSnapshot(),
      setError: (message) => {
        this.errorMessage = message;
      },
    });
    this.assetSelection = new AssetSelection({
      vault: this.vault,
      syncSnapshot: () => this.syncSnapshot(),
      setError: (message) => {
        this.errorMessage = message;
      },
      createLesson: (items) => this.lessonEditor.create(items, () => this.assetSelection.clear()),
      linkToLesson: (lessonId, items) =>
        this.lessonEditor.linkItems(lessonId, items, () => this.assetSelection.clear()),
      createGroup: (assetIds) => this.createAssetGroupFromAssets(assetIds),
      addToGroup: (groupId, assetIds) => this.addAssetsToGroup(groupId, assetIds),
    });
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
    this.replacement = new AssetReplacement({
      vault: this.vault,
      shell: this.shell,
      getVaultGeneration: () => this.vaultGeneration,
      syncSnapshot: (options) => this.syncSnapshot(options),
      setError: (message) => {
        this.errorMessage = message;
      },
      onInboxItemConsumed: (relativePath) => {
        this.inbox.prepareForItemRemoval(relativePath);
      },
    });
    this.inbox = new InboxStore({
      vault: this.vault,
      shell: this.shell,
      getVaultPath: () => this.activeVault?.path ?? null,
      getVaultGeneration: () => this.vaultGeneration,
      syncSnapshot: () => this.syncSnapshot(),
      setError: (message) => {
        this.errorMessage = message;
      },
      closeQuickLook: () => this.closeAssetQuickLook(),
      onColdDrop: () => {
        this.lessonEditor.close();
        this.navSelection = { kind: 'inbox' };
      },
      onVerifiedOriginals: (originalPaths, importedCount) => {
        this.import.setPendingTrashOriginals({ lessonId: null, importedCount, originalPaths });
      },
    });
    this.sharing = new Sharing(this.shell);
    this.inspector = new AssetInspector({
      vault: this.vault,
      syncSnapshot: () => this.syncSnapshot(),
      onJumpToLesson: async (lessonId) => {
        this.activeTab = 'lessons';
        await this.lessonEditor.open(lessonId);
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
        this.lessonEditor.close();
        await this.timetable.openDay(isoDate);
      },
    });
    this.classroom = new ClassroomStore({
      vault: this.vault,
      shell: this.shell,
      getVaultPath: () => this.activeVault?.path ?? null,
      getVaultGeneration: () => this.vaultGeneration,
      isClassroomNavActive: () => this.navSelection.kind === 'classroom',
      syncSnapshot: () => this.safeSyncSnapshot(),
    });
  }

  async openCalendarForEvent(eventId: string): Promise<void> {
    await this.calendar.openEvent(eventId);
  }

  async openTimetableForDate(isoDate: string): Promise<void> {
    await this.calendar.openTimetableForDate(isoDate);
  }

  private async syncSnapshot(options?: {
    external?: boolean;
    replacedAssetId?: string;
  }): Promise<void> {
    if (!this.activeVault) {
      return;
    }
    const generation = this.vaultGeneration;
    const seq = ++this.syncSeq;
    const requestedActiveLessonId = this.lessonEditor.requestedLessonId;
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
      const incomingAssetsById = collectHydratedSnapshotAssets(snapshot);

      const changedMediaAssetIds = new Set<string>();
      if (options?.replacedAssetId) {
        changedMediaAssetIds.add(options.replacedAssetId);
      }
      for (const [assetId, nextAsset] of incomingAssetsById) {
        const prevSig = this.knownAssetMediaSignatures.get(assetId);
        if (prevSig) {
          const fileMetadataChanged =
            prevSig.relativePath !== nextAsset.relativePath ||
            prevSig.filename !== nextAsset.filename ||
            prevSig.sizeBytes !== nextAsset.sizeBytes ||
            prevSig.mimeType !== nextAsset.mimeType ||
            prevSig.kind !== nextAsset.kind ||
            prevSig.isMissing !== nextAsset.isMissing;
          const externalUpdated =
            Boolean(options?.external) && prevSig.updatedAt !== nextAsset.updatedAt;
          if (fileMetadataChanged || externalUpdated) {
            changedMediaAssetIds.add(assetId);
          }
        }
        this.knownAssetMediaSignatures.set(assetId, {
          relativePath: nextAsset.relativePath,
          filename: nextAsset.filename,
          sizeBytes: nextAsset.sizeBytes,
          mimeType: nextAsset.mimeType,
          kind: nextAsset.kind,
          isMissing: nextAsset.isMissing,
          updatedAt: nextAsset.updatedAt,
        });
      }
      if (changedMediaAssetIds.size > 0) {
        this.bumpAssetFileRevisions(changedMediaAssetIds);
      }

      this.lessons = reconcileListByKey(this.lessons, snapshot.lessons, (l) => l.id);
      this.assets = reconcileListByKey(this.assets, snapshot.assets, (a) => a.id);
      this.assetLibraryItems = reconcileListByKey(
        this.assetLibraryItems,
        snapshot.assetLibraryItems,
        (item) => (item.itemKind === 'asset' ? `asset:${item.asset.id}` : `group:${item.group.id}`)
      );

      this.inbox.applySnapshot(snapshot.inboxItems);

      this.lessonEditor.applySnapshot(requestedActiveLessonId, snapshot.activeLesson);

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
      this.classroom.applyVaultSnapshot(snapshot.classroomUnsortedNotesCount, options);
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

  private resetForVaultSwitch(): void {
    this._vaultGeneration += 1;
    this.syncSeq += 1;
    this.activeVault = null;
    this.missingVaultPath = null;
    this.navSelection = { kind: 'timetable' };
    this.activeTab = 'assets';
    this.themes = [];
    this.printProfiles = [];
    this.tags = [];
    this.scopedAssetTags = [];
    this.activeTagId = null;
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.assetSelection.reset();
    this.searchQuery = '';
    this.lessons = [];
    this.assets = [];
    this.assetLibraryItems = [];
    this.inbox.reset();
    this.lessonEditor.close();
    this.import.reset();
    this.replacement.reset();
    this.sharing.reset();
    this.inspector.reset();
    this.bundle.reset();
    this.timetable.reset();
    this.calendar.reset();
    this.classroom.reset();
    this.assetFileRevisions = {};
    this.knownAssetMediaSignatures.clear();
    this.pendingInvalidatedAssetIds.clear();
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
      await this.inbox.addFiles(combined, { source: 'cold-dock' });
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
        await this.inbox.addFiles(queued, { source: 'queued-dock' });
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
    if (tab === 'assets') {
      this.lessonEditor.close();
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
      this.assetSelection.removeAssets(uniqueIds);
      await this.inspector.openGroup(created, { focusTitle: true });
      return created;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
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
      this.assetSelection.removeAssets(assetIds);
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

  resolveAssetUrl(relativePath: string): string {
    if (!this.activeVault) {
      return '';
    }
    return this.shell.resolveAssetUrl(this.activeVault.path, relativePath);
  }

  async selectTagFilter(tagId: string | null): Promise<void> {
    this.activeTagId = tagId;
    this.lessonEditor.close();
    await this.safeSyncSnapshot();
  }

  async clearTagFilter(): Promise<void> {
    await this.selectTagFilter(null);
  }

  async setSearchQuery(query: string): Promise<void> {
    this.searchQuery = query;
    this.lessonEditor.close();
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
    if (this.classroom.isReportEditorDirty && !(await this.classroom.flushReportDraft())) return;
    this.navSelection = { kind: 'all' };
    this.activeTagId = null;
    this.lessonEditor.close();
    await this.safeSyncSnapshot();
  }

  async searchAllAssets(): Promise<void> {
    if (this.classroom.isReportEditorDirty && !(await this.classroom.flushReportDraft())) return;
    this.navSelection = { kind: 'all' };
    this.assetFilterTagIds = [];
    this.assetFilterKind = null;
    this.assetUnusedOnly = false;
    this.lessonEditor.close();
    await this.safeSyncSnapshot();
  }

  async queryAssetPicker(input: AssetPickerInput = {}): Promise<AssetPickerResult> {
    if (!this.activeVault) {
      return { scopedTags: [], effectiveTagIds: [], items: [] };
    }
    return this.vault.query({ op: 'getAssetPickerItems', input });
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
      this.assetSelection.removeAssets([assetId]);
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
      this.assetSelection.removeGroup(groupId);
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
      this.assetSelection.removeGroup(groupId);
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

  async handleDockFilesDropped(paths: string[], coldLaunch: boolean): Promise<void> {
    const filtered = paths.filter((path) => path.trim().length > 0);
    if (filtered.length === 0) {
      return;
    }

    if (this.status === 'ready' && this.activeVault) {
      await this.inbox.addFiles(filtered, { source: coldLaunch ? 'cold-dock' : 'warm-dock' });
    } else {
      this.pendingDockDropPaths = [...this.pendingDockDropPaths, ...filtered];
    }
  }

  async openInboxFromWarmToast(): Promise<void> {
    this.inbox.dismissWarmToast();
    await this.selectNav({ kind: 'inbox' });
  }

  async selectNav(selection: NavSelection): Promise<void> {
    if (this.navSelection.kind === 'classroom' && selection.kind !== 'classroom' &&
        this.classroom.isReportEditorDirty && !(await this.classroom.flushReportDraft())) return;
    this.navSelection = selection;
    if (selection.kind === 'all' || selection.kind === 'theme') {
      this.activeTab = 'assets';
    }
    this.lessonEditor.close();
    await this.safeSyncSnapshot();
  }

  async openInboxItem(relativePath: string): Promise<void> {
    if (this.classroom.isReportEditorDirty && !(await this.classroom.flushReportDraft())) return;
    this.inspector.close();
    this.lessonEditor.close();
    this.navSelection = { kind: 'inbox' };
    this.inbox.selectItem(relativePath);
    this.inbox.clearSelection();
    await this.safeSyncSnapshot();
    const stillVisible = this.inbox.filteredItems.some((item) => item.relativePath === relativePath);
    if (!stillVisible) {
      this.inbox.clearFilters();
    }
    this.inbox.selectItem(relativePath);
  }

  async openTagFilter(tagId: string): Promise<void> {
    if (this.classroom.isReportEditorDirty && !(await this.classroom.flushReportDraft())) return;
    this.inspector.close();
    this.lessonEditor.close();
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
