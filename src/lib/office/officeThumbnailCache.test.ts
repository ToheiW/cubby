import { describe, expect, it, vi } from 'vitest';
import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
import { createOfficeThumbnailCache } from './officeThumbnailCache';

describe('OfficeThumbnailCache', () => {
  it('caches resolved URLs per (assetId, bucket) and deduplicates concurrent in-flight calls', async () => {
    let resolveFirst!: (value: string | null) => void;
    const getOfficeThumbnailUrl = vi.fn(
      (assetId: string, bucket: ThumbnailBucket): Promise<string | null> => {
        if (assetId === 'a1' && bucket === 'thumbnail') {
          return new Promise<string | null>((resolve) => {
            resolveFirst = resolve;
          });
        }
        return Promise.resolve(`asset://thumb/${assetId}/${bucket}.png`);
      }
    );

    const cache = createOfficeThumbnailCache({ getOfficeThumbnailUrl });

    const p1 = cache.getThumbnailUrl('a1', 'thumbnail');
    const p2 = cache.getThumbnailUrl('a1', 'thumbnail');
    const pInspector = cache.getThumbnailUrl('a1', 'inspector');

    expect(getOfficeThumbnailUrl).toHaveBeenCalledTimes(2);
    resolveFirst('asset://thumb/a1/thumbnail.png');

    const [r1, r2, rInspector] = await Promise.all([p1, p2, pInspector]);
    expect(r1).toBe('asset://thumb/a1/thumbnail.png');
    expect(r2).toBe(r1);
    expect(rInspector).toBe('asset://thumb/a1/inspector.png');

    // Warm hit serves from memory without invoking shell again
    const r3 = await cache.getThumbnailUrl('a1', 'thumbnail');
    expect(r3).toBe(r1);
    expect(getOfficeThumbnailUrl).toHaveBeenCalledTimes(2);
  });

  it('caches null unavailable results for the session but never caches rejected errors', async () => {
    let attempts = 0;
    const getOfficeThumbnailUrl = vi.fn(async (assetId: string): Promise<string | null> => {
      if (assetId === 'unavailable') {
        return null;
      }
      attempts += 1;
      if (attempts === 1) {
        throw new Error('Transient IPC failure');
      }
      return 'asset://recovered.png';
    });

    const cache = createOfficeThumbnailCache({ getOfficeThumbnailUrl });

    expect(await cache.getThumbnailUrl('unavailable', 'thumbnail')).toBeNull();
    expect(await cache.getThumbnailUrl('unavailable', 'thumbnail')).toBeNull();
    expect(getOfficeThumbnailUrl).toHaveBeenCalledTimes(1);

    await expect(cache.getThumbnailUrl('flaky', 'thumbnail')).rejects.toThrow(
      'Transient IPC failure'
    );
    expect(await cache.getThumbnailUrl('flaky', 'thumbnail')).toBe('asset://recovered.png');
    expect(getOfficeThumbnailUrl).toHaveBeenCalledTimes(3);
  });

  it('clears cache on Vault switch and prevents stale in-flight requests from repopulating it', async () => {
    let resolveStale!: (value: string | null) => void;
    let callNum = 0;
    const getOfficeThumbnailUrl = vi.fn((): Promise<string | null> => {
      callNum += 1;
      if (callNum === 1) {
        return new Promise((resolve) => {
          resolveStale = resolve;
        });
      }
      return Promise.resolve('asset://fresh-vault.png');
    });

    const cache = createOfficeThumbnailCache({ getOfficeThumbnailUrl });

    const stalePromise = cache.getThumbnailUrl('same-id', 'thumbnail');
    cache.clearCache();

    // Even after stale request settles, it must not poison the cleared cache
    resolveStale('asset://old-vault.png');
    expect(await stalePromise).toBe('asset://old-vault.png');

    const fresh = await cache.getThumbnailUrl('same-id', 'thumbnail');
    expect(fresh).toBe('asset://fresh-vault.png');
    expect(getOfficeThumbnailUrl).toHaveBeenCalledTimes(2);
  });
});
