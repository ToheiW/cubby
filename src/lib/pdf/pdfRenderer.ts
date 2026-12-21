import { appendUrlCacheBustParam } from '$lib/utils/urlCacheBust';

export interface PdfPageDimensions {
  width: number;
  height: number;
}

export interface PdfThumbnailOptions {
  signal?: AbortSignal;
  assetId?: string;
  cacheKey?: string;
}

export interface PdfDocumentOptions {
  cacheKey?: string;
}

export interface PdfJsRendererOptions {
  nativeThumbnailResolver?: (assetId: string) => Promise<string | null>;
}

export interface PdfRenderer {
  renderThumbnail(url: string, maxWidth?: number, options?: PdfThumbnailOptions): Promise<string>;
  getCachedThumbnail?(url: string, maxWidth?: number, cacheKey?: string): string | null;
  getPageCount(url: string, options?: PdfDocumentOptions): Promise<number>;
  renderPageToCanvas(
    url: string,
    pageNumber: number,
    canvas: HTMLCanvasElement,
    scale?: number,
    options?: PdfDocumentOptions
  ): Promise<PdfPageDimensions>;
  invalidateAsset?(assetId: string): void;
  clearCache(): void;
}

const DEFAULT_THUMBNAIL_WIDTH = 420;
const DEFAULT_PREVIEW_SCALE = 1.35;
const MAX_CACHED_THUMBNAILS = 500;
const MAX_CONCURRENT_THUMBNAILS = 2;
const MAX_CACHED_INTERACTIVE_DOCS = 3;

function revokeIfBlobUrl(url: string): void {
  if (url.startsWith('blob:') && typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
    try {
      URL.revokeObjectURL(url);
    } catch {
      // Ignore revoke failures
    }
  }
}

function createAbortError(): Error {
  const err = new Error('PDF thumbnail render aborted');
  err.name = 'AbortError';
  return err;
}

export function isPdfRenderAbortedError(err: unknown): boolean {
  return (
    typeof err === 'object' &&
    err !== null &&
    'name' in err &&
    (err as { name?: unknown }).name === 'AbortError'
  );
}

function appendCacheBustParam(url: string, cacheKey?: string): string {
  return appendUrlCacheBustParam(url, 'ck', cacheKey);
}

function buildThumbnailCacheKey(url: string, maxWidth: number, cacheKey?: string): string {
  return cacheKey ? `${url}::${maxWidth}::${cacheKey}` : `${url}::${maxWidth}`;
}

function urlMatchesAssetId(url: string, assetId: string): boolean {
  if (!assetId) {
    return false;
  }
  const encodedId = encodeURIComponent(assetId);
  return (
    url.includes(`/assets/${assetId}/`) ||
    url.includes(`%2Fassets%2F${encodedId}%2F`) ||
    url.includes(`assets%2F${encodedId}%2F`)
  );
}

interface InFlightThumbnailEntry {
  controller: AbortController;
  waiters: number;
  promise: Promise<string>;
}

export function createCachedPdfRenderer(inner: PdfRenderer): PdfRenderer {
  const thumbnailCache = new Map<string, string>();
  const inFlight = new Map<string, InFlightThumbnailEntry>();
  const keysByAssetId = new Map<string, Set<string>>();

  function trackAssetKey(assetId: string | undefined, key: string): void {
    if (!assetId) {
      return;
    }
    let set = keysByAssetId.get(assetId);
    if (!set) {
      set = new Set<string>();
      keysByAssetId.set(assetId, set);
    }
    set.add(key);
  }

  function setCacheEntry(key: string, value: string, assetId?: string): void {
    const existing = thumbnailCache.get(key);
    if (existing !== undefined) {
      thumbnailCache.delete(key);
      if (existing !== value) {
        revokeIfBlobUrl(existing);
      }
    }
    thumbnailCache.set(key, value);
    trackAssetKey(assetId, key);
    while (thumbnailCache.size > MAX_CACHED_THUMBNAILS) {
      const oldestKey = thumbnailCache.keys().next().value;
      if (oldestKey === undefined) {
        break;
      }
      const oldestValue = thumbnailCache.get(oldestKey);
      thumbnailCache.delete(oldestKey);
      if (oldestValue) {
        revokeIfBlobUrl(oldestValue);
      }
    }
  }

  return {
    getCachedThumbnail(
      url: string,
      maxWidth = DEFAULT_THUMBNAIL_WIDTH,
      cacheKey?: string
    ): string | null {
      const key = buildThumbnailCacheKey(url, maxWidth, cacheKey);
      const cached = thumbnailCache.get(key);
      if (cached !== undefined) {
        // Refresh LRU position
        thumbnailCache.delete(key);
        thumbnailCache.set(key, cached);
        return cached;
      }
      return null;
    },

    async renderThumbnail(
      url: string,
      maxWidth = DEFAULT_THUMBNAIL_WIDTH,
      options?: PdfThumbnailOptions
    ): Promise<string> {
      const cacheKey = options?.cacheKey;
      const key = buildThumbnailCacheKey(url, maxWidth, cacheKey);
      const cached = thumbnailCache.get(key);
      if (cached) {
        thumbnailCache.delete(key);
        thumbnailCache.set(key, cached);
        return cached;
      }

      const signal = options?.signal;
      const assetId = options?.assetId;
      if (signal?.aborted) {
        throw createAbortError();
      }

      let entry = inFlight.get(key);
      if (!entry) {
        const controller = new AbortController();
        trackAssetKey(assetId, key);
        const promise = inner
          .renderThumbnail(url, maxWidth, { signal: controller.signal, assetId, cacheKey })
          .then((dataUrl) => {
            if (inFlight.get(key) === entry) {
              inFlight.delete(key);
              setCacheEntry(key, dataUrl, assetId);
            } else {
              revokeIfBlobUrl(dataUrl);
            }
            return dataUrl;
          })
          .catch((err) => {
            if (inFlight.get(key) === entry) {
              inFlight.delete(key);
            }
            throw err;
          });
        entry = { controller, waiters: 0, promise };
        inFlight.set(key, entry);
      }

      const activeEntry = entry;
      activeEntry.waiters += 1;

      if (!signal) {
        return activeEntry.promise.finally(() => {
          activeEntry.waiters = Math.max(0, activeEntry.waiters - 1);
        });
      }

      return new Promise<string>((resolve, reject) => {
        let settled = false;

        const detachWaiter = () => {
          signal.removeEventListener('abort', onAbort);
          activeEntry.waiters = Math.max(0, activeEntry.waiters - 1);
          if (activeEntry.waiters === 0 && inFlight.get(key) === activeEntry) {
            activeEntry.controller.abort();
          }
        };

        const onAbort = () => {
          if (settled) {
            return;
          }
          settled = true;
          detachWaiter();
          reject(createAbortError());
        };

        signal.addEventListener('abort', onAbort, { once: true });

        activeEntry.promise.then(
          (result) => {
            if (settled) {
              return;
            }
            settled = true;
            signal.removeEventListener('abort', onAbort);
            activeEntry.waiters = Math.max(0, activeEntry.waiters - 1);
            resolve(result);
          },
          (err) => {
            if (settled) {
              return;
            }
            settled = true;
            signal.removeEventListener('abort', onAbort);
            activeEntry.waiters = Math.max(0, activeEntry.waiters - 1);
            reject(err);
          }
        );
      });
    },

    getPageCount(url: string, options?: PdfDocumentOptions): Promise<number> {
      return inner.getPageCount(url, options);
    },

    renderPageToCanvas(
      url: string,
      pageNumber: number,
      canvas: HTMLCanvasElement,
      scale = DEFAULT_PREVIEW_SCALE,
      options?: PdfDocumentOptions
    ): Promise<PdfPageDimensions> {
      return inner.renderPageToCanvas(url, pageNumber, canvas, scale, options);
    },

    invalidateAsset(assetId: string): void {
      const trackedKeys = keysByAssetId.get(assetId);
      if (trackedKeys) {
        for (const key of trackedKeys) {
          const cached = thumbnailCache.get(key);
          if (cached !== undefined) {
            thumbnailCache.delete(key);
            revokeIfBlobUrl(cached);
          }
          const active = inFlight.get(key);
          if (active) {
            inFlight.delete(key);
            active.controller.abort();
          }
        }
        keysByAssetId.delete(assetId);
      }
      for (const [key, value] of Array.from(thumbnailCache.entries())) {
        if (urlMatchesAssetId(key, assetId)) {
          thumbnailCache.delete(key);
          revokeIfBlobUrl(value);
        }
      }
      for (const [key, entry] of Array.from(inFlight.entries())) {
        if (urlMatchesAssetId(key, assetId)) {
          inFlight.delete(key);
          entry.controller.abort();
        }
      }
      inner.invalidateAsset?.(assetId);
    },

    clearCache(): void {
      for (const value of thumbnailCache.values()) {
        revokeIfBlobUrl(value);
      }
      thumbnailCache.clear();
      keysByAssetId.clear();
      for (const entry of inFlight.values()) {
        entry.controller.abort();
      }
      inFlight.clear();
      inner.clearCache();
    },
  };
}

type PdfJsModule = typeof import('pdfjs-dist/legacy/build/pdf.mjs');
type PdfLoadingTask = ReturnType<PdfJsModule['getDocument']>;
type PdfDocumentProxy = Awaited<PdfLoadingTask['promise']>;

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

interface QueuedThumbnailTask {
  signal?: AbortSignal;
  run: () => Promise<string>;
  resolve: (value: string) => void;
  reject: (err: unknown) => void;
  onAbort?: () => void;
}

interface CachedInteractiveDoc {
  loadingTask: PdfLoadingTask;
  promise: Promise<PdfDocumentProxy>;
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

async function encodeCanvasThumbnail(canvas: HTMLCanvasElement): Promise<string> {
  if (
    typeof canvas.toBlob === 'function' &&
    typeof URL !== 'undefined' &&
    typeof URL.createObjectURL === 'function'
  ) {
    const blob = await new Promise<Blob | null>((resolve) => {
      try {
        canvas.toBlob((result) => resolve(result), 'image/jpeg', 0.82);
      } catch {
        resolve(null);
      }
    });
    if (blob) {
      return URL.createObjectURL(blob);
    }
  }
  return canvas.toDataURL('image/png');
}

export function createPdfJsRenderer(options: PdfJsRendererOptions = {}): PdfRenderer {
  const nativeThumbnailResolver = options.nativeThumbnailResolver;
  const nativeThumbCache = new Map<string, string | null>();
  const nativeThumbInFlight = new Map<string, Promise<string | null>>();
  const activeCanvasJobs = new WeakMap<HTMLCanvasElement, CanvasRenderJob>();
  const interactiveDocCache = new Map<string, CachedInteractiveDoc>();
  const thumbnailQueue: QueuedThumbnailTask[] = [];
  let activeThumbnails = 0;
  let activeInteractive = 0;

  async function resolveNativeThumbnail(
    assetId: string,
    cacheKey?: string
  ): Promise<string | null> {
    if (!nativeThumbnailResolver) {
      return null;
    }
    const mapKey = cacheKey ? `${assetId}::${cacheKey}` : assetId;
    if (nativeThumbCache.has(mapKey)) {
      return nativeThumbCache.get(mapKey) ?? null;
    }
    const existing = nativeThumbInFlight.get(mapKey);
    if (existing) {
      return existing;
    }
    const promise = nativeThumbnailResolver(assetId)
      .then((rawUrl) => {
        const displayUrl = rawUrl ? appendCacheBustParam(rawUrl, cacheKey) : null;
        if (nativeThumbInFlight.get(mapKey) === promise) {
          nativeThumbInFlight.delete(mapKey);
          nativeThumbCache.set(mapKey, displayUrl);
        }
        return displayUrl;
      })
      .catch(() => {
        if (nativeThumbInFlight.get(mapKey) === promise) {
          nativeThumbInFlight.delete(mapKey);
        }
        return null;
      });
    nativeThumbInFlight.set(mapKey, promise);
    return promise;
  }

  function pumpThumbnailQueue(): void {
    while (
      activeInteractive === 0 &&
      activeThumbnails < MAX_CONCURRENT_THUMBNAILS &&
      thumbnailQueue.length > 0
    ) {
      const next = thumbnailQueue.shift()!;
      if (next.onAbort && next.signal) {
        next.signal.removeEventListener('abort', next.onAbort);
      }
      if (next.signal?.aborted) {
        next.reject(createAbortError());
        continue;
      }

      activeThumbnails += 1;
      void next
        .run()
        .then(next.resolve, next.reject)
        .finally(() => {
          activeThumbnails = Math.max(0, activeThumbnails - 1);
          pumpThumbnailQueue();
        });
    }
  }

  function scheduleThumbnail(
    run: () => Promise<string>,
    signal?: AbortSignal
  ): Promise<string> {
    if (signal?.aborted) {
      return Promise.reject(createAbortError());
    }
    return new Promise<string>((resolve, reject) => {
      const task: QueuedThumbnailTask = {
        signal,
        run,
        resolve,
        reject,
      };
      if (signal) {
        const onAbort = () => {
          const idx = thumbnailQueue.indexOf(task);
          if (idx >= 0) {
            thumbnailQueue.splice(idx, 1);
            reject(createAbortError());
          }
        };
        task.onAbort = onAbort;
        signal.addEventListener('abort', onAbort, { once: true });
      }
      thumbnailQueue.push(task);
      pumpThumbnailQueue();
    });
  }

  async function withInteractivePriority<T>(fn: () => Promise<T>): Promise<T> {
    activeInteractive += 1;
    try {
      return await fn();
    } finally {
      activeInteractive = Math.max(0, activeInteractive - 1);
      pumpThumbnailQueue();
    }
  }

  async function getInteractiveDocument(
    pdfjs: PdfJsModule,
    url: string,
    cacheKey?: string
  ): Promise<PdfDocumentProxy> {
    const docKey = cacheKey ? `${url}::${cacheKey}` : url;
    const existing = interactiveDocCache.get(docKey);
    if (existing) {
      // Refresh LRU position
      interactiveDocCache.delete(docKey);
      interactiveDocCache.set(docKey, existing);
      return existing.promise;
    }

    const effectiveUrl = appendCacheBustParam(url, cacheKey);
    const loadingTask = pdfjs.getDocument({ url: effectiveUrl });
    const entry: CachedInteractiveDoc = {
      loadingTask,
      promise: loadingTask.promise.catch((err) => {
        if (interactiveDocCache.get(docKey) === entry) {
          interactiveDocCache.delete(docKey);
        }
        void loadingTask.destroy().catch(() => {});
        throw err;
      }),
    };

    interactiveDocCache.set(docKey, entry);

    while (interactiveDocCache.size > MAX_CACHED_INTERACTIVE_DOCS) {
      const oldestKey = interactiveDocCache.keys().next().value;
      if (oldestKey === undefined || oldestKey === docKey) {
        break;
      }
      const evicted = interactiveDocCache.get(oldestKey);
      interactiveDocCache.delete(oldestKey);
      if (evicted) {
        void evicted.loadingTask.destroy().catch(() => {});
      }
    }

    return entry.promise;
  }

  function clearInteractiveDocs(): void {
    for (const entry of interactiveDocCache.values()) {
      void entry.loadingTask.destroy().catch(() => {});
    }
    interactiveDocCache.clear();
  }

  const raw: PdfRenderer = {
    async renderThumbnail(
      url: string,
      maxWidth = DEFAULT_THUMBNAIL_WIDTH,
      options?: PdfThumbnailOptions
    ): Promise<string> {
      const signal = options?.signal;
      const assetId = options?.assetId;
      const cacheKey = options?.cacheKey;
      if (signal?.aborted) {
        throw createAbortError();
      }

      if (assetId && nativeThumbnailResolver) {
        const nativeUrl = await resolveNativeThumbnail(assetId, cacheKey);
        if (signal?.aborted) {
          throw createAbortError();
        }
        if (nativeUrl) {
          return nativeUrl;
        }
      }

      return scheduleThumbnail(async () => {
        if (signal?.aborted) {
          throw createAbortError();
        }
        const pdfjs = await loadPdfJs();
        if (signal?.aborted) {
          throw createAbortError();
        }
        const loadingTask = pdfjs.getDocument({ url: appendCacheBustParam(url, cacheKey) });
        try {
          const pdf = await loadingTask.promise;
          if (signal?.aborted) {
            throw createAbortError();
          }
          const page = await pdf.getPage(1);
          if (signal?.aborted) {
            throw createAbortError();
          }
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

          // Paint an opaque white page background so JPEG encoding never produces black transparency
          context.fillStyle = '#ffffff';
          context.fillRect(0, 0, canvas.width, canvas.height);

          const renderTask = page.render({
            canvas,
            canvasContext: context,
            viewport,
          });
          const onAbortDuringRender = () => {
            renderTask.cancel();
          };
          signal?.addEventListener('abort', onAbortDuringRender, { once: true });
          try {
            await renderTask.promise;
          } catch (err) {
            if (signal?.aborted || isRenderingCancelledError(err, pdfjs)) {
              throw createAbortError();
            }
            throw err;
          } finally {
            signal?.removeEventListener('abort', onAbortDuringRender);
          }

          if (signal?.aborted) {
            throw createAbortError();
          }

          const encoded = await encodeCanvasThumbnail(canvas);
          // Release offscreen canvas backing store promptly
          canvas.width = 0;
          canvas.height = 0;
          return encoded;
        } finally {
          await loadingTask.destroy().catch(() => {});
        }
      }, signal);
    },

    async getPageCount(url: string, options?: PdfDocumentOptions): Promise<number> {
      return withInteractivePriority(async () => {
        const pdfjs = await loadPdfJs();
        const pdf = await getInteractiveDocument(pdfjs, url, options?.cacheKey);
        return pdf.numPages;
      });
    },

    async renderPageToCanvas(
      url: string,
      pageNumber: number,
      canvas: HTMLCanvasElement,
      scale = DEFAULT_PREVIEW_SCALE,
      options?: PdfDocumentOptions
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

      const run = withInteractivePriority(async (): Promise<PdfPageDimensions> => {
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

        try {
          const pdf = await getInteractiveDocument(pdfjs, url, options?.cacheKey);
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
        }
      });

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

    invalidateAsset(assetId: string): void {
      const prefix = `${assetId}::`;
      for (const key of Array.from(nativeThumbCache.keys())) {
        if (key === assetId || key.startsWith(prefix)) {
          nativeThumbCache.delete(key);
        }
      }
      for (const key of Array.from(nativeThumbInFlight.keys())) {
        if (key === assetId || key.startsWith(prefix)) {
          nativeThumbInFlight.delete(key);
        }
      }
      for (const [docKey, entry] of Array.from(interactiveDocCache.entries())) {
        if (urlMatchesAssetId(docKey, assetId)) {
          interactiveDocCache.delete(docKey);
          void entry.loadingTask.destroy().catch(() => {});
        }
      }
    },

    clearCache(): void {
      nativeThumbCache.clear();
      nativeThumbInFlight.clear();
      while (thumbnailQueue.length > 0) {
        const queued = thumbnailQueue.shift()!;
        if (queued.onAbort && queued.signal) {
          queued.signal.removeEventListener('abort', queued.onAbort);
        }
        queued.reject(createAbortError());
      }
      clearInteractiveDocs();
    },
  };

  return createCachedPdfRenderer(raw);
}
