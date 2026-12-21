import { convertFileSrc as tauriConvertFileSrc } from '@tauri-apps/api/core';
import { listen as tauriListen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open } from '@tauri-apps/plugin-dialog';
import { revealItemInDir as tauriRevealItemInDir } from '@tauri-apps/plugin-opener';
import { commands, type Result } from '$lib/bindings';
import {
  isSafeAvatarRelativePath,
  isSafeClassroomPhotoMediaPath,
} from '$lib/types/classroomCatalog';
import type { DockFilesDroppedEvent, FileDropEvent } from '$lib/types';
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
} from './desktopShell';
import { unwrapSpectaResult } from './tauriVaultClient';

export interface TauriDesktopShellDeps {
  convertFileSrc?: (filePath: string) => string;
  isCommandKeyPressed?: () => Promise<boolean>;
  getOfficeThumbnail?: (
    assetId: string,
    bucket: ThumbnailBucket
  ) => Promise<Result<string | null, string>>;
  getPdfThumbnail?: (
    assetId: string,
    bucket: ThumbnailBucket
  ) => Promise<Result<string | null, string>>;
  getImageAssetThumbnail?: (
    assetId: string,
    bucket: ThumbnailBucket
  ) => Promise<Result<string | null, string>>;
  getClassroomPhotoThumbnail?: (
    relativePath: string,
    bucket: ThumbnailBucket
  ) => Promise<Result<string | null, string>>;
  getClassroomAvatarThumbnail?: (
    relativePath: string,
    bucket: ThumbnailBucket
  ) => Promise<Result<string | null, string>>;
  getInboxImageThumbnail?: (
    relativePath: string,
    bucket: ThumbnailBucket
  ) => Promise<Result<string | null, string>>;
  openAssetQuickLook?: (assetId: string, mode: QuickLookMode) => Promise<Result<null, string>>;
  closeAssetQuickLook?: () => Promise<Result<null, string>>;
  openAssetInDefaultApp?: (assetId: string) => Promise<Result<null, string>>;
  revealAssetInFinder?: (assetId: string) => Promise<Result<null, string>>;
  copyAssetToClipboard?: (assetId: string) => Promise<Result<ShareOutcome, string>>;
  shareAsset?: (
    assetId: string,
    anchor: ShareAnchorRect
  ) => Promise<Result<ShareOutcome, string>>;
  copyAssetGroupToClipboard?: (groupId: string) => Promise<Result<ShareOutcome, string>>;
  shareAssetGroup?: (
    groupId: string,
    anchor: ShareAnchorRect
  ) => Promise<Result<ShareOutcome, string>>;
  copyClassroomPhotosToClipboard?: (photoIds: string[]) => Promise<Result<ShareOutcome, string>>;
  getFaceEnrolmentPreviewDataUrl?: (referenceId: string) => Promise<Result<string | null, string>>;
  getLocalImagePreviewDataUrl?: (sourcePath: string) => Promise<Result<string, string>>;
  listenFaceAnalysisUpdated?: (handler: (activityId: string) => void) => Promise<() => void>;
  revealItemInDir?: (filePath: string) => Promise<void>;
  openInboxFolderInFinder?: () => Promise<Result<null, string>>;
  openInboxFileInDefaultApp?: (relativePath: string) => Promise<Result<null, string>>;
  revealInboxFileInFinder?: (relativePath: string) => Promise<Result<null, string>>;
  listenInboxChanged?: (handler: () => void) => Promise<() => void>;
  listenVaultChanged?: (handler: () => void) => Promise<() => void>;
  getInboxOfficeThumbnail?: (
    relativePath: string,
    bucket: ThumbnailBucket
  ) => Promise<Result<string | null, string>>;
  openInboxQuickLook?: (
    relativePath: string,
    mode: QuickLookMode
  ) => Promise<Result<null, string>>;
  takePendingDockDrops?: () => Promise<Result<string[], string>>;
  listenDockFilesDropped?: (
    handler: (event: DockFilesDroppedEvent) => void
  ) => Promise<() => void>;
  listPrinters?: () => Promise<Result<PrinterConfig[], string>>;
  savePrinters?: (printers: PrinterConfig[]) => Promise<Result<PrinterConfig[], string>>;
  listCupsQueues?: () => Promise<Result<string[], string>>;
  listMacosPrintPresets?: (cupsQueue: string) => Promise<Result<string[], string>>;
  listMacosPrintPresetsWithAuth?: (cupsQueue: string) => Promise<Result<MacOsPresetInfo[], string>>;
  inspectPrinterPreflight?: (
    printer: PrinterConfig
  ) => Promise<Result<PrinterPreflightDiagnostics, string>>;
  getPrinterStatus?: (printer: PrinterConfig) => Promise<Result<PrinterStatus, string>>;
  preparePrintBatch?: (input: PreparePrintBatchInput) => Promise<Result<BatchPlan, string>>;
  submitPrintBatch?: (input: SubmitPrintBatchInput) => Promise<Result<BatchSubmitReport, string>>;
  getLocalSyncStatus?: () => Promise<Result<LocalSyncStatus, string>>;
  setLocalSyncEnabled?: (enabled: boolean) => Promise<Result<LocalSyncStatus, string>>;
  regenerateSyncPairingCode?: (
    preferredHost: string | null
  ) => Promise<Result<QrPairingPayload, string>>;
  listPairedDevices?: () => Promise<Result<PairedDeviceInfo[], string>>;
  revokePairedDevice?: (deviceId: string) => Promise<Result<boolean, string>>;
}

export function createTauriDesktopShellAdapter(
  deps: TauriDesktopShellDeps = {}
): DesktopShellAdapter {
  const toFileSrc = deps.convertFileSrc ?? tauriConvertFileSrc;
  const checkCommandKey = deps.isCommandKeyPressed ?? commands.isCommandKeyPressed;
  const getOfficeThumb = deps.getOfficeThumbnail ?? commands.getOfficeThumbnail;
  const getPdfThumb = deps.getPdfThumbnail ?? commands.getPdfThumbnail;
  const getImageAssetThumb = deps.getImageAssetThumbnail ?? commands.getImageAssetThumbnail;
  const getClassroomPhotoThumb =
    deps.getClassroomPhotoThumbnail ?? commands.getClassroomPhotoThumbnail;
  const getClassroomAvatarThumb =
    deps.getClassroomAvatarThumbnail ?? commands.getClassroomAvatarThumbnail;
  const getInboxImageThumb = deps.getInboxImageThumbnail ?? commands.getInboxImageThumbnail;
  const openQuickLook = deps.openAssetQuickLook ?? commands.openAssetQuickLook;
  const closeQuickLook = deps.closeAssetQuickLook ?? commands.closeAssetQuickLook;
  const openAsset = deps.openAssetInDefaultApp ?? commands.openAssetInDefaultApp;
  const revealAsset = deps.revealAssetInFinder ?? commands.revealAssetInFinder;
  const copyAsset = deps.copyAssetToClipboard ?? commands.copyAssetToClipboard;
  const shareAssetCmd = deps.shareAsset ?? commands.shareAsset;
  const copyGroup = deps.copyAssetGroupToClipboard ?? commands.copyAssetGroupToClipboard;
  const shareGroupCmd = deps.shareAssetGroup ?? commands.shareAssetGroup;
  const copyClassroomPhotosCmd =
    deps.copyClassroomPhotosToClipboard ?? commands.copyClassroomPhotosToClipboard;
  const getFaceEnrolmentPreviewCmd =
    deps.getFaceEnrolmentPreviewDataUrl ?? commands.getFaceEnrolmentPreviewDataUrl;
  const getLocalImagePreviewCmd =
    deps.getLocalImagePreviewDataUrl ?? commands.getLocalImagePreviewDataUrl;
  const listenFaceAnalysisUpdated =
    deps.listenFaceAnalysisUpdated ??
    ((handler: (activityId: string) => void) =>
      tauriListen<string>('face-analysis-updated', (event) => {
        handler(event.payload);
      }));
  const revealPath = deps.revealItemInDir ?? tauriRevealItemInDir;
  const openInboxFolder = deps.openInboxFolderInFinder ?? commands.openInboxFolderInFinder;
  const openInboxFile = deps.openInboxFileInDefaultApp ?? commands.openInboxFileInDefaultApp;
  const revealInboxFile = deps.revealInboxFileInFinder ?? commands.revealInboxFileInFinder;
  const listenInboxChanged =
    deps.listenInboxChanged ??
    ((handler: () => void) =>
      tauriListen('inbox-changed', () => {
        handler();
      }));
  const listenVaultChanged =
    deps.listenVaultChanged ??
    ((handler: () => void) =>
      tauriListen('vault-changed', () => {
        handler();
      }));
  const getInboxOfficeThumb = deps.getInboxOfficeThumbnail ?? commands.getInboxOfficeThumbnail;
  const openInboxQL = deps.openInboxQuickLook ?? commands.openInboxQuickLook;
  const takeDockDrops = deps.takePendingDockDrops ?? commands.takePendingDockDrops;
  const listenDockDrops =
    deps.listenDockFilesDropped ??
    (async (handler: (event: DockFilesDroppedEvent) => void) =>
      tauriListen<DockFilesDroppedEvent>('dock-files-dropped', (event) => {
        handler(event.payload);
      }));
  const listPrintersCmd = deps.listPrinters ?? commands.listPrinters;
  const savePrintersCmd = deps.savePrinters ?? commands.savePrinters;
  const listCupsQueuesCmd = deps.listCupsQueues ?? commands.listCupsQueues;
  const listMacosPrintPresetsCmd = deps.listMacosPrintPresets ?? commands.listMacosPrintPresets;
  const listMacosPrintPresetsWithAuthCmd =
    deps.listMacosPrintPresetsWithAuth ?? commands.listMacosPrintPresetsWithAuth;
  const inspectPrinterPreflightCmd =
    deps.inspectPrinterPreflight ?? commands.inspectPrinterPreflight;
  const getPrinterStatusCmd = deps.getPrinterStatus ?? commands.getPrinterStatus;
  const preparePrintBatchCmd = deps.preparePrintBatch ?? commands.preparePrintBatch;
  const submitPrintBatchCmd = deps.submitPrintBatch ?? commands.submitPrintBatch;
  const getLocalSyncStatusCmd = deps.getLocalSyncStatus ?? commands.getLocalSyncStatus;
  const setLocalSyncEnabledCmd = deps.setLocalSyncEnabled ?? commands.setLocalSyncEnabled;
  const regenerateSyncPairingCodeCmd =
    deps.regenerateSyncPairingCode ?? commands.regenerateSyncPairingCode;
  const listPairedDevicesCmd = deps.listPairedDevices ?? commands.listPairedDevices;
  const revokePairedDeviceCmd = deps.revokePairedDevice ?? commands.revokePairedDevice;

  return {
    async pickFolder(options?: PickFolderOptions): Promise<string | null> {
      const selected = await open({
        directory: true,
        multiple: false,
        title: options?.title,
      });
      return typeof selected === 'string' ? selected : null;
    },

    async pickFiles(options?: PickFilesOptions): Promise<string[]> {
      const selected = await open({
        directory: false,
        multiple: options?.multiple ?? true,
        title: options?.title,
      });
      if (Array.isArray(selected)) {
        return selected.filter((item): item is string => typeof item === 'string');
      }
      if (typeof selected === 'string') {
        return [selected];
      }
      return [];
    },

    async pickImageFile(options?: PickImageFileOptions): Promise<string | null> {
      const selected = await open({
        directory: false,
        multiple: false,
        title: options?.title ?? 'Choose Student Avatar Photo',
        filters: [
          {
            name: 'Images',
            extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'heic'],
          },
        ],
      });
      return typeof selected === 'string' ? selected : null;
    },

    async pickImageFiles(options?: PickImageFileOptions): Promise<string[]> {
      const selected = await open({
        directory: false,
        multiple: true,
        title: options?.title ?? 'Import Classroom Photos',
        filters: [
          {
            name: 'Images',
            extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'heic', 'heif', 'bmp', 'tif', 'tiff'],
          },
        ],
      });
      if (Array.isArray(selected)) {
        return selected.filter((item): item is string => typeof item === 'string');
      }
      if (typeof selected === 'string') {
        return [selected];
      }
      return [];
    },

    async pickLegacyDatabaseFile(
      options?: PickLegacyDatabaseFileOptions
    ): Promise<string | null> {
      const selected = await open({
        directory: false,
        multiple: false,
        title: options?.title ?? 'Choose FieldNotes Database (fieldnotes.db)',
        filters: [
          {
            name: 'SQLite Database',
            extensions: ['db', 'sqlite', 'sqlite3'],
          },
        ],
      });
      return typeof selected === 'string' ? selected : null;
    },

    async onFileDrop(handler: (event: FileDropEvent) => void): Promise<() => void> {
      const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === 'enter') {
          handler({ type: 'enter', paths: payload.paths });
        } else if (payload.type === 'over') {
          handler({ type: 'over', paths: [] });
        } else if (payload.type === 'drop') {
          handler({ type: 'drop', paths: payload.paths });
        } else {
          handler({ type: 'leave' });
        }
      });
      return unlisten;
    },

    async isCommandKeyPressed(): Promise<boolean> {
      return checkCommandKey();
    },

    convertFileSrc(filePath: string): string {
      return toFileSrc(filePath);
    },

    resolveAssetUrl(vaultRoot: string, relativePath: string): string {
      if (!vaultRoot || !relativePath) {
        return '';
      }
      return toFileSrc(joinVaultPath(vaultRoot, relativePath));
    },

    resolveStudentAvatarUrl(vaultRoot: string, relativePath: string): string {
      if (!vaultRoot || !isSafeAvatarRelativePath(relativePath)) {
        return '';
      }
      return toFileSrc(joinVaultPath(vaultRoot, relativePath));
    },

    resolveClassroomPhotoUrl(vaultRoot: string, relativePath: string): string {
      if (!vaultRoot || !isSafeClassroomPhotoMediaPath(relativePath)) {
        return '';
      }
      return toFileSrc(joinVaultPath(vaultRoot, relativePath));
    },

    async getOfficeThumbnailUrl(assetId: string, bucket: ThumbnailBucket): Promise<string | null> {
      const cachedPath = unwrapSpectaResult(await getOfficeThumb(assetId, bucket));
      return cachedPath ? toFileSrc(cachedPath) : null;
    },

    async getPdfThumbnailUrl(assetId: string, bucket: ThumbnailBucket): Promise<string | null> {
      const cachedPath = unwrapSpectaResult(await getPdfThumb(assetId, bucket));
      return cachedPath ? toFileSrc(cachedPath) : null;
    },

    async getImageAssetThumbnailUrl(
      assetId: string,
      bucket: ThumbnailBucket
    ): Promise<string | null> {
      const cachedPath = unwrapSpectaResult(await getImageAssetThumb(assetId, bucket));
      return cachedPath ? toFileSrc(cachedPath) : null;
    },

    async getClassroomPhotoThumbnailUrl(
      relativePath: string,
      bucket: ThumbnailBucket
    ): Promise<string | null> {
      if (!isSafeClassroomPhotoMediaPath(relativePath)) {
        return null;
      }
      const cachedPath = unwrapSpectaResult(await getClassroomPhotoThumb(relativePath, bucket));
      return cachedPath ? toFileSrc(cachedPath) : null;
    },

    async getClassroomAvatarThumbnailUrl(
      relativePath: string,
      bucket: ThumbnailBucket
    ): Promise<string | null> {
      if (!isSafeAvatarRelativePath(relativePath)) {
        return null;
      }
      const cachedPath = unwrapSpectaResult(await getClassroomAvatarThumb(relativePath, bucket));
      return cachedPath ? toFileSrc(cachedPath) : null;
    },

    async getInboxImageThumbnailUrl(
      relativePath: string,
      bucket: ThumbnailBucket
    ): Promise<string | null> {
      if (!relativePath) {
        return null;
      }
      const cachedPath = unwrapSpectaResult(await getInboxImageThumb(relativePath, bucket));
      return cachedPath ? toFileSrc(cachedPath) : null;
    },

    async openAssetQuickLook(assetId: string, mode: QuickLookMode = 'open'): Promise<void> {
      unwrapSpectaResult(await openQuickLook(assetId, mode));
    },

    async closeAssetQuickLook(): Promise<void> {
      unwrapSpectaResult(await closeQuickLook());
    },

    async openAssetInDefaultApp(assetId: string): Promise<void> {
      unwrapSpectaResult(await openAsset(assetId));
    },

    async revealAssetInFinder(assetId: string): Promise<void> {
      unwrapSpectaResult(await revealAsset(assetId));
    },

    async copyAssetToClipboard(assetId: string): Promise<ShareOutcome> {
      return unwrapSpectaResult(await copyAsset(assetId));
    },

    async shareAsset(assetId: string, anchor: ShareAnchorRect): Promise<ShareOutcome> {
      return unwrapSpectaResult(await shareAssetCmd(assetId, anchor));
    },

    async copyAssetGroupToClipboard(groupId: string): Promise<ShareOutcome> {
      return unwrapSpectaResult(await copyGroup(groupId));
    },

    async shareAssetGroup(groupId: string, anchor: ShareAnchorRect): Promise<ShareOutcome> {
      return unwrapSpectaResult(await shareGroupCmd(groupId, anchor));
    },

    async copyClassroomPhotosToClipboard(photoIds: string[]): Promise<ShareOutcome> {
      return unwrapSpectaResult(await copyClassroomPhotosCmd(photoIds));
    },

    async getFaceEnrolmentPreviewDataUrl(referenceId: string): Promise<string | null> {
      return unwrapSpectaResult(await getFaceEnrolmentPreviewCmd(referenceId));
    },

    async getLocalImagePreviewDataUrl(sourcePath: string): Promise<string> {
      return unwrapSpectaResult(await getLocalImagePreviewCmd(sourcePath));
    },

    async onFaceAnalysisUpdated(handler: (activityId: string) => void): Promise<() => void> {
      return listenFaceAnalysisUpdated(handler);
    },

    async revealPathInFinder(filePath: string): Promise<void> {
      await revealPath(filePath);
    },

    async openInboxFolderInFinder(): Promise<void> {
      unwrapSpectaResult(await openInboxFolder());
    },

    async openInboxFileInDefaultApp(relativePath: string): Promise<void> {
      unwrapSpectaResult(await openInboxFile(relativePath));
    },

    async revealInboxFileInFinder(relativePath: string): Promise<void> {
      unwrapSpectaResult(await revealInboxFile(relativePath));
    },

    async onInboxChanged(handler: () => void): Promise<() => void> {
      return listenInboxChanged(handler);
    },

    async onVaultChanged(handler: () => void): Promise<() => void> {
      return listenVaultChanged(handler);
    },

    async getInboxOfficeThumbnailUrl(
      relativePath: string,
      bucket: ThumbnailBucket
    ): Promise<string | null> {
      const cachedPath = unwrapSpectaResult(await getInboxOfficeThumb(relativePath, bucket));
      return cachedPath ? toFileSrc(cachedPath) : null;
    },

    async openInboxQuickLook(
      relativePath: string,
      mode: QuickLookMode = 'open'
    ): Promise<void> {
      unwrapSpectaResult(await openInboxQL(relativePath, mode));
    },

    async onDockFilesDropped(
      handler: (event: DockFilesDroppedEvent) => void
    ): Promise<() => void> {
      return listenDockDrops(handler);
    },

    async takePendingDockDrops(): Promise<string[]> {
      return unwrapSpectaResult(await takeDockDrops());
    },

    async listPrinters(): Promise<PrinterConfig[]> {
      return unwrapSpectaResult(await listPrintersCmd());
    },

    async savePrinters(printers: PrinterConfig[]): Promise<PrinterConfig[]> {
      return unwrapSpectaResult(await savePrintersCmd(printers));
    },

    async listCupsQueues(): Promise<string[]> {
      return unwrapSpectaResult(await listCupsQueuesCmd());
    },

    async listMacOsPrintPresets(cupsQueue: string): Promise<string[]> {
      return unwrapSpectaResult(await listMacosPrintPresetsCmd(cupsQueue));
    },

    async listMacOsPrintPresetsWithAuth(cupsQueue: string): Promise<MacOsPresetInfo[]> {
      return unwrapSpectaResult(await listMacosPrintPresetsWithAuthCmd(cupsQueue));
    },

    async inspectPrinterPreflight(printer: PrinterConfig): Promise<PrinterPreflightDiagnostics> {
      return unwrapSpectaResult(await inspectPrinterPreflightCmd(printer));
    },

    async getPrinterStatus(printer: PrinterConfig): Promise<PrinterStatus> {
      return unwrapSpectaResult(await getPrinterStatusCmd(printer));
    },

    async preparePrintBatch(input: PreparePrintBatchInput): Promise<BatchPlan> {
      return unwrapSpectaResult(await preparePrintBatchCmd(input));
    },

    async submitPrintBatch(input: SubmitPrintBatchInput): Promise<BatchSubmitReport> {
      return unwrapSpectaResult(await submitPrintBatchCmd(input));
    },

    async getLocalSyncStatus(): Promise<LocalSyncStatus> {
      return unwrapSpectaResult(await getLocalSyncStatusCmd());
    },

    async setLocalSyncEnabled(enabled: boolean): Promise<LocalSyncStatus> {
      return unwrapSpectaResult(await setLocalSyncEnabledCmd(enabled));
    },

    async regenerateSyncPairingCode(preferredHost: string | null = null): Promise<QrPairingPayload> {
      return unwrapSpectaResult(await regenerateSyncPairingCodeCmd(preferredHost));
    },

    async listPairedDevices(): Promise<PairedDeviceInfo[]> {
      return unwrapSpectaResult(await listPairedDevicesCmd());
    },

    async revokePairedDevice(deviceId: string): Promise<boolean> {
      return unwrapSpectaResult(await revokePairedDeviceCmd(deviceId));
    },
  };
}
