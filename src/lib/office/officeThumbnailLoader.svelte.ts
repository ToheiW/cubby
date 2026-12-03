import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
import type { Asset } from '$lib/types';
import type { OfficeThumbnailCache } from './officeThumbnailCache.svelte';

export interface OfficeThumbnailLoader {
  readonly url: string | null;
  readonly isLoading: boolean;
  readonly hasError: boolean;
  markImageError(): void;
}

export function createOfficeThumbnailLoader(
  cache: OfficeThumbnailCache,
  bucket: ThumbnailBucket,
  getAsset: () => Pick<Asset, 'id' | 'kind' | 'isMissing' | 'sizeBytes'>
): OfficeThumbnailLoader {
  let url = $state<string | null>(null);
  let isLoading = $state(false);
  let hasError = $state(false);
  let loadedAssetId: string | null = null;

  $effect(() => {
    const asset = getAsset();
    const currentId = asset.id;
    const currentKind = asset.kind;
    const isMissing = asset.isMissing;
    const currentSizeBytes = asset.sizeBytes;
    void cache.revision;

    if (isMissing || currentKind !== 'office') {
      loadedAssetId = null;
      url = null;
      hasError = false;
      isLoading = false;
      return;
    }

    const isSameAssetRefresh = loadedAssetId === currentId;
    loadedAssetId = currentId;

    let cancelled = false;
    if (!isSameAssetRefresh) {
      url = null;
      hasError = false;
      isLoading = true;
    }

    void cache
      .getThumbnailUrl(currentId, bucket, { sizeBytes: currentSizeBytes })
      .then((nextUrl) => {
        if (!cancelled) {
          hasError = false;
          url = nextUrl;
          isLoading = false;
        }
      })
      .catch(() => {
        if (!cancelled) {
          hasError = true;
          url = null;
          isLoading = false;
        }
      });

    return () => {
      cancelled = true;
    };
  });

  return {
    get url() {
      return url;
    },
    get isLoading() {
      return isLoading;
    },
    get hasError() {
      return hasError;
    },
    markImageError() {
      hasError = true;
    },
  };
}
