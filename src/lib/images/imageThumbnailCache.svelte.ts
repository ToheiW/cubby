import type { DesktopShellAdapter, ThumbnailBucket } from '$lib/adapter/desktopShell';
import { appendCacheBustVersion } from '$lib/office/officeThumbnailCache.svelte';

export interface ImageThumbnailRequestOptions {
  sizeBytes?: number;
  modifiedAt?: string;
}

export interface ImageThumbnailCache {
  readonly revision: number;
  readonly hasImageAssetThumbnailer: boolean;
  readonly hasClassroomPhotoThumbnailer: boolean;
  readonly hasClassroomAvatarThumbnailer: boolean;
  readonly hasInboxImageThumbnailer: boolean;
  getCachedImageAssetUrl(
    assetId: string,
    bucket: ThumbnailBucket,
    options?: ImageThumbnailRequestOptions
  ): string | null | undefined;
  getImageAssetThumbnailUrl(
    assetId: string,
    bucket: ThumbnailBucket,
    options?: ImageThumbnailRequestOptions
  ): Promise<string | null>;
  getCachedClassroomPhotoUrl(
    relativePath: string,
    bucket: ThumbnailBucket
  ): string | null | undefined;
  getClassroomPhotoThumbnailUrl(
    relativePath: string,
    bucket: ThumbnailBucket
  ): Promise<string | null>;
  getCachedClassroomAvatarUrl(
    relativePath: string,
    bucket: ThumbnailBucket
  ): string | null | undefined;
  getClassroomAvatarThumbnailUrl(
    relativePath: string,
    bucket: ThumbnailBucket
  ): Promise<string | null>;
  getCachedInboxImageUrl(
    relativePath: string,
    bucket: ThumbnailBucket,
    options?: ImageThumbnailRequestOptions
  ): string | null | undefined;
  getInboxImageThumbnailUrl(
    relativePath: string,
    bucket: ThumbnailBucket,
    options?: ImageThumbnailRequestOptions
  ): Promise<string | null>;
  revalidate(): void;
  clearCache(): void;
}

type ImageThumbnailSource = Partial<
  Pick<
    DesktopShellAdapter,
    | 'getImageAssetThumbnailUrl'
    | 'getClassroomPhotoThumbnailUrl'
    | 'getClassroomAvatarThumbnailUrl'
    | 'getInboxImageThumbnailUrl'
  >
>;

interface CacheEntry {
  rawUrl: string | null;
  displayUrl: string | null;
  sizeBytes?: number;
  modifiedAt?: string;
}

const OPAQUE_RASTER_EXTS = new Set(['heic', 'heif', 'jpg', 'jpeg', 'tif', 'tiff', 'bmp']);
const ALPHA_RASTER_EXTS = new Set(['png', 'webp']);
const LARGE_ALPHA_IMAGE_THRESHOLD_BYTES = 2 * 1024 * 1024;

function extractExtension(filenameOrPath: string | null | undefined): string {
  if (!filenameOrPath) {
    return '';
  }
  const clean = filenameOrPath.split('?')[0].split('#')[0];
  const dot = clean.lastIndexOf('.');
  if (dot < 0 || dot === clean.length - 1) {
    return '';
  }
  return clean.slice(dot + 1).toLowerCase();
}

/**
 * Determines whether a curriculum Image Asset (or Inbox image) should use a disk-cached
 * downscaled JPEG thumbnail. Always thumbnails HEIC/HEIF and opaque camera formats, while
 * keeping small PNG/WebP clip-art lossless with native transparency and preserving GIF/SVG.
 */
export function shouldUseImageAssetThumbnail(
  filenameOrPath: string | null | undefined,
  sizeBytes?: number
): boolean {
  const ext = extractExtension(filenameOrPath);
  if (OPAQUE_RASTER_EXTS.has(ext)) {
    return true;
  }
  if (ALPHA_RASTER_EXTS.has(ext)) {
    return sizeBytes !== undefined && sizeBytes > LARGE_ALPHA_IMAGE_THRESHOLD_BYTES;
  }
  return false;
}

/**
 * Determines whether a Classroom Photo, Activity Cover, or Student Avatar path should use a
 * disk-cached downscaled JPEG thumbnail (all raster photo formats, preserving GIF/SVG).
 */
export function shouldUseClassroomImageThumbnail(
  relativePath: string | null | undefined
): boolean {
  const ext = extractExtension(relativePath);
  return OPAQUE_RASTER_EXTS.has(ext) || ALPHA_RASTER_EXTS.has(ext);
}

export function createImageThumbnailCache(source: ImageThumbnailSource): ImageThumbnailCache {
  const urlCache = new Map<string, CacheEntry>();
  const lastResolved = new Map<string, CacheEntry>();
  const inFlight = new Map<string, Promise<string | null>>();
  let cacheGeneration = 0;
  let revision = $state(0);

  function matchesOptions(entry: CacheEntry, options?: ImageThumbnailRequestOptions): boolean {
    const sizeBytes = options?.sizeBytes;
    const modifiedAt = options?.modifiedAt;
    const sizeChanged =
      sizeBytes !== undefined &&
      entry.sizeBytes !== undefined &&
      entry.sizeBytes !== sizeBytes;
    const modifiedChanged =
      modifiedAt !== undefined &&
      entry.modifiedAt !== undefined &&
      entry.modifiedAt !== modifiedAt;
    return !sizeChanged && !modifiedChanged;
  }

  function peekEntry(
    key: string,
    options?: ImageThumbnailRequestOptions
  ): string | null | undefined {
    const cached = urlCache.get(key);
    if (cached === undefined) {
      return undefined;
    }
    if (!matchesOptions(cached, options)) {
      return undefined;
    }
    return cached.displayUrl;
  }

  function loadEntry(
    key: string,
    fetcher: () => Promise<string | null>,
    options?: ImageThumbnailRequestOptions
  ): Promise<string | null> {
    const sizeBytes = options?.sizeBytes;
    const modifiedAt = options?.modifiedAt;
    const cached = urlCache.get(key);
    if (cached !== undefined) {
      if (matchesOptions(cached, options)) {
        return Promise.resolve(cached.displayUrl);
      }
      urlCache.delete(key);
      inFlight.delete(key);
    }

    const existing = inFlight.get(key);
    if (existing) {
      return existing;
    }

    const requestGeneration = cacheGeneration;
    const requestRevision = revision;
    const promise = fetcher()
      .then((rawUrl) => {
        const prev = lastResolved.get(key);
        let displayUrl: string | null;
        if (rawUrl === null) {
          displayUrl = null;
        } else {
          const unchangedFromPrev =
            prev !== undefined &&
            prev.rawUrl === rawUrl &&
            matchesOptions(prev, options);
          if (unchangedFromPrev) {
            displayUrl = prev.displayUrl;
          } else if (requestRevision > 0) {
            displayUrl = appendCacheBustVersion(rawUrl, requestRevision);
          } else if (prev !== undefined) {
            displayUrl = appendCacheBustVersion(rawUrl, 1);
          } else {
            displayUrl = rawUrl;
          }
        }

        if (requestGeneration === cacheGeneration) {
          const entry: CacheEntry = { rawUrl, displayUrl, sizeBytes, modifiedAt };
          urlCache.set(key, entry);
          lastResolved.set(key, entry);
          inFlight.delete(key);
        }
        return displayUrl;
      })
      .catch((err) => {
        if (requestGeneration === cacheGeneration) {
          inFlight.delete(key);
        }
        throw err;
      });

    inFlight.set(key, promise);
    return promise;
  }

  return {
    get revision(): number {
      return revision;
    },

    get hasImageAssetThumbnailer(): boolean {
      return typeof source.getImageAssetThumbnailUrl === 'function';
    },

    get hasClassroomPhotoThumbnailer(): boolean {
      return typeof source.getClassroomPhotoThumbnailUrl === 'function';
    },

    get hasClassroomAvatarThumbnailer(): boolean {
      return typeof source.getClassroomAvatarThumbnailUrl === 'function';
    },

    get hasInboxImageThumbnailer(): boolean {
      return typeof source.getInboxImageThumbnailUrl === 'function';
    },

    getCachedImageAssetUrl(
      assetId: string,
      bucket: ThumbnailBucket,
      options?: ImageThumbnailRequestOptions
    ): string | null | undefined {
      return peekEntry(`asset::${assetId}::${bucket}`, options);
    },

    getImageAssetThumbnailUrl(
      assetId: string,
      bucket: ThumbnailBucket,
      options?: ImageThumbnailRequestOptions
    ): Promise<string | null> {
      const fetchThumb = source.getImageAssetThumbnailUrl;
      if (!fetchThumb) {
        return Promise.resolve(null);
      }
      return loadEntry(
        `asset::${assetId}::${bucket}`,
        () => fetchThumb.call(source, assetId, bucket),
        options
      );
    },

    getCachedClassroomPhotoUrl(
      relativePath: string,
      bucket: ThumbnailBucket
    ): string | null | undefined {
      return peekEntry(`classroom-photo::${relativePath}::${bucket}`);
    },

    getClassroomPhotoThumbnailUrl(
      relativePath: string,
      bucket: ThumbnailBucket
    ): Promise<string | null> {
      const fetchThumb = source.getClassroomPhotoThumbnailUrl;
      if (!fetchThumb) {
        return Promise.resolve(null);
      }
      return loadEntry(
        `classroom-photo::${relativePath}::${bucket}`,
        () => fetchThumb.call(source, relativePath, bucket)
      );
    },

    getCachedClassroomAvatarUrl(
      relativePath: string,
      bucket: ThumbnailBucket
    ): string | null | undefined {
      return peekEntry(`classroom-avatar::${relativePath}::${bucket}`);
    },

    getClassroomAvatarThumbnailUrl(
      relativePath: string,
      bucket: ThumbnailBucket
    ): Promise<string | null> {
      const fetchThumb = source.getClassroomAvatarThumbnailUrl;
      if (!fetchThumb) {
        return Promise.resolve(null);
      }
      return loadEntry(
        `classroom-avatar::${relativePath}::${bucket}`,
        () => fetchThumb.call(source, relativePath, bucket)
      );
    },

    getCachedInboxImageUrl(
      relativePath: string,
      bucket: ThumbnailBucket,
      options?: ImageThumbnailRequestOptions
    ): string | null | undefined {
      return peekEntry(`inbox-img::${relativePath}::${bucket}`, options);
    },

    getInboxImageThumbnailUrl(
      relativePath: string,
      bucket: ThumbnailBucket,
      options?: ImageThumbnailRequestOptions
    ): Promise<string | null> {
      const fetchThumb = source.getInboxImageThumbnailUrl;
      if (!fetchThumb) {
        return Promise.resolve(null);
      }
      return loadEntry(
        `inbox-img::${relativePath}::${bucket}`,
        () => fetchThumb.call(source, relativePath, bucket),
        options
      );
    },

    revalidate(): void {
      cacheGeneration += 1;
      revision += 1;
      urlCache.clear();
      inFlight.clear();
    },

    clearCache(): void {
      cacheGeneration += 1;
      revision = 0;
      urlCache.clear();
      lastResolved.clear();
      inFlight.clear();
    },
  };
}
