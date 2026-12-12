import type { DesktopShellAdapter, ShareAnchorRect, ShareOutcome } from '$lib/adapter/desktopShell';
import { formatError } from '$lib/store/storeUtils';
import {
  formatCopySuccessToast,
  formatShareSkippedToast,
  shareTargetKey,
} from '$lib/utils/shareFeedback';

export interface ShareToast {
  id: number;
  tone: 'success' | 'error';
  title: string;
  detail: string | null;
}

export class Sharing {
  toast = $state<ShareToast | null>(null);
  private copiedTargetKey = $state<string | null>(null);
  private toastTimer: ReturnType<typeof setTimeout> | null = null;
  private copiedTargetTimer: ReturnType<typeof setTimeout> | null = null;
  private toastSeq = 0;

  constructor(private readonly shell: DesktopShellAdapter) {}

  reset(): void {
    this.dismissToast();
    if (this.copiedTargetTimer !== null) {
      clearTimeout(this.copiedTargetTimer);
      this.copiedTargetTimer = null;
    }
    this.copiedTargetKey = null;
  }

  private showToast(tone: 'success' | 'error', title: string, detail: string | null): void {
    if (this.toastTimer !== null) {
      clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    const id = ++this.toastSeq;
    this.toast = { id, tone, title, detail };
    const durationMs = tone === 'success' ? 3500 : 5000;
    this.toastTimer = setTimeout(() => {
      if (this.toast?.id === id) {
        this.toast = null;
      }
      this.toastTimer = null;
    }, durationMs);
  }

  private markCopiedTarget(key: string): void {
    if (this.copiedTargetTimer !== null) {
      clearTimeout(this.copiedTargetTimer);
      this.copiedTargetTimer = null;
    }
    this.copiedTargetKey = key;
    this.copiedTargetTimer = setTimeout(() => {
      if (this.copiedTargetKey === key) {
        this.copiedTargetKey = null;
      }
      this.copiedTargetTimer = null;
    }, 1800);
  }

  dismissToast(): void {
    if (this.toastTimer !== null) {
      clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    this.toast = null;
  }

  isCopiedTarget(key: string): boolean {
    return this.copiedTargetKey === key;
  }

  private handleCopyOutcome(targetKey: string, outcome: ShareOutcome): void {
    this.markCopiedTarget(targetKey);
    const toast = formatCopySuccessToast(outcome);
    this.showToast('success', toast.title, toast.detail);
  }

  private handleShareOutcome(outcome: ShareOutcome): void {
    const skippedToast = formatShareSkippedToast(outcome);
    if (skippedToast) {
      this.showToast('success', skippedToast.title, skippedToast.detail);
    }
  }

  async copyAssetToClipboard(assetId: string): Promise<boolean> {
    try {
      const outcome = await this.shell.copyAssetToClipboard(assetId);
      this.handleCopyOutcome(shareTargetKey('asset', assetId), outcome);
      return true;
    } catch (err) {
      this.showToast('error', 'Could not copy Asset.', formatError(err));
      return false;
    }
  }

  async shareAsset(assetId: string, anchor: ShareAnchorRect): Promise<boolean> {
    try {
      const outcome = await this.shell.shareAsset(assetId, anchor);
      this.handleShareOutcome(outcome);
      return true;
    } catch (err) {
      this.showToast('error', 'Could not open Share Sheet.', formatError(err));
      return false;
    }
  }

  async copyAssetGroupToClipboard(groupId: string): Promise<boolean> {
    try {
      const outcome = await this.shell.copyAssetGroupToClipboard(groupId);
      this.handleCopyOutcome(shareTargetKey('group', groupId), outcome);
      return true;
    } catch (err) {
      this.showToast('error', 'Could not copy Asset Group.', formatError(err));
      return false;
    }
  }

  async shareAssetGroup(groupId: string, anchor: ShareAnchorRect): Promise<boolean> {
    try {
      const outcome = await this.shell.shareAssetGroup(groupId, anchor);
      this.handleShareOutcome(outcome);
      return true;
    } catch (err) {
      this.showToast('error', 'Could not open Share Sheet.', formatError(err));
      return false;
    }
  }
}
