import {
  joinVaultPath,
  type BatchPlan,
  type BatchSubmitReport,
  type DesktopShellAdapter,
  type LocalSyncStatus,
  type MacOsPresetInfo,
  type PairedDeviceInfo,
  type PickFilesOptions,
  type PickFolderOptions,
  type PickImageFileOptions,
  type PickLegacyDatabaseFileOptions,
  type PreparePrintBatchInput,
  type PrinterConfig,
  type PrinterPreflightDiagnostics,
  type PrinterStatus,
  type QrPairingPayload,
  type QuickLookMode,
  type ShareAnchorRect,
  type ShareOutcome,
  type SubmitPrintBatchInput,
  type ThumbnailBucket,
} from '$lib/adapter/desktopShell';
import {
  isSafeAvatarRelativePath,
  isSafeClassroomPhotoMediaPath,
} from '$lib/types/classroomCatalog';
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

export type ImageThumbnailResolver = (
  key: string,
  bucket: ThumbnailBucket
) => string | null | Promise<string | null>;

export interface ImageThumbnailCall {
  key: string;
  bucket: ThumbnailBucket;
}

export interface MockDesktopShellOptions {
  folderResponses?: Array<string | null>;
  fileResponses?: string[][];
  imageFileResponses?: Array<string | null>;
  imageFilesResponses?: string[][];
  legacyDatabaseFileResponses?: Array<string | null>;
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
  imageAssetThumbnailResolver?: ImageThumbnailResolver;
  classroomPhotoThumbnailResolver?: ImageThumbnailResolver;
  classroomAvatarThumbnailResolver?: ImageThumbnailResolver;
  inboxImageThumbnailResolver?: ImageThumbnailResolver;
  pendingDockDrops?: string[];
  printers?: PrinterConfig[];
  cupsQueues?: string[];
  macOsPrintPresets?: Record<string, string[]>;
  macOsPrintPresetsWithAuth?: Record<string, MacOsPresetInfo[]>;
  printerPreflight?:
    | PrinterPreflightDiagnostics
    | ((printer: PrinterConfig) => PrinterPreflightDiagnostics | Promise<PrinterPreflightDiagnostics>);
  printerStatus?: PrinterStatus | ((printer: PrinterConfig) => PrinterStatus | Promise<PrinterStatus>);
  preparePrintBatchHandler?: (input: PreparePrintBatchInput) => BatchPlan | Promise<BatchPlan>;
  submitPrintBatchHandler?: (
    input: SubmitPrintBatchInput
  ) => BatchSubmitReport | Promise<BatchSubmitReport>;
  syncBridge?: LocalSyncBridge;
}

export interface LocalSyncBridge {
  getLocalSyncStatus(): Promise<LocalSyncStatus>;
  setLocalSyncEnabled(enabled: boolean): Promise<LocalSyncStatus>;
  regenerateSyncPairingCode(preferredHost?: string | null): Promise<QrPairingPayload>;
  listPairedDevices(): Promise<PairedDeviceInfo[]>;
  revokePairedDevice(deviceId: string): Promise<boolean>;
  getFaceEnrolmentPreviewDataUrl?(referenceId: string): Promise<string | null>;
}

/**
 * Pure OS side-effect mock for `DesktopShellAdapter` (ADR-0004).
 * Holds zero Vault or domain state — only queued dialog replies, drag-drop listeners,
 * modifier key state, Office thumbnail responses, and recorded open/reveal calls.
 */
export class MockDesktopShellAdapter implements DesktopShellAdapter {
  private readonly folderQueue: Array<string | null>;
  private readonly fileQueue: string[][];
  private readonly imageFileQueue: Array<string | null>;
  private readonly imageFilesQueue: string[][];
  private readonly legacyDatabaseFileQueue: Array<string | null>;
  private readonly dropHandlers = new Set<(event: FileDropEvent) => void>();
  private readonly inboxChangedHandlers = new Set<() => void>();
  private readonly vaultChangedHandlers = new Set<() => void>();
  private readonly faceAnalysisUpdatedHandlers = new Set<(activityId: string) => void>();
  private readonly dockDropHandlers = new Set<(event: DockFilesDroppedEvent) => void>();
  private readonly pendingDockDrops: string[];
  private readonly openedAssetIds: string[] = [];
  private readonly revealedAssetIds: string[] = [];
  private readonly copiedAssetIds: string[] = [];
  private readonly sharedAssetCalls: ShareAssetCall[] = [];
  private readonly copiedAssetGroupIds: string[] = [];
  private readonly sharedAssetGroupCalls: ShareAssetGroupCall[] = [];
  private readonly copiedClassroomPhotoBatches: string[][] = [];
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
  private readonly imageAssetThumbnailCalls: ImageThumbnailCall[] = [];
  private readonly classroomPhotoThumbnailCalls: ImageThumbnailCall[] = [];
  private readonly classroomAvatarThumbnailCalls: ImageThumbnailCall[] = [];
  private readonly inboxImageThumbnailCalls: ImageThumbnailCall[] = [];
  getImageAssetThumbnailUrl?: (assetId: string, bucket: ThumbnailBucket) => Promise<string | null>;
  getClassroomPhotoThumbnailUrl?: (
    relativePath: string,
    bucket: ThumbnailBucket
  ) => Promise<string | null>;
  getClassroomAvatarThumbnailUrl?: (
    relativePath: string,
    bucket: ThumbnailBucket
  ) => Promise<string | null>;
  getInboxImageThumbnailUrl?: (
    relativePath: string,
    bucket: ThumbnailBucket
  ) => Promise<string | null>;
  private revealPathError: string | null = null;
  private commandKeyPressed: boolean;
  private printers: PrinterConfig[];
  private cupsQueues: string[];
  private readonly macOsPrintPresets = new Map<string, string[]>();
  private readonly macOsPrintPresetsWithAuth = new Map<string, MacOsPresetInfo[]>();
  private printerPreflightProvider:
    | PrinterPreflightDiagnostics
    | ((printer: PrinterConfig) => PrinterPreflightDiagnostics | Promise<PrinterPreflightDiagnostics>)
    | null;
  private printerStatusProvider:
    | PrinterStatus
    | ((printer: PrinterConfig) => PrinterStatus | Promise<PrinterStatus>)
    | null;
  private preparePrintBatchHandler:
    | ((input: PreparePrintBatchInput) => BatchPlan | Promise<BatchPlan>)
    | null;
  private submitPrintBatchHandler:
    | ((input: SubmitPrintBatchInput) => BatchSubmitReport | Promise<BatchSubmitReport>)
    | null;
  private readonly preparePrintBatchCalls: PreparePrintBatchInput[] = [];
  private readonly submitPrintBatchCalls: SubmitPrintBatchInput[] = [];
  private syncBridge: LocalSyncBridge | null;

  constructor(options: MockDesktopShellOptions = {}) {
    this.folderQueue = [...(options.folderResponses ?? [])];
    this.fileQueue = (options.fileResponses ?? []).map((batch) => [...batch]);
    this.imageFileQueue = [...(options.imageFileResponses ?? [])];
    this.imageFilesQueue = (options.imageFilesResponses ?? []).map((batch) => [...batch]);
    this.legacyDatabaseFileQueue = [...(options.legacyDatabaseFileResponses ?? [])];
    this.pendingDockDrops = [...(options.pendingDockDrops ?? [])];
    this.commandKeyPressed = options.commandKeyPressed ?? false;
    this.officeThumbnailResolver = options.officeThumbnailResolver ?? null;
    this.inboxOfficeThumbnailResolver = options.inboxOfficeThumbnailResolver ?? null;
    if (options.imageAssetThumbnailResolver) {
      const resolver = options.imageAssetThumbnailResolver;
      this.getImageAssetThumbnailUrl = async (assetId: string, bucket: ThumbnailBucket) => {
        this.imageAssetThumbnailCalls.push({ key: assetId, bucket });
        return await resolver(assetId, bucket);
      };
    }
    if (options.classroomPhotoThumbnailResolver) {
      const resolver = options.classroomPhotoThumbnailResolver;
      this.getClassroomPhotoThumbnailUrl = async (
        relativePath: string,
        bucket: ThumbnailBucket
      ) => {
        this.classroomPhotoThumbnailCalls.push({ key: relativePath, bucket });
        return await resolver(relativePath, bucket);
      };
    }
    if (options.classroomAvatarThumbnailResolver) {
      const resolver = options.classroomAvatarThumbnailResolver;
      this.getClassroomAvatarThumbnailUrl = async (
        relativePath: string,
        bucket: ThumbnailBucket
      ) => {
        this.classroomAvatarThumbnailCalls.push({ key: relativePath, bucket });
        return await resolver(relativePath, bucket);
      };
    }
    if (options.inboxImageThumbnailResolver) {
      const resolver = options.inboxImageThumbnailResolver;
      this.getInboxImageThumbnailUrl = async (relativePath: string, bucket: ThumbnailBucket) => {
        this.inboxImageThumbnailCalls.push({ key: relativePath, bucket });
        return await resolver(relativePath, bucket);
      };
    }
    this.printers = (options.printers ?? []).map((p) => ({ ...p }));
    this.cupsQueues = [...(options.cupsQueues ?? ['KONICA_MINOLTA_bizhub_C458'])];
    if (options.macOsPrintPresets) {
      for (const [queue, presets] of Object.entries(options.macOsPrintPresets)) {
        this.macOsPrintPresets.set(queue, [...presets]);
      }
    }
    if (options.macOsPrintPresetsWithAuth) {
      for (const [queue, infos] of Object.entries(options.macOsPrintPresetsWithAuth)) {
        this.macOsPrintPresetsWithAuth.set(
          queue,
          infos.map((info) => ({ ...info, auth: { ...info.auth } }))
        );
      }
    }
    this.printerPreflightProvider = options.printerPreflight ?? null;
    this.printerStatusProvider = options.printerStatus ?? null;
    this.preparePrintBatchHandler = options.preparePrintBatchHandler ?? null;
    this.submitPrintBatchHandler = options.submitPrintBatchHandler ?? null;
    this.syncBridge = options.syncBridge ?? null;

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

  queueImageFileResponse(...paths: Array<string | null>): void {
    this.imageFileQueue.push(...paths);
  }

  queueImageFilesResponse(...batches: string[][]): void {
    for (const batch of batches) {
      this.imageFilesQueue.push([...batch]);
    }
  }

  queueLegacyDatabaseFileResponse(...paths: Array<string | null>): void {
    this.legacyDatabaseFileQueue.push(...paths);
  }

  getCopiedClassroomPhotoBatches(): string[][] {
    return this.copiedClassroomPhotoBatches.map((batch) => [...batch]);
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

  getImageAssetThumbnailCalls(): ImageThumbnailCall[] {
    return this.imageAssetThumbnailCalls.map((call) => ({ ...call }));
  }

  getClassroomPhotoThumbnailCalls(): ImageThumbnailCall[] {
    return this.classroomPhotoThumbnailCalls.map((call) => ({ ...call }));
  }

  getClassroomAvatarThumbnailCalls(): ImageThumbnailCall[] {
    return this.classroomAvatarThumbnailCalls.map((call) => ({ ...call }));
  }

  getInboxImageThumbnailCalls(): ImageThumbnailCall[] {
    return this.inboxImageThumbnailCalls.map((call) => ({ ...call }));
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
    this.imageAssetThumbnailCalls.length = 0;
    this.classroomPhotoThumbnailCalls.length = 0;
    this.classroomAvatarThumbnailCalls.length = 0;
    this.inboxImageThumbnailCalls.length = 0;
    this.inboxQuickLookCalls.length = 0;
    this.preparePrintBatchCalls.length = 0;
    this.submitPrintBatchCalls.length = 0;
  }

  setPrinters(printers: PrinterConfig[]): void {
    this.printers = printers.map((p) => ({ ...p }));
  }

  setCupsQueues(queues: string[]): void {
    this.cupsQueues = [...queues];
  }

  setMacOsPrintPresets(cupsQueue: string, presets: string[]): void {
    this.macOsPrintPresets.set(cupsQueue, [...presets]);
  }

  setMacOsPrintPresetsWithAuth(cupsQueue: string, presets: MacOsPresetInfo[]): void {
    this.macOsPrintPresetsWithAuth.set(
      cupsQueue,
      presets.map((info) => ({ ...info, auth: { ...info.auth } }))
    );
    this.macOsPrintPresets.set(
      cupsQueue,
      presets.map((info) => info.name)
    );
  }

  setPrinterPreflight(
    preflight:
      | PrinterPreflightDiagnostics
      | ((printer: PrinterConfig) => PrinterPreflightDiagnostics | Promise<PrinterPreflightDiagnostics>)
      | null
  ): void {
    this.printerPreflightProvider = preflight;
  }

  setPrinterStatus(
    status: PrinterStatus | ((printer: PrinterConfig) => PrinterStatus | Promise<PrinterStatus>) | null
  ): void {
    this.printerStatusProvider = status;
  }

  setPreparePrintBatchHandler(
    handler: ((input: PreparePrintBatchInput) => BatchPlan | Promise<BatchPlan>) | null
  ): void {
    this.preparePrintBatchHandler = handler;
  }

  setSubmitPrintBatchHandler(
    handler:
      | ((input: SubmitPrintBatchInput) => BatchSubmitReport | Promise<BatchSubmitReport>)
      | null
  ): void {
    this.submitPrintBatchHandler = handler;
  }

  getPreparePrintBatchCalls(): PreparePrintBatchInput[] {
    return this.preparePrintBatchCalls.map((call) => ({
      ...call,
      printer: { ...call.printer },
      items: call.items.map((item) => ({ ...item, settings: { ...item.settings } })),
    }));
  }

  getSubmitPrintBatchCalls(): SubmitPrintBatchInput[] {
    return this.submitPrintBatchCalls.map((call) => ({
      ...call,
      plan: {
        ...call.plan,
        items: call.plan.items.map((item) => ({ ...item, settings: { ...item.settings } })),
      },
    }));
  }

  async pickFolder(_options?: PickFolderOptions): Promise<string | null> {
    if (this.folderQueue.length === 0) {
      return null;
    }
    return this.folderQueue.shift() ?? null;
  }

  async pickFiles(options?: PickFilesOptions): Promise<string[]> {
    if (this.fileQueue.length === 0) {
      return [];
    }
    const batch = [...(this.fileQueue.shift() ?? [])];
    return options?.multiple === false ? batch.slice(0, 1) : batch;
  }

  async pickImageFile(_options?: PickImageFileOptions): Promise<string | null> {
    if (this.imageFileQueue.length === 0) {
      return null;
    }
    return this.imageFileQueue.shift() ?? null;
  }

  async pickImageFiles(_options?: PickImageFileOptions): Promise<string[]> {
    if (this.imageFilesQueue.length === 0) {
      return [];
    }
    return [...(this.imageFilesQueue.shift() ?? [])];
  }

  async pickLegacyDatabaseFile(_options?: PickLegacyDatabaseFileOptions): Promise<string | null> {
    if (this.legacyDatabaseFileQueue.length === 0) {
      return null;
    }
    return this.legacyDatabaseFileQueue.shift() ?? null;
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

  resolveStudentAvatarUrl(vaultRoot: string, relativePath: string): string {
    if (!vaultRoot || !isSafeAvatarRelativePath(relativePath)) {
      return '';
    }
    return this.convertFileSrc(joinVaultPath(vaultRoot, relativePath));
  }

  resolveClassroomPhotoUrl(vaultRoot: string, relativePath: string): string {
    if (!vaultRoot || !isSafeClassroomPhotoMediaPath(relativePath)) {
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

  async copyClassroomPhotosToClipboard(photoIds: string[]): Promise<ShareOutcome> {
    if (this.defaultShareError !== null) {
      throw new Error(this.defaultShareError);
    }
    this.copiedClassroomPhotoBatches.push([...photoIds]);
    return {
      kind: 'files',
      itemCount: photoIds.length,
      skippedTextCount: 0,
      skippedMissingCount: 0,
    };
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

  async onFaceAnalysisUpdated(handler: (activityId: string) => void): Promise<() => void> {
    this.faceAnalysisUpdatedHandlers.add(handler);
    return () => {
      this.faceAnalysisUpdatedHandlers.delete(handler);
    };
  }

  emitFaceAnalysisUpdated(activityId: string): void {
    for (const handler of [...this.faceAnalysisUpdatedHandlers]) {
      handler(activityId);
    }
  }

  async getFaceEnrolmentPreviewDataUrl(referenceId: string): Promise<string | null> {
    if (this.syncBridge?.getFaceEnrolmentPreviewDataUrl) {
      return await this.syncBridge.getFaceEnrolmentPreviewDataUrl(referenceId);
    }
    return `data:image/jpeg;base64,ZW5yb2wt${encodeURIComponent(referenceId)}`;
  }

  async getLocalImagePreviewDataUrl(sourcePath: string): Promise<string> {
    return `mock-file://${sourcePath}`;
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

  async listPrinters(): Promise<PrinterConfig[]> {
    return this.printers.map((p) => ({ ...p }));
  }

  async savePrinters(printers: PrinterConfig[]): Promise<PrinterConfig[]> {
    const normalized = printers.map((p) => ({ ...p }));
    if (normalized.length > 0) {
      let lastDefaultIdx = -1;
      for (let i = 0; i < normalized.length; i += 1) {
        if (normalized[i].isDefault) {
          lastDefaultIdx = i;
        }
      }
      if (lastDefaultIdx === -1) {
        lastDefaultIdx = 0;
      }
      for (let i = 0; i < normalized.length; i += 1) {
        normalized[i].isDefault = i === lastDefaultIdx;
      }
    }
    this.printers = normalized;
    return this.printers.map((p) => ({ ...p }));
  }

  async listCupsQueues(): Promise<string[]> {
    return [...this.cupsQueues];
  }

  async listMacOsPrintPresets(cupsQueue: string): Promise<string[]> {
    return [...(this.macOsPrintPresets.get(cupsQueue) ?? [])];
  }

  async listMacOsPrintPresetsWithAuth(cupsQueue: string): Promise<MacOsPresetInfo[]> {
    const explicit = this.macOsPrintPresetsWithAuth.get(cupsQueue);
    if (explicit) {
      return explicit.map((info) => ({
        name: info.name,
        auth: {
          ...info.auth,
          fixHints: [...(info.auth.fixHints ?? [])],
          detectedAuthKeys: [...(info.auth.detectedAuthKeys ?? [])],
        },
      }));
    }
    const names = this.macOsPrintPresets.get(cupsQueue) ?? [];
    return names.map((name) => ({
      name,
      auth: {
        presetName: name,
        status: 'ready',
        summary: 'User Auth & ID&Print ready',
        fixHints: [],
        hasUserAuth: true,
        hasAccountTrack: false,
        hasNameServerAuth: false,
        outputMethod: 'AuthPrint',
        hasPrivateUserName: true,
        hasUserKey: true,
        detectedAuthKeys: ['KMAuthentication', 'UserType', 'UserName', 'UserKey', 'OutputMethod'],
      },
    }));
  }

  async inspectPrinterPreflight(printer: PrinterConfig): Promise<PrinterPreflightDiagnostics> {
    if (typeof this.printerPreflightProvider === 'function') {
      return await this.printerPreflightProvider(printer);
    }
    if (this.printerPreflightProvider) {
      return {
        auth: {
          ...this.printerPreflightProvider.auth,
          fixHints: [...(this.printerPreflightProvider.auth.fixHints ?? [])],
          detectedAuthKeys: [...(this.printerPreflightProvider.auth.detectedAuthKeys ?? [])],
        },
        cupsQueue: this.printerPreflightProvider.cupsQueue
          ? {
              ...this.printerPreflightProvider.cupsQueue,
              blockingErrors: [...(this.printerPreflightProvider.cupsQueue.blockingErrors ?? [])],
              fixHints: [...(this.printerPreflightProvider.cupsQueue.fixHints ?? [])],
            }
          : null,
      };
    }

    if (printer.driverDialect !== 'konicaMinoltaC458') {
      return {
        auth: {
          presetName: printer.macosPresetName ?? null,
          status: 'notRequired',
          summary: 'Standard CUPS printer — macOS auth preset not required.',
          fixHints: [],
          hasUserAuth: false,
          hasAccountTrack: false,
          hasNameServerAuth: false,
          outputMethod: null,
          hasPrivateUserName: false,
          hasUserKey: false,
          detectedAuthKeys: [],
        },
        cupsQueue: null,
      };
    }

    const presetName = printer.macosPresetName?.trim() || null;
    if (!presetName) {
      return {
        auth: {
          presetName: null,
          status: 'missingPreset',
          summary:
            'No macOS Driver Auth Setup preset is selected for this Konica Minolta C458. School copiers requiring User Authentication or ID&Print silently discard unauthenticated jobs without returning an error.',
          fixHints: [
            'Open Printer Settings and select a saved macOS Print Preset that has User Authentication / ID&Print enabled.',
          ],
          hasUserAuth: false,
          hasAccountTrack: false,
          hasNameServerAuth: false,
          outputMethod: null,
          hasPrivateUserName: false,
          hasUserKey: false,
          detectedAuthKeys: [],
        },
        cupsQueue: null,
      };
    }

    const explicitList = this.macOsPrintPresetsWithAuth.get(printer.cupsQueue);
    if (explicitList) {
      const matched = explicitList.find((p) => p.name === presetName);
      if (matched) {
        return {
          auth: {
            ...matched.auth,
            fixHints: [...(matched.auth.fixHints ?? [])],
            detectedAuthKeys: [...(matched.auth.detectedAuthKeys ?? [])],
          },
          cupsQueue: null,
        };
      }
      return {
        auth: {
          presetName,
          status: 'presetNotFound',
          summary: `macOS print preset '${presetName}' was not found for printer queue '${printer.cupsQueue}'.`,
          fixHints: ['Open Printer Settings and pick a saved macOS Print Preset for this printer.'],
          hasUserAuth: false,
          hasAccountTrack: false,
          hasNameServerAuth: false,
          outputMethod: null,
          hasPrivateUserName: false,
          hasUserKey: false,
          detectedAuthKeys: [],
        },
        cupsQueue: null,
      };
    }

    return {
      auth: {
        presetName,
        status: 'ready',
        summary: 'User Auth & ID&Print ready',
        fixHints: [],
        hasUserAuth: true,
        hasAccountTrack: false,
        hasNameServerAuth: false,
        outputMethod: 'AuthPrint',
        hasPrivateUserName: true,
        hasUserKey: true,
        detectedAuthKeys: ['KMAuthentication', 'UserType', 'UserName', 'UserKey', 'OutputMethod'],
      },
      cupsQueue: null,
    };
  }

  async getPrinterStatus(printer: PrinterConfig): Promise<PrinterStatus> {
    if (typeof this.printerStatusProvider === 'function') {
      return await this.printerStatusProvider(printer);
    }
    if (this.printerStatusProvider) {
      return {
        ...this.printerStatusProvider,
        stateReasons: [...this.printerStatusProvider.stateReasons],
        alertDescriptions: [...this.printerStatusProvider.alertDescriptions],
        inputTrays: this.printerStatusProvider.inputTrays.map((t) => ({ ...t })),
        markers: this.printerStatusProvider.markers.map((m) => ({ ...m })),
        blockingErrors: [...this.printerStatusProvider.blockingErrors],
        warnings: [...this.printerStatusProvider.warnings],
      };
    }
    return {
      printerName: printer.name,
      ippUri: printer.ippUri ?? null,
      reachable: true,
      state: 'idle',
      stateReasons: ['none'],
      alertDescriptions: [],
      acceptingJobs: true,
      queuedJobCount: 0,
      inputTrays: [],
      markers: [],
      blockingErrors: [],
      warnings: [],
    };
  }

  async preparePrintBatch(input: PreparePrintBatchInput): Promise<BatchPlan> {
    this.preparePrintBatchCalls.push(input);
    if (this.preparePrintBatchHandler) {
      return await this.preparePrintBatchHandler(input);
    }
    const printerStatus =
      !input.skipPreflight && input.printer.ippUri
        ? await this.getPrinterStatus(input.printer)
        : null;
    const preparedItems = input.items.map((item) => {
      const estimatedPages = 1;
      const sheetsPerCopy =
        item.settings.duplexMode === 'oneSided'
          ? estimatedPages
          : Math.ceil(estimatedPages / 2);
      const estimatedSheets = sheetsPerCopy * (item.settings.copies ?? 1);
      return {
        id: item.id,
        label: item.label,
        sourcePath: item.filePath,
        printablePath: item.filePath,
        settings: { ...item.settings },
        estimatedPages,
        estimatedSheets,
      };
    });
    const totalEstimatedSheets = preparedItems.reduce((sum, i) => sum + i.estimatedSheets, 0);
    return {
      printer: { ...input.printer },
      items: preparedItems,
      skippedItems: [],
      totalEstimatedSheets,
      printerStatus,
      preflightBlocked: Boolean(printerStatus && printerStatus.blockingErrors.length > 0),
    };
  }

  async submitPrintBatch(input: SubmitPrintBatchInput): Promise<BatchSubmitReport> {
    this.submitPrintBatchCalls.push(input);
    if (this.submitPrintBatchHandler) {
      return await this.submitPrintBatchHandler(input);
    }
    if (input.plan.preflightBlocked && !input.overridePreflight) {
      throw new Error('Printer preflight blocked submission');
    }
    return {
      printerId: input.plan.printer.id,
      printerName: input.plan.printer.name,
      haltedOnError: false,
      outcomes: input.plan.items.map((item, idx) => ({
        id: item.id,
        label: item.label,
        status: 'submitted' as const,
        cupsJobId: `${input.plan.printer.cupsQueue}-${idx + 1}`,
        error: null,
      })),
    };
  }

  async getLocalSyncStatus(): Promise<LocalSyncStatus> {
    if (this.syncBridge) {
      return await this.syncBridge.getLocalSyncStatus();
    }
    return {
      enabled: false,
      running: false,
      vaultId: null,
      host: null,
      fallbackHosts: [],
      port: null,
      certFingerprint: null,
      qrPayload: null,
      pairedDevices: [],
    };
  }

  async setLocalSyncEnabled(enabled: boolean): Promise<LocalSyncStatus> {
    if (this.syncBridge) {
      return await this.syncBridge.setLocalSyncEnabled(enabled);
    }
    throw new Error('No Rust syncBridge attached to MockDesktopShellAdapter');
  }

  async regenerateSyncPairingCode(preferredHost: string | null = null): Promise<QrPairingPayload> {
    if (this.syncBridge) {
      return await this.syncBridge.regenerateSyncPairingCode(preferredHost);
    }
    throw new Error('No Rust syncBridge attached to MockDesktopShellAdapter');
  }

  async listPairedDevices(): Promise<PairedDeviceInfo[]> {
    if (this.syncBridge) {
      return await this.syncBridge.listPairedDevices();
    }
    return [];
  }

  async revokePairedDevice(deviceId: string): Promise<boolean> {
    if (this.syncBridge) {
      return await this.syncBridge.revokePairedDevice(deviceId);
    }
    throw new Error('No Rust syncBridge attached to MockDesktopShellAdapter');
  }
}
