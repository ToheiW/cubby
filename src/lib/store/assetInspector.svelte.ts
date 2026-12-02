import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type { Asset, LessonSummary, UpdateAssetInput } from '$lib/types';

export interface AssetInspectorDeps {
  vault: VaultClient;
  syncSnapshot: () => Promise<void>;
  onJumpToLesson: (lessonId: string) => Promise<void>;
}

export class AssetInspector {
  asset = $state<Asset | null>(null);
  lessons = $state<LessonSummary[]>([]);
  isLoadingLessons = $state(false);
  saveError = $state<string | null>(null);
  isSaving = $state(false);

  constructor(private readonly deps: AssetInspectorDeps) {}

  async open(asset: Asset): Promise<void> {
    this.saveError = null;
    this.asset = asset;
    this.lessons = [];
    this.isLoadingLessons = true;
    try {
      await this.deps.syncSnapshot();
    } catch (err) {
      if (this.asset?.id === asset.id) {
        this.lessons = [];
        this.isLoadingLessons = false;
        this.saveError = formatError(err);
      }
    }
  }

  close(): void {
    this.reset();
  }

  async jumpToLesson(lessonId: string): Promise<void> {
    this.close();
    await this.deps.onJumpToLesson(lessonId);
  }

  private async runAssetMutation(mutate: () => Promise<Asset>): Promise<Asset | null> {
    this.saveError = null;
    this.isSaving = true;
    try {
      const updated = await mutate();
      await this.deps.syncSnapshot();
      return updated;
    } catch (err) {
      this.saveError = formatError(err);
      return null;
    } finally {
      this.isSaving = false;
    }
  }

  updateAsset(input: UpdateAssetInput): Promise<Asset | null> {
    return this.runAssetMutation(() =>
      this.deps.vault.mutate({ op: 'updateAsset', input })
    );
  }

  setThemes(assetId: string, themeIds: string[]): Promise<Asset | null> {
    return this.runAssetMutation(() =>
      this.deps.vault.mutate({
        op: 'setAssetThemes',
        assetId,
        themeIds,
      })
    );
  }

  attachTag(assetId: string, name: string): Promise<Asset | null> {
    return this.runAssetMutation(() =>
      this.deps.vault.mutate({
        op: 'attachTagToAsset',
        assetId,
        name,
      })
    );
  }

  detachTag(assetId: string, tagId: string): Promise<Asset | null> {
    return this.runAssetMutation(() =>
      this.deps.vault.mutate({
        op: 'detachTagFromAsset',
        assetId,
        tagId,
      })
    );
  }

  clearSaveError(): void {
    this.saveError = null;
  }

  applySnapshot(
    requestedAssetId: string | null,
    asset: Asset | null,
    lessons: LessonSummary[]
  ): void {
    if ((this.asset?.id ?? null) !== requestedAssetId) {
      return;
    }
    if (asset) {
      this.asset = asset;
      this.lessons = lessons;
      this.isLoadingLessons = false;
    } else if (requestedAssetId !== null) {
      this.reset();
    }
  }

  reset(): void {
    this.asset = null;
    this.lessons = [];
    this.isLoadingLessons = false;
    this.saveError = null;
    this.isSaving = false;
  }
}
