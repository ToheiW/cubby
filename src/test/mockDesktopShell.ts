import {
  joinVaultPath,
  type DesktopShellAdapter,
  type PickFilesOptions,
  type PickFolderOptions,
} from '$lib/adapter/desktopShell';
import type { FileDropEvent } from '$lib/types';

export interface MockDesktopShellOptions {
  folderResponses?: Array<string | null>;
  fileResponses?: string[][];
  commandKeyPressed?: boolean;
}

/**
 * Pure OS side-effect mock for `DesktopShellAdapter` (ADR-0004).
 * Holds zero Vault or domain state — only queued dialog replies, drag-drop listeners,
 * modifier key state, and recorded open/reveal calls.
 */
export class MockDesktopShellAdapter implements DesktopShellAdapter {
  private readonly folderQueue: Array<string | null>;
  private readonly fileQueue: string[][];
  private readonly dropHandlers = new Set<(event: FileDropEvent) => void>();
  private readonly openedAssetIds: string[] = [];
  private readonly revealedAssetIds: string[] = [];
  private readonly revealedPaths: string[] = [];
  private revealPathError: string | null = null;
  private commandKeyPressed: boolean;

  constructor(options: MockDesktopShellOptions = {}) {
    this.folderQueue = [...(options.folderResponses ?? [])];
    this.fileQueue = (options.fileResponses ?? []).map((batch) => [...batch]);
    this.commandKeyPressed = options.commandKeyPressed ?? false;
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

  setCommandKeyPressed(pressed: boolean): void {
    this.commandKeyPressed = pressed;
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

  setRevealPathError(error: string | null): void {
    this.revealPathError = error;
  }

  clearRecordedActions(): void {
    this.openedAssetIds.length = 0;
    this.revealedAssetIds.length = 0;
    this.revealedPaths.length = 0;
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
}
