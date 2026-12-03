import type { DesktopShellAdapter, ThumbnailBucket } from '$lib/adapter/desktopShell';

export interface OfficeThumbnailRequestOptions {
  sizeBytes?: number;
  modifiedAt?: string;
}

export interface OfficeThumbnailCache {
  readonly revision: number;
  getThumbnailUrl(
    assetId: string,
    bucket: ThumbnailBucket,
    options?: OfficeThumbnailRequestOptions
  ): Promise<string | null>;
  getInboxThumbnailUrl(
    relativePath: string,
    bucket: ThumbnailBucket,
    options?: OfficeThumbnailRequestOptions
  ): Promise<string | null>;
  revalidate(): void;
  clearCache(): void;
}

type OfficeThumbnailSource = Pick<DesktopShellAdapter, 'getOfficeThumbnailUrl'> &
  Partial<Pick<DesktopShellAdapter, 'getInboxOfficeThumbnailUrl'>>;

interface CacheEntry {
  rawUrl: string | null;
  displayUrl: string | null;
  sizeBytes?: number;
  modifiedAt?: string;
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

  function loadEntry(
    key: string,
    fetcher: () => Promise<string | null>,
    options?: OfficeThumbnailRequestOptions
  ): Promise<string | null> {
    const sizeBytes = options?.sizeBytes;
    const modifiedAt = options?.modifiedAt;
    const cached = urlCache.get(key);
    if (cached !== undefined) {
      const sizeChanged =
        sizeBytes !== undefined &&
        cached.sizeBytes !== undefined &&
        cached.sizeBytes !== sizeBytes;
      const modifiedChanged =
        modifiedAt !== undefined &&
        cached.modifiedAt !== undefined &&
        cached.modifiedAt !== modifiedAt;
      if (!sizeChanged && !modifiedChanged) {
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
            (sizeBytes === undefined ||
              prev.sizeBytes === undefined ||
              prev.sizeBytes === sizeBytes) &&
            (modifiedAt === undefined ||
              prev.modifiedAt === undefined ||
              prev.modifiedAt === modifiedAt);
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

    getThumbnailUrl(
      assetId: string,
      bucket: ThumbnailBucket,
      options?: OfficeThumbnailRequestOptions
    ): Promise<string | null> {
      return loadEntry(
        `${assetId}::${bucket}`,
        () => source.getOfficeThumbnailUrl(assetId, bucket),
        options
      );
    },

    getInboxThumbnailUrl(
      relativePath: string,
      bucket: ThumbnailBucket,
      options?: OfficeThumbnailRequestOptions
    ): Promise<string | null> {
      const fetchInbox = source.getInboxOfficeThumbnailUrl;
      if (!fetchInbox) {
        return Promise.resolve(null);
      }
      return loadEntry(
        `inbox::${relativePath}::${bucket}`,
        () => fetchInbox.call(source, relativePath, bucket),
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
