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

  private _version = 0;
  private inspectRequestId = 0;

  constructor(private readonly deps: AssetInspectorDeps) {}

  get version(): number {
    return this._version;
  }

  async open(asset: Asset): Promise<void> {
    this.saveError = null;
    this._version += 1;
    this.asset = asset;
    const reqId = ++this.inspectRequestId;
    this.isLoadingLessons = true;
    try {
      const usedIn = await this.deps.vault.query({
        op: 'listAssetLessons',
        assetId: asset.id,
      });
      if (reqId === this.inspectRequestId) {
        this.lessons = usedIn;
      }
    } catch (err) {
      if (reqId === this.inspectRequestId) {
        this.lessons = [];
        this.saveError = formatError(err);
      }
    } finally {
      if (reqId === this.inspectRequestId) {
        this.isLoadingLessons = false;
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
    requestedVersion: number,
    asset: Asset | null,
    lessons: LessonSummary[]
  ): void {
    if (
      this._version !== requestedVersion ||
      (this.asset?.id ?? null) !== requestedAssetId
    ) {
      return;
    }
    if (asset) {
      this.inspectRequestId += 1;
      this.asset = asset;
      this.lessons = lessons;
      this.isLoadingLessons = false;
    } else if (requestedAssetId !== null) {
      this.reset();
    }
  }

  reset(): void {
    this.inspectRequestId += 1;
    this._version += 1;
    this.asset = null;
    this.lessons = [];
    this.isLoadingLessons = false;
    this.saveError = null;
    this.isSaving = false;
  }
}
