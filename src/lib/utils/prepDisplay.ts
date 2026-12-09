import type {
  PrepChecklistAssetItem,
  PrepChecklistDaySummary,
  PrepChecklistPlacedItemSummary,
} from '$lib/types';

export interface DayPrepPillInfo {
  label: string;
  isReady: boolean;
}

export function formatRemainingPrepCounts(
  remainingPrintCount: number,
  remainingOtherPrepCount: number
): string {
  const parts: string[] = [];
  if (remainingPrintCount > 0) {
    parts.push(`${remainingPrintCount} to print`);
  }
  if (remainingOtherPrepCount > 0) {
    parts.push(`${remainingOtherPrepCount} to prep`);
  }
  return parts.join(' · ');
}

export function formatDayPrepPill(summary: PrepChecklistDaySummary | undefined): DayPrepPillInfo | null {
  if (!summary || summary.isDayOff || summary.totalAssets === 0) {
    return null;
  }
  if (summary.isReady) {
    return { label: 'Ready', isReady: true };
  }
  const label =
    formatRemainingPrepCounts(summary.remainingPrintCount, summary.remainingOtherPrepCount) ||
    `${summary.remainingTotalCount} to prep`;
  return { label, isReady: false };
}

export function buildPlacementPrepTooltip(
  summary: PrepChecklistPlacedItemSummary,
  assetsById: ReadonlyMap<string, PrepChecklistAssetItem>
): string {
  if (summary.allAlreadyMade) {
    return 'Already made';
  }
  if (summary.allNoPrepNeeded) {
    return 'No prep needed';
  }
  if (summary.isReady) {
    return 'Ready';
  }

  if (summary.itemKind === 'asset' && summary.assetIds.length === 1) {
    const asset = assetsById.get(summary.assetIds[0]);
    if (asset) {
      const remainingLabels = asset.steps
        .filter((step) => !step.isCompleted)
        .map((step) => step.label);
      if (remainingLabels.length > 0) {
        return `Needs: ${remainingLabels.join(', ')}`;
      }
    }
  }

  const perAssetDetails: string[] = [];
  for (const assetId of summary.assetIds) {
    const asset = assetsById.get(assetId);
    if (!asset || asset.isReady) {
      continue;
    }
    const remainingLabels = asset.steps
      .filter((step) => !step.isCompleted)
      .map((step) => step.label);
    if (remainingLabels.length > 0) {
      perAssetDetails.push(`${asset.title}: ${remainingLabels.join(', ')}`);
    }
  }

  if (perAssetDetails.length > 0) {
    const visible = perAssetDetails.slice(0, 4);
    const extra = perAssetDetails.length - visible.length;
    const suffix = extra > 0 ? ` (+${extra} more)` : '';
    return `Needs — ${visible.join(' · ')}${suffix}`;
  }

  const fallback = formatRemainingPrepCounts(
    summary.remainingPrintCount,
    summary.remainingOtherPrepCount
  );
  return fallback ? `Needs: ${fallback}` : 'Prep remaining';
}
