import type { VaultAdapter } from '$lib/adapter/vaultAdapter';
import { getPdfRenderer } from '$lib/pdf/pdfRenderer';
import type {
  CreateThemeInput,
  FileDropEvent,
  ImportAssetsResult,
  LessonDetail,
  LessonSummary,
  NavSelection,
  PendingTrashOriginals,
  PropItem,
  Tag,
  Theme,
  UpdateLessonInput,
  UpdateThemeInput,
  VaultInfo,
  ViewMode,
} from '$lib/types';

export type VaultStatus = 'loading' | 'picker' | 'ready';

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
  viewMode = $state<ViewMode>('grid');
  themes = $state<Theme[]>([]);
  tags = $state<Tag[]>([]);
  activeTagId = $state<string | null>(null);
  searchQuery = $state('');
  lessons = $state<LessonSummary[]>([]);
  activeLesson = $state<LessonDetail | null>(null);
  lessonSaveError = $state<string | null>(null);
  isSavingLesson = $state(false);
  isImportingAssets = $state(false);
  pendingTrashOriginals = $state<PendingTrashOriginals | null>(null);
  isTrashingOriginals = $state(false);
  private lessonsRequestId = 0;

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

  constructor(private readonly adapter: VaultAdapter) {}

  private async loadVaultData(): Promise<void> {
    const [themes, tags] = await Promise.all([
      this.adapter.listThemes(),
      this.adapter.listTags(),
    ]);
    this.themes = themes;
    this.tags = tags;
    if (this.activeTagId && !tags.some((t) => t.id === this.activeTagId)) {
      this.activeTagId = null;
    }
    const requestId = ++this.lessonsRequestId;
    const fetched = await this.adapter.listLessons(
      this.navSelection,
      this.activeTagId,
      this.searchQuery
    );
    if (requestId === this.lessonsRequestId) {
      this.lessons = fetched;
    }
  }

  async initialize(): Promise<void> {
    this.status = 'loading';
    this.errorMessage = null;
    this.missingVaultPath = null;
    this.searchQuery = '';
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;

    try {
      const startup = await this.adapter.getStartupVaultState();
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

  async createNewVault(): Promise<boolean> {
    this.errorMessage = null;
    this.isBusy = true;

    try {
      const selectedPath = await this.adapter.pickFolder({
        title: 'Choose a folder for your new Vault',
      });
      if (!selectedPath) {
        return false;
      }

      const vault = await this.adapter.createVault(selectedPath);
      getPdfRenderer().clearCache();
      this.activeVault = vault;
      this.missingVaultPath = null;
      this.navSelection = { kind: 'all' };
      this.activeTagId = null;
      this.searchQuery = '';
      this.activeLesson = null;
      this.lessonSaveError = null;
      await this.loadVaultData();
      this.status = 'ready';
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
      const selectedPath = await this.adapter.pickFolder({
        title: 'Open an existing Vault folder',
      });
      if (!selectedPath) {
        return false;
      }

      const vault = await this.adapter.openVault(selectedPath);
      getPdfRenderer().clearCache();
      this.activeVault = vault;
      this.missingVaultPath = null;
      this.navSelection = { kind: 'all' };
      this.activeTagId = null;
      this.searchQuery = '';
      this.activeLesson = null;
      this.lessonSaveError = null;
      await this.loadVaultData();
      this.status = 'ready';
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
      this.themes = await this.adapter.listThemes();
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
      const fetched = await this.adapter.listLessons(
        this.navSelection,
        this.activeTagId,
        this.searchQuery
      );
      if (requestId === this.lessonsRequestId) {
        this.lessons = fetched;
      }
    } catch (err) {
      if (requestId === this.lessonsRequestId) {
        this.errorMessage = formatError(err);
      }
    }
  }

  async createTheme(input: CreateThemeInput): Promise<Theme | null> {
    this.errorMessage = null;
    try {
      const created = await this.adapter.createTheme(input);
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
      const updated = await this.adapter.updateTheme(input);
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
      this.themes = await this.adapter.reorderThemes(orderedIds);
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
      await this.adapter.deleteTheme(id);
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
      await this.refreshLessons();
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
      const created = await this.adapter.createLesson({
        title: 'Untitled Lesson',
        themeIds: initialThemeIds,
      });
      this.activeLesson = created;
      await this.loadVaultData();
      if (this.activeVault) {
        const allLessons = await this.adapter.listLessons({ kind: 'all' });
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
      const detail = await this.adapter.getLesson(id);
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
      const updated = await this.adapter.updateLesson(input);
      if (this.activeLesson?.id === updated.id) {
        this.activeLesson = updated;
      }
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
      const updated = await this.adapter.setLessonThemes(lessonId, themeIds);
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
      const updated = await this.adapter.setLessonCoverAsset(lessonId, assetId);
      if (this.activeLesson?.id === updated.id) {
        this.activeLesson = updated;
      }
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
    return this.adapter.resolveAssetUrl(relativePath);
  }

  async attachTagToLesson(lessonId: string, name: string): Promise<LessonDetail | null> {
    this.lessonSaveError = null;
    this.isSavingLesson = true;
    try {
      const updated = await this.adapter.attachTagToLesson(lessonId, name);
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
      const updated = await this.adapter.detachTagFromLesson(lessonId, tagId);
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
    await this.refreshLessons();
  }

  async clearSearch(): Promise<void> {
    if (!this.searchQuery) {
      return;
    }
    this.searchQuery = '';
    await this.refreshLessons();
  }

  async searchAllLessons(): Promise<void> {
    this.navSelection = { kind: 'all' };
    this.activeTagId = null;
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    await this.refreshLessons();
  }

  async deleteLesson(id: string): Promise<boolean> {
    this.errorMessage = null;
    this.lessonSaveError = null;
    try {
      await this.adapter.deleteLesson(id);
      if (this.activeLesson?.id === id) {
        this.activeLesson = null;
      }
      if (this.pendingTrashOriginals?.lessonId === id) {
        this.pendingTrashOriginals = null;
      }
      await this.loadVaultData();
      if (this.activeVault) {
        const allLessons = await this.adapter.listLessons({ kind: 'all' });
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
      const created = await this.adapter.addProp(lessonId, label);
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
      const updated = await this.adapter.updateProp(id, label);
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
      const reordered = await this.adapter.reorderProps(lessonId, orderedIds);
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
      await this.adapter.deleteProp(id);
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

  async pickAndImportAssets(lessonId: string): Promise<ImportAssetsResult | null> {
    this.errorMessage = null;
    try {
      const selectedPaths = await this.adapter.pickFiles({
        title: 'Choose files to copy into this Lesson',
      });
      if (selectedPaths.length === 0) {
        return null;
      }
      return await this.importAssets(lessonId, selectedPaths);
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    }
  }

  async importAssets(lessonId: string, sourcePaths: string[]): Promise<ImportAssetsResult | null> {
    if (sourcePaths.length === 0) {
      return null;
    }

    this.errorMessage = null;
    this.isImportingAssets = true;
    try {
      const result = await this.adapter.importAssets(lessonId, sourcePaths);
      if (this.activeLesson?.id === lessonId) {
        const refreshed = await this.adapter.getLesson(lessonId);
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
      } else {
        await this.refreshLessons();
      }
      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          assetCount: this.activeVault.assetCount + result.assets.length,
        };
      }
      if (result.verifiedOriginalPaths.length > 0) {
        this.pendingTrashOriginals = {
          lessonId,
          importedCount: result.assets.length,
          originalPaths: result.verifiedOriginalPaths,
        };
      }
      return result;
    } catch (err) {
      this.errorMessage = formatError(err);
      return null;
    } finally {
      this.isImportingAssets = false;
    }
  }

  async trashPendingOriginals(): Promise<boolean> {
    const pending = this.pendingTrashOriginals;
    if (!pending || pending.originalPaths.length === 0) {
      return false;
    }

    this.errorMessage = null;
    this.isTrashingOriginals = true;
    try {
      await this.adapter.trashOriginalFiles(pending.originalPaths);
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

  async deleteAsset(assetId: string): Promise<boolean> {
    this.errorMessage = null;
    try {
      await this.adapter.deleteAsset(assetId);
      if (this.activeLesson) {
        const hadAsset = this.activeLesson.assets.some((a) => a.id === assetId);
        if (hadAsset) {
          const refreshed = await this.adapter.getLesson(this.activeLesson.id);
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
      } else {
        await this.refreshLessons();
      }
      if (this.activeVault) {
        this.activeVault = {
          ...this.activeVault,
          assetCount: Math.max(0, this.activeVault.assetCount - 1),
        };
      }
      return true;
    } catch (err) {
      this.errorMessage = formatError(err);
      return false;
    }
  }

  async openAssetInDefaultApp(assetId: string): Promise<void> {
    this.errorMessage = null;
    try {
      await this.adapter.openAssetInDefaultApp(assetId);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  async revealAssetInFinder(assetId: string): Promise<void> {
    this.errorMessage = null;
    try {
      await this.adapter.revealAssetInFinder(assetId);
    } catch (err) {
      this.errorMessage = formatError(err);
    }
  }

  subscribeFileDrop(handler: (event: FileDropEvent) => void): Promise<() => void> {
    return this.adapter.onFileDrop(handler);
  }

  async selectNav(selection: NavSelection): Promise<void> {
    this.navSelection = selection;
    this.activeLesson = null;
    this.lessonSaveError = null;
    this.pendingTrashOriginals = null;
    await this.refreshLessons();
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
}

export function createVaultStore(adapter: VaultAdapter): VaultStore {
  return new VaultStore(adapter);
}
