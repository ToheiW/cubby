import { SvelteMap } from 'svelte/reactivity';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reorderByIds } from '$lib/store/storeUtils';
import type {
  AssetLibraryItemIds,
  CreateLessonReflectionInput,
  LessonDetail,
  LessonRecentReflections,
  LessonRecentReflectionsInput,
  LessonReflection,
  ListLessonReflectionsFilter,
  PropItem,
  UpdateLessonInput,
  UpdateLessonReflectionInput,
} from '$lib/types';

interface LessonEditorDeps {
  vault: VaultClient;
  getDefaultThemeIds: () => string[] | null;
  hasActiveVault: () => boolean;
  getVaultGeneration: () => number;
  syncSnapshot: () => Promise<void>;
  setError: (message: string | null) => void;
}

export class LessonEditor {
  activeLesson = $state<LessonDetail | null>(null);
  saveError = $state<string | null>(null);
  private lastFailedSave: (() => Promise<unknown>) | null = null;
  isSaving = $state(false);
  private readonly themeWrites = new SvelteMap<string, {
    generation: number;
    ids: string[];
    saved: Promise<LessonDetail | null>;
  }>();
  private requestedId: string | null = null;

  constructor(private readonly deps: LessonEditorDeps) {}

  get requestedLessonId(): string | null {
    return this.requestedId;
  }

  applySnapshot(requestedId: string | null, lesson: LessonDetail | null): void {
    if (requestedId !== this.requestedId) {
      return;
    }
    if (!lesson) {
      this.close();
      return;
    }
    if (lesson.id !== this.activeLesson?.id) {
      this.clearSaveError();
      this.isSaving = false;
    }
    this.activeLesson = lesson;
  }

  async open(id: string): Promise<LessonDetail | null> {
    this.deps.setError(null);
    if (!this.deps.hasActiveVault()) {
      return null;
    }
    const generation = this.deps.getVaultGeneration();
    this.requestedId = id;
    try {
      await this.deps.syncSnapshot();
      if (generation !== this.deps.getVaultGeneration() || this.activeLesson?.id !== id) {
        return null;
      }
      return this.activeLesson;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        if (this.requestedId === id) {
          this.requestedId = this.activeLesson?.id ?? null;
        }
        this.deps.setError(formatError(err));
      }
      return null;
    }
  }

  close(): void {
    this.activeLesson = null;
    this.requestedId = null;
    this.clearSaveError();
    this.isSaving = false;
  }

  clearSaveError(): void {
    this.saveError = null;
    this.lastFailedSave = null;
  }

  async retryLastSave(): Promise<void> {
    const retry = this.lastFailedSave;
    this.lastFailedSave = null;
    if (retry) {
      await retry();
      return;
    }
    this.saveError = null;
    if (this.activeLesson) {
      await this.open(this.activeLesson.id);
    }
  }

  private async runSave<T>(
    lessonId: string | undefined,
    action: () => Promise<T>,
    fallback: T,
    onError?: () => void
  ): Promise<T> {
    const generation = this.deps.getVaultGeneration();
    // A debounced edit can flush after navigation. Its feedback belongs to the edited Lesson.
    const isCurrent = () =>
      lessonId !== undefined &&
      this.activeLesson?.id === lessonId &&
      this.deps.getVaultGeneration() === generation;
    if (isCurrent()) {
      this.clearSaveError();
      this.isSaving = true;
    }
    try {
      const result = await action();
      await this.deps.syncSnapshot();
      return result;
    } catch (err) {
      onError?.();
      if (isCurrent()) {
        this.lastFailedSave = () => this.runSave(lessonId, action, fallback, onError);
        this.saveError = formatError(err);
      }
      return fallback;
    } finally {
      if (isCurrent()) {
        this.isSaving = false;
      }
    }
  }

  update(input: UpdateLessonInput): Promise<LessonDetail | null> {
    return this.runSave(
      input.id,
      () => this.deps.vault.mutate({ op: 'updateLesson', input }),
      null
    );
  }

  selectedThemeIds(lesson: LessonDetail): string[] {
    const pending = this.themeWrites.get(lesson.id);
    return pending?.generation === this.deps.getVaultGeneration() ? pending.ids : lesson.themeIds;
  }

  // Each write replaces the entire selection. Compose rapid clicks against
  // the newest intent and persist them in order, even across snapshot refreshes.
  async setThemes(lessonId: string, themeIds: string[]): Promise<LessonDetail | null> {
    const generation = this.deps.getVaultGeneration();
    const previous = this.themeWrites.get(lessonId);
    const save = () => {
      if (generation !== this.deps.getVaultGeneration()) return null;
      return this.runSave(
        lessonId,
        () => this.deps.vault.mutate({ op: 'setLessonThemes', lessonId, themeIds }),
        null
      );
    };
    const saved = previous?.generation === generation
      ? previous.saved.then(save)
      : Promise.resolve(save());
    const write = { generation, ids: themeIds, saved };
    this.themeWrites.set(lessonId, write);
    try {
      return await saved;
    } finally {
      if (this.themeWrites.get(lessonId) === write) this.themeWrites.delete(lessonId);
    }
  }

  attachTag(lessonId: string, name: string): Promise<LessonDetail | null> {
    return this.runSave(
      lessonId,
      () =>
        this.deps.vault.mutate({
          op: 'attachTagToLesson',
          lessonId,
          name,
        }),
      null
    );
  }

  detachTag(lessonId: string, tagId: string): Promise<LessonDetail | null> {
    return this.runSave(
      lessonId,
      () =>
        this.deps.vault.mutate({
          op: 'detachTagFromLesson',
          lessonId,
          tagId,
        }),
      null
    );
  }

  addProp(lessonId: string, label: string): Promise<PropItem | null> {
    return this.runSave(
      lessonId,
      () => this.deps.vault.mutate({ op: 'addProp', lessonId, label }),
      null
    );
  }

  updateProp(id: string, label: string): Promise<PropItem | null> {
    return this.runSave(
      this.activeLesson?.props.find((prop) => prop.id === id)?.lessonId,
      () => this.deps.vault.mutate({ op: 'updateProp', id, label }),
      null
    );
  }

  reorderProps(lessonId: string, orderedIds: string[]): Promise<boolean> {
    const generation = this.deps.getVaultGeneration();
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

    return this.runSave(
      lessonId,
      async () => {
        await this.deps.vault.mutate({ op: 'reorderProps', lessonId, orderedIds });
        return true;
      },
      false,
      () => {
        if (
          generation === this.deps.getVaultGeneration() &&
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
    const lessonId = this.activeLesson?.props.find((prop) => prop.id === id)?.lessonId;
    return this.runSave(lessonId, async () => {
      await this.deps.vault.mutate({ op: 'deleteProp', id });
      return true;
    }, false);
  }

  // These operations report through the shared error banner, outside save/retry.
  private async runMutation<T, F>(
    action: () => Promise<T>,
    fallback: F,
    onCurrentVaultSuccess?: (result: T) => void
  ): Promise<T | F> {
    const generation = this.deps.getVaultGeneration();
    this.deps.setError(null);
    try {
      const result = await action();
      // Only creation and selection actions commit local state tied to the original Vault.
      if (onCurrentVaultSuccess && generation !== this.deps.getVaultGeneration()) {
        return result;
      }
      onCurrentVaultSuccess?.(result);
      await this.deps.syncSnapshot();
      return result;
    } catch (err) {
      this.deps.setError(formatError(err));
      return fallback;
    }
  }

  create(
    items?: AssetLibraryItemIds,
    onCreated?: () => void
  ): Promise<LessonDetail | null> {
    this.clearSaveError();
    const themeIds = this.deps.getDefaultThemeIds();
    return this.runMutation(
      () =>
        items
          ? this.deps.vault.mutate({
              op: 'createLessonFromAssets',
              input: { ...items, themeIds },
            })
          : this.deps.vault.mutate({
              op: 'createLesson',
              input: { title: 'Untitled Lesson', themeIds: themeIds ?? [] },
            }),
      null,
      (created) => {
        this.clearSaveError();
        this.isSaving = false;
        this.activeLesson = created;
        this.requestedId = created.id;
        onCreated?.();
      }
    );
  }

  delete(id: string): Promise<boolean> {
    this.clearSaveError();
    return this.runMutation(async () => {
      await this.deps.vault.mutate({ op: 'deleteLesson', id });
      return true;
    }, false);
  }

  setCoverAsset(lessonId: string, assetId: string | null): Promise<LessonDetail | null> {
    return this.runMutation(
      () => this.deps.vault.mutate({ op: 'setLessonCoverAsset', lessonId, assetId }),
      null
    );
  }

  async linkItems(
    lessonId: string,
    { assetIds, assetGroupIds }: AssetLibraryItemIds,
    onLinked?: () => void
  ): Promise<LessonDetail | null> {
    if (assetIds.length === 0 && assetGroupIds.length === 0) {
      return this.activeLesson?.id === lessonId ? this.activeLesson : null;
    }
    return this.runMutation(
      async () => {
        let updated: LessonDetail | null = null;
        if (assetIds.length > 0) {
          updated = await this.deps.vault.mutate({ op: 'linkAssetsToLesson', lessonId, assetIds });
        }
        if (assetGroupIds.length > 0) {
          updated = await this.deps.vault.mutate({
            op: 'linkAssetGroupsToLesson',
            lessonId,
            groupIds: assetGroupIds,
          });
        }
        return updated;
      },
      null,
      onLinked
    );
  }

  unlinkAsset(lessonId: string, assetId: string): Promise<boolean> {
    return this.runMutation(async () => {
      await this.deps.vault.mutate({ op: 'unlinkAssetFromLesson', lessonId, assetId });
      return true;
    }, false);
  }

  unlinkAssetGroup(lessonId: string, groupId: string): Promise<boolean> {
    return this.runMutation(async () => {
      await this.deps.vault.mutate({ op: 'unlinkAssetGroupFromLesson', lessonId, groupId });
      return true;
    }, false);
  }

  async listReflections(filter: ListLessonReflectionsFilter): Promise<LessonReflection[]> {
    if (!this.deps.hasActiveVault()) {
      return [];
    }
    return this.deps.vault.query({
      op: 'listLessonReflections',
      filter,
    });
  }

  async getRecentReflections(
    input: LessonRecentReflectionsInput
  ): Promise<LessonRecentReflections | null> {
    if (!this.deps.hasActiveVault()) {
      return null;
    }
    return this.deps.vault.query({
      op: 'getLessonRecentReflections',
      input,
    });
  }

  async createReflection(input: CreateLessonReflectionInput): Promise<LessonReflection | null> {
    const generation = this.deps.getVaultGeneration();
    const created = await this.deps.vault.mutate({
      op: 'createLessonReflection',
      input,
    });
    if (generation === this.deps.getVaultGeneration()) {
      await this.deps.syncSnapshot();
    }
    return created;
  }

  async updateReflection(input: UpdateLessonReflectionInput): Promise<LessonReflection | null> {
    const generation = this.deps.getVaultGeneration();
    const updated = await this.deps.vault.mutate({
      op: 'updateLessonReflection',
      input,
    });
    if (generation === this.deps.getVaultGeneration()) {
      await this.deps.syncSnapshot();
    }
    return updated;
  }

  async deleteReflection(reflectionId: string): Promise<boolean> {
    const generation = this.deps.getVaultGeneration();
    await this.deps.vault.mutate({
      op: 'deleteLessonReflection',
      reflectionId,
    });
    if (generation === this.deps.getVaultGeneration()) {
      await this.deps.syncSnapshot();
    }
    return true;
  }
}
