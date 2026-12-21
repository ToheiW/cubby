import { vi } from 'vitest';
import type {
  PdfDocumentOptions,
  PdfPageDimensions,
  PdfRenderer,
  PdfThumbnailOptions,
} from '$lib/pdf/pdfRenderer';

export interface MockPdfRendererOptions {
  pageCount?: number;
}

/**
 * Per-test mock for `PdfRenderer` injected at the `App` seam (ADR-0004).
 * Replaces PDF.js worker/canvas rendering in jsdom tests without global singletons.
 */
export class MockPdfRenderer implements PdfRenderer {
  private pageCount: number;

  readonly renderThumbnail = vi.fn(
    async (url: string, _maxWidth?: number, _options?: PdfThumbnailOptions): Promise<string> =>
      `data:image/png;base64,pdf-thumb-${encodeURIComponent(url)}`
  );

  readonly getPageCount = vi.fn(
    async (_url: string, _options?: PdfDocumentOptions): Promise<number> => this.pageCount
  );

  readonly renderPageToCanvas = vi.fn(
    async (
      _url: string,
      pageNumber: number,
      canvas: HTMLCanvasElement,
      _scale?: number,
      _options?: PdfDocumentOptions
    ): Promise<PdfPageDimensions> => {
      canvas.dataset.renderedPage = String(pageNumber);
      return { width: 640, height: 820 };
    }
  );

  readonly invalidateAsset = vi.fn((_assetId: string): void => {});

  readonly clearCache = vi.fn((): void => {});

  constructor(options: MockPdfRendererOptions = {}) {
    this.pageCount = options.pageCount ?? 3;
  }

  setPageCount(count: number): void {
    this.pageCount = count;
  }
}
