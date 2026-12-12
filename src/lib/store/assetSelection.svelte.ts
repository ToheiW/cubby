import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type { AssetGroup, AssetLibraryItemIds, LessonDetail } from '$lib/types';

interface AssetSelectionDeps {
  vault: VaultClient;
  syncSnapshot: () => Promise<void>;
  setError: (message: string | null) => void;
  createLesson: (items: AssetLibraryItemIds) => Promise<LessonDetail | null>;
  linkToLesson: (lessonId: string, items: AssetLibraryItemIds) => Promise<LessonDetail | null>;
  createGroup: (assetIds: string[]) => Promise<AssetGroup | null>;
  addToGroup: (groupId: string, assetIds: string[]) => Promise<AssetGroup | null>;
}

export class AssetSelection {
  assetIds = $state<string[]>([]);
  groupIds = $state<string[]>([]);
  isBusy = $state(false);
  count = $derived(this.assetIds.length + this.groupIds.length);
  canAddToGroup = $derived(this.assetIds.length > 0 && this.groupIds.length === 0);
  canGroup = $derived(this.canAddToGroup && this.assetIds.length >= 2);

  constructor(private readonly deps: AssetSelectionDeps) {}

  reset(): void {
    this.clear();
    this.isBusy = false;
  }

  clear(): void {
    this.assetIds = [];
    this.groupIds = [];
  }

  toggleAsset(id: string): void {
    this.assetIds = toggleId(this.assetIds, id);
  }

  toggleGroup(id: string): void {
    this.groupIds = toggleId(this.groupIds, id);
  }

  removeAssets(ids: string[]): void {
    const removed = new Set(ids);
    this.assetIds = this.assetIds.filter((id) => !removed.has(id));
  }

  removeGroup(groupId: string): void {
    this.groupIds = this.groupIds.filter((id) => id !== groupId);
  }

  private async runBulkAction<T>(action: () => Promise<T>): Promise<T> {
    this.isBusy = true;
    try {
      return await action();
    } finally {
      this.isBusy = false;
    }
  }

  async addMetadata(tagNames: string[], themeIds: string[]): Promise<boolean> {
    if (!this.count) {
      return false;
    }
    const cleanTags = tagNames.map((t) => t.trim()).filter((t) => t.length > 0);
    const cleanThemes = Array.from(new Set(themeIds.filter((id) => id.trim().length > 0)));
    if (cleanTags.length === 0 && cleanThemes.length === 0) {
      return false;
    }

    this.deps.setError(null);
    return this.runBulkAction(async () => {
      try {
        await this.deps.vault.mutate({
          op: 'bulkUpdateAssetMetadata',
          input: {
            assetIds: this.assetIds,
            ...(this.groupIds.length > 0 ? { assetGroupIds: this.groupIds } : {}),
            tagNames: cleanTags,
            themeIds: cleanThemes,
          },
        });
        await this.deps.syncSnapshot();
        return true;
      } catch (err) {
        this.deps.setError(formatError(err));
        return false;
      }
    });
  }

  private get selectedItems(): AssetLibraryItemIds {
    return { assetIds: this.assetIds, assetGroupIds: this.groupIds };
  }

  async createLesson(): Promise<LessonDetail | null> {
    if (!this.count) {
      return null;
    }
    return this.runBulkAction(() => this.deps.createLesson(this.selectedItems));
  }

  async linkToLesson(lessonId: string): Promise<LessonDetail | null> {
    if (!this.count) {
      return null;
    }
    return this.runBulkAction(() => this.deps.linkToLesson(lessonId, this.selectedItems));
  }

  async createGroup(): Promise<AssetGroup | null> {
    if (!this.canGroup) {
      return null;
    }
    return this.runBulkAction(() => this.deps.createGroup([...this.assetIds]));
  }

  async addToGroup(groupId: string): Promise<AssetGroup | null> {
    if (!this.canAddToGroup) {
      return null;
    }
    return this.runBulkAction(() => this.deps.addToGroup(groupId, [...this.assetIds]));
  }
}

function toggleId(ids: string[], id: string): string[] {
  return ids.includes(id) ? ids.filter((item) => item !== id) : [...ids, id];
}
