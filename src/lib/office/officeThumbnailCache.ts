import type { DesktopShellAdapter, ThumbnailBucket } from '$lib/adapter/desktopShell';

export interface OfficeThumbnailCache {
  getThumbnailUrl(assetId: string, bucket: ThumbnailBucket): Promise<string | null>;
  clearCache(): void;
}

type OfficeThumbnailSource = Pick<DesktopShellAdapter, 'getOfficeThumbnailUrl'>;

export function createOfficeThumbnailCache(source: OfficeThumbnailSource): OfficeThumbnailCache {
  const urlCache = new Map<string, string | null>();
  const inFlight = new Map<string, Promise<string | null>>();
  let cacheGeneration = 0;

  return {
    getThumbnailUrl(assetId: string, bucket: ThumbnailBucket): Promise<string | null> {
      const key = `${assetId}::${bucket}`;
      if (urlCache.has(key)) {
        return Promise.resolve(urlCache.get(key) ?? null);
      }

      const existing = inFlight.get(key);
      if (existing) {
        return existing;
      }

      const requestGeneration = cacheGeneration;
      const promise = source
        .getOfficeThumbnailUrl(assetId, bucket)
        .then((url) => {
          if (requestGeneration === cacheGeneration) {
            urlCache.set(key, url);
            inFlight.delete(key);
          }
          return url;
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

    clearCache(): void {
      cacheGeneration += 1;
      urlCache.clear();
      inFlight.clear();
    },
  };
}
