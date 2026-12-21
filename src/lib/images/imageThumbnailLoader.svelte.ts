import { untrack } from 'svelte';
import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
import type { Asset, InboxItem } from '$lib/types';
import {
  shouldUseClassroomImageThumbnail,
  shouldUseImageAssetThumbnail,
  type ImageThumbnailCache,
} from './imageThumbnailCache.svelte';

export interface ImageThumbnailLoader {
  /** Resolved thumbnail URL (or immediate fallback URL when thumbnailing is not applicable). */
  readonly url: string | null;
  /** True while waiting for native thumbnail generation (so callers never render raw HEIC early). */
  readonly isPending: boolean;
  /** True when serving a downscaled cached JPEG thumbnail rather than the raw original URL. */
  readonly isThumbnail: boolean;
  markImageError(): void;
}

interface ImageThumbnailRequest {
  key: string;
  signature: string;
  fallbackUrl: string;
  useNativeThumbnail: boolean;
  peekUrl: () => string | null | undefined;
  fetchUrl: () => Promise<string | null>;
}

function createParameterizedImageThumbnailLoader(
  cache: ImageThumbnailCache,
  getRequest: () => ImageThumbnailRequest | null,
  getIsVisible: () => boolean = () => true
): ImageThumbnailLoader {
  let asyncUrl = $state<string | null>(null);
  let asyncResolvedSig = $state<string | null>(null);
  let asyncIsThumbnail = $state(false);
  let failedThumbnailSig = $state<string | null>(null);
  let failedFallbackSig = $state<string | null>(null);

  let resolvedKey: string | null = null;
  let resolvedSignature: string | null = null;
  let resolvedRevision = -1;

  const requestInfo = $derived.by(() => {
    const req = getRequest();
    if (!req) {
      return null;
    }
    const sig = `${req.key}\0${req.signature}\0${req.fallbackUrl}\0${req.useNativeThumbnail ? '1' : '0'}`;
    return { req, sig };
  });

  const isVisible = $derived(getIsVisible());

  // Synchronously read warm cache or direct fallback so cached/non-thumbnailed images render on frame 0.
  const syncState = $derived.by(() => {
    const info = requestInfo;
    void cache.revision;
    if (!info) {
      return { url: null as string | null, isPending: false, isThumbnail: false };
    }
    const { req, sig } = info;
    if (!req.useNativeThumbnail) {
      if (failedFallbackSig === sig) {
        return { url: null, isPending: false, isThumbnail: false };
      }
      return { url: req.fallbackUrl || null, isPending: false, isThumbnail: false };
    }

    if (failedThumbnailSig === sig) {
      if (failedFallbackSig === sig) {
        return { url: null, isPending: false, isThumbnail: false };
      }
      return { url: req.fallbackUrl || null, isPending: false, isThumbnail: false };
    }

    const cached = req.peekUrl();
    if (cached !== undefined) {
      if (cached !== null) {
        return { url: cached, isPending: false, isThumbnail: true };
      }
      if (failedFallbackSig === sig) {
        return { url: null, isPending: false, isThumbnail: false };
      }
      return { url: req.fallbackUrl || null, isPending: false, isThumbnail: false };
    }

    if (asyncResolvedSig === sig) {
      if (asyncUrl) {
        return { url: asyncUrl, isPending: false, isThumbnail: asyncIsThumbnail };
      }
      if (failedFallbackSig === sig) {
        return { url: null, isPending: false, isThumbnail: false };
      }
      return { url: req.fallbackUrl || null, isPending: false, isThumbnail: false };
    }

    return { url: null, isPending: true, isThumbnail: false };
  });

  $effect(() => {
    const info = requestInfo;
    const currentRevision = cache.revision;
    const visible = isVisible;

    if (!info || !info.req.useNativeThumbnail) {
      resolvedKey = null;
      resolvedSignature = null;
      resolvedRevision = -1;
      asyncUrl = null;
      asyncResolvedSig = null;
      asyncIsThumbnail = false;
      return;
    }

    const { req, sig } = info;
    const isSameKey = resolvedKey === req.key;
    const isAlreadyResolved =
      isSameKey &&
      resolvedSignature === req.signature &&
      resolvedRevision === currentRevision;

    if (isAlreadyResolved) {
      return;
    }

    const cached = untrack(() => req.peekUrl());
    if (cached !== undefined) {
      resolvedKey = req.key;
      resolvedSignature = req.signature;
      resolvedRevision = currentRevision;
      asyncUrl = cached;
      asyncIsThumbnail = cached !== null;
      asyncResolvedSig = sig;
      return;
    }

    if (!isSameKey) {
      resolvedKey = null;
      resolvedSignature = null;
      resolvedRevision = -1;
      asyncUrl = null;
      asyncResolvedSig = null;
      asyncIsThumbnail = false;
    }

    if (!visible) {
      return;
    }

    let cancelled = false;
    void req
      .fetchUrl()
      .then((nextUrl) => {
        if (!cancelled) {
          resolvedKey = req.key;
          resolvedSignature = req.signature;
          resolvedRevision = currentRevision;
          asyncUrl = nextUrl;
          asyncIsThumbnail = nextUrl !== null;
          asyncResolvedSig = sig;
        }
      })
      .catch(() => {
        if (!cancelled) {
          resolvedKey = req.key;
          resolvedSignature = req.signature;
          resolvedRevision = currentRevision;
          asyncUrl = null;
          asyncIsThumbnail = false;
          asyncResolvedSig = sig;
        }
      });

    return () => {
      cancelled = true;
    };
  });

  return {
    get url() {
      return syncState.url;
    },
    get isPending() {
      return syncState.isPending;
    },
    get isThumbnail() {
      return syncState.isThumbnail;
    },
    markImageError() {
      const info = requestInfo;
      if (!info) {
        return;
      }
      if (syncState.isThumbnail) {
        failedThumbnailSig = info.sig;
      } else {
        failedFallbackSig = info.sig;
      }
    },
  };
}

export function createClassroomPhotoThumbnailLoader(
  cache: ImageThumbnailCache,
  bucket: ThumbnailBucket | (() => ThumbnailBucket),
  getTarget: () => { relativePath: string | null | undefined; fallbackUrl: string } | null,
  getIsVisible: () => boolean = () => true
): ImageThumbnailLoader {
  return createParameterizedImageThumbnailLoader(
    cache,
    () => {
      const target = getTarget();
      if (!target || !target.relativePath || !target.fallbackUrl) {
        return null;
      }
      const rel = target.relativePath;
      const resolvedBucket = typeof bucket === 'function' ? bucket() : bucket;
      const useNativeThumbnail =
        cache.hasClassroomPhotoThumbnailer && shouldUseClassroomImageThumbnail(rel);
      return {
        key: `classroom-photo::${rel}::${resolvedBucket}`,
        signature: `${rel}::${resolvedBucket}`,
        fallbackUrl: target.fallbackUrl,
        useNativeThumbnail,
        peekUrl: () => cache.getCachedClassroomPhotoUrl(rel, resolvedBucket),
        fetchUrl: () => cache.getClassroomPhotoThumbnailUrl(rel, resolvedBucket),
      };
    },
    getIsVisible
  );
}

export function createClassroomAvatarThumbnailLoader(
  cache: ImageThumbnailCache,
  bucket: ThumbnailBucket,
  getTarget: () => { relativePath: string | null | undefined; fallbackUrl: string } | null,
  getIsVisible: () => boolean = () => true
): ImageThumbnailLoader {
  return createParameterizedImageThumbnailLoader(
    cache,
    () => {
      const target = getTarget();
      if (!target || !target.relativePath || !target.fallbackUrl) {
        return null;
      }
      const rel = target.relativePath;
      const useNativeThumbnail =
        cache.hasClassroomAvatarThumbnailer && shouldUseClassroomImageThumbnail(rel);
      return {
        key: `classroom-avatar::${rel}::${bucket}`,
        signature: `${rel}::${bucket}`,
        fallbackUrl: target.fallbackUrl,
        useNativeThumbnail,
        peekUrl: () => cache.getCachedClassroomAvatarUrl(rel, bucket),
        fetchUrl: () => cache.getClassroomAvatarThumbnailUrl(rel, bucket),
      };
    },
    getIsVisible
  );
}

export function createImageAssetThumbnailLoader(
  cache: ImageThumbnailCache,
  bucket: ThumbnailBucket,
  getAsset: () => Pick<Asset, 'id' | 'kind' | 'isMissing' | 'relativePath' | 'filename' | 'sizeBytes'>,
  getFallbackUrl: () => string,
  getIsVisible: () => boolean = () => true,
  getFileRevision: () => number = () => 0
): ImageThumbnailLoader {
  return createParameterizedImageThumbnailLoader(
    cache,
    () => {
      const asset = getAsset();
      const fallbackUrl = getFallbackUrl();
      if (asset.isMissing || asset.kind !== 'image' || !fallbackUrl) {
        return null;
      }
      const fileRevision = getFileRevision();
      const modifiedAt = fileRevision > 0 ? `r${fileRevision}` : undefined;
      const filenameOrPath = asset.relativePath ?? asset.filename;
      const useNativeThumbnail =
        cache.hasImageAssetThumbnailer &&
        shouldUseImageAssetThumbnail(filenameOrPath, asset.sizeBytes);
      return {
        key: `asset-img::${asset.id}::${bucket}`,
        signature: `${asset.id}::${bucket}::${asset.relativePath ?? ''}::${asset.sizeBytes}::${modifiedAt ?? ''}`,
        fallbackUrl,
        useNativeThumbnail,
        peekUrl: () =>
          cache.getCachedImageAssetUrl(asset.id, bucket, {
            sizeBytes: asset.sizeBytes,
            modifiedAt,
          }),
        fetchUrl: () =>
          cache.getImageAssetThumbnailUrl(asset.id, bucket, {
            sizeBytes: asset.sizeBytes,
            modifiedAt,
          }),
      };
    },
    getIsVisible
  );
}

export function createInboxImageThumbnailLoader(
  cache: ImageThumbnailCache,
  bucket: ThumbnailBucket,
  getItem: () => Pick<InboxItem, 'relativePath' | 'kind' | 'sizeBytes' | 'modifiedAt'> | null,
  getFallbackUrl: () => string,
  getIsVisible: () => boolean = () => true
): ImageThumbnailLoader {
  return createParameterizedImageThumbnailLoader(
    cache,
    () => {
      const item = getItem();
      const fallbackUrl = getFallbackUrl();
      if (!item || item.kind !== 'image' || !item.relativePath || !fallbackUrl) {
        return null;
      }
      const rel = item.relativePath;
      const useNativeThumbnail =
        cache.hasInboxImageThumbnailer && shouldUseImageAssetThumbnail(rel, item.sizeBytes);
      return {
        key: `inbox-img::${rel}::${bucket}`,
        signature: `${rel}::${bucket}::${item.sizeBytes}::${item.modifiedAt}`,
        fallbackUrl,
        useNativeThumbnail,
        peekUrl: () =>
          cache.getCachedInboxImageUrl(rel, bucket, {
            sizeBytes: item.sizeBytes,
            modifiedAt: item.modifiedAt,
          }),
        fetchUrl: () =>
          cache.getInboxImageThumbnailUrl(rel, bucket, {
            sizeBytes: item.sizeBytes,
            modifiedAt: item.modifiedAt,
          }),
      };
    },
    getIsVisible
  );
}
