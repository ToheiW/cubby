import type { DesktopShellAdapter, QuickLookMode } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reconcileListByKey } from '$lib/store/storeUtils';
import type {
  FileInboxItemsInput,
  FileInboxItemsResult,
  InboxFilterKind,
  InboxIntakeResult,
  InboxItem,
  ReuseExistingAssetInput,
  ReuseExistingAssetResult,
  WarmInboxToast,
} from '$lib/types';

interface InboxDependencies {
  vault: VaultClient;
  shell: DesktopShellAdapter;
  getVaultPath: () => string | null;
  getVaultGeneration: () => number;
  syncSnapshot: () => Promise<void>;
  setError: (message: string | null) => void;
  closeQuickLook: () => Promise<void>;
  onColdDrop: () => void;
  onVerifiedOriginals: (originalPaths: string[], importedCount: number) => void;
}

export class InboxStore {
  items = $state<InboxItem[]>([]);
  searchQuery = $state('');
  filterKind = $state<InboxFilterKind>('all');
  activePath = $state<string | null>(null);
  selectedPaths = $state<string[]>([]);
  keepSelectionForNext = $state(false);
  stickyThemeIds = $state<string[]>([]);
  stickyTagNames = $state<string[]>([]);

  isTriaging = $state(false);
  isAdding = $state(false);
  warmToast = $state<WarmInboxToast | null>(null);

  filteredItems = $derived.by(() => {
    const query = this.searchQuery.trim().toLowerCase();
    const kind = this.filterKind;
    return this.items.filter((item) => {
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

  hasActiveFilters = $derived(
    this.searchQuery.trim().length > 0 || this.filterKind !== 'all'
  );

  activeItem = $derived.by(() => {
    const visible = this.filteredItems;
    if (visible.length === 0) {
      return null;
    }
    if (this.activePath) {
      const match = visible.find((item) => item.relativePath === this.activePath);
      if (match) {
        return match;
      }
    }
    return visible[0];
  });

  selectedItems = $derived.by(() => {
    if (this.selectedPaths.length === 0) {
      return [];
    }
    const selectedSet = new Set(this.selectedPaths);
    return this.filteredItems.filter((item) => selectedSet.has(item.relativePath));
  });

  constructor(private readonly deps: InboxDependencies) {}

  reset(): void {
    this.isTriaging = false;
    this.isAdding = false;
    this.warmToast = null;
    this.items = [];
    this.searchQuery = '';
    this.filterKind = 'all';
    this.activePath = null;
    this.selectedPaths = [];
    this.keepSelectionForNext = false;
    this.stickyThemeIds = [];
    this.stickyTagNames = [];
  }

  applySnapshot(incoming: InboxItem[]): void {
    const prevActivePath = this.activePath ?? this.activeItem?.relativePath ?? null;
    const prevVisible = this.filteredItems;
    this.items = reconcileListByKey(
      this.items,
      incoming,
      (item) => item.relativePath
    );

    if (this.selectedPaths.length > 0) {
      const existingPaths = new Set(incoming.map((item) => item.relativePath));
      const pruned = this.selectedPaths.filter((p) => existingPaths.has(p));
      if (pruned.length !== this.selectedPaths.length) {
        this.selectedPaths = pruned;
      }
    }

    if (prevActivePath !== null) {
      const nextVisible = this.filteredItems;
      if (!nextVisible.some((item) => item.relativePath === prevActivePath)) {
        this.activePath = this.resolveNextSelection(
          prevActivePath,
          prevVisible,
          nextVisible
        );
      }
    }
  }

  private resolveNextSelection(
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

  setSearchQuery(query: string): void {
    this.searchQuery = query;
  }

  clearSearch(): void {
    this.searchQuery = '';
  }

  setFilterKind(kind: InboxFilterKind): void {
    this.filterKind = kind;
  }

  clearFilters(): void {
    this.searchQuery = '';
    this.filterKind = 'all';
  }

  selectItem(relativePath: string | null): void {
    this.activePath = relativePath;
  }

  isItemSelected(relativePath: string): boolean {
    return this.selectedPaths.includes(relativePath);
  }

  toggleItemSelected(relativePath: string): void {
    if (this.selectedPaths.includes(relativePath)) {
      this.selectedPaths = this.selectedPaths.filter((p) => p !== relativePath);
    } else {
      this.selectedPaths = [...this.selectedPaths, relativePath];
    }
  }

  toggleFolderSelected(relativePaths: string[]): void {
    if (relativePaths.length === 0) {
      return;
    }
    const selectedSet = new Set(this.selectedPaths);
    const allSelected = relativePaths.every((p) => selectedSet.has(p));
    if (allSelected) {
      const toRemove = new Set(relativePaths);
      this.selectedPaths = this.selectedPaths.filter((p) => !toRemove.has(p));
    } else {
      const next = [...this.selectedPaths];
      for (const path of relativePaths) {
        if (!selectedSet.has(path)) {
          selectedSet.add(path);
          next.push(path);
        }
      }
      this.selectedPaths = next;
    }
  }

  clearSelection(): void {
    this.selectedPaths = [];
  }

  prepareForItemRemoval(relativePath: string): void {
    this.activePath = this.computeNextPath([relativePath]);
    if (this.selectedPaths.includes(relativePath)) {
      this.selectedPaths = this.selectedPaths.filter((p) => p !== relativePath);
    }
    if (this.filteredItems.length <= 1) {
      void this.deps.closeQuickLook();
    }
  }

  setKeepSelectionForNext(enabled: boolean): void {
    this.keepSelectionForNext = enabled;
    if (!enabled) {
      this.stickyThemeIds = [];
      this.stickyTagNames = [];
    }
  }

  saveStickySelection(themeIds: string[], tagNames: string[]): void {
    if (!this.keepSelectionForNext) {
      this.stickyThemeIds = [];
      this.stickyTagNames = [];
      return;
    }
    this.stickyThemeIds = [...themeIds];
    this.stickyTagNames = [...tagNames];
  }

  resolveItemUrl(relativePath: string): string {
    const vaultPath = this.deps.getVaultPath();
    if (!relativePath || !vaultPath) {
      return '';
    }
    return this.deps.shell.resolveAssetUrl(vaultPath, `inbox/${relativePath}`);
  }

  private computeNextPath(removedPaths: string[]): string | null {
    const removedSet = new Set(removedPaths);
    const visible = this.filteredItems;
    if (visible.length === 0) {
      return null;
    }
    const anchorPath = this.activeItem?.relativePath ?? removedPaths[0] ?? null;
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

  async fileItems(input: FileInboxItemsInput): Promise<FileInboxItemsResult | null> {
    if (input.relativePaths.length === 0) {
      return null;
    }
    return this.triage(input.relativePaths, async (markMutated) => {
      const result = await this.deps.vault.mutate({ op: 'fileInboxItems', input });
      markMutated();
      return result;
    });
  }

  async trashItems(relativePaths: string[]): Promise<number | null> {
    if (relativePaths.length === 0) {
      return 0;
    }
    return this.triage(relativePaths, async (markMutated) => {
      const result = await this.deps.vault.mutate({ op: 'trashInboxItems', relativePaths });
      markMutated();
      return result;
    });
  }

  async reuseExistingItem(
    input: ReuseExistingAssetInput,
    options?: {
      createGroup?: {
        title: string;
        themeIds: string[];
        tagNames: string[];
      } | null;
    }
  ): Promise<ReuseExistingAssetResult | null> {
    const removedPaths = input.inboxRelativePath ? [input.inboxRelativePath] : [];
    return this.triage(removedPaths, async (markMutated) => {
      let effectiveGroupId = input.groupId ?? undefined;
      if (options?.createGroup) {
        const createdGroup = await this.deps.vault.mutate({
          op: 'createAssetGroup',
          input: {
            title: options.createGroup.title,
            assetIds: [],
            themeIds: options.createGroup.themeIds,
            tagNames: options.createGroup.tagNames,
          },
        });
        markMutated();
        effectiveGroupId = createdGroup.id;
      }

      const result = await this.deps.vault.mutate({
        op: 'reuseExistingAsset',
        input: {
          ...input,
          groupId: effectiveGroupId,
          themeIds: effectiveGroupId ? [] : input.themeIds,
          tagNames: effectiveGroupId ? [] : input.tagNames,
        },
      });
      markMutated();
      return result;
    });
  }

  async resolveBatchDuplicates(options: {
    createGroup?: {
      title: string;
      themeIds: string[];
      tagNames: string[];
    } | null;
    duplicateResolutions: Array<{
      input: ReuseExistingAssetInput;
      attachToCreatedGroup?: boolean;
    }>;
    trashOnlyPaths?: string[];
    fileNewInput: FileInboxItemsInput | null;
  }): Promise<boolean> {
    const removedPaths: string[] = [];
    for (const item of options.duplicateResolutions) {
      if (item.input.inboxRelativePath) {
        removedPaths.push(item.input.inboxRelativePath);
      }
    }
    if (options.trashOnlyPaths) {
      removedPaths.push(...options.trashOnlyPaths);
    }
    if (options.fileNewInput) {
      removedPaths.push(...options.fileNewInput.relativePaths);
    }
    if (removedPaths.length === 0) {
      return false;
    }

    const result = await this.triage(removedPaths, async (markMutated) => {
      let createdGroupId: string | undefined;
      const hasNewFiles = Boolean(
        options.fileNewInput && options.fileNewInput.relativePaths.length > 0
      );
      const hasDuplicatesForCreatedGroup = options.duplicateResolutions.some(
        (resolution) => resolution.attachToCreatedGroup
      );
      if (options.createGroup && (hasNewFiles || hasDuplicatesForCreatedGroup)) {
        const createdGroup = await this.deps.vault.mutate({
          op: 'createAssetGroup',
          input: {
            title: options.createGroup.title,
            assetIds: [],
            themeIds: options.createGroup.themeIds,
            tagNames: options.createGroup.tagNames,
          },
        });
        markMutated();
        createdGroupId = createdGroup.id;
      }

      for (const resolution of options.duplicateResolutions) {
        const targetGroupId =
          resolution.attachToCreatedGroup && createdGroupId
            ? createdGroupId
            : resolution.input.groupId ?? undefined;
        await this.deps.vault.mutate({
          op: 'reuseExistingAsset',
          input: {
            ...resolution.input,
            groupId: targetGroupId,
            themeIds: targetGroupId ? [] : resolution.input.themeIds,
            tagNames: targetGroupId ? [] : resolution.input.tagNames,
          },
        });
        markMutated();
      }

      if (options.trashOnlyPaths && options.trashOnlyPaths.length > 0) {
        await this.deps.vault.mutate({
          op: 'trashInboxItems',
          relativePaths: options.trashOnlyPaths,
        });
        markMutated();
      }

      if (options.fileNewInput && options.fileNewInput.relativePaths.length > 0) {
        const fileInput: FileInboxItemsInput = createdGroupId
          ? {
              ...options.fileNewInput,
              themeIds: [],
              tagNames: [],
              groupId: createdGroupId,
              createGroupTitle: undefined,
            }
          : options.fileNewInput;
        await this.deps.vault.mutate({
          op: 'fileInboxItems',
          input: fileInput,
        });
        markMutated();
      }
      return true;
    });
    return result === true;
  }

  private async triage<T>(
    relativePaths: string[],
    action: (markMutated: () => void) => Promise<T>
  ): Promise<T | null> {
    this.deps.setError(null);
    this.isTriaging = true;
    const nextPath = this.computeNextPath(relativePaths);
    let anyMutated = false;
    const markMutated = () => {
      anyMutated = true;
    };
    try {
      const result = await action(markMutated);
      this.activePath = nextPath;
      if (this.selectedPaths.length > 0) {
        this.clearSelection();
      }
      await this.deps.syncSnapshot();
      if (this.filteredItems.length === 0) {
        void this.deps.closeQuickLook();
      }
      return result;
    } catch (err) {
      if (anyMutated) {
        try {
          await this.deps.syncSnapshot();
        } catch {
          // Preserve original mutation error below.
        }
      }
      this.deps.setError(formatError(err));
      return null;
    } finally {
      this.isTriaging = false;
    }
  }

  async openFolderInFinder(): Promise<void> {
    this.deps.setError(null);
    try {
      await this.deps.shell.openInboxFolderInFinder();
    } catch (err) {
      this.deps.setError(formatError(err));
    }
  }

  async openFileInDefaultApp(relativePath: string): Promise<void> {
    this.deps.setError(null);
    try {
      await this.deps.shell.openInboxFileInDefaultApp(relativePath);
    } catch (err) {
      this.deps.setError(formatError(err));
    }
  }

  async revealFileInFinder(relativePath: string): Promise<void> {
    this.deps.setError(null);
    try {
      await this.deps.shell.revealInboxFileInFinder(relativePath);
    } catch (err) {
      this.deps.setError(formatError(err));
    }
  }

  async openQuickLook(relativePath: string, mode: QuickLookMode = 'open'): Promise<boolean> {
    this.deps.setError(null);
    try {
      await this.deps.shell.openInboxQuickLook(relativePath, mode);
      return true;
    } catch (err) {
      this.deps.setError(formatError(err));
      return false;
    }
  }

  async addFiles(
    sourcePaths: string[],
    options: { source?: 'in-app' | 'warm-dock' | 'cold-dock' | 'queued-dock' } = {}
  ): Promise<InboxIntakeResult | null> {
    const filtered = sourcePaths.filter((path) => path.trim().length > 0);
    if (filtered.length === 0 || !this.deps.getVaultPath()) {
      return null;
    }

    const source = options.source ?? 'in-app';
    const generation = this.deps.getVaultGeneration();
    this.deps.setError(null);
    this.isAdding = true;
    try {
      const result = await this.deps.vault.mutate({
        op: 'addToInbox',
        input: { sourcePaths: filtered },
      });

      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }

      if (source === 'cold-dock' || source === 'queued-dock') {
        this.deps.onColdDrop();
      }

      await this.deps.syncSnapshot();

      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }

      if (result.verifiedOriginalPaths.length > 0) {
        this.deps.onVerifiedOriginals(result.verifiedOriginalPaths, result.addedCount);
      }

      if (source === 'warm-dock' && (result.addedCount > 0 || result.skippedCount > 0)) {
        this.warmToast = {
          addedCount: result.addedCount,
          skippedCount: result.skippedCount,
        };
      }

      return result;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.deps.setError(formatError(err));
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isAdding = false;
      }
    }
  }

  async pickAndAddFiles(): Promise<InboxIntakeResult | null> {
    this.deps.setError(null);
    try {
      const selectedPaths = await this.deps.shell.pickFiles({
        title: 'Choose files to add to Inbox',
      });
      if (selectedPaths.length === 0) {
        return null;
      }
      return await this.addFiles(selectedPaths, { source: 'in-app' });
    } catch (err) {
      this.deps.setError(formatError(err));
      return null;
    }
  }

  dismissWarmToast(): void {
    this.warmToast = null;
  }
}
