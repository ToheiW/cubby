import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  createCachedPdfRenderer,
  getPdfRenderer,
  resetPdfRenderer,
  setPdfRenderer,
  type PdfRenderer,
} from './pdfRenderer';

describe('PdfRenderer seam & session cache', () => {
  afterEach(() => {
    resetPdfRenderer();
  });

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

  it('allows swapping and resetting the active PdfRenderer for tests', async () => {
    const stub: PdfRenderer = {
      renderThumbnail: async () => 'data:image/png;base64,stub',
      getPageCount: async () => 5,
      renderPageToCanvas: async () => ({ width: 500, height: 700 }),
      clearCache: () => {},
    };

    setPdfRenderer(stub);
    expect(getPdfRenderer()).toBe(stub);
    expect(await getPdfRenderer().getPageCount('asset://localhost/a.pdf')).toBe(5);

    resetPdfRenderer();
    expect(getPdfRenderer()).not.toBe(stub);
  });
});
