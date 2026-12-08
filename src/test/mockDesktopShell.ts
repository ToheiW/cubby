import {
  joinVaultPath,
  type DesktopShellAdapter,
  type PickFilesOptions,
  type PickFolderOptions,
  type QuickLookMode,
  type ShareAnchorRect,
  type ShareOutcome,
  type ThumbnailBucket,
} from '$lib/adapter/desktopShell';
import type { DockFilesDroppedEvent, FileDropEvent } from '$lib/types';

export type OfficeThumbnailResolver = (
  assetId: string,
  bucket: ThumbnailBucket
) => string | null | Promise<string | null>;

export interface OfficeThumbnailCall {
  assetId: string;
  bucket: ThumbnailBucket;
}

export interface QuickLookCall {
  assetId: string;
  mode: QuickLookMode;
}

export type InboxOfficeThumbnailResolver = (
  relativePath: string,
  bucket: ThumbnailBucket
) => string | null | Promise<string | null>;

export interface InboxOfficeThumbnailCall {
  relativePath: string;
  bucket: ThumbnailBucket;
}

export interface InboxQuickLookCall {
  relativePath: string;
  mode: QuickLookMode;
}

export interface ShareAssetCall {
  assetId: string;
  anchor: ShareAnchorRect;
}

export interface ShareAssetGroupCall {
  groupId: string;
  anchor: ShareAnchorRect;
}

export interface MockDesktopShellOptions {
  folderResponses?: Array<string | null>;
  fileResponses?: string[][];
  commandKeyPressed?: boolean;
  officeThumbnailUrls?: Record<
    string,
    string | null | Partial<Record<ThumbnailBucket, string | null>>
  >;
  officeThumbnailResolver?: OfficeThumbnailResolver;
  inboxOfficeThumbnailUrls?: Record<
    string,
    string | null | Partial<Record<ThumbnailBucket, string | null>>
  >;
  inboxOfficeThumbnailResolver?: InboxOfficeThumbnailResolver;
  pendingDockDrops?: string[];
}

/**
 * Pure OS side-effect mock for `DesktopShellAdapter` (ADR-0004).
 * Holds zero Vault or domain state — only queued dialog replies, drag-drop listeners,
 * modifier key state, Office thumbnail responses, and recorded open/reveal calls.
 */
export class MockDesktopShellAdapter implements DesktopShellAdapter {
  private readonly folderQueue: Array<string | null>;
  private readonly fileQueue: string[][];
  private readonly dropHandlers = new Set<(event: FileDropEvent) => void>();
  private readonly inboxChangedHandlers = new Set<() => void>();
  private readonly vaultChangedHandlers = new Set<() => void>();
  private readonly dockDropHandlers = new Set<(event: DockFilesDroppedEvent) => void>();
  private readonly pendingDockDrops: string[];
  private readonly openedAssetIds: string[] = [];
  private readonly revealedAssetIds: string[] = [];
  private readonly copiedAssetIds: string[] = [];
  private readonly sharedAssetCalls: ShareAssetCall[] = [];
  private readonly copiedAssetGroupIds: string[] = [];
  private readonly sharedAssetGroupCalls: ShareAssetGroupCall[] = [];
  private readonly shareOutcomes = new Map<string, ShareOutcome>();
  private readonly shareErrors = new Map<string, string>();
  private defaultShareError: string | null = null;
  private readonly revealedPaths: string[] = [];
  private openInboxFolderCount = 0;
  private readonly openedInboxPaths: string[] = [];
  private readonly revealedInboxPaths: string[] = [];
  private readonly quickLookCalls: QuickLookCall[] = [];
  private quickLookCloseCount = 0;
  private readonly officeThumbnailCalls: OfficeThumbnailCall[] = [];
  private readonly officeThumbnailUrls = new Map<string, string | null>();
  private readonly officeThumbnailErrors = new Map<string, string>();
  private officeThumbnailResolver: OfficeThumbnailResolver | null;
  private readonly inboxOfficeThumbnailCalls: InboxOfficeThumbnailCall[] = [];
  private readonly inboxOfficeThumbnailUrls = new Map<string, string | null>();
  private readonly inboxOfficeThumbnailErrors = new Map<string, string>();
  private inboxOfficeThumbnailResolver: InboxOfficeThumbnailResolver | null;
  private readonly inboxQuickLookCalls: InboxQuickLookCall[] = [];
  private revealPathError: string | null = null;
  private commandKeyPressed: boolean;

  constructor(options: MockDesktopShellOptions = {}) {
    this.folderQueue = [...(options.folderResponses ?? [])];
    this.fileQueue = (options.fileResponses ?? []).map((batch) => [...batch]);
    this.pendingDockDrops = [...(options.pendingDockDrops ?? [])];
    this.commandKeyPressed = options.commandKeyPressed ?? false;
    this.officeThumbnailResolver = options.officeThumbnailResolver ?? null;
    this.inboxOfficeThumbnailResolver = options.inboxOfficeThumbnailResolver ?? null;

    if (options.officeThumbnailUrls) {
      for (const [assetId, value] of Object.entries(options.officeThumbnailUrls)) {
        if (value === null || typeof value === 'string') {
          this.setOfficeThumbnailUrl(assetId, value);
        } else {
          if ('thumbnail' in value) {
            this.setOfficeThumbnailUrl(assetId, value.thumbnail ?? null, 'thumbnail');
          }
          if ('inspector' in value) {
            this.setOfficeThumbnailUrl(assetId, value.inspector ?? null, 'inspector');
          }
        }
      }
    }

    if (options.inboxOfficeThumbnailUrls) {
      for (const [relativePath, value] of Object.entries(options.inboxOfficeThumbnailUrls)) {
        if (value === null || typeof value === 'string') {
          this.setInboxOfficeThumbnailUrl(relativePath, value);
        } else {
          if ('thumbnail' in value) {
            this.setInboxOfficeThumbnailUrl(relativePath, value.thumbnail ?? null, 'thumbnail');
          }
          if ('inspector' in value) {
            this.setInboxOfficeThumbnailUrl(relativePath, value.inspector ?? null, 'inspector');
          }
        }
      }
    }
  }

  private static thumbKey(assetId: string, bucket?: ThumbnailBucket): string {
    return bucket ? `${assetId}::${bucket}` : assetId;
  }

  queueFolderResponse(...paths: Array<string | null>): void {
    this.folderQueue.push(...paths);
  }

  queueFileResponse(...batches: string[][]): void {
    for (const batch of batches) {
      this.fileQueue.push([...batch]);
    }
  }

  emitFileDrop(event: FileDropEvent): void {
    for (const handler of this.dropHandlers) {
      handler(event);
    }
  }

  emitInboxChanged(): void {
    for (const handler of this.inboxChangedHandlers) {
      handler();
    }
  }

  emitVaultChanged(): void {
    for (const handler of this.vaultChangedHandlers) {
      handler();
    }
  }

  queuePendingDockDrops(...paths: string[]): void {
    this.pendingDockDrops.push(...paths);
  }

  emitDockFilesDropped(event: DockFilesDroppedEvent): void {
    for (const handler of this.dockDropHandlers) {
      handler(event);
    }
  }

  setCommandKeyPressed(pressed: boolean): void {
    this.commandKeyPressed = pressed;
  }

  setOfficeThumbnailUrl(assetId: string, url: string | null, bucket?: ThumbnailBucket): void {
    const key = MockDesktopShellAdapter.thumbKey(assetId, bucket);
    this.officeThumbnailErrors.delete(key);
    this.officeThumbnailUrls.set(key, url);
  }

  setOfficeThumbnailError(assetId: string, error: string | null, bucket?: ThumbnailBucket): void {
    const key = MockDesktopShellAdapter.thumbKey(assetId, bucket);
    if (error === null) {
      this.officeThumbnailErrors.delete(key);
    } else {
      this.officeThumbnailErrors.set(key, error);
    }
  }

  setOfficeThumbnailResolver(resolver: OfficeThumbnailResolver | null): void {
    this.officeThumbnailResolver = resolver;
  }

  getOfficeThumbnailCalls(): OfficeThumbnailCall[] {
    return this.officeThumbnailCalls.map((call) => ({ ...call }));
  }

  setInboxOfficeThumbnailUrl(
    relativePath: string,
    url: string | null,
    bucket?: ThumbnailBucket
  ): void {
    const key = MockDesktopShellAdapter.thumbKey(relativePath, bucket);
    this.inboxOfficeThumbnailErrors.delete(key);
    this.inboxOfficeThumbnailUrls.set(key, url);
  }

  setInboxOfficeThumbnailError(
    relativePath: string,
    error: string | null,
    bucket?: ThumbnailBucket
  ): void {
    const key = MockDesktopShellAdapter.thumbKey(relativePath, bucket);
    if (error === null) {
      this.inboxOfficeThumbnailErrors.delete(key);
    } else {
      this.inboxOfficeThumbnailErrors.set(key, error);
    }
  }

  setInboxOfficeThumbnailResolver(resolver: InboxOfficeThumbnailResolver | null): void {
    this.inboxOfficeThumbnailResolver = resolver;
  }

  getInboxOfficeThumbnailCalls(): InboxOfficeThumbnailCall[] {
    return this.inboxOfficeThumbnailCalls.map((call) => ({ ...call }));
  }

  getInboxQuickLookCalls(): InboxQuickLookCall[] {
    return this.inboxQuickLookCalls.map((call) => ({ ...call }));
  }

  getInboxQuickLookOpenedPaths(): string[] {
    return this.inboxQuickLookCalls.map((call) => call.relativePath);
  }

  getOpenedAssetIds(): string[] {
    return [...this.openedAssetIds];
  }

  getRevealedAssetIds(): string[] {
    return [...this.revealedAssetIds];
  }

  getCopiedAssetIds(): string[] {
    return [...this.copiedAssetIds];
  }

  getSharedAssetCalls(): ShareAssetCall[] {
    return this.sharedAssetCalls.map((call) => ({ assetId: call.assetId, anchor: { ...call.anchor } }));
  }

  getCopiedAssetGroupIds(): string[] {
    return [...this.copiedAssetGroupIds];
  }

  getSharedAssetGroupCalls(): ShareAssetGroupCall[] {
    return this.sharedAssetGroupCalls.map((call) => ({
      groupId: call.groupId,
      anchor: { ...call.anchor },
    }));
  }

  setShareOutcome(id: string, outcome: ShareOutcome | null): void {
    if (outcome === null) {
      this.shareOutcomes.delete(id);
    } else {
      this.shareOutcomes.set(id, outcome);
    }
  }

  setShareError(id: string, error: string | null): void {
    if (error === null) {
      this.shareErrors.delete(id);
    } else {
      this.shareErrors.set(id, error);
    }
  }

  setDefaultShareError(error: string | null): void {
    this.defaultShareError = error;
  }

  getRevealedPaths(): string[] {
    return [...this.revealedPaths];
  }

  getOpenInboxFolderCount(): number {
    return this.openInboxFolderCount;
  }

  getOpenedInboxPaths(): string[] {
    return [...this.openedInboxPaths];
  }

  getRevealedInboxPaths(): string[] {
    return [...this.revealedInboxPaths];
  }

  getQuickLookCalls(): QuickLookCall[] {
    return this.quickLookCalls.map((call) => ({ ...call }));
  }

  getQuickLookOpenedAssetIds(): string[] {
    return this.quickLookCalls.map((call) => call.assetId);
  }

  getQuickLookCloseCount(): number {
    return this.quickLookCloseCount;
  }

  setRevealPathError(error: string | null): void {
    this.revealPathError = error;
  }

  clearRecordedActions(): void {
    this.openedAssetIds.length = 0;
    this.revealedAssetIds.length = 0;
    this.copiedAssetIds.length = 0;
    this.sharedAssetCalls.length = 0;
    this.copiedAssetGroupIds.length = 0;
    this.sharedAssetGroupCalls.length = 0;
    this.revealedPaths.length = 0;
    this.openInboxFolderCount = 0;
    this.openedInboxPaths.length = 0;
    this.revealedInboxPaths.length = 0;
    this.quickLookCalls.length = 0;
    this.quickLookCloseCount = 0;
    this.officeThumbnailCalls.length = 0;
    this.inboxOfficeThumbnailCalls.length = 0;
    this.inboxQuickLookCalls.length = 0;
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
    return [...(this.fileQueue.shift() ?? [])];
  }

  async onFileDrop(handler: (event: FileDropEvent) => void): Promise<() => void> {
    this.dropHandlers.add(handler);
    return () => {
      this.dropHandlers.delete(handler);
    };
  }

  async isCommandKeyPressed(): Promise<boolean> {
    return this.commandKeyPressed;
  }

  convertFileSrc(filePath: string): string {
    return `asset://localhost/${encodeURIComponent(filePath)}`;
  }

  resolveAssetUrl(vaultRoot: string, relativePath: string): string {
    if (!vaultRoot || !relativePath) {
      return '';
    }
    return this.convertFileSrc(joinVaultPath(vaultRoot, relativePath));
  }

  async getOfficeThumbnailUrl(assetId: string, bucket: ThumbnailBucket): Promise<string | null> {
    this.officeThumbnailCalls.push({ assetId, bucket });

    const bucketKey = MockDesktopShellAdapter.thumbKey(assetId, bucket);
    const assetKey = MockDesktopShellAdapter.thumbKey(assetId);

    const bucketErr = this.officeThumbnailErrors.get(bucketKey);
    if (bucketErr !== undefined) {
      throw new Error(bucketErr);
    }
    const assetErr = this.officeThumbnailErrors.get(assetKey);
    if (assetErr !== undefined) {
      throw new Error(assetErr);
    }

    if (this.officeThumbnailUrls.has(bucketKey)) {
      return this.officeThumbnailUrls.get(bucketKey) ?? null;
    }
    if (this.officeThumbnailUrls.has(assetKey)) {
      return this.officeThumbnailUrls.get(assetKey) ?? null;
    }

    if (this.officeThumbnailResolver) {
      return await this.officeThumbnailResolver(assetId, bucket);
    }

    return null;
  }

  async openAssetQuickLook(assetId: string, mode: QuickLookMode = 'open'): Promise<void> {
    this.quickLookCalls.push({ assetId, mode });
  }

  async closeAssetQuickLook(): Promise<void> {
    this.quickLookCloseCount += 1;
  }

  async openAssetInDefaultApp(assetId: string): Promise<void> {
    this.openedAssetIds.push(assetId);
  }

  async revealAssetInFinder(assetId: string): Promise<void> {
    this.revealedAssetIds.push(assetId);
  }

  private resolveMockShareOutcome(id: string): ShareOutcome {
    const err = this.shareErrors.get(id) ?? this.defaultShareError;
    if (err !== null) {
      throw new Error(err);
    }
    return (
      this.shareOutcomes.get(id) ?? {
        kind: 'files',
        itemCount: 1,
        skippedTextCount: 0,
        skippedMissingCount: 0,
      }
    );
  }

  async copyAssetToClipboard(assetId: string): Promise<ShareOutcome> {
    this.copiedAssetIds.push(assetId);
    return this.resolveMockShareOutcome(assetId);
  }

  async shareAsset(assetId: string, anchor: ShareAnchorRect): Promise<ShareOutcome> {
    this.sharedAssetCalls.push({ assetId, anchor: { ...anchor } });
    return this.resolveMockShareOutcome(assetId);
  }

  async copyAssetGroupToClipboard(groupId: string): Promise<ShareOutcome> {
    this.copiedAssetGroupIds.push(groupId);
    return this.resolveMockShareOutcome(groupId);
  }

  async shareAssetGroup(groupId: string, anchor: ShareAnchorRect): Promise<ShareOutcome> {
    this.sharedAssetGroupCalls.push({ groupId, anchor: { ...anchor } });
    return this.resolveMockShareOutcome(groupId);
  }

  async revealPathInFinder(filePath: string): Promise<void> {
    if (this.revealPathError !== null) {
      throw new Error(this.revealPathError);
    }
    this.revealedPaths.push(filePath);
  }

  async openInboxFolderInFinder(): Promise<void> {
    this.openInboxFolderCount += 1;
  }

  async openInboxFileInDefaultApp(relativePath: string): Promise<void> {
    this.openedInboxPaths.push(relativePath);
  }

  async revealInboxFileInFinder(relativePath: string): Promise<void> {
    this.revealedInboxPaths.push(relativePath);
  }

  async onInboxChanged(handler: () => void): Promise<() => void> {
    this.inboxChangedHandlers.add(handler);
    return () => {
      this.inboxChangedHandlers.delete(handler);
    };
  }

  async onVaultChanged(handler: () => void): Promise<() => void> {
    this.vaultChangedHandlers.add(handler);
    return () => {
      this.vaultChangedHandlers.delete(handler);
    };
  }

  async getInboxOfficeThumbnailUrl(
    relativePath: string,
    bucket: ThumbnailBucket
  ): Promise<string | null> {
    this.inboxOfficeThumbnailCalls.push({ relativePath, bucket });

    const bucketKey = MockDesktopShellAdapter.thumbKey(relativePath, bucket);
    const pathKey = MockDesktopShellAdapter.thumbKey(relativePath);

    const bucketErr = this.inboxOfficeThumbnailErrors.get(bucketKey);
    if (bucketErr !== undefined) {
      throw new Error(bucketErr);
    }
    const pathErr = this.inboxOfficeThumbnailErrors.get(pathKey);
    if (pathErr !== undefined) {
      throw new Error(pathErr);
    }

    if (this.inboxOfficeThumbnailUrls.has(bucketKey)) {
      return this.inboxOfficeThumbnailUrls.get(bucketKey) ?? null;
    }
    if (this.inboxOfficeThumbnailUrls.has(pathKey)) {
      return this.inboxOfficeThumbnailUrls.get(pathKey) ?? null;
    }

    if (this.inboxOfficeThumbnailResolver) {
      return await this.inboxOfficeThumbnailResolver(relativePath, bucket);
    }

    return null;
  }

  async openInboxQuickLook(relativePath: string, mode: QuickLookMode = 'open'): Promise<void> {
    this.inboxQuickLookCalls.push({ relativePath, mode });
  }

  async onDockFilesDropped(
    handler: (event: DockFilesDroppedEvent) => void
  ): Promise<() => void> {
    this.dockDropHandlers.add(handler);
    return () => {
      this.dockDropHandlers.delete(handler);
    };
  }

  async takePendingDockDrops(): Promise<string[]> {
    return this.pendingDockDrops.splice(0, this.pendingDockDrops.length);
  }
}
