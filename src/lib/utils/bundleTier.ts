import type { BundleSizeEstimate, BundleSizeTier } from '$lib/types';

export const WECHAT_AMBER_THRESHOLD_BYTES = 100 * 1024 * 1024;
export const WECHAT_RED_THRESHOLD_BYTES = 200 * 1024 * 1024;

export function emptyBundleEstimate(): BundleSizeEstimate {
  return {
    totalBytes: 0,
    assetCount: 0,
    missingAssets: [],
  };
}

export function getBundleSizeTier(totalBytes: number): BundleSizeTier {
  if (totalBytes > WECHAT_RED_THRESHOLD_BYTES) {
    return 'red';
  }
  if (totalBytes >= WECHAT_AMBER_THRESHOLD_BYTES) {
    return 'amber';
  }
  return 'green';
}

export interface BundleSizeTierMeta {
  readonly containerClass: string;
  readonly badgeClass: string;
  readonly label: string;
  readonly hint: string;
}

export function getBundleSizeTierMeta(tier: BundleSizeTier): BundleSizeTierMeta {
  if (tier === 'red') {
    return {
      containerClass: 'border-rose-200 bg-rose-50 text-rose-900',
      badgeClass: 'bg-rose-100 text-rose-700',
      label: 'Over 200 MB WeChat limit',
      hint: 'Large for a single WeChat transfer — you can still export now.',
    };
  }
  if (tier === 'amber') {
    return {
      containerClass: 'border-amber-200 bg-amber-50 text-amber-900',
      badgeClass: 'bg-amber-100 text-amber-800',
      label: 'Approaching WeChat limit',
      hint: 'Between 100–200 MB — double-check before sending via WeChat.',
    };
  }
  return {
    containerClass: 'border-emerald-200 bg-emerald-50/80 text-emerald-900',
    badgeClass: 'bg-emerald-100 text-emerald-800',
    label: 'WeChat ready',
    hint: 'Under 100 MB — ideal size for WeChat transfer.',
  };
}
