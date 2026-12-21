import { describe, expect, it, vi } from 'vitest';
import {
  createCachedPdfRenderer,
  createPdfJsRenderer,
  isPdfRenderAbortedError,
} from './pdfRenderer';

describe('PdfRenderer seam & session cache', () => {
  it('caches thumbnail data URLs per session, exposes synchronous cache lookups, and deduplicates concurrent requests', async () => {
    const renderThumbnail = vi.fn(
      async (url: string, maxWidth?: number) => `data:image/png;base64,thumb:${url}:${maxWidth ?? 360}`
    );
    const getPageCount = vi.fn(async () => 3);
    const renderPageToCanvas = vi.fn(async () => ({ width: 600, height: 800 }));

    const cached = createCachedPdfRenderer({
      renderThumbnail,
      getPageCount,
      renderPageToCanvas,
      clearCache: () => {},
    });

    expect(cached.getCachedThumbnail?.('asset://localhost/worksheet.pdf', 320)).toBeNull();

    const [first, second] = await Promise.all([
      cached.renderThumbnail('asset://localhost/worksheet.pdf', 320),
      cached.renderThumbnail('asset://localhost/worksheet.pdf', 320),
    ]);
    const third = await cached.renderThumbnail('asset://localhost/worksheet.pdf', 320);

    expect(first).toBe('data:image/png;base64,thumb:asset://localhost/worksheet.pdf:320');
    expect(second).toBe(first);
    expect(third).toBe(first);
    expect(cached.getCachedThumbnail?.('asset://localhost/worksheet.pdf', 320)).toBe(first);
    expect(renderThumbnail).toHaveBeenCalledTimes(1);

    // Clearing cache forces a fresh render
    cached.clearCache();
    expect(cached.getCachedThumbnail?.('asset://localhost/worksheet.pdf', 320)).toBeNull();
    await cached.renderThumbnail('asset://localhost/worksheet.pdf', 320);
    expect(renderThumbnail).toHaveBeenCalledTimes(2);
  });

  it('aborts an in-flight thumbnail only when all waiters abort', async () => {
    let innerAborted = false;
    let resolveInner!: (value: string) => void;
    const renderThumbnail = vi.fn(
      (_url: string, _maxWidth?: number, opts?: { signal?: AbortSignal }) =>
        new Promise<string>((resolve) => {
          resolveInner = resolve;
          opts?.signal?.addEventListener('abort', () => {
            innerAborted = true;
          });
        })
    );

    const cached = createCachedPdfRenderer({
      renderThumbnail,
      getPageCount: vi.fn(async () => 1),
      renderPageToCanvas: vi.fn(async () => ({ width: 100, height: 100 })),
      clearCache: () => {},
    });

    const c1 = new AbortController();
    const c2 = new AbortController();
    const p1 = cached.renderThumbnail('asset://localhost/a.pdf', 360, { signal: c1.signal });
    const p2 = cached.renderThumbnail('asset://localhost/a.pdf', 360, { signal: c2.signal });

    // Aborting only one waiter must NOT abort the shared inner render
    c1.abort();
    await expect(p1).rejects.toSatisfy((err: unknown) => isPdfRenderAbortedError(err));
    expect(innerAborted).toBe(false);

    resolveInner('data:image/png;base64,ok');
    await expect(p2).resolves.toBe('data:image/png;base64,ok');
  });

  it('prefers nativeThumbnailResolver when available and caches across widths', async () => {
    const nativeResolver = vi.fn(async (assetId: string) => `asset://localhost/cache/${assetId}.jpg`);
    const renderer = createPdfJsRenderer({ nativeThumbnailResolver: nativeResolver });

    const gridThumb = await renderer.renderThumbnail('asset://localhost/doc.pdf', 360, {
      assetId: 'asset-42',
    });
    const listThumb = await renderer.renderThumbnail('asset://localhost/doc.pdf', 120, {
      assetId: 'asset-42',
    });

    expect(gridThumb).toBe('asset://localhost/cache/asset-42.jpg');
    expect(listThumb).toBe('asset://localhost/cache/asset-42.jpg');
    expect(nativeResolver).toHaveBeenCalledTimes(1);
    expect(renderer.getCachedThumbnail?.('asset://localhost/doc.pdf', 360)).toBe(gridThumb);
  });

  it('creates independent PdfJsRenderer instances per App mount instead of a global singleton', () => {
    const first = createPdfJsRenderer();
    const second = createPdfJsRenderer();

    expect(first).not.toBe(second);
    expect(typeof first.renderThumbnail).toBe('function');
    expect(typeof first.getPageCount).toBe('function');
    expect(typeof first.renderPageToCanvas).toBe('function');
    expect(typeof first.clearCache).toBe('function');
  });

  it('invalidates cached thumbnails when cacheKey changes or invalidateAsset is called', async () => {
    let renderCount = 0;
    const renderThumbnail = vi.fn(
      async (url: string, maxWidth?: number, options?: { cacheKey?: string }) =>
        `data:image/png;base64,thumb:${++renderCount}:${url}:${maxWidth ?? 360}:${options?.cacheKey ?? 'none'}`
    );
    const innerInvalidate = vi.fn();

    const cached = createCachedPdfRenderer({
      renderThumbnail,
      getPageCount: vi.fn(async () => 2),
      renderPageToCanvas: vi.fn(async () => ({ width: 500, height: 700 })),
      invalidateAsset: innerInvalidate,
      clearCache: () => {},
    });

    const url = 'asset://localhost/Vault/assets/asset-1/worksheet.pdf';
    const otherUrl = 'asset://localhost/Vault/assets/asset-2/poster.pdf';

    const v1 = await cached.renderThumbnail(url, 360, { assetId: 'asset-1', cacheKey: 'sha-v1' });
    const other = await cached.renderThumbnail(otherUrl, 360, { assetId: 'asset-2', cacheKey: 'sha-other' });

    // Same URL & cacheKey hits cache
    expect(cached.getCachedThumbnail?.(url, 360, 'sha-v1')).toBe(v1);
    expect(await cached.renderThumbnail(url, 360, { assetId: 'asset-1', cacheKey: 'sha-v1' })).toBe(v1);
    expect(renderThumbnail).toHaveBeenCalledTimes(2);

    // Same URL with a new cacheKey (same-filename replacement) misses cache and re-renders
    expect(cached.getCachedThumbnail?.(url, 360, 'sha-v2')).toBeNull();
    const v2 = await cached.renderThumbnail(url, 360, { assetId: 'asset-1', cacheKey: 'sha-v2' });
    expect(v2).not.toBe(v1);
    expect(renderThumbnail).toHaveBeenCalledTimes(3);

    // invalidateAsset evicts asset-1 entries while keeping asset-2 intact
    cached.invalidateAsset?.('asset-1');
    expect(innerInvalidate).toHaveBeenCalledWith('asset-1');
    expect(cached.getCachedThumbnail?.(url, 360, 'sha-v1')).toBeNull();
    expect(cached.getCachedThumbnail?.(url, 360, 'sha-v2')).toBeNull();
    expect(cached.getCachedThumbnail?.(otherUrl, 360, 'sha-other')).toBe(other);
  });

  it('busts nativeThumbnailResolver cache when cacheKey changes or invalidateAsset is called', async () => {
    const nativeResolver = vi.fn(async (assetId: string) => `asset://localhost/cache/${assetId}.jpg`);
    const renderer = createPdfJsRenderer({ nativeThumbnailResolver: nativeResolver });
    const pdfUrl = 'asset://localhost/Vault/assets/asset-99/sheet.pdf';

    const first = await renderer.renderThumbnail(pdfUrl, 360, {
      assetId: 'asset-99',
      cacheKey: 'rev-1',
    });
    expect(first).toBe('asset://localhost/cache/asset-99.jpg?ck=rev-1');
    expect(nativeResolver).toHaveBeenCalledTimes(1);

    // New cacheKey re-invokes resolver and updates cache-busting query param
    const second = await renderer.renderThumbnail(pdfUrl, 360, {
      assetId: 'asset-99',
      cacheKey: 'rev-2',
    });
    expect(second).toBe('asset://localhost/cache/asset-99.jpg?ck=rev-2');
    expect(nativeResolver).toHaveBeenCalledTimes(2);

    // invalidateAsset clears native cache even for the same cacheKey
    renderer.invalidateAsset?.('asset-99');
    await renderer.renderThumbnail(pdfUrl, 360, {
      assetId: 'asset-99',
      cacheKey: 'rev-2',
    });
    expect(nativeResolver).toHaveBeenCalledTimes(3);
  });
});
