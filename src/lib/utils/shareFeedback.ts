import type { ShareAnchorRect, ShareOutcome } from '$lib/adapter/desktopShell';
import type { Asset, AssetGroup } from '$lib/types';

export interface ShareToastMessage {
  title: string;
  detail: string | null;
}

export function shareTargetKey(kind: 'asset' | 'group', id: string): string {
  return `${kind}:${id}`;
}

export function canShareAsset(asset: Pick<Asset, 'kind' | 'isMissing' | 'title' | 'notesMarkdown'>): boolean {
  if (asset.kind === 'text') {
    return asset.title.trim().length > 0 || asset.notesMarkdown.trim().length > 0;
  }
  return !asset.isMissing;
}

export function canShareAssetGroup(group: Pick<AssetGroup, 'assets'>): boolean {
  return group.assets.some((member) => canShareAsset(member));
}

export function getShareAnchorFromEvent(event: Event): ShareAnchorRect {
  const el = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
  if (!el) {
    return { x: 0, y: 0, width: 1, height: 1 };
  }
  const rect = el.getBoundingClientRect();
  return {
    x: rect.left,
    y: rect.top,
    width: rect.width,
    height: rect.height,
  };
}

export function formatSkippedSummary(outcome: ShareOutcome): string | null {
  const parts: string[] = [];
  if (outcome.skippedTextCount > 0) {
    parts.push(
      `${outcome.skippedTextCount} text ${outcome.skippedTextCount === 1 ? 'Asset' : 'Assets'}`
    );
  }
  if (outcome.skippedMissingCount > 0) {
    parts.push(
      `${outcome.skippedMissingCount} missing ${outcome.skippedMissingCount === 1 ? 'file' : 'files'}`
    );
  }
  if (parts.length === 0) {
    return null;
  }
  return `${parts.join(' and ')} skipped.`;
}

export function formatCopySuccessToast(outcome: ShareOutcome): ShareToastMessage {
  const skipped = formatSkippedSummary(outcome);
  if (outcome.kind === 'files') {
    const title =
      outcome.itemCount === 1
        ? 'Copied file to clipboard.'
        : `Copied ${outcome.itemCount} files to clipboard.`;
    return {
      title,
      detail: skipped ?? 'Ready to paste into WeChat or another app.',
    };
  }

  const title =
    outcome.itemCount === 1
      ? 'Copied text to clipboard.'
      : `Copied ${outcome.itemCount} text Assets to clipboard.`;
  return {
    title,
    detail: skipped ?? 'Ready to paste into WeChat or another app.',
  };
}

export function formatShareSkippedToast(outcome: ShareOutcome): ShareToastMessage | null {
  const skipped = formatSkippedSummary(outcome);
  if (!skipped) {
    return null;
  }
  const title =
    outcome.kind === 'files'
      ? outcome.itemCount === 1
        ? 'Sharing 1 file.'
        : `Sharing ${outcome.itemCount} files.`
      : outcome.itemCount === 1
        ? 'Sharing 1 text Asset.'
        : `Sharing ${outcome.itemCount} text Assets.`;
  return { title, detail: skipped };
}
