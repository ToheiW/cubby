import type {
  Asset,
  AssetKind,
  BundleExportResult,
  BundleSizeEstimate,
  CreateLessonInput,
  CreateTextAssetInput,
  CreateThemeInput,
  FileDropEvent,
  ImportAssetsResult,
  ImportFileAssetsInput,
  LessonDetail,
  LessonSummary,
  ListAssetsOptions,
  MissingAssetWarning,
  NavSelection,
  PropItem,
  StartupVaultState,
  Tag,
  Theme,
  UpdateAssetInput,
  UpdateLessonInput,
  UpdateThemeInput,
  VaultInfo,
} from '$lib/types';
import type { PickFilesOptions, PickFolderOptions, VaultAdapter } from './vaultAdapter';

export interface InitialAssetSeed {
  id: string;
  title?: string;
  notesMarkdown?: string;
  lessonId?: string;
  filename: string | null;
  relativePath: string | null;
  mimeType: string;
  kind: AssetKind;
  sizeBytes: number;
  isMissing?: boolean;
  themeIds?: string[];
  tags?: Tag[];
  lessonIds?: string[];
  createdAt: string;
  updatedAt?: string;
}

export type InitialLessonSeed = Omit<LessonDetail, 'coverAsset' | 'assets'> & {
  coverAsset?: Asset | null;
  assets: InitialAssetSeed[];
};

export type InitialThemeSeed = Omit<Theme, 'lessonCount' | 'assetCount'> & {
  lessonCount?: number;
  assetCount?: number;
};

export interface InMemoryVaultAdapterOptions {
  existingVaults?: VaultInfo[];
  lastVaultPath?: string | null;
  startupError?: { path: string; message: string } | null;
  folderResponses?: Array<string | null>;
  fileResponses?: string[][];
  themesByVault?: Record<string, InitialThemeSeed[]>;
  lessonsByVault?: Record<string, InitialLessonSeed[]>;
  assetsByVault?: Record<string, InitialAssetSeed[]>;
  sourceFileSizes?: Record<string, number>;
  tagsByVault?: Record<string, Tag[]>;
}

interface StoredLesson {
  id: string;
  title: string;
  aimsMarkdown: string;
  coverAssetId: string | null;
  themeIds: string[];
  tags: Tag[];
  props: PropItem[];
  assetIds: string[];
  createdAt: string;
  updatedAt: string;
}

function basename(filePath: string): string {
  const trimmed = filePath.replace(/\/+$/, '');
  const parts = trimmed.split('/');
  return parts[parts.length - 1] || 'Vault';
}

function detectMimeAndKind(filename: string): { mimeType: string; kind: AssetKind } {
  const dotIdx = filename.lastIndexOf('.');
  const ext = dotIdx > 0 ? filename.slice(dotIdx + 1).toLowerCase() : '';
  switch (ext) {
    case 'png':
      return { mimeType: 'image/png', kind: 'image' };
    case 'jpg':
    case 'jpeg':
      return { mimeType: 'image/jpeg', kind: 'image' };
    case 'gif':
      return { mimeType: 'image/gif', kind: 'image' };
    case 'webp':
      return { mimeType: 'image/webp', kind: 'image' };
    case 'svg':
      return { mimeType: 'image/svg+xml', kind: 'image' };
    case 'pdf':
      return { mimeType: 'application/pdf', kind: 'pdf' };
    case 'mp3':
      return { mimeType: 'audio/mpeg', kind: 'audio' };
    case 'wav':
      return { mimeType: 'audio/wav', kind: 'audio' };
    case 'm4a':
      return { mimeType: 'audio/mp4', kind: 'audio' };
    case 'txt':
      return { mimeType: 'text/plain', kind: 'other' };
    case 'docx':
      return {
        mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
        kind: 'other',
      };
    default:
      return { mimeType: 'application/octet-stream', kind: 'other' };
  }
}

function resolveUniqueFilename(existingFilenames: Set<string>, original: string): string {
  const dotIdx = original.lastIndexOf('.');
  const hasExt = dotIdx > 0 && dotIdx + 1 < original.length;
  const stem = hasExt ? original.slice(0, dotIdx) : original;
  const ext = hasExt ? original.slice(dotIdx + 1) : null;

  let attempt = 1;
  while (true) {
    const candidate =
      attempt === 1 ? original : ext ? `${stem} (${attempt}).${ext}` : `${stem} (${attempt})`;
    const lower = candidate.toLowerCase();
    if (!existingFilenames.has(lower)) {
      existingFilenames.add(lower);
      return candidate;
    }
    attempt += 1;
  }
}

function isVisualKind(kind: AssetKind): boolean {
  return kind === 'image' || kind === 'pdf';
}

function resolveCoverAsset(assets: Asset[], coverAssetId: string | null): Asset | null {
  if (coverAssetId) {
    const explicit = assets.find((a) => a.id === coverAssetId && isVisualKind(a.kind));
    if (explicit) {
      return cloneAsset(explicit);
    }
  }
  const fallback = assets.find((a) => isVisualKind(a.kind));
  return fallback ? cloneAsset(fallback) : null;
}

function cloneAsset(asset: Asset): Asset {
  return {
    ...asset,
    themeIds: [...asset.themeIds],
    tags: asset.tags.map((t) => ({ ...t })),
    lessonIds: [...asset.lessonIds],
  };
}

function normalizeSeedAsset(seed: InitialAssetSeed, fallbackThemeIds: string[], fallbackLessonId?: string): Asset {
  const lessonIds = new Set<string>(seed.lessonIds ?? []);
  if (seed.lessonId) {
    lessonIds.add(seed.lessonId);
  }
  if (fallbackLessonId) {
    lessonIds.add(fallbackLessonId);
  }
  return {
    id: seed.id,
    title: seed.title ?? seed.filename ?? 'Untitled Asset',
    notesMarkdown: seed.notesMarkdown ?? '',
    filename: seed.filename,
    relativePath: seed.relativePath,
    mimeType: seed.mimeType,
    kind: seed.kind,
    sizeBytes: seed.sizeBytes,
    isMissing: seed.isMissing ?? false,
    themeIds: [...(seed.themeIds ?? fallbackThemeIds)],
    tags: (seed.tags ?? []).map((t) => ({ ...t })),
    lessonIds: Array.from(lessonIds),
    createdAt: seed.createdAt,
    updatedAt: seed.updatedAt ?? seed.createdAt,
  };
}

export class InMemoryVaultAdapter implements VaultAdapter {
  private vaults = new Map<string, VaultInfo>();
  private themesByVault = new Map<string, Theme[]>();
  private lessonsByVault = new Map<string, StoredLesson[]>();
  private assetsByVault = new Map<string, Asset[]>();
  private tagsByVault = new Map<string, Tag[]>();
  private trashedLessonIds: string[] = [];
  private trashedAssetIds: string[] = [];
  private trashedOriginalPaths: string[] = [];
  private verifiedOriginalPaths = new Set<string>();
  private openedAssetIds: string[] = [];
  private revealedAssetIds: string[] = [];
  private sourceFileSizes = new Map<string, number>();
  private fileDropListeners = new Set<(event: FileDropEvent) => void>();
  private commandKeyPressed = false;
  private activeVaultPath: string | null = null;
  private lastVaultPath: string | null;
  private startupError: { path: string; message: string } | null;
  private folderQueue: Array<string | null>;
  private fileQueue: string[][];
  private nextId = 1;
  private updateLessonError: string | null = null;
  private importAssetsError: string | null = null;
  private bundleExportError: string | null = null;
  private exportedBundleCalls: string[][] = [];
  private exportSequence = 0;

  constructor(options: InMemoryVaultAdapterOptions = {}) {
    for (const vault of options.existingVaults ?? []) {
      this.vaults.set(vault.path, { ...vault });
      const initialThemes: Theme[] = (options.themesByVault?.[vault.path] ?? []).map((t) => ({
        ...t,
        lessonCount: t.lessonCount ?? 0,
        assetCount: t.assetCount ?? 0,
      }));
      this.themesByVault.set(vault.path, initialThemes);

      const assetMap = new Map<string, Asset>();
      for (const seedAsset of options.assetsByVault?.[vault.path] ?? []) {
        const normalized = normalizeSeedAsset(seedAsset, []);
        assetMap.set(normalized.id, normalized);
      }

      const storedLessons: StoredLesson[] = [];
      for (const seedLesson of options.lessonsByVault?.[vault.path] ?? []) {
        const assetIds: string[] = [];
        for (const seedAsset of seedLesson.assets) {
          assetIds.push(seedAsset.id);
          const existing = assetMap.get(seedAsset.id);
          if (existing) {
            if (!existing.lessonIds.includes(seedLesson.id)) {
              existing.lessonIds.push(seedLesson.id);
            }
          } else {
            assetMap.set(
              seedAsset.id,
              normalizeSeedAsset(seedAsset, seedLesson.themeIds, seedLesson.id)
            );
          }
        }
        storedLessons.push({
          id: seedLesson.id,
          title: seedLesson.title,
          aimsMarkdown: seedLesson.aimsMarkdown,
          coverAssetId: seedLesson.coverAssetId,
          themeIds: [...seedLesson.themeIds],
          tags: seedLesson.tags.map((t) => ({ ...t })),
          props: seedLesson.props.map((p) => ({ ...p })),
          assetIds,
          createdAt: seedLesson.createdAt,
          updatedAt: seedLesson.updatedAt,
        });
      }

      this.lessonsByVault.set(vault.path, storedLessons);
      this.assetsByVault.set(vault.path, Array.from(assetMap.values()));

      // Seed tags from options.tagsByVault plus any tags on seeded lessons or assets
      const tagMap = new Map<string, Tag>();
      for (const tag of options.tagsByVault?.[vault.path] ?? []) {
        tagMap.set(tag.id, { ...tag });
      }
      for (const lesson of storedLessons) {
        for (const tag of lesson.tags) {
          if (!tagMap.has(tag.id)) {
            tagMap.set(tag.id, { ...tag });
          }
        }
      }
      for (const asset of assetMap.values()) {
        for (const tag of asset.tags) {
          if (!tagMap.has(tag.id)) {
            tagMap.set(tag.id, { ...tag });
          }
        }
      }
      this.tagsByVault.set(vault.path, Array.from(tagMap.values()));
    }
    this.lastVaultPath = options.lastVaultPath ?? null;
    this.startupError = options.startupError ?? null;
    this.folderQueue = [...(options.folderResponses ?? [])];
    this.fileQueue = [...(options.fileResponses ?? [])];
    for (const [path, size] of Object.entries(options.sourceFileSizes ?? {})) {
      this.sourceFileSizes.set(path, size);
    }
  }

  queueFolderResponse(path: string | null): void {
    this.folderQueue.push(path);
  }

  queueFileResponse(paths: string[]): void {
    this.fileQueue.push([...paths]);
  }

  emitFileDrop(event: FileDropEvent): void {
    for (const listener of this.fileDropListeners) {
      listener(event);
    }
  }

  setCommandKeyPressed(pressed: boolean): void {
    this.commandKeyPressed = pressed;
  }

  getLastVaultPath(): string | null {
    return this.lastVaultPath;
  }

  getTrashedLessonIds(): string[] {
    return [...this.trashedLessonIds];
  }

  getTrashedAssetIds(): string[] {
    return [...this.trashedAssetIds];
  }

  getTrashedOriginalPaths(): string[] {
    return [...this.trashedOriginalPaths];
  }

  getOpenedAssetIds(): string[] {
    return [...this.openedAssetIds];
  }

  getRevealedAssetIds(): string[] {
    return [...this.revealedAssetIds];
  }

  setUpdateLessonError(message: string | null): void {
    this.updateLessonError = message;
  }

  setImportAssetsError(message: string | null): void {
    this.importAssetsError = message;
  }

  setBundleExportError(message: string | null): void {
    this.bundleExportError = message;
  }

  getExportedBundleCalls(): string[][] {
    return this.exportedBundleCalls.map((ids) => [...ids]);
  }

  markAssetMissing(assetId: string, missing = true): void {
    for (const assets of this.assetsByVault.values()) {
      const asset = assets.find((a) => a.id === assetId);
      if (asset) {
        asset.isMissing = missing;
      }
    }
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

  private getVaultLessonsRef(vaultPath: string): StoredLesson[] {
    let list = this.lessonsByVault.get(vaultPath);
    if (!list) {
      list = [];
      this.lessonsByVault.set(vaultPath, list);
    }
    return list;
  }

  private getVaultAssetsRef(vaultPath: string): Asset[] {
    let list = this.assetsByVault.get(vaultPath);
    if (!list) {
      list = [];
      this.assetsByVault.set(vaultPath, list);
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

  private hydrateAsset(vaultPath: string, asset: Asset): Asset {
    const lessons = this.getVaultLessonsRef(vaultPath);
    const lessonIds = lessons
      .filter((l) => l.assetIds.includes(asset.id))
      .map((l) => l.id);
    return {
      ...cloneAsset(asset),
      themeIds: this.sortThemeIds(vaultPath, asset.themeIds),
      lessonIds,
    };
  }

  private hydrateLessonAssets(vaultPath: string, lesson: StoredLesson): Asset[] {
    const byId = new Map(this.getVaultAssetsRef(vaultPath).map((a) => [a.id, a]));
    const result: Asset[] = [];
    for (const assetId of lesson.assetIds) {
      const found = byId.get(assetId);
      if (found) {
        result.push(this.hydrateAsset(vaultPath, found));
      }
    }
    return result;
  }

  private toLessonDetail(vaultPath: string, lesson: StoredLesson): LessonDetail {
    const assets = this.hydrateLessonAssets(vaultPath, lesson);
    return {
      id: lesson.id,
      title: lesson.title,
      aimsMarkdown: lesson.aimsMarkdown,
      coverAssetId: lesson.coverAssetId,
      coverAsset: resolveCoverAsset(assets, lesson.coverAssetId),
      themeIds: [...lesson.themeIds],
      tags: lesson.tags.map((t) => ({ ...t })),
      props: lesson.props.map((p) => ({ ...p })),
      assets,
      createdAt: lesson.createdAt,
      updatedAt: lesson.updatedAt,
    };
  }

  private toLessonSummary(vaultPath: string, lesson: StoredLesson): LessonSummary {
    const assets = this.hydrateLessonAssets(vaultPath, lesson);
    return {
      id: lesson.id,
      title: lesson.title,
      aimsMarkdown: lesson.aimsMarkdown,
      coverAssetId: lesson.coverAssetId,
      coverAsset: resolveCoverAsset(assets, lesson.coverAssetId),
      themeIds: [...lesson.themeIds],
      tags: lesson.tags.map((t) => ({ ...t })),
      createdAt: lesson.createdAt,
      updatedAt: lesson.updatedAt,
    };
  }

  private pruneOrphanedTags(vaultPath: string): void {
    const lessons = this.getVaultLessonsRef(vaultPath);
    const assets = this.getVaultAssetsRef(vaultPath);
    const usedIds = new Set<string>();
    for (const lesson of lessons) {
      for (const tag of lesson.tags) {
        usedIds.add(tag.id);
      }
    }
    for (const asset of assets) {
      for (const tag of asset.tags) {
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
    if (this.startupError) {
      return {
        status: 'error',
        path: this.startupError.path,
        message: this.startupError.message,
      };
    }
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
    this.assetsByVault.set(path, []);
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

  async pickFiles(_options?: PickFilesOptions): Promise<string[]> {
    if (this.fileQueue.length === 0) {
      return [];
    }
    return this.fileQueue.shift() ?? [];
  }

  async onFileDrop(handler: (event: FileDropEvent) => void): Promise<() => void> {
    this.fileDropListeners.add(handler);
    return () => {
      this.fileDropListeners.delete(handler);
    };
  }

  async isCommandKeyPressed(): Promise<boolean> {
    return this.commandKeyPressed;
  }

  convertFileSrc(filePath: string): string {
    return `asset://localhost/${encodeURIComponent(filePath)}`;
  }

  resolveAssetUrl(relativePath: string): string {
    if (!this.activeVaultPath || !relativePath) {
      return '';
    }
    const cleanRoot = this.activeVaultPath.replace(/\/+$/, '');
    const cleanRelative = relativePath.replace(/^\/+/, '');
    return this.convertFileSrc(`${cleanRoot}/${cleanRelative}`);
  }

  async listThemes(): Promise<Theme[]> {
    const vaultPath = this.requireActiveVaultPath();
    const lessons = this.getVaultLessonsRef(vaultPath);
    const assets = this.getVaultAssetsRef(vaultPath);
    return [...this.getVaultThemesRef(vaultPath)]
      .sort((a, b) => a.sortOrder - b.sortOrder)
      .map((theme) => ({
        ...theme,
        lessonCount: lessons.filter((l) => l.themeIds.includes(theme.id)).length,
        assetCount: assets.filter((a) => a.themeIds.includes(theme.id)).length,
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
      icon: (input.icon ?? '').trim() || 'folder',
      color: (input.color ?? '').trim() || 'blue',
      sortOrder: maxOrder + 1,
      lessonCount: 0,
      assetCount: 0,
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
    existing.icon = (input.icon ?? '').trim() || 'folder';
    existing.color = (input.color ?? '').trim() || 'blue';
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

    // Preserve all Lessons and Assets, removing only the link to the deleted Theme
    for (const lesson of this.getVaultLessonsRef(vaultPath)) {
      lesson.themeIds = lesson.themeIds.filter((themeId) => themeId !== id);
    }
    for (const asset of this.getVaultAssetsRef(vaultPath)) {
      asset.themeIds = asset.themeIds.filter((themeId) => themeId !== id);
    }

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.themeCount = list.length;
    }
  }

  async listLessons(
    filter: NavSelection,
    tagId?: string | null,
    searchQuery?: string | null
  ): Promise<LessonSummary[]> {
    const vaultPath = this.requireActiveVaultPath();
    const lessons = this.getVaultLessonsRef(vaultPath);
    const normalizedSearch = searchQuery?.trim().toLowerCase() ?? '';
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
      if (tagId && !lesson.tags.some((tag) => tag.id === tagId)) {
        return false;
      }
      if (normalizedSearch.length > 0) {
        const linkedAssets = this.hydrateLessonAssets(vaultPath, lesson);
        const matchesTitle = lesson.title.toLowerCase().includes(normalizedSearch);
        const matchesAims = lesson.aimsMarkdown.toLowerCase().includes(normalizedSearch);
        const matchesProp = lesson.props.some((prop) =>
          prop.label.toLowerCase().includes(normalizedSearch)
        );
        const matchesTag = lesson.tags.some((tag) =>
          tag.name.toLowerCase().includes(normalizedSearch)
        );
        const matchesAsset = linkedAssets.some(
          (asset) =>
            asset.title.toLowerCase().includes(normalizedSearch) ||
            (asset.filename ?? '').toLowerCase().includes(normalizedSearch) ||
            asset.notesMarkdown.toLowerCase().includes(normalizedSearch)
        );
        return matchesTitle || matchesAims || matchesProp || matchesTag || matchesAsset;
      }
      return true;
    });

    return [...filtered]
      .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
      .map((l) => this.toLessonSummary(vaultPath, l));
  }

  async getLesson(id: string): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const found = this.getVaultLessonsRef(vaultPath).find((l) => l.id === id);
    if (!found) {
      throw new Error(`Lesson not found: ${id}`);
    }
    return this.toLessonDetail(vaultPath, found);
  }

  async createLesson(input: CreateLessonInput): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lessons = this.getVaultLessonsRef(vaultPath);
    const title = input.title.trim() || 'Untitled Lesson';
    const now = new Date().toISOString();
    const lesson: StoredLesson = {
      id: `lesson-${this.nextId++}`,
      title,
      aimsMarkdown: '',
      coverAssetId: null,
      themeIds: this.sortThemeIds(vaultPath, input.themeIds ?? []),
      tags: [],
      props: [],
      assetIds: [],
      createdAt: now,
      updatedAt: now,
    };
    lessons.push(lesson);

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.lessonCount = lessons.length;
    }

    return this.toLessonDetail(vaultPath, lesson);
  }

  async createLessonFromAssets(
    assetIds: string[],
    themeIds?: string[] | null
  ): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const uniqueAssetIds = Array.from(new Set(assetIds));
    if (uniqueAssetIds.length === 0) {
      throw new Error('Select at least one Asset to create a Lesson.');
    }

    const vaultAssets = this.getVaultAssetsRef(vaultPath);
    const selectedAssets: Asset[] = [];
    for (const id of uniqueAssetIds) {
      const found = vaultAssets.find((a) => a.id === id);
      if (!found) {
        throw new Error(`Asset not found: ${id}`);
      }
      selectedAssets.push(found);
    }

    let resolvedThemeIds: string[];
    if (themeIds !== undefined && themeIds !== null) {
      resolvedThemeIds = this.sortThemeIds(vaultPath, themeIds);
    } else {
      const firstThemes = this.sortThemeIds(vaultPath, selectedAssets[0].themeIds);
      resolvedThemeIds = firstThemes.filter((tid) =>
        selectedAssets.slice(1).every((asset) => asset.themeIds.includes(tid))
      );
    }

    const firstVisual = selectedAssets.find((a) => isVisualKind(a.kind));
    const tagMap = new Map<string, Tag>();
    for (const asset of selectedAssets) {
      for (const tag of asset.tags) {
        if (!tagMap.has(tag.id)) {
          tagMap.set(tag.id, { ...tag });
        }
      }
    }
    const unionTags = Array.from(tagMap.values()).sort((a, b) =>
      a.name.localeCompare(b.name, undefined, { sensitivity: 'base' })
    );

    const lessons = this.getVaultLessonsRef(vaultPath);
    const now = new Date().toISOString();
    const lesson: StoredLesson = {
      id: `lesson-${this.nextId++}`,
      title: 'Untitled Lesson',
      aimsMarkdown: '',
      coverAssetId: firstVisual ? firstVisual.id : null,
      themeIds: resolvedThemeIds,
      tags: unionTags,
      props: [],
      assetIds: uniqueAssetIds,
      createdAt: now,
      updatedAt: now,
    };
    lessons.push(lesson);

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.lessonCount = lessons.length;
    }

    return this.toLessonDetail(vaultPath, lesson);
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

    if (input.title != null) {
      const trimmed = input.title.trim();
      if (!trimmed) {
        throw new Error('Lesson title cannot be empty.');
      }
      lesson.title = trimmed;
    }
    if (input.aimsMarkdown != null) {
      lesson.aimsMarkdown = input.aimsMarkdown;
    }
    lesson.updatedAt = new Date().toISOString();

    return this.toLessonDetail(vaultPath, lesson);
  }

  async setLessonThemes(lessonId: string, themeIds: string[]): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }

    lesson.themeIds = this.sortThemeIds(vaultPath, themeIds);
    lesson.updatedAt = new Date().toISOString();
    return this.toLessonDetail(vaultPath, lesson);
  }

  async setLessonCoverAsset(lessonId: string, assetId: string | null): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }

    if (assetId !== null) {
      if (!lesson.assetIds.includes(assetId)) {
        throw new Error(`Asset not found: ${assetId}`);
      }
      const asset = this.getVaultAssetsRef(vaultPath).find((a) => a.id === assetId);
      if (!asset) {
        throw new Error(`Asset not found: ${assetId}`);
      }
      if (!isVisualKind(asset.kind)) {
        throw new Error('Only image and PDF Assets can be set as a Lesson cover.');
      }
    }

    lesson.coverAssetId = assetId;
    lesson.updatedAt = new Date().toISOString();
    return this.toLessonDetail(vaultPath, lesson);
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
    // Assets remain intact in assetsByVault; only orphan tags across Lessons + Assets are pruned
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
    return this.toLessonDetail(vaultPath, lesson);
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
    return this.toLessonDetail(vaultPath, lesson);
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

  async listAssets(options: ListAssetsOptions): Promise<Asset[]> {
    const vaultPath = this.requireActiveVaultPath();
    const hydrated = this.getVaultAssetsRef(vaultPath).map((a) =>
      this.hydrateAsset(vaultPath, a)
    );
    const normalizedSearch = options.searchQuery?.trim().toLowerCase() ?? '';
    const filterTagIds = options.tagIds ?? [];

    const filter = options.filter ?? { kind: 'all' };
    const filtered = hydrated.filter((asset) => {
      const matchesNav =
        filter.kind === 'all'
          ? true
          : filter.kind === 'unassigned'
            ? asset.themeIds.length === 0
            : asset.themeIds.includes(filter.themeId);
      if (!matchesNav) {
        return false;
      }
      for (const tid of filterTagIds) {
        if (!asset.tags.some((t) => t.id === tid)) {
          return false;
        }
      }
      if (options.kind && asset.kind !== options.kind) {
        return false;
      }
      if (options.unusedOnly && asset.lessonIds.length > 0) {
        return false;
      }
      if (normalizedSearch.length > 0) {
        const matchesTitle = asset.title.toLowerCase().includes(normalizedSearch);
        const matchesFilename = (asset.filename ?? '').toLowerCase().includes(normalizedSearch);
        const matchesNotes = asset.notesMarkdown.toLowerCase().includes(normalizedSearch);
        const matchesTag = asset.tags.some((t) =>
          t.name.toLowerCase().includes(normalizedSearch)
        );
        return matchesTitle || matchesFilename || matchesNotes || matchesTag;
      }
      return true;
    });

    return filtered.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
  }

  private upsertTag(vaultPath: string, rawName: string, now: string): Tag {
    const trimmed = rawName.trim();
    if (!trimmed) {
      throw new Error('Tag name cannot be empty.');
    }
    const tags = this.getVaultTagsRef(vaultPath);
    const existing = tags.find((t) => t.name.toLowerCase() === trimmed.toLowerCase());
    if (existing) {
      return existing;
    }
    const created: Tag = {
      id: `tag-${this.nextId++}`,
      name: trimmed,
      createdAt: now,
    };
    tags.push(created);
    return created;
  }

  async createTextAsset(input: CreateTextAssetInput): Promise<Asset> {
    const vaultPath = this.requireActiveVaultPath();
    const title = input.title.trim();
    if (!title) {
      throw new Error('Asset title cannot be empty.');
    }

    const now = new Date().toISOString();
    let targetLesson: StoredLesson | undefined;
    if (input.lessonId) {
      targetLesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === input.lessonId);
      if (!targetLesson) {
        throw new Error(`Lesson not found: ${input.lessonId}`);
      }
    }
    const resolvedThemes =
      input.themeIds != null
        ? [...input.themeIds]
        : targetLesson
          ? [...targetLesson.themeIds]
          : [];

    const assetTags: Tag[] = [];
    for (const rawTag of input.tagNames ?? []) {
      const trimmed = rawTag.trim();
      if (!trimmed) {
        continue;
      }
      const tag = this.upsertTag(vaultPath, trimmed, now);
      if (!assetTags.some((t) => t.id === tag.id)) {
        assetTags.push({ ...tag });
      }
    }
    assetTags.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));

    const assetId = `asset-${this.nextId++}`;
    const asset: Asset = {
      id: assetId,
      title,
      notesMarkdown: input.notesMarkdown ?? '',
      filename: null,
      relativePath: null,
      mimeType: 'text/markdown',
      kind: 'text',
      sizeBytes: 0,
      isMissing: false,
      themeIds: this.sortThemeIds(vaultPath, resolvedThemes),
      tags: assetTags,
      lessonIds: targetLesson ? [targetLesson.id] : [],
      createdAt: now,
      updatedAt: now,
    };

    const vaultAssets = this.getVaultAssetsRef(vaultPath);
    vaultAssets.push(asset);
    if (targetLesson) {
      targetLesson.assetIds.push(assetId);
      targetLesson.updatedAt = now;
    }

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.assetCount = vaultAssets.length;
    }

    return this.hydrateAsset(vaultPath, asset);
  }

  async updateAsset(input: UpdateAssetInput): Promise<Asset> {
    const vaultPath = this.requireActiveVaultPath();
    const asset = this.getVaultAssetsRef(vaultPath).find((a) => a.id === input.id);
    if (!asset) {
      throw new Error(`Asset not found: ${input.id}`);
    }

    if (input.title != null) {
      const trimmed = input.title.trim();
      if (!trimmed) {
        throw new Error('Asset title cannot be empty.');
      }
      asset.title = trimmed;
    }
    if (input.notesMarkdown != null) {
      asset.notesMarkdown = input.notesMarkdown;
    }
    asset.updatedAt = new Date().toISOString();

    return this.hydrateAsset(vaultPath, asset);
  }

  async setAssetThemes(assetId: string, themeIds: string[]): Promise<Asset> {
    const vaultPath = this.requireActiveVaultPath();
    const asset = this.getVaultAssetsRef(vaultPath).find((a) => a.id === assetId);
    if (!asset) {
      throw new Error(`Asset not found: ${assetId}`);
    }

    asset.themeIds = this.sortThemeIds(vaultPath, themeIds);
    asset.updatedAt = new Date().toISOString();
    return this.hydrateAsset(vaultPath, asset);
  }

  async attachTagToAsset(assetId: string, name: string): Promise<Asset> {
    const vaultPath = this.requireActiveVaultPath();
    const asset = this.getVaultAssetsRef(vaultPath).find((a) => a.id === assetId);
    if (!asset) {
      throw new Error(`Asset not found: ${assetId}`);
    }

    const now = new Date().toISOString();
    const tag = this.upsertTag(vaultPath, name, now);
    if (!asset.tags.some((t) => t.id === tag.id)) {
      asset.tags = [...asset.tags, { ...tag }].sort((a, b) =>
        a.name.toLowerCase().localeCompare(b.name.toLowerCase())
      );
    }
    asset.updatedAt = now;
    return this.hydrateAsset(vaultPath, asset);
  }

  async detachTagFromAsset(assetId: string, tagId: string): Promise<Asset> {
    const vaultPath = this.requireActiveVaultPath();
    const asset = this.getVaultAssetsRef(vaultPath).find((a) => a.id === assetId);
    if (!asset) {
      throw new Error(`Asset not found: ${assetId}`);
    }

    asset.tags = asset.tags.filter((t) => t.id !== tagId);
    asset.updatedAt = new Date().toISOString();
    this.pruneOrphanedTags(vaultPath);
    return this.hydrateAsset(vaultPath, asset);
  }

  async listAssetLessons(assetId: string): Promise<LessonSummary[]> {
    const vaultPath = this.requireActiveVaultPath();
    const asset = this.getVaultAssetsRef(vaultPath).find((a) => a.id === assetId);
    if (!asset) {
      throw new Error(`Asset not found: ${assetId}`);
    }

    return this.getVaultLessonsRef(vaultPath)
      .filter((l) => l.assetIds.includes(assetId))
      .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
      .map((l) => this.toLessonSummary(vaultPath, l));
  }

  async listScopedAssetTags(filter: NavSelection): Promise<Tag[]> {
    const vaultPath = this.requireActiveVaultPath();
    const assets = this.getVaultAssetsRef(vaultPath);
    const tagMap = new Map<string, Tag>();

    for (const asset of assets) {
      const matchesNav =
        filter.kind === 'all'
          ? true
          : filter.kind === 'unassigned'
            ? asset.themeIds.length === 0
            : asset.themeIds.includes(filter.themeId);
      if (!matchesNav) {
        continue;
      }
      for (const tag of asset.tags) {
        if (!tagMap.has(tag.id)) {
          tagMap.set(tag.id, { ...tag });
        }
      }
    }

    return Array.from(tagMap.values()).sort((a, b) =>
      a.name.localeCompare(b.name, undefined, { sensitivity: 'base' })
    );
  }

  async importAssets(lessonId: string, sourcePaths: string[]): Promise<ImportAssetsResult> {
    return this.importFileAssets({
      lessonId,
      sourcePaths,
      moveOriginals: false,
    });
  }

  async importFileAssets(input: ImportFileAssetsInput): Promise<ImportAssetsResult> {
    const vaultPath = this.requireActiveVaultPath();
    if (this.importAssetsError) {
      throw new Error(this.importAssetsError);
    }

    const lesson = input.lessonId
      ? this.getVaultLessonsRef(vaultPath).find((l) => l.id === input.lessonId)
      : null;
    if (input.lessonId && !lesson) {
      throw new Error(`Lesson not found: ${input.lessonId}`);
    }

    if (input.sourcePaths.length === 0) {
      return {
        assets: [],
        verifiedOriginalPaths: [],
        trashedOriginalCount: 0,
      };
    }

    const vaultAssets = this.getVaultAssetsRef(vaultPath);
    const existingNames = new Set(
      lesson
        ? this.hydrateLessonAssets(vaultPath, lesson)
            .map((a) => a.filename?.toLowerCase())
            .filter((n): n is string => Boolean(n))
        : []
    );

    const mergedThemeIds = this.sortThemeIds(vaultPath, [
      ...(input.themeIds ?? []),
      ...(lesson ? lesson.themeIds : []),
    ]);

    const now = new Date().toISOString();
    const tags = this.getVaultTagsRef(vaultPath);
    const resolvedTags: Tag[] = [];
    for (const rawName of input.tagNames ?? []) {
      const trimmed = rawName.trim();
      if (!trimmed) {
        continue;
      }
      let tag = tags.find((t) => t.name.toLowerCase() === trimmed.toLowerCase());
      if (!tag) {
        tag = {
          id: `tag-${this.nextId++}`,
          name: trimmed,
          createdAt: now,
        };
        tags.push(tag);
      }
      if (!resolvedTags.some((t) => t.id === tag.id)) {
        resolvedTags.push({ ...tag });
      }
    }
    resolvedTags.sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));

    const created: Asset[] = [];
    const externalOriginals: string[] = [];
    const seenExternalOriginals = new Set<string>();

    for (const sourcePath of input.sourcePaths) {
      const originalName = basename(sourcePath);
      const finalFilename = lesson
        ? resolveUniqueFilename(existingNames, originalName)
        : originalName;
      const { mimeType, kind } = detectMimeAndKind(finalFilename);
      const sizeBytes = this.sourceFileSizes.get(sourcePath) ?? 4096;
      const assetId = `asset-${this.nextId++}`;

      const asset: Asset = {
        id: assetId,
        title: finalFilename,
        notesMarkdown: '',
        filename: finalFilename,
        relativePath: `assets/${assetId}/${finalFilename}`,
        mimeType,
        kind,
        sizeBytes,
        isMissing: false,
        themeIds: [...mergedThemeIds],
        tags: resolvedTags.map((t) => ({ ...t })),
        lessonIds: lesson ? [lesson.id] : [],
        createdAt: now,
        updatedAt: now,
      };
      vaultAssets.push(asset);
      if (lesson) {
        lesson.assetIds.push(assetId);
      }
      created.push(this.hydrateAsset(vaultPath, asset));

      if (!sourcePath.startsWith(vaultPath) && !seenExternalOriginals.has(sourcePath)) {
        seenExternalOriginals.add(sourcePath);
        externalOriginals.push(sourcePath);
      }
    }

    if (lesson) {
      lesson.updatedAt = now;
    }
    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.assetCount = vaultAssets.length;
    }

    if (input.moveOriginals) {
      for (const path of externalOriginals) {
        this.trashedOriginalPaths.push(path);
      }
      return {
        assets: created,
        verifiedOriginalPaths: [],
        trashedOriginalCount: externalOriginals.length,
      };
    }

    for (const path of externalOriginals) {
      this.verifiedOriginalPaths.add(path);
    }

    return {
      assets: created,
      verifiedOriginalPaths: externalOriginals,
      trashedOriginalCount: 0,
    };
  }

  async linkAssetsToLesson(lessonId: string, assetIds: string[]): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }

    const uniqueAssetIds = Array.from(new Set(assetIds));
    if (uniqueAssetIds.length === 0) {
      return this.toLessonDetail(vaultPath, lesson);
    }

    const vaultAssets = this.getVaultAssetsRef(vaultPath);
    const selectedAssets: Asset[] = [];
    for (const id of uniqueAssetIds) {
      const found = vaultAssets.find((a) => a.id === id);
      if (!found) {
        throw new Error(`Asset not found: ${id}`);
      }
      selectedAssets.push(found);
    }

    const existingCover = resolveCoverAsset(
      this.hydrateLessonAssets(vaultPath, lesson),
      lesson.coverAssetId
    );
    let linkedAny = false;
    for (const id of uniqueAssetIds) {
      if (!lesson.assetIds.includes(id)) {
        lesson.assetIds.push(id);
        linkedAny = true;
      }
    }
    if (!existingCover) {
      const firstVisual = selectedAssets.find((a) => isVisualKind(a.kind));
      if (firstVisual) {
        lesson.coverAssetId = firstVisual.id;
        linkedAny = true;
      }
    }
    if (linkedAny) {
      lesson.updatedAt = new Date().toISOString();
    }

    return this.toLessonDetail(vaultPath, lesson);
  }

  async bulkAddAssetTags(assetIds: string[], tagNames: string[]): Promise<Asset[]> {
    const vaultPath = this.requireActiveVaultPath();
    const uniqueAssetIds = Array.from(new Set(assetIds));
    if (uniqueAssetIds.length === 0) {
      return [];
    }

    const normalizedNames: string[] = [];
    for (const raw of tagNames) {
      const trimmed = raw.trim();
      if (!trimmed) {
        continue;
      }
      if (!normalizedNames.some((n) => n.toLowerCase() === trimmed.toLowerCase())) {
        normalizedNames.push(trimmed);
      }
    }
    if (normalizedNames.length === 0) {
      throw new Error('Provide at least one Tag name.');
    }

    const vaultAssets = this.getVaultAssetsRef(vaultPath);
    const targets: Asset[] = [];
    for (const id of uniqueAssetIds) {
      const found = vaultAssets.find((a) => a.id === id);
      if (!found) {
        throw new Error(`Asset not found: ${id}`);
      }
      targets.push(found);
    }

    const vaultTags = this.getVaultTagsRef(vaultPath);
    const now = new Date().toISOString();
    const resolvedTags: Tag[] = [];
    for (const name of normalizedNames) {
      let existing = vaultTags.find((t) => t.name.toLowerCase() === name.toLowerCase());
      if (!existing) {
        existing = {
          id: `tag-${this.nextId++}`,
          name,
          createdAt: now,
        };
        vaultTags.push(existing);
      }
      resolvedTags.push(existing);
    }

    for (const asset of targets) {
      for (const tag of resolvedTags) {
        if (!asset.tags.some((t) => t.id === tag.id)) {
          asset.tags.push({ ...tag });
        }
      }
      asset.tags.sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
      asset.updatedAt = now;
    }

    return targets.map((asset) => this.hydrateAsset(vaultPath, asset));
  }

  async bulkAddAssetThemes(assetIds: string[], themeIds: string[]): Promise<Asset[]> {
    const vaultPath = this.requireActiveVaultPath();
    const uniqueAssetIds = Array.from(new Set(assetIds));
    if (uniqueAssetIds.length === 0) {
      return [];
    }

    const uniqueThemeIds = Array.from(new Set(themeIds));
    if (uniqueThemeIds.length === 0) {
      throw new Error('Select at least one Theme.');
    }

    const vaultAssets = this.getVaultAssetsRef(vaultPath);
    const targets: Asset[] = [];
    for (const id of uniqueAssetIds) {
      const found = vaultAssets.find((a) => a.id === id);
      if (!found) {
        throw new Error(`Asset not found: ${id}`);
      }
      targets.push(found);
    }

    const now = new Date().toISOString();
    for (const asset of targets) {
      asset.themeIds = this.sortThemeIds(vaultPath, [...asset.themeIds, ...uniqueThemeIds]);
      asset.updatedAt = now;
    }

    return targets.map((asset) => this.hydrateAsset(vaultPath, asset));
  }

  async unlinkAssetFromLesson(lessonId: string, assetId: string): Promise<LessonDetail> {
    const vaultPath = this.requireActiveVaultPath();
    const lesson = this.getVaultLessonsRef(vaultPath).find((l) => l.id === lessonId);
    if (!lesson) {
      throw new Error(`Lesson not found: ${lessonId}`);
    }

    lesson.assetIds = lesson.assetIds.filter((id) => id !== assetId);
    if (lesson.coverAssetId === assetId) {
      lesson.coverAssetId = null;
    }
    lesson.updatedAt = new Date().toISOString();

    return this.toLessonDetail(vaultPath, lesson);
  }

  async trashOriginalFiles(paths: string[]): Promise<number> {
    this.requireActiveVaultPath();
    let count = 0;
    for (const path of paths) {
      if (!this.verifiedOriginalPaths.has(path)) {
        throw new Error(`Path is not a verified imported original: ${path}`);
      }
      this.verifiedOriginalPaths.delete(path);
      this.trashedOriginalPaths.push(path);
      count += 1;
    }
    return count;
  }

  async deleteAsset(assetId: string): Promise<void> {
    const vaultPath = this.requireActiveVaultPath();
    const assets = this.getVaultAssetsRef(vaultPath);
    const idx = assets.findIndex((a) => a.id === assetId);
    if (idx === -1) {
      throw new Error(`Asset not found: ${assetId}`);
    }
    const [removed] = assets.splice(idx, 1);
    if (removed.kind !== 'text' && !removed.isMissing) {
      this.trashedAssetIds.push(assetId);
    }

    const now = new Date().toISOString();
    for (const lesson of this.getVaultLessonsRef(vaultPath)) {
      if (lesson.assetIds.includes(assetId)) {
        lesson.assetIds = lesson.assetIds.filter((id) => id !== assetId);
        if (lesson.coverAssetId === assetId) {
          lesson.coverAssetId = null;
        }
        lesson.updatedAt = now;
      }
    }

    this.pruneOrphanedTags(vaultPath);

    const vault = this.vaults.get(vaultPath);
    if (vault) {
      vault.assetCount = assets.length;
    }
  }

  async openAssetInDefaultApp(assetId: string): Promise<void> {
    const vaultPath = this.requireActiveVaultPath();
    const asset = this.getVaultAssetsRef(vaultPath).find((a) => a.id === assetId);
    if (!asset) {
      throw new Error(`Asset not found: ${assetId}`);
    }
    if (asset.isMissing || !asset.relativePath) {
      throw new Error(`Asset file is missing from disk: ${asset.relativePath ?? asset.title}`);
    }
    this.openedAssetIds.push(assetId);
  }

  async revealAssetInFinder(assetId: string): Promise<void> {
    const vaultPath = this.requireActiveVaultPath();
    const asset = this.getVaultAssetsRef(vaultPath).find((a) => a.id === assetId);
    if (!asset) {
      throw new Error(`Asset not found: ${assetId}`);
    }
    if (asset.isMissing || !asset.relativePath) {
      throw new Error(`Asset file is missing from disk: ${asset.relativePath ?? asset.title}`);
    }
    this.revealedAssetIds.push(assetId);
  }

  async estimateBundleSize(lessonIds: string[]): Promise<BundleSizeEstimate> {
    const vaultPath = this.requireActiveVaultPath();
    const lessons = this.getVaultLessonsRef(vaultPath);
    const seen = new Set<string>();
    let totalBytes = 0;
    let assetCount = 0;
    const missingAssets: MissingAssetWarning[] = [];
    let includedLessons = 0;

    for (const lessonId of lessonIds) {
      if (seen.has(lessonId)) {
        continue;
      }
      seen.add(lessonId);
      const lesson = lessons.find((l) => l.id === lessonId);
      if (!lesson) {
        throw new Error(`Lesson not found: ${lessonId}`);
      }
      includedLessons += 1;
      totalBytes += 1024;
      const textEncoder = new TextEncoder();
      const assets = this.hydrateLessonAssets(vaultPath, lesson);
      for (const asset of assets) {
        if (asset.kind === 'text') {
          const contentBytes =
            textEncoder.encode(asset.title).length +
            textEncoder.encode(asset.notesMarkdown).length;
          totalBytes += Math.max(256, contentBytes);
          continue;
        }
        if (asset.notesMarkdown.trim().length > 0) {
          totalBytes += textEncoder.encode(asset.notesMarkdown).length;
        }
        if (asset.isMissing) {
          missingAssets.push({
            lessonId: lesson.id,
            lessonTitle: lesson.title,
            assetId: asset.id,
            filename: asset.filename ?? asset.title,
          });
        } else {
          totalBytes += Math.max(0, asset.sizeBytes);
          assetCount += 1;
        }
      }
    }

    if (includedLessons > 0) {
      totalBytes += 512;
    }

    return {
      totalBytes,
      assetCount,
      missingAssets,
    };
  }

  async exportBundleZip(lessonIds: string[]): Promise<BundleExportResult> {
    if (this.bundleExportError) {
      throw new Error(this.bundleExportError);
    }
    if (lessonIds.length === 0) {
      throw new Error('Cannot export an empty Bundle');
    }

    const estimate = await this.estimateBundleSize(lessonIds);
    const uniqueIds = Array.from(new Set(lessonIds));
    this.exportedBundleCalls.push(uniqueIds);
    this.exportSequence += 1;

    const dateStr = '2026-11-30';
    const zipFilename =
      this.exportSequence === 1
        ? `Week_Prep_${dateStr}.zip`
        : `Week_Prep_${dateStr}-${this.exportSequence}.zip`;

    return {
      zipPath: `/Users/teacher/Downloads/${zipFilename}`,
      zipFilename,
      totalBytes: estimate.totalBytes,
      lessonCount: uniqueIds.length,
      assetCount: estimate.assetCount,
      missingAssets: estimate.missingAssets,
    };
  }
}
