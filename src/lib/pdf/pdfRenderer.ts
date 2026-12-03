export interface PdfPageDimensions {
  width: number;
  height: number;
}

export interface PdfRenderer {
  renderThumbnail(url: string, maxWidth?: number): Promise<string>;
  getPageCount(url: string): Promise<number>;
  renderPageToCanvas(
    url: string,
    pageNumber: number,
    canvas: HTMLCanvasElement,
    scale?: number
  ): Promise<PdfPageDimensions>;
  clearCache(): void;
}

const DEFAULT_THUMBNAIL_WIDTH = 420;
const DEFAULT_PREVIEW_SCALE = 1.35;

export function createCachedPdfRenderer(inner: PdfRenderer): PdfRenderer {
  const thumbnailCache = new Map<string, string>();
  const inFlight = new Map<string, Promise<string>>();

  return {
    async renderThumbnail(url: string, maxWidth = DEFAULT_THUMBNAIL_WIDTH): Promise<string> {
      const key = `${url}::${maxWidth}`;
      const cached = thumbnailCache.get(key);
      if (cached) {
        return cached;
      }

      const existing = inFlight.get(key);
      if (existing) {
        return existing;
      }

      const promise = inner
        .renderThumbnail(url, maxWidth)
        .then((dataUrl) => {
          thumbnailCache.set(key, dataUrl);
          inFlight.delete(key);
          return dataUrl;
        })
        .catch((err) => {
          inFlight.delete(key);
          throw err;
        });

      inFlight.set(key, promise);
      return promise;
    },

    getPageCount(url: string): Promise<number> {
      return inner.getPageCount(url);
    },

    renderPageToCanvas(
      url: string,
      pageNumber: number,
      canvas: HTMLCanvasElement,
      scale = DEFAULT_PREVIEW_SCALE
    ): Promise<PdfPageDimensions> {
      return inner.renderPageToCanvas(url, pageNumber, canvas, scale);
    },

    clearCache(): void {
      thumbnailCache.clear();
      inFlight.clear();
      inner.clearCache();
    },
  };
}

type PdfJsModule = typeof import('pdfjs-dist/legacy/build/pdf.mjs');
let pdfjsPromise: Promise<PdfJsModule> | null = null;

async function loadPdfJs(): Promise<PdfJsModule> {
  if (!pdfjsPromise) {
    pdfjsPromise = import('pdfjs-dist/legacy/build/pdf.mjs').then((pdfjs) => {
      if (!pdfjs.GlobalWorkerOptions.workerSrc) {
        pdfjs.GlobalWorkerOptions.workerSrc = new URL(
          'pdfjs-dist/legacy/build/pdf.worker.min.mjs',
          import.meta.url
        ).toString();
      }
      return pdfjs;
    });
  }
  return pdfjsPromise;
}

interface CanvasRenderJob {
  cancelled: boolean;
  cancelActiveTask: (() => void) | null;
  settled: Promise<void>;
}

function isRenderingCancelledError(err: unknown, pdfjs: PdfJsModule): boolean {
  if (err instanceof pdfjs.RenderingCancelledException) {
    return true;
  }
  return (
    typeof err === 'object' &&
    err !== null &&
    'name' in err &&
    (err as { name?: unknown }).name === 'RenderingCancelledException'
  );
}

export function createPdfJsRenderer(): PdfRenderer {
  const activeCanvasJobs = new WeakMap<HTMLCanvasElement, CanvasRenderJob>();

  const raw: PdfRenderer = {
    async renderThumbnail(url: string, maxWidth = DEFAULT_THUMBNAIL_WIDTH): Promise<string> {
      const pdfjs = await loadPdfJs();
      const loadingTask = pdfjs.getDocument({ url });
      const pdf = await loadingTask.promise;
      try {
        const page = await pdf.getPage(1);
        const baseViewport = page.getViewport({ scale: 1 });
        const scale = Math.min(2, Math.max(0.25, maxWidth / Math.max(1, baseViewport.width)));
        const viewport = page.getViewport({ scale });

        const canvas = document.createElement('canvas');
        canvas.width = Math.max(1, Math.floor(viewport.width));
        canvas.height = Math.max(1, Math.floor(viewport.height));
        const context = canvas.getContext('2d');
        if (!context) {
          throw new Error('Could not acquire 2D canvas context for PDF thumbnail.');
        }

        await page.render({
          canvas,
          canvasContext: context,
          viewport,
        }).promise;

        return canvas.toDataURL('image/png');
      } finally {
        await loadingTask.destroy();
      }
    },

    async getPageCount(url: string): Promise<number> {
      const pdfjs = await loadPdfJs();
      const loadingTask = pdfjs.getDocument({ url });
      const pdf = await loadingTask.promise;
      try {
        return pdf.numPages;
      } finally {
        await loadingTask.destroy();
      }
    },

    async renderPageToCanvas(
      url: string,
      pageNumber: number,
      canvas: HTMLCanvasElement,
      scale = DEFAULT_PREVIEW_SCALE
    ): Promise<PdfPageDimensions> {
      const previousJob = activeCanvasJobs.get(canvas);
      const job: CanvasRenderJob = {
        cancelled: false,
        cancelActiveTask: null,
        settled: Promise.resolve(),
      };

      if (previousJob) {
        previousJob.cancelled = true;
        previousJob.cancelActiveTask?.();
      }

      const run = (async (): Promise<PdfPageDimensions> => {
        if (previousJob) {
          await previousJob.settled;
        }
        if (job.cancelled) {
          return { width: canvas.width, height: canvas.height };
        }

        const pdfjs = await loadPdfJs();
        if (job.cancelled) {
          return { width: canvas.width, height: canvas.height };
        }

        const loadingTask = pdfjs.getDocument({ url });
        try {
          const pdf = await loadingTask.promise;
          if (job.cancelled) {
            return { width: canvas.width, height: canvas.height };
          }

          const clampedPage = Math.max(1, Math.min(pageNumber, pdf.numPages));
          const page = await pdf.getPage(clampedPage);
          if (job.cancelled) {
            return { width: canvas.width, height: canvas.height };
          }

          const viewport = page.getViewport({ scale });

          canvas.width = Math.max(1, Math.floor(viewport.width));
          canvas.height = Math.max(1, Math.floor(viewport.height));
          const context = canvas.getContext('2d');
          if (!context) {
            throw new Error('Could not acquire 2D canvas context for PDF preview.');
          }

          const renderTask = page.render({
            canvas,
            canvasContext: context,
            viewport,
          });
          job.cancelActiveTask = () => {
            renderTask.cancel();
          };

          try {
            await renderTask.promise;
          } catch (err) {
            if (job.cancelled || isRenderingCancelledError(err, pdfjs)) {
              return { width: canvas.width, height: canvas.height };
            }
            throw err;
          } finally {
            job.cancelActiveTask = null;
          }

          return { width: canvas.width, height: canvas.height };
        } catch (err) {
          if (job.cancelled) {
            return { width: canvas.width, height: canvas.height };
          }
          throw err;
        } finally {
          await loadingTask.destroy().catch(() => {});
        }
      })();

      job.settled = run.then(
        () => {},
        () => {}
      );
      activeCanvasJobs.set(canvas, job);

      try {
        return await run;
      } finally {
        if (activeCanvasJobs.get(canvas) === job) {
          activeCanvasJobs.delete(canvas);
        }
      }
    },

    clearCache(): void {
      // Handled by createCachedPdfRenderer wrapper
    },
  };

  return createCachedPdfRenderer(raw);
}
