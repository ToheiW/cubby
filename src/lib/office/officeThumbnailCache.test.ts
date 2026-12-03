import { describe, expect, it, vi } from 'vitest';
import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
import { createOfficeThumbnailCache } from './officeThumbnailCache.svelte';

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

  it('revalidates on external edit, appends cache-busting ?v= only when path or size changes, and avoids churn on unchanged assets', async () => {
    let editedVersion = 1;
    const getOfficeThumbnailUrl = vi.fn(
      async (assetId: string, bucket: ThumbnailBucket): Promise<string | null> => {
        if (assetId === 'edited-path') {
          return `asset://thumb/edited__${bucket}__h${editedVersion}.png`;
        }
        if (assetId === 'edited-size-same-path') {
          return `asset://thumb/same-path.png?token=abc#page1`;
        }
        if (assetId === 'data-url-asset') {
          return editedVersion === 1
            ? 'data:image/png;base64,AAA'
            : 'data:image/png;base64,BBB';
        }
        return `asset://thumb/unchanged__${bucket}__h1.png`;
      }
    );

    const cache = createOfficeThumbnailCache({ getOfficeThumbnailUrl });
    expect(cache.revision).toBe(0);

    // Initial load -> no ?v= suffix
    expect(await cache.getThumbnailUrl('edited-path', 'thumbnail', { sizeBytes: 100 })).toBe(
      'asset://thumb/edited__thumbnail__h1.png'
    );
    expect(
      await cache.getThumbnailUrl('edited-size-same-path', 'thumbnail', { sizeBytes: 100 })
    ).toBe('asset://thumb/same-path.png?token=abc#page1');
    expect(await cache.getThumbnailUrl('unchanged', 'thumbnail', { sizeBytes: 200 })).toBe(
      'asset://thumb/unchanged__thumbnail__h1.png'
    );
    expect(await cache.getThumbnailUrl('data-url-asset', 'thumbnail', { sizeBytes: 50 })).toBe(
      'data:image/png;base64,AAA'
    );

    // Simulate external edits + window focus revalidation
    editedVersion = 2;
    cache.revalidate();
    expect(cache.revision).toBe(1);

    // 1. New hashed path -> appends ?v=1
    expect(await cache.getThumbnailUrl('edited-path', 'thumbnail', { sizeBytes: 100 })).toBe(
      'asset://thumb/edited__thumbnail__h2.png?v=1'
    );

    // 2. Same base path but updated sizeBytes -> appends &v=1 before #hash
    expect(
      await cache.getThumbnailUrl('edited-size-same-path', 'thumbnail', { sizeBytes: 250 })
    ).toBe('asset://thumb/same-path.png?token=abc&v=1#page1');

    // 3. Unchanged path AND unchanged sizeBytes -> keeps previous display URL with zero churn
    expect(await cache.getThumbnailUrl('unchanged', 'thumbnail', { sizeBytes: 200 })).toBe(
      'asset://thumb/unchanged__thumbnail__h1.png'
    );

    // 4. data: URLs must never have query parameters appended
    expect(await cache.getThumbnailUrl('data-url-asset', 'thumbnail', { sizeBytes: 75 })).toBe(
      'data:image/png;base64,BBB'
    );

    // Warm hit after revalidation serves cached value without another IPC call
    const callsBeforeWarmHit = getOfficeThumbnailUrl.mock.calls.length;
    expect(await cache.getThumbnailUrl('edited-path', 'thumbnail', { sizeBytes: 100 })).toBe(
      'asset://thumb/edited__thumbnail__h2.png?v=1'
    );
    expect(getOfficeThumbnailUrl).toHaveBeenCalledTimes(callsBeforeWarmHit);

    // Vault switch clears revision & history so next load has no ?v=
    cache.clearCache();
    expect(cache.revision).toBe(0);
    expect(await cache.getThumbnailUrl('edited-path', 'thumbnail', { sizeBytes: 100 })).toBe(
      'asset://thumb/edited__thumbnail__h2.png'
    );
  });

  it('invalidates cached entry when sizeBytes changes and transitions cleanly between null and available on revalidate', async () => {
    let available = false;
    let version = 1;
    const getOfficeThumbnailUrl = vi.fn(async (assetId: string): Promise<string | null> => {
      if (assetId === 'toggle') {
        return available ? `asset://thumb/toggle_v${version}.png` : null;
      }
      return `asset://thumb/doc_v${version}.png`;
    });

    const cache = createOfficeThumbnailCache({ getOfficeThumbnailUrl });

    // Initially unavailable (null)
    expect(await cache.getThumbnailUrl('toggle', 'inspector', { sizeBytes: 100 })).toBeNull();

    // Repaired externally + revalidated -> upgrades from null to versioned URL
    available = true;
    cache.revalidate();
    expect(await cache.getThumbnailUrl('toggle', 'inspector', { sizeBytes: 120 })).toBe(
      'asset://thumb/toggle_v1.png?v=1'
    );

    // Corrupted externally + revalidated -> falls back to null
    available = false;
    cache.revalidate();
    expect(await cache.getThumbnailUrl('toggle', 'inspector', { sizeBytes: 120 })).toBeNull();

    // Even without revalidate(), a changed sizeBytes invalidates the cached entry for that asset
    expect(await cache.getThumbnailUrl('doc', 'thumbnail', { sizeBytes: 100 })).toBe(
      'asset://thumb/doc_v1.png?v=2'
    );
    version = 2;
    expect(await cache.getThumbnailUrl('doc', 'thumbnail', { sizeBytes: 300 })).toBe(
      'asset://thumb/doc_v2.png?v=2'
    );
  });

  it('caches and revalidates Inbox Office thumbnails separately from Assets and invalidates on modifiedAt or sizeBytes change', async () => {
    let version = 1;
    const getOfficeThumbnailUrl = vi.fn(async () => 'asset://thumb/asset-doc.png');
    const getInboxOfficeThumbnailUrl = vi.fn(
      async (relativePath: string, bucket: ThumbnailBucket): Promise<string | null> =>
        `asset://thumb/inbox/${relativePath}__${bucket}__v${version}.png`
    );

    const cache = createOfficeThumbnailCache({
      getOfficeThumbnailUrl,
      getInboxOfficeThumbnailUrl,
    });

    // Initial load & warm hit
    const first = await cache.getInboxThumbnailUrl('Teachers/Winter/lesson.docx', 'inspector', {
      sizeBytes: 100,
      modifiedAt: '2026-12-01T10:00:00Z',
    });
    expect(first).toBe('asset://thumb/inbox/Teachers/Winter/lesson.docx__inspector__v1.png');
    const warm = await cache.getInboxThumbnailUrl('Teachers/Winter/lesson.docx', 'inspector', {
      sizeBytes: 100,
      modifiedAt: '2026-12-01T10:00:00Z',
    });
    expect(warm).toBe(first);
    expect(getInboxOfficeThumbnailUrl).toHaveBeenCalledTimes(1);
    expect(getOfficeThumbnailUrl).not.toHaveBeenCalled();

    // External edit changing modifiedAt (even with identical sizeBytes) invalidates cache
    version = 2;
    const afterMtimeEdit = await cache.getInboxThumbnailUrl(
      'Teachers/Winter/lesson.docx',
      'inspector',
      {
        sizeBytes: 100,
        modifiedAt: '2026-12-01T10:05:00Z',
      }
    );
    expect(afterMtimeEdit).toBe(
      'asset://thumb/inbox/Teachers/Winter/lesson.docx__inspector__v2.png?v=1'
    );
    expect(getInboxOfficeThumbnailUrl).toHaveBeenCalledTimes(2);

    // Focus revalidation bumps revision and refetches
    version = 3;
    cache.revalidate();
    const afterFocus = await cache.getInboxThumbnailUrl(
      'Teachers/Winter/lesson.docx',
      'inspector',
      {
        sizeBytes: 100,
        modifiedAt: '2026-12-01T10:05:00Z',
      }
    );
    expect(afterFocus).toBe(
      'asset://thumb/inbox/Teachers/Winter/lesson.docx__inspector__v3.png?v=1'
    );
    expect(getInboxOfficeThumbnailUrl).toHaveBeenCalledTimes(3);

    // clearCache resets revision & cached Inbox entries
    cache.clearCache();
    expect(
      await cache.getInboxThumbnailUrl('Teachers/Winter/lesson.docx', 'inspector', {
        sizeBytes: 100,
        modifiedAt: '2026-12-01T10:05:00Z',
      })
    ).toBe('asset://thumb/inbox/Teachers/Winter/lesson.docx__inspector__v3.png');
    expect(getInboxOfficeThumbnailUrl).toHaveBeenCalledTimes(4);
  });
});
