import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
import type { Asset, InboxItem } from '$lib/types';
import type { OfficeThumbnailCache } from './officeThumbnailCache.svelte';

export interface OfficeThumbnailLoader {
  readonly url: string | null;
  readonly isLoading: boolean;
  readonly hasError: boolean;
  markImageError(): void;
  retry(): void;
}

interface OfficeThumbnailRequest {
  key: string;
  fetchUrl: () => Promise<string | null>;
}

function createParameterizedOfficeThumbnailLoader(
  cache: OfficeThumbnailCache,
  getRequest: () => OfficeThumbnailRequest | null
): OfficeThumbnailLoader {
  let url = $state<string | null>(null);
  let isLoading = $state(false);
  let hasError = $state(false);
  let retryToken = $state(0);
  let loadedKey: string | null = null;

  $effect(() => {
    const request = getRequest();
    void cache.revision;
    void retryToken;

    if (!request) {
      loadedKey = null;
      url = null;
      hasError = false;
      isLoading = false;
      return;
    }

    const isSameKeyRefresh = loadedKey === request.key;
    loadedKey = request.key;

    let cancelled = false;
    if (!isSameKeyRefresh) {
      url = null;
      hasError = false;
      isLoading = true;
    }

    void request
      .fetchUrl()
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
    retry() {
      loadedKey = null;
      url = null;
      hasError = false;
      isLoading = true;
      retryToken += 1;
    },
  };
}

export function createOfficeThumbnailLoader(
  cache: OfficeThumbnailCache,
  bucket: ThumbnailBucket,
  getAsset: () => Pick<Asset, 'id' | 'kind' | 'isMissing' | 'sizeBytes'>
): OfficeThumbnailLoader {
  return createParameterizedOfficeThumbnailLoader(cache, () => {
    const asset = getAsset();
    const currentId = asset.id;
    const currentKind = asset.kind;
    const isMissing = asset.isMissing;
    const currentSizeBytes = asset.sizeBytes;

    if (isMissing || currentKind !== 'office') {
      return null;
    }

    return {
      key: currentId,
      fetchUrl: () => cache.getThumbnailUrl(currentId, bucket, { sizeBytes: currentSizeBytes }),
    };
  });
}

export function createInboxOfficeThumbnailLoader(
  cache: OfficeThumbnailCache,
  bucket: ThumbnailBucket,
  getItem: () => Pick<InboxItem, 'relativePath' | 'kind' | 'sizeBytes' | 'modifiedAt'>
): OfficeThumbnailLoader {
  return createParameterizedOfficeThumbnailLoader(cache, () => {
    const item = getItem();
    const currentPath = item.relativePath;
    const currentKind = item.kind;
    const currentSizeBytes = item.sizeBytes;
    const currentModifiedAt = item.modifiedAt;

    if (!currentPath || currentKind !== 'office') {
      return null;
    }

    return {
      key: currentPath,
      fetchUrl: () =>
        cache.getInboxThumbnailUrl(currentPath, bucket, {
          sizeBytes: currentSizeBytes,
          modifiedAt: currentModifiedAt,
        }),
    };
  });
}
