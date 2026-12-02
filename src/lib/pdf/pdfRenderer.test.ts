import { describe, expect, it, vi } from 'vitest';
import { createCachedPdfRenderer, createPdfJsRenderer } from './pdfRenderer';

describe('PdfRenderer seam & session cache', () => {
  it('caches thumbnail data URLs per session and deduplicates concurrent requests', async () => {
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

    const [first, second] = await Promise.all([
      cached.renderThumbnail('asset://localhost/worksheet.pdf', 320),
      cached.renderThumbnail('asset://localhost/worksheet.pdf', 320),
    ]);
    const third = await cached.renderThumbnail('asset://localhost/worksheet.pdf', 320);

    expect(first).toBe('data:image/png;base64,thumb:asset://localhost/worksheet.pdf:320');
    expect(second).toBe(first);
    expect(third).toBe(first);
    expect(renderThumbnail).toHaveBeenCalledTimes(1);

    // Clearing cache forces a fresh render
    cached.clearCache();
    await cached.renderThumbnail('asset://localhost/worksheet.pdf', 320);
    expect(renderThumbnail).toHaveBeenCalledTimes(2);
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
});
