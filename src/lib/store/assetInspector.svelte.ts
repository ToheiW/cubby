import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reconcileListByKey, reorderByIds, structuralEqual } from '$lib/store/storeUtils';
import type {
  Asset,
  AssetGroup,
  LessonSummary,
  UpdateAssetGroupInput,
  UpdateAssetInput,
  UpdateAssetPrepConfigInput,
  UpdateAssetPrintSettingsInput,
} from '$lib/types';

export type AssetInspectorScrollSection = 'prep';

export interface AssetInspectorDeps {
  vault: VaultClient;
  syncSnapshot: () => Promise<void>;
  onJumpToLesson: (lessonId: string) => Promise<void>;
}

export class AssetInspector {
  asset = $state<Asset | null>(null);
  private pendingAssetId = $state<string | null>(null);
  pendingScrollSection = $state<AssetInspectorScrollSection | null>(null);
  lessons = $state<LessonSummary[]>([]);
  isLoadingLessons = $state(false);
  group = $state<AssetGroup | null>(null);
  private pendingGroupId = $state<string | null>(null);
  groupLessons = $state<LessonSummary[]>([]);
  isLoadingGroupLessons = $state(false);
  shouldFocusTitle = $state(false);
  saveError = $state<string | null>(null);
  isSaving = $state(false);
  private lastFailedAction: (() => Promise<unknown>) | null = null;

  constructor(private readonly deps: AssetInspectorDeps) {}

  get requestedAssetId(): string | null {
    return this.asset?.id ?? this.pendingAssetId;
  }

  get requestedGroupId(): string | null {
    return this.group?.id ?? this.pendingGroupId;
  }

  async open(asset: Asset, options: { scrollTo?: AssetInspectorScrollSection } = {}): Promise<void> {
    this.saveError = null;
    this.lastFailedAction = null;
    this.group = null;
    this.pendingGroupId = null;
    this.groupLessons = [];
    this.isLoadingGroupLessons = false;
    this.shouldFocusTitle = false;
    this.pendingAssetId = null;
    this.pendingScrollSection = options.scrollTo ?? null;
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

  async openById(
    assetId: string,
    options: { scrollTo?: AssetInspectorScrollSection } = {}
  ): Promise<void> {
    this.saveError = null;
    this.lastFailedAction = null;
    this.group = null;
    this.pendingGroupId = null;
    this.groupLessons = [];
    this.isLoadingGroupLessons = false;
    this.shouldFocusTitle = false;
    this.asset = null;
    this.pendingAssetId = assetId;
    this.pendingScrollSection = options.scrollTo ?? null;
    this.lessons = [];
    this.isLoadingLessons = true;
    try {
      await this.deps.syncSnapshot();
    } catch (err) {
      if (this.pendingAssetId === assetId) {
        this.pendingAssetId = null;
        this.pendingScrollSection = null;
        this.lessons = [];
        this.isLoadingLessons = false;
        this.saveError = formatError(err);
      }
    }
  }

  async openGroup(group: AssetGroup, options: { focusTitle?: boolean } = {}): Promise<void> {
    this.saveError = null;
    this.lastFailedAction = null;
    this.asset = null;
    this.pendingAssetId = null;
    this.pendingScrollSection = null;
    this.lessons = [];
    this.isLoadingLessons = false;
    this.group = group;
    this.pendingGroupId = null;
    this.groupLessons = [];
    this.isLoadingGroupLessons = true;
    this.shouldFocusTitle = options.focusTitle ?? false;
    try {
      await this.deps.syncSnapshot();
    } catch (err) {
      if (this.group?.id === group.id) {
        this.groupLessons = [];
        this.isLoadingGroupLessons = false;
        this.saveError = formatError(err);
      }
    }
  }

  async openGroupById(groupId: string): Promise<void> {
    this.saveError = null;
    this.lastFailedAction = null;
    this.asset = null;
    this.pendingAssetId = null;
    this.pendingScrollSection = null;
    this.lessons = [];
    this.isLoadingLessons = false;
    this.shouldFocusTitle = false;
    this.group = null;
    this.pendingGroupId = groupId;
    this.groupLessons = [];
    this.isLoadingGroupLessons = true;
    try {
      await this.deps.syncSnapshot();
    } catch (err) {
      if (this.pendingGroupId === groupId) {
        this.pendingGroupId = null;
        this.groupLessons = [];
        this.isLoadingGroupLessons = false;
        this.saveError = formatError(err);
      }
    }
  }

  async inspectGroupMember(member: Asset): Promise<void> {
    this.saveError = null;
    this.lastFailedAction = null;
    this.shouldFocusTitle = false;
    this.pendingAssetId = null;
    this.pendingScrollSection = null;
    this.asset = member;
    this.lessons = [];
    this.isLoadingLessons = true;
    try {
      await this.deps.syncSnapshot();
    } catch (err) {
      if (this.asset?.id === member.id) {
        this.lessons = [];
        this.isLoadingLessons = false;
        this.saveError = formatError(err);
      }
    }
  }

  async backToParentGroup(): Promise<void> {
    this.saveError = null;
    this.lastFailedAction = null;
    this.asset = null;
    this.pendingAssetId = null;
    this.pendingScrollSection = null;
    this.lessons = [];
    this.isLoadingLessons = false;
    this.shouldFocusTitle = false;
    const originGroupId = this.group?.id ?? null;
    if (originGroupId) {
      try {
        await this.deps.syncSnapshot();
      } catch (err) {
        if ((this.group?.id ?? null) === originGroupId && this.asset === null) {
          this.saveError = formatError(err);
        }
      }
    }
  }

  clearPendingScrollSection(): void {
    this.pendingScrollSection = null;
  }

  consumeFocusTitle(): boolean {
    if (!this.shouldFocusTitle) {
      return false;
    }
    this.shouldFocusTitle = false;
    return true;
  }

  close(): void {
    this.reset();
  }

  async jumpToLesson(lessonId: string): Promise<void> {
    this.close();
    await this.deps.onJumpToLesson(lessonId);
  }

  private async runAssetMutation(mutate: () => Promise<Asset>): Promise<Asset | null> {
    const originAssetId = this.asset?.id ?? null;
    const originGroupId = this.group?.id ?? null;
    this.saveError = null;
    this.lastFailedAction = null;
    this.isSaving = true;
    try {
      const updated = await mutate();
      await this.deps.syncSnapshot();
      return updated;
    } catch (err) {
      if ((this.asset?.id ?? null) === originAssetId && (this.group?.id ?? null) === originGroupId) {
        this.lastFailedAction = () => this.runAssetMutation(mutate);
        this.saveError = formatError(err);
      }
      return null;
    } finally {
      this.isSaving = false;
    }
  }

  private async runGroupMutation(mutate: () => Promise<AssetGroup>): Promise<AssetGroup | null> {
    const originGroupId = this.group?.id ?? null;
    const originAssetId = this.asset?.id ?? null;
    this.saveError = null;
    this.lastFailedAction = null;
    this.isSaving = true;
    try {
      const updated = await mutate();
      await this.deps.syncSnapshot();
      return updated;
    } catch (err) {
      if ((this.group?.id ?? null) === originGroupId && (this.asset?.id ?? null) === originAssetId) {
        this.lastFailedAction = () => this.runGroupMutation(mutate);
        this.saveError = formatError(err);
      }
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

  updatePrintSettings(input: UpdateAssetPrintSettingsInput): Promise<Asset | null> {
    return this.runAssetMutation(() =>
      this.deps.vault.mutate({ op: 'updateAssetPrintSettings', input })
    );
  }

  updatePrepConfig(input: UpdateAssetPrepConfigInput): Promise<Asset | null> {
    return this.runAssetMutation(() =>
      this.deps.vault.mutate({ op: 'updateAssetPrepConfig', input })
    );
  }

  resetPrepStepsToDefault(assetId: string): Promise<Asset | null> {
    return this.updatePrepConfig({
      assetId,
      resetPrepStepsToDefault: true,
    });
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

  updateAssetGroup(input: UpdateAssetGroupInput): Promise<AssetGroup | null> {
    return this.runGroupMutation(() =>
      this.deps.vault.mutate({ op: 'updateAssetGroup', input })
    );
  }

  setGroupThemes(groupId: string, themeIds: string[]): Promise<AssetGroup | null> {
    return this.runGroupMutation(() =>
      this.deps.vault.mutate({
        op: 'setAssetGroupThemes',
        groupId,
        themeIds,
      })
    );
  }

  attachGroupTag(groupId: string, name: string): Promise<AssetGroup | null> {
    return this.runGroupMutation(() =>
      this.deps.vault.mutate({
        op: 'attachTagToAssetGroup',
        groupId,
        name,
      })
    );
  }

  detachGroupTag(groupId: string, tagId: string): Promise<AssetGroup | null> {
    return this.runGroupMutation(() =>
      this.deps.vault.mutate({
        op: 'detachTagFromAssetGroup',
        groupId,
        tagId,
      })
    );
  }

  async reorderGroupMembers(groupId: string, orderedIds: string[]): Promise<boolean> {
    const originGroupId = this.group?.id ?? null;
    const originAssetId = this.asset?.id ?? null;
    this.saveError = null;
    this.lastFailedAction = null;
    this.isSaving = true;
    const previousAssets =
      this.group?.id === groupId ? [...this.group.assets] : null;

    if (this.group?.id === groupId) {
      this.group = {
        ...this.group,
        assets: reorderByIds(this.group.assets, orderedIds),
      };
    }

    try {
      await this.deps.vault.mutate({
        op: 'reorderAssetGroupMembers',
        groupId,
        orderedIds,
      });
      await this.deps.syncSnapshot();
      return true;
    } catch (err) {
      if (this.group?.id === groupId && previousAssets) {
        this.group = {
          ...this.group,
          assets: previousAssets,
        };
      }
      if ((this.group?.id ?? null) === originGroupId && (this.asset?.id ?? null) === originAssetId) {
        this.lastFailedAction = () => this.reorderGroupMembers(groupId, orderedIds);
        this.saveError = formatError(err);
      }
      return false;
    } finally {
      this.isSaving = false;
    }
  }

  setGroupCover(groupId: string, assetId: string | null): Promise<AssetGroup | null> {
    return this.runGroupMutation(() =>
      this.deps.vault.mutate({
        op: 'setAssetGroupCover',
        groupId,
        assetId,
      })
    );
  }

  removeMemberFromGroup(groupId: string, assetId: string): Promise<AssetGroup | null> {
    return this.runGroupMutation(() =>
      this.deps.vault.mutate({
        op: 'removeAssetFromGroup',
        groupId,
        assetId,
      })
    );
  }

  clearSaveError(): void {
    this.saveError = null;
    this.lastFailedAction = null;
  }

  async retryLastAction(): Promise<void> {
    const retry = this.lastFailedAction;
    this.lastFailedAction = null;
    if (retry) {
      await retry();
      return;
    }
    const originAssetId = this.asset?.id ?? null;
    const originGroupId = this.group?.id ?? null;
    this.saveError = null;
    try {
      await this.deps.syncSnapshot();
    } catch (err) {
      if ((this.asset?.id ?? null) === originAssetId && (this.group?.id ?? null) === originGroupId) {
        this.saveError = formatError(err);
      }
    }
  }

  applySnapshot(
    requestedAssetId: string | null,
    asset: Asset | null,
    lessons: LessonSummary[],
    requestedGroupId: string | null,
    group: AssetGroup | null,
    groupLessons: LessonSummary[]
  ): void {
    if ((this.asset?.id ?? this.pendingAssetId) === requestedAssetId) {
      if (asset) {
        this.pendingAssetId = null;
        if (!structuralEqual(this.asset, asset)) {
          this.asset = asset;
        }
        this.lessons = reconcileListByKey(this.lessons, lessons, (l) => l.id);
        this.isLoadingLessons = false;
      } else if (requestedAssetId !== null) {
        this.pendingAssetId = null;
        this.pendingScrollSection = null;
        this.asset = null;
        this.lessons = [];
        this.isLoadingLessons = false;
      }
    }

    if ((this.group?.id ?? this.pendingGroupId) === requestedGroupId) {
      if (group) {
        this.pendingGroupId = null;
        if (!structuralEqual(this.group, group)) {
          this.group = group;
        }
        this.groupLessons = reconcileListByKey(this.groupLessons, groupLessons, (l) => l.id);
        this.isLoadingGroupLessons = false;
      } else if (requestedGroupId !== null) {
        this.pendingGroupId = null;
        this.group = null;
        this.groupLessons = [];
        this.isLoadingGroupLessons = false;
      }
    }
  }

  reset(): void {
    this.asset = null;
    this.pendingAssetId = null;
    this.pendingScrollSection = null;
    this.lessons = [];
    this.isLoadingLessons = false;
    this.group = null;
    this.pendingGroupId = null;
    this.groupLessons = [];
    this.isLoadingGroupLessons = false;
    this.shouldFocusTitle = false;
    this.saveError = null;
    this.lastFailedAction = null;
    this.isSaving = false;
  }
}
