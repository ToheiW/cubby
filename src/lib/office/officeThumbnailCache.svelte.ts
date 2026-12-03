import type { DesktopShellAdapter, ThumbnailBucket } from '$lib/adapter/desktopShell';

export interface OfficeThumbnailRequestOptions {
  sizeBytes?: number;
}

export interface OfficeThumbnailCache {
  readonly revision: number;
  getThumbnailUrl(
    assetId: string,
    bucket: ThumbnailBucket,
    options?: OfficeThumbnailRequestOptions
  ): Promise<string | null>;
  revalidate(): void;
  clearCache(): void;
}

type OfficeThumbnailSource = Pick<DesktopShellAdapter, 'getOfficeThumbnailUrl'>;

interface CacheEntry {
  rawUrl: string | null;
  displayUrl: string | null;
  sizeBytes?: number;
}

export function appendCacheBustVersion(url: string, version: number): string {
  if (version <= 0 || url.startsWith('data:')) {
    return url;
  }
  const hashIndex = url.indexOf('#');
  const base = hashIndex >= 0 ? url.slice(0, hashIndex) : url;
  const hash = hashIndex >= 0 ? url.slice(hashIndex) : '';
  const separator = base.includes('?') ? '&' : '?';
  return `${base}${separator}v=${version}${hash}`;
}

export function createOfficeThumbnailCache(source: OfficeThumbnailSource): OfficeThumbnailCache {
  const urlCache = new Map<string, CacheEntry>();
  const lastResolved = new Map<string, CacheEntry>();
  const inFlight = new Map<string, Promise<string | null>>();
  let cacheGeneration = 0;
  let revision = $state(0);

  return {
    get revision(): number {
      return revision;
    },

    getThumbnailUrl(
      assetId: string,
      bucket: ThumbnailBucket,
      options?: OfficeThumbnailRequestOptions
    ): Promise<string | null> {
      const key = `${assetId}::${bucket}`;
      const sizeBytes = options?.sizeBytes;
      const cached = urlCache.get(key);
      if (cached !== undefined) {
        const sizeChanged =
          sizeBytes !== undefined &&
          cached.sizeBytes !== undefined &&
          cached.sizeBytes !== sizeBytes;
        if (!sizeChanged) {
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
      const promise = source
        .getOfficeThumbnailUrl(assetId, bucket)
        .then((rawUrl) => {
          const prev = lastResolved.get(key);
          let displayUrl: string | null;
          if (rawUrl === null) {
            displayUrl = null;
          } else {
            const unchangedFromPrev =
              prev !== undefined &&
              prev.rawUrl === rawUrl &&
              (sizeBytes === undefined ||
                prev.sizeBytes === undefined ||
                prev.sizeBytes === sizeBytes);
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
            const entry: CacheEntry = { rawUrl, displayUrl, sizeBytes };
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
