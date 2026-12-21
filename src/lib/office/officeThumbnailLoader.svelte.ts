import { untrack } from 'svelte';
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
  signature: string;
  fetchUrl: () => Promise<string | null>;
}

function createParameterizedOfficeThumbnailLoader(
  cache: OfficeThumbnailCache,
  getRequest: () => OfficeThumbnailRequest | null,
  getIsVisible: () => boolean = () => true
): OfficeThumbnailLoader {
  let url = $state<string | null>(null);
  let isLoading = $state(false);
  let hasError = $state(false);
  let retryToken = $state(0);

  let resolvedKey: string | null = null;
  let resolvedSignature: string | null = null;
  let resolvedRevision = -1;
  let resolvedRetryToken = -1;

  // Memoize primitive request fields via $derived so replacing `asset`/`item` with an
  // equivalent snapshot object does not re-run or tear down the fetch $effect.
  const requestSignature = $derived.by(() => {
    const req = getRequest();
    return req ? `${req.key}\0${req.signature}` : null;
  });
  const isVisible = $derived(getIsVisible());

  $effect(() => {
    const sig = requestSignature;
    const currentRevision = cache.revision;
    const currentRetryToken = retryToken;
    const visible = isVisible;

    if (sig === null) {
      resolvedKey = null;
      resolvedSignature = null;
      resolvedRevision = -1;
      resolvedRetryToken = -1;
      url = null;
      hasError = false;
      isLoading = false;
      return;
    }

    const request = untrack(() => getRequest());
    if (!request) {
      resolvedKey = null;
      resolvedSignature = null;
      resolvedRevision = -1;
      resolvedRetryToken = -1;
      url = null;
      hasError = false;
      isLoading = false;
      return;
    }

    const isSameKey = resolvedKey === request.key;
    const isAlreadyResolved =
      isSameKey &&
      resolvedSignature === request.signature &&
      resolvedRevision === currentRevision &&
      resolvedRetryToken === currentRetryToken;

    if (isAlreadyResolved) {
      return;
    }

    if (!isSameKey) {
      resolvedKey = null;
      resolvedSignature = null;
      resolvedRevision = -1;
      resolvedRetryToken = -1;
      url = null;
      hasError = false;
      isLoading = false;
    }

    if (!visible) {
      return;
    }

    const isSameKeyRefresh = isSameKey;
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
          resolvedKey = request.key;
          resolvedSignature = request.signature;
          resolvedRevision = currentRevision;
          resolvedRetryToken = currentRetryToken;
          hasError = false;
          url = nextUrl;
          isLoading = false;
        }
      })
      .catch(() => {
        if (!cancelled) {
          resolvedKey = request.key;
          resolvedSignature = request.signature;
          resolvedRevision = currentRevision;
          resolvedRetryToken = currentRetryToken;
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
      resolvedKey = null;
      resolvedSignature = null;
      resolvedRevision = -1;
      resolvedRetryToken = -1;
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
  getAsset: () => Pick<Asset, 'id' | 'kind' | 'isMissing' | 'relativePath' | 'sizeBytes'>,
  getIsVisible: () => boolean = () => true,
  getFileRevision: () => number = () => 0
): OfficeThumbnailLoader {
  return createParameterizedOfficeThumbnailLoader(
    cache,
    () => {
      const asset = getAsset();
      const currentId = asset.id;
      const currentKind = asset.kind;
      const isMissing = asset.isMissing;
      const currentSizeBytes = asset.sizeBytes;
      const fileRevision = getFileRevision();
      const modifiedAt = fileRevision > 0 ? `r${fileRevision}` : undefined;

      if (isMissing || currentKind !== 'office') {
        return null;
      }

      return {
        key: currentId,
        signature: `${currentId}::${bucket}::${asset.relativePath ?? ''}::${currentSizeBytes}::${modifiedAt ?? ''}`,
        fetchUrl: () =>
          cache.getThumbnailUrl(currentId, bucket, {
            sizeBytes: currentSizeBytes,
            modifiedAt,
          }),
      };
    },
    getIsVisible
  );
}

export function createInboxOfficeThumbnailLoader(
  cache: OfficeThumbnailCache,
  bucket: ThumbnailBucket,
  getItem: () => Pick<InboxItem, 'relativePath' | 'kind' | 'sizeBytes' | 'modifiedAt'>,
  getIsVisible: () => boolean = () => true
): OfficeThumbnailLoader {
  return createParameterizedOfficeThumbnailLoader(
    cache,
    () => {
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
        signature: `${currentPath}::${bucket}::${currentSizeBytes}::${currentModifiedAt}`,
        fetchUrl: () =>
          cache.getInboxThumbnailUrl(currentPath, bucket, {
            sizeBytes: currentSizeBytes,
            modifiedAt: currentModifiedAt,
          }),
      };
    },
    getIsVisible
  );
}
