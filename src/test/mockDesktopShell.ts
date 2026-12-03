import {
  joinVaultPath,
  type DesktopShellAdapter,
  type PickFilesOptions,
  type PickFolderOptions,
  type QuickLookMode,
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

export interface MockDesktopShellOptions {
  folderResponses?: Array<string | null>;
  fileResponses?: string[][];
  commandKeyPressed?: boolean;
  officeThumbnailUrls?: Record<
    string,
    string | null | Partial<Record<ThumbnailBucket, string | null>>
  >;
  officeThumbnailResolver?: OfficeThumbnailResolver;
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
  private readonly dockDropHandlers = new Set<(event: DockFilesDroppedEvent) => void>();
  private readonly pendingDockDrops: string[];
  private readonly openedAssetIds: string[] = [];
  private readonly revealedAssetIds: string[] = [];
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
  private revealPathError: string | null = null;
  private commandKeyPressed: boolean;

  constructor(options: MockDesktopShellOptions = {}) {
    this.folderQueue = [...(options.folderResponses ?? [])];
    this.fileQueue = (options.fileResponses ?? []).map((batch) => [...batch]);
    this.pendingDockDrops = [...(options.pendingDockDrops ?? [])];
    this.commandKeyPressed = options.commandKeyPressed ?? false;
    this.officeThumbnailResolver = options.officeThumbnailResolver ?? null;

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

  getOpenedAssetIds(): string[] {
    return [...this.openedAssetIds];
  }

  getRevealedAssetIds(): string[] {
    return [...this.revealedAssetIds];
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
    this.revealedPaths.length = 0;
    this.openInboxFolderCount = 0;
    this.openedInboxPaths.length = 0;
    this.revealedInboxPaths.length = 0;
    this.quickLookCalls.length = 0;
    this.quickLookCloseCount = 0;
    this.officeThumbnailCalls.length = 0;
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
