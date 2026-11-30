import type {
  CreateLessonInput,
  CreateThemeInput,
  LessonDetail,
  LessonSummary,
  NavSelection,
  PropItem,
  StartupVaultState,
  Tag,
  Theme,
  UpdateLessonInput,
  UpdateThemeInput,
  VaultInfo,
} from '$lib/types';
import type { PickFolderOptions, VaultAdapter } from './vaultAdapter';

export interface InMemoryVaultAdapterOptions {
  existingVaults?: VaultInfo[];
  lastVaultPath?: string | null;
  folderResponses?: Array<string | null>;
  themesByVault?: Record<string, Theme[]>;
  lessonsByVault?: Record<string, LessonDetail[]>;
  tagsByVault?: Record<string, Tag[]>;
}

function basename(filePath: string): string {
  const trimmed = filePath.replace(/\/+$/, '');
  const parts = trimmed.split('/');
  return parts[parts.length - 1] || 'Vault';
}

function cloneLessonDetail(lesson: LessonDetail): LessonDetail {
  return {
    ...lesson,
    themeIds: [...lesson.themeIds],
    tags: lesson.tags.map((tag) => ({ ...tag })),
    props: lesson.props.map((prop) => ({ ...prop })),
    assets: lesson.assets.map((asset) => ({ ...asset })),
  };
}

function toLessonSummary(lesson: LessonDetail): LessonSummary {
  return {
    id: lesson.id,
    title: lesson.title,
    aimsMarkdown: lesson.aimsMarkdown,
    coverAssetId: lesson.coverAssetId,
    themeIds: [...lesson.themeIds],
    tags: lesson.tags.map((tag) => ({ ...tag })),
    createdAt: lesson.createdAt,
    updatedAt: lesson.updatedAt,
  };
}

export class InMemoryVaultAdapter implements VaultAdapter {
  private vaults = new Map<string, VaultInfo>();
  private themesByVault = new Map<string, Theme[]>();
  private lessonsByVault = new Map<string, LessonDetail[]>();
  private tagsByVault = new Map<string, Tag[]>();
  private trashedLessonIds: string[] = [];
  private activeVaultPath: string | null = null;
  private lastVaultPath: string | null;
  private folderQueue: Array<string | null>;
  private nextId = 1;
  private updateLessonError: string | null = null;

  constructor(options: InMemoryVaultAdapterOptions = {}) {
    for (const vault of options.existingVaults ?? []) {
      this.vaults.set(vault.path, { ...vault });
      const initialThemes = (options.themesByVault?.[vault.path] ?? []).map((t) => ({ ...t }));
      this.themesByVault.set(vault.path, initialThemes);
      const initialLessons = (options.lessonsByVault?.[vault.path] ?? []).map(cloneLessonDetail);
      this.lessonsByVault.set(vault.path, initialLessons);

      // Seed tags from options.tagsByVault plus any tags already attached to seeded lessons
      const tagMap = new Map<string, Tag>();
      for (const tag of options.tagsByVault?.[vault.path] ?? []) {
        tagMap.set(tag.id, { ...tag });
      }
      for (const lesson of initialLessons) {
        for (const tag of lesson.tags) {
          if (!tagMap.has(tag.id)) {
            tagMap.set(tag.id, { ...tag });
          }
        }
      }
      this.tagsByVault.set(vault.path, Array.from(tagMap.values()));
    }
    this.lastVaultPath = options.lastVaultPath ?? null;
    this.folderQueue = [...(options.folderResponses ?? [])];
  }

  queueFolderResponse(path: string | null): void {
    this.folderQueue.push(path);
  }

  getLastVaultPath(): string | null {
    return this.lastVaultPath;
  }

  getTrashedLessonIds(): string[] {
    return [...this.trashedLessonIds];
  }

  setUpdateLessonError(message: string | null): void {
    this.updateLessonError = message;
  }

  private requireActiveVaultPath(): string {
    if (!this.activeVaultPath) {
      throw new Error('No active Vault is currently open.');
    }
    return this.activeVaultPath;
  }

  private getVaultThemesRef(vaultPath: string): Theme[] {
    let list = this.themesByVault.get(vaultPath);
    if (!list) {
      list = [];
      this.themesByVault.set(vaultPath, list);
    }
    return list;
  }

  private getVaultLessonsRef(vaultPath: string): LessonDetail[] {
    let list = this.lessonsByVault.get(vaultPath);
    if (!list) {
      list = [];
      this.lessonsByVault.set(vaultPath, list);
    }
    return list;
  }

  private getVaultTagsRef(vaultPath: string): Tag[] {
    let list = this.tagsByVault.get(vaultPath);
    if (!list) {
      list = [];
      this.tagsByVault.set(vaultPath, list);
    }
    return list;
  }

  private pruneOrphanedTags(vaultPath: string): void {
    const lessons = this.getVaultLessonsRef(vaultPath);
    const usedIds = new Set<string>();
    for (const lesson of lessons) {
      for (const tag of lesson.tags) {
        usedIds.add(tag.id);
      }
    }
    const tags = this.getVaultTagsRef(vaultPath);
    this.tagsByVault.set(
      vaultPath,
      tags.filter((tag) => usedIds.has(tag.id))
    );
  }

  private sortThemeIds(vaultPath: string, themeIds: string[]): string[] {
    const themes = this.getVaultThemesRef(vaultPath);
    const orderMap = new Map(themes.map((t, idx) => [t.id, t.sortOrder ?? idx]));
    const unique = Array.from(new Set(themeIds)).filter((id) => orderMap.has(id));
    return unique.sort((a, b) => (orderMap.get(a) ?? 0) - (orderMap.get(b) ?? 0));
  }

  async getStartupVaultState(): Promise<StartupVaultState> {
    if (!this.lastVaultPath) {
      return { status: 'none' };
    }
    const existing = this.vaults.get(this.lastVaultPath);
    if (!existing) {
      return { status: 'missing', missingPath: this.lastVaultPath };
    }
    this.activeVaultPath = existing.path;
    return { status: 'opened', vault: { ...existing } };
  }

  async createVault(path: string): Promise<VaultInfo> {
    if (this.vaults.has(path)) {
      throw new Error(`A Vault already exists at "${path}". Use "Open Existing Vault" instead.`);
    }
    const vault: VaultInfo = {
      path,
      name: basename(path),
      themeCount: 0,
      lessonCount: 0,
      assetCount: 0,
    };
    this.vaults.set(path, vault);
    this.themesByVault.set(path, []);
    this.lessonsByVault.set(path, []);
    this.tagsByVault.set(path, []);
    this.lastVaultPath = path;
    this.activeVaultPath = path;
    return { ...vault };
  }

  async openVault(path: string): Promise<VaultInfo> {
    const existing = this.vaults.get(path);
    if (!existing) {
      throw new Error(`No Vault found at "${path}".`);
    }
    this.lastVaultPath = path;
    this.activeVaultPath = path;
    return { ...existing };
  }

  async pickFolder(_options?: PickFolderOptions): Promise<string | null> {
    if (this.folderQueue.length === 0) {
      return null;
    }
    return this.folderQueue.shift() ?? null;
  }

  convertFileSrc(filePath: string): string {
    return `asset://localhost/${encodeURIComponent(filePath)}`;
  }

  async listThemes(): Promise<Theme[]> {
    const vaultPath = this.requireActiveVaultPath();
    const lessons = this.getVaultLessonsRef(vaultPath);
    return [...this.getVaultThemesRef(vaultPath)]
      .sort((a, b) => a.sortOrder - b.sortOrder)
      .map((theme) => ({
        ...theme,
        lessonCount: lessons.filter((l) => l.themeIds.includes(theme.id)).length,
      }));
  }

  async createTheme(input: CreateThemeInput): Promise<Theme> {
    const vaultPath = this.requireActiveVaultPath();
    const name = input.name.trim();
    if (!name) {
      throw new Error('Theme name cannot be empty.');
    }

    const list = this.getVaultThemesRef(vaultPath);
    const maxOrder = list.reduce((max, item) => Math.max(max, item.sortOrder), -1);
    const now = new Date().toISOString();
    const theme: Theme = {
      id: `theme-${this.nextId++}`,
      name,
      icon: input.icon.trim() || 'folder',
      color: input.color.trim() || 'blue',
      sortOrder: maxOrder + 1,
      lessonCount: 0,
      createdAt: now,
      updatedAt: now,
    };
    list.push(theme);

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.themeCount = list.length;
    }

    return { ...theme };
  }

  async updateTheme(input: UpdateThemeInput): Promise<Theme> {
    const vaultPath = this.requireActiveVaultPath();
    const name = input.name.trim();
    if (!name) {
      throw new Error('Theme name cannot be empty.');
    }

    const list = this.getVaultThemesRef(vaultPath);
    const existing = list.find((t) => t.id === input.id);
    if (!existing) {
      throw new Error(`Theme not found: ${input.id}`);
    }

    existing.name = name;
    existing.icon = input.icon.trim() || 'folder';
    existing.color = input.color.trim() || 'blue';
    existing.updatedAt = new Date().toISOString();

    return { ...existing };
  }

  async reorderThemes(orderedIds: string[]): Promise<Theme[]> {
    const vaultPath = this.requireActiveVaultPath();
    const list = this.getVaultThemesRef(vaultPath);
    const byId = new Map(list.map((t) => [t.id, t]));
    const finalList: Theme[] = [];

    for (const id of orderedIds) {
      const found = byId.get(id);
      if (found && !finalList.includes(found)) {
        finalList.push(found);
      }
    }
    for (const item of list) {
      if (!finalList.includes(item)) {
        finalList.push(item);
      }
    }

    const now = new Date().toISOString();
    finalList.forEach((item, idx) => {
      item.sortOrder = idx;
      item.updatedAt = now;
    });
    this.themesByVault.set(vaultPath, finalList);

    return this.listThemes();
  }

  async deleteTheme(id: string): Promise<void> {
    const vaultPath = this.requireActiveVaultPath();
    const list = this.getVaultThemesRef(vaultPath);
    const idx = list.findIndex((t) => t.id === id);
    if (idx === -1) {
      throw new Error(`Theme not found: ${id}`);
    }
    list.splice(idx, 1);

    // Preserve all Lessons, removing only the link to the deleted Theme
    for (const lesson of this.getVaultLessonsRef(vaultPath)) {
      lesson.themeIds = lesson.themeIds.filter((themeId) => themeId !== id);
    }

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.themeCount = list.length;
    }
  }

  async listLessons(filter: NavSelection, tagId?: string | null): Promise<LessonSummary[]> {
    const vaultPath = this.requireActiveVaultPath();
    const lessons = this.getVaultLessonsRef(vaultPath);
    const filtered = lessons.filter((lesson) => {
      const matchesNav =
        filter.kind === 'all'
          ? true
          : filter.kind === 'unassigned'
            ? lesson.themeIds.length === 0
            : lesson.themeIds.includes(filter.themeId);
      if (!matchesNav) {
        return false;
      }
      if (tagId) {
        return lesson.tags.some((tag) => tag.id === tagId);
      }
      return true;
    });

    return [...filtered]
      .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
      .map(toLessonSummary);
  }

  async getLesson(id: string): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const found = this.getVaultLessonsRef(vaultPath).find((l) => l.id === id);
    if (!found) {
      throw new Error(`Lesson not found: ${id}`);
    }
    return cloneLessonDetail(found);
  }

  async createLesson(input: CreateLessonInput): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lessons = this.getVaultLessonsRef(vaultPath);
    const title = input.title.trim() || 'Untitled Lesson';
    const now = new Date().toISOString();
    const lesson: LessonDetail = {
      id: `lesson-${this.nextId++}`,
      title,
      aimsMarkdown: '',
      coverAssetId: null,
      themeIds: this.sortThemeIds(vaultPath, input.themeIds),
      tags: [],
      props: [],
      assets: [],
      createdAt: now,
      updatedAt: now,
    };
    lessons.push(lesson);

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.lessonCount = lessons.length;
    }

    return cloneLessonDetail(lesson);
  }

  async updateLesson(input: UpdateLessonInput): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    if (this.updateLessonError) {
      throw new Error(this.updateLessonError);
    }

    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === input.id);
    if (!lesson) {
      throw new Error(`Lesson not found: ${input.id}`);
    }

    if (input.title !== undefined) {
      const trimmed = input.title.trim();
      if (!trimmed) {
        throw new Error('Lesson title cannot be empty.');
      }
      lesson.title = trimmed;
    }
    if (input.aimsMarkdown !== undefined) {
      lesson.aimsMarkdown = input.aimsMarkdown;
    }
    lesson.updatedAt = new Date().toISOString();

    return cloneLessonDetail(lesson);
  }

  async setLessonThemes(lessonId: string, themeIds: string[]): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }

    lesson.themeIds = this.sortThemeIds(vaultPath, themeIds);
    lesson.updatedAt = new Date().toISOString();
    return cloneLessonDetail(lesson);
  }

  async deleteLesson(id: string): Promise<void> {
    const vaultPath = this.requireActiveVaultPath();
    const lessons = this.getVaultLessonsRef(vaultPath);
    const idx = lessons.findIndex((l) => l.id === id);
    if (idx === -1) {
      throw new Error(`Lesson not found: ${id}`);
    }
    lessons.splice(idx, 1);
    this.trashedLessonIds.push(id);
    this.pruneOrphanedTags(vaultPath);

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.lessonCount = lessons.length;
    }
  }

  async listTags(): Promise<Tag[]> {
    const vaultPath = this.requireActiveVaultPath();
    return [...this.getVaultTagsRef(vaultPath)]
      .sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }))
      .map((tag) => ({ ...tag }));
  }

  async attachTagToLesson(lessonId: string, name: string): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }
    const trimmed = name.trim();
    if (!trimmed) {
      throw new Error('Tag name cannot be empty.');
    }

    const tags = this.getVaultTagsRef(vaultPath);
    let tag = tags.find((t) => t.name.toLowerCase() === trimmed.toLowerCase());
    if (!tag) {
      tag = {
        id: `tag-${this.nextId++}`,
        name: trimmed,
        createdAt: new Date().toISOString(),
      };
      tags.push(tag);
    }

    if (!lesson.tags.some((t) => t.id === tag.id)) {
      lesson.tags = [...lesson.tags, { ...tag }].sort((a, b) =>
        a.name.localeCompare(b.name, undefined, { sensitivity: 'base' })
      );
    }
    lesson.updatedAt = new Date().toISOString();
    return cloneLessonDetail(lesson);
  }

  async detachTagFromLesson(lessonId: string, tagId: string): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }

    lesson.tags = lesson.tags.filter((t) => t.id !== tagId);
    lesson.updatedAt = new Date().toISOString();
    this.pruneOrphanedTags(vaultPath);
    return cloneLessonDetail(lesson);
  }

  async addProp(lessonId: string, label: string): Promise<PropItem> {
    const vaultPath = this.requireActiveVaultPath();
    const trimmed = label.trim();
    if (!trimmed) {
      throw new Error('Prop label cannot be empty.');
    }

    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }

    const maxOrder = lesson.props.reduce((max, item) => Math.max(max, item.sortOrder), -1);
    const now = new Date().toISOString();
    const prop: PropItem = {
      id: `prop-${this.nextId++}`,
      lessonId,
      label: trimmed,
      sortOrder: maxOrder + 1,
      createdAt: now,
    };
    lesson.props.push(prop);
    lesson.updatedAt = now;
    return { ...prop };
  }

  async updateProp(id: string, label: string): Promise<PropItem> {
    const vaultPath = this.requireActiveVaultPath();
    const trimmed = label.trim();
    if (!trimmed) {
      throw new Error('Prop label cannot be empty.');
    }

    for (const lesson of this.getVaultLessonsRef(vaultPath)) {
      const prop = lesson.props.find((p) => p.id === id);
      if (prop) {
        prop.label = trimmed;
        lesson.updatedAt = new Date().toISOString();
        return { ...prop };
      }
    }

    throw new Error(`Prop not found: ${id}`);
  }

  async reorderProps(lessonId: string, orderedIds: string[]): Promise<PropItem[]> {
    const vaultPath = this.requireActiveVaultPath();
    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }

    const byId = new Map(lesson.props.map((p) => [p.id, p]));
    const finalList: PropItem[] = [];
    for (const id of orderedIds) {
      const found = byId.get(id);
      if (found && !finalList.includes(found)) {
        finalList.push(found);
      }
    }
    for (const prop of lesson.props) {
      if (!finalList.includes(prop)) {
        finalList.push(prop);
      }
    }

    finalList.forEach((item, idx) => {
      item.sortOrder = idx;
    });
    lesson.props = finalList;
    lesson.updatedAt = new Date().toISOString();

    return finalList.map((prop) => ({ ...prop }));
  }

  async deleteProp(id: string): Promise<void> {
    const vaultPath = this.requireActiveVaultPath();
    for (const lesson of this.getVaultLessonsRef(vaultPath)) {
      const idx = lesson.props.findIndex((p) => p.id === id);
      if (idx !== -1) {
        lesson.props.splice(idx, 1);
        lesson.updatedAt = new Date().toISOString();
        return;
      }
    }

    throw new Error(`Prop not found: ${id}`);
  }
}
