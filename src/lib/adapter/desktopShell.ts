import type {
  BatchPlan,
  BatchSubmitReport,
  LocalSyncStatus,
  MacOsPresetInfo,
  PairedDeviceInfo,
  PreparePrintBatchInput,
  PrinterConfig,
  PrinterPreflightDiagnostics,
  PrinterStatus,
  QrPairingPayload,
  QuickLookMode,
  ShareAnchorRect,
  ShareOutcome,
  SharePayloadKind,
  SubmitPrintBatchInput,
  ThumbnailBucket,
} from '$lib/bindings';
import type { DockFilesDroppedEvent, FileDropEvent } from '$lib/types';

export type {
  BatchPlan,
  BatchSubmitReport,
  LocalSyncStatus,
  MacOsPresetInfo,
  PairedDeviceInfo,
  PreparePrintBatchInput,
  PrinterConfig,
  PrinterPreflightDiagnostics,
  PrinterStatus,
  QrPairingPayload,
  QuickLookMode,
  ShareAnchorRect,
  ShareOutcome,
  SharePayloadKind,
  SubmitPrintBatchInput,
  ThumbnailBucket,
};

export interface PickFolderOptions {
  title?: string;
}

export interface PickFilesOptions {
  title?: string;
  multiple?: boolean;
}

export interface PickImageFileOptions {
  title?: string;
}

export interface PickLegacyDatabaseFileOptions {
  title?: string;
}

/**
 * Stateless OS-only desktop shell seam: native dialogs, webview drag-and-drop,
 * modifier key polling, asset URL conversion, Office Quick Look thumbnails, and
 * macOS opener/Finder integration.
 */
export interface DesktopShellAdapter {
  pickFolder(options?: PickFolderOptions): Promise<string | null>;
  pickFiles(options?: PickFilesOptions): Promise<string[]>;
  pickImageFile(options?: PickImageFileOptions): Promise<string | null>;
  pickImageFiles(options?: PickImageFileOptions): Promise<string[]>;
  pickLegacyDatabaseFile(options?: PickLegacyDatabaseFileOptions): Promise<string | null>;
  onFileDrop(handler: (event: FileDropEvent) => void): Promise<() => void>;
  isCommandKeyPressed(): Promise<boolean>;
  convertFileSrc(filePath: string): string;
  resolveAssetUrl(vaultRoot: string, relativePath: string): string;
  resolveStudentAvatarUrl(vaultRoot: string, relativePath: string): string;
  resolveClassroomPhotoUrl(vaultRoot: string, relativePath: string): string;
  getFaceEnrolmentPreviewDataUrl(referenceId: string): Promise<string | null>;
  getLocalImagePreviewDataUrl(sourcePath: string): Promise<string>;
  onFaceAnalysisUpdated(handler: (activityId: string) => void): Promise<() => void>;
  getOfficeThumbnailUrl(assetId: string, bucket: ThumbnailBucket): Promise<string | null>;
  getPdfThumbnailUrl?(assetId: string, bucket: ThumbnailBucket): Promise<string | null>;
  getImageAssetThumbnailUrl?(assetId: string, bucket: ThumbnailBucket): Promise<string | null>;
  getClassroomPhotoThumbnailUrl?(
    relativePath: string,
    bucket: ThumbnailBucket
  ): Promise<string | null>;
  getClassroomAvatarThumbnailUrl?(
    relativePath: string,
    bucket: ThumbnailBucket
  ): Promise<string | null>;
  getInboxImageThumbnailUrl?(
    relativePath: string,
    bucket: ThumbnailBucket
  ): Promise<string | null>;
  openAssetQuickLook(assetId: string, mode?: QuickLookMode): Promise<void>;
  closeAssetQuickLook(): Promise<void>;
  openAssetInDefaultApp(assetId: string): Promise<void>;
  revealAssetInFinder(assetId: string): Promise<void>;
  copyAssetToClipboard(assetId: string): Promise<ShareOutcome>;
  shareAsset(assetId: string, anchor: ShareAnchorRect): Promise<ShareOutcome>;
  copyAssetGroupToClipboard(groupId: string): Promise<ShareOutcome>;
  shareAssetGroup(groupId: string, anchor: ShareAnchorRect): Promise<ShareOutcome>;
  copyClassroomPhotosToClipboard(photoIds: string[]): Promise<ShareOutcome>;
  revealPathInFinder(filePath: string): Promise<void>;
  openInboxFolderInFinder(): Promise<void>;
  openInboxFileInDefaultApp(relativePath: string): Promise<void>;
  revealInboxFileInFinder(relativePath: string): Promise<void>;
  onInboxChanged(handler: () => void): Promise<() => void>;
  onVaultChanged(handler: () => void): Promise<() => void>;
  getInboxOfficeThumbnailUrl(relativePath: string, bucket: ThumbnailBucket): Promise<string | null>;
  openInboxQuickLook(relativePath: string, mode?: QuickLookMode): Promise<void>;
  onDockFilesDropped(handler: (event: DockFilesDroppedEvent) => void): Promise<() => void>;
  takePendingDockDrops(): Promise<string[]>;
  listPrinters(): Promise<PrinterConfig[]>;
  savePrinters(printers: PrinterConfig[]): Promise<PrinterConfig[]>;
  listCupsQueues(): Promise<string[]>;
  listMacOsPrintPresets(cupsQueue: string): Promise<string[]>;
  listMacOsPrintPresetsWithAuth(cupsQueue: string): Promise<MacOsPresetInfo[]>;
  inspectPrinterPreflight(printer: PrinterConfig): Promise<PrinterPreflightDiagnostics>;
  getPrinterStatus(printer: PrinterConfig): Promise<PrinterStatus>;
  preparePrintBatch(input: PreparePrintBatchInput): Promise<BatchPlan>;
  submitPrintBatch(input: SubmitPrintBatchInput): Promise<BatchSubmitReport>;
  getLocalSyncStatus(): Promise<LocalSyncStatus>;
  setLocalSyncEnabled(enabled: boolean): Promise<LocalSyncStatus>;
  regenerateSyncPairingCode(preferredHost?: string | null): Promise<QrPairingPayload>;
  listPairedDevices(): Promise<PairedDeviceInfo[]>;
  revokePairedDevice(deviceId: string): Promise<boolean>;
}

export function joinVaultPath(vaultRoot: string, relativePath: string): string {
  const cleanRoot = vaultRoot.replace(/\/+$/, '');
  const cleanRelative = relativePath.replace(/^\/+/, '');
  return `${cleanRoot}/${cleanRelative}`;
}
