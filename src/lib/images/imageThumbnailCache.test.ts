import { describe, expect, it, vi } from 'vitest';
import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
import {
  createImageThumbnailCache,
  shouldUseClassroomImageThumbnail,
  shouldUseImageAssetThumbnail,
} from './imageThumbnailCache.svelte';

describe('image thumbnail format selection', () => {
  it('always thumbnails HEIC/HEIF and opaque camera formats for Assets', () => {
    expect(shouldUseImageAssetThumbnail('IMG_001.HEIC')).toBe(true);
    expect(shouldUseImageAssetThumbnail('assets/a1/photo.heif')).toBe(true);
    expect(shouldUseImageAssetThumbnail('scan.jpg')).toBe(true);
    expect(shouldUseImageAssetThumbnail('photo.JPEG')).toBe(true);
    expect(shouldUseImageAssetThumbnail('sheet.tiff')).toBe(true);
  });

  it('keeps small PNG/WebP clip-art and SVG/GIF direct, while thumbnailing very large PNGs', () => {
    expect(shouldUseImageAssetThumbnail('sun.png', 45_000)).toBe(false);
    expect(shouldUseImageAssetThumbnail('sticker.webp', 120_000)).toBe(false);
    expect(shouldUseImageAssetThumbnail('huge_scan.png', 3_500_000)).toBe(true);
    expect(shouldUseImageAssetThumbnail('diagram.svg', 10_000)).toBe(false);
    expect(shouldUseImageAssetThumbnail('loop.gif', 5_000_000)).toBe(false);
  });

  it('thumbnails all classroom raster formats including HEIC and PNG', () => {
    expect(shouldUseClassroomImageThumbnail('classroom_photos/photos/p1/IMG_1.HEIC')).toBe(true);
    expect(shouldUseClassroomImageThumbnail('classroom_photos/covers/a1/1/cover.png')).toBe(true);
    expect(shouldUseClassroomImageThumbnail('classroom_photos/photos/p1/anim.gif')).toBe(false);
  });
});

describe('createImageThumbnailCache', () => {
  it('deduplicates concurrent classroom photo requests and serves warm synchronous lookups', async () => {
    let resolveThumb!: (url: string | null) => void;
    const fetcher = vi.fn(
      (_relativePath: string, _bucket: ThumbnailBucket) =>
        new Promise<string | null>((resolve) => {
          resolveThumb = resolve;
        })
    );
    const cache = createImageThumbnailCache({
      getClassroomPhotoThumbnailUrl: fetcher,
    });

    expect(cache.hasClassroomPhotoThumbnailer).toBe(true);
    expect(cache.hasImageAssetThumbnailer).toBe(false);
    expect(
      cache.getCachedClassroomPhotoUrl('classroom_photos/photos/p1/img.heic', 'thumbnail')
    ).toBeUndefined();

    const p1 = cache.getClassroomPhotoThumbnailUrl(
      'classroom_photos/photos/p1/img.heic',
      'thumbnail'
    );
    const p2 = cache.getClassroomPhotoThumbnailUrl(
      'classroom_photos/photos/p1/img.heic',
      'thumbnail'
    );
    expect(fetcher).toHaveBeenCalledTimes(1);

    resolveThumb('asset://localhost/%2Fcache%2Fphoto-p1__thumbnail__abc.jpg');
    expect(await Promise.all([p1, p2])).toEqual([
      'asset://localhost/%2Fcache%2Fphoto-p1__thumbnail__abc.jpg',
      'asset://localhost/%2Fcache%2Fphoto-p1__thumbnail__abc.jpg',
    ]);

    // Warm lookup returns synchronously without calling fetcher again
    expect(
      cache.getCachedClassroomPhotoUrl('classroom_photos/photos/p1/img.heic', 'thumbnail')
    ).toBe('asset://localhost/%2Fcache%2Fphoto-p1__thumbnail__abc.jpg');
    expect(fetcher).toHaveBeenCalledTimes(1);
  });

  it('keeps stable URL on revalidate when underlying path is unchanged and busts when changed', async () => {
    let current = 'asset://localhost/%2Fcache%2Fa1__thumbnail__v1.jpg';
    const fetcher = vi.fn(async (_assetId: string, _bucket: ThumbnailBucket) => current);
    const cache = createImageThumbnailCache({
      getImageAssetThumbnailUrl: fetcher,
    });

    const first = await cache.getImageAssetThumbnailUrl('a1', 'thumbnail', { sizeBytes: 100 });
    expect(first).toBe('asset://localhost/%2Fcache%2Fa1__thumbnail__v1.jpg');

    cache.revalidate();
    const same = await cache.getImageAssetThumbnailUrl('a1', 'thumbnail', { sizeBytes: 100 });
    expect(same).toBe(first);

    current = 'asset://localhost/%2Fcache%2Fa1__thumbnail__v2.jpg';
    cache.revalidate();
    const updated = await cache.getImageAssetThumbnailUrl('a1', 'thumbnail', { sizeBytes: 200 });
    expect(updated).toBe('asset://localhost/%2Fcache%2Fa1__thumbnail__v2.jpg?v=2');

    cache.clearCache();
    expect(cache.getCachedImageAssetUrl('a1', 'thumbnail', { sizeBytes: 200 })).toBeUndefined();
  });
});
