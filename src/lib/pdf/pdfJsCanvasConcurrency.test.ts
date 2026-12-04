// @vitest-environment node
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import * as pdfjs from 'pdfjs-dist/legacy/build/pdf.mjs';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { createPdfJsRenderer } from './pdfRenderer';

pdfjs.GlobalWorkerOptions.workerSrc = pathToFileURL(
  path.resolve('node_modules/pdfjs-dist/legacy/build/pdf.worker.mjs')
).href;

const encoder = new TextEncoder();

function buildTestPdfBytes(pageSizes: Array<{ width: number; height: number }>): Uint8Array {
  const objects: string[] = [];
  objects.push('1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n');
  const kids = pageSizes.map((_, i) => `${3 + i * 2} 0 R`).join(' ');
  objects.push(`2 0 obj\n<< /Type /Pages /Kids [${kids}] /Count ${pageSizes.length} >>\nendobj\n`);

  pageSizes.forEach(({ width, height }, i) => {
    const pageObjNum = 3 + i * 2;
    const contentObjNum = pageObjNum + 1;
    const stream = `0.2 0.4 0.8 rg 36 36 ${Math.max(10, width - 72)} 30 re f`;
    objects.push(
      `${pageObjNum} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${width} ${height}] /Contents ${contentObjNum} 0 R >>\nendobj\n`
    );
    objects.push(
      `${contentObjNum} 0 obj\n<< /Length ${stream.length} >>\nstream\n${stream}\nendstream\nendobj\n`
    );
  });

  let pdf = '%PDF-1.4\n';
  const offsets: number[] = [0];
  for (const obj of objects) {
    offsets.push(encoder.encode(pdf).byteLength);
    pdf += obj;
  }
  const xrefOffset = encoder.encode(pdf).byteLength;
  pdf += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (let i = 1; i < offsets.length; i++) {
    pdf += `${String(offsets[i]).padStart(10, '0')} 00000 n \n`;
  }
  pdf += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xrefOffset}\n%%EOF\n`;
  return encoder.encode(pdf);
}

function createStubCanvas(): HTMLCanvasElement {
  const noop = () => {};
  const canvas = {
    width: 1,
    height: 1,
    toDataURL: () => 'data:image/png;base64,stub',
    getContext(contextId: string) {
      if (contextId !== '2d') return null;
      return new Proxy(
        {
          canvas,
          getTransform: () => ({ a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 }),
          createImageData: (w: number, h: number) => ({
            width: w,
            height: h,
            data: new Uint8ClampedArray(w * h * 4),
          }),
          getImageData: (_x: number, _y: number, w: number, h: number) => ({
            width: w,
            height: h,
            data: new Uint8ClampedArray(w * h * 4),
          }),
        },
        {
          get(target, prop) {
            if (prop in target) return Reflect.get(target, prop);
            return noop;
          },
          set(target, prop, val) {
            Reflect.set(target, prop, val);
            return true;
          },
        }
      );
    },
  };
  return canvas as unknown as HTMLCanvasElement;
}

describe('createPdfJsRenderer — concurrent canvas render cancellation & serialization', () => {
  const tempFiles: string[] = [];
  let tempFileCounter = 0;
  let hadWindow = false;
  let previousWindow: unknown;

  beforeEach(() => {
    hadWindow = 'window' in globalThis;
    previousWindow = (globalThis as Record<string, unknown>).window;
    // Emulate browser 60Hz requestAnimationFrame so pdfjs InternalRenderTask schedules async frames
    (globalThis as Record<string, unknown>).window = {
      requestAnimationFrame: (cb: FrameRequestCallback) =>
        setTimeout(() => cb(performance.now()), 16),
      cancelAnimationFrame: (id: number) => clearTimeout(id),
    };
  });

  afterEach(() => {
    if (hadWindow) {
      (globalThis as Record<string, unknown>).window = previousWindow;
    } else {
      delete (globalThis as Record<string, unknown>).window;
    }
    for (const file of tempFiles.splice(0)) {
      if (fs.existsSync(file)) {
        fs.unlinkSync(file);
      }
    }
  });

  function writeTempPdf(name: string, bytes: Uint8Array): string {
    const filePath = path.join(
      os.tmpdir(),
      `lesson-vault-pdf-test-${Date.now()}-${tempFileCounter++}-${name}`
    );
    fs.writeFileSync(filePath, bytes);
    tempFiles.push(filePath);
    return pathToFileURL(filePath).href;
  }

  it('cancels superseded renders on the same canvas during rapid page scrolling without canvas collision errors', async () => {
    const url = writeTempPdf(
      'rapid-scroll.pdf',
      buildTestPdfBytes([
        { width: 400, height: 600 },
        { width: 500, height: 700 },
        { width: 600, height: 800 },
        { width: 700, height: 900 },
        { width: 800, height: 500 }, // landscape final target page 5
      ])
    );

    const renderer = createPdfJsRenderer();
    const canvas = createStubCanvas();

    // Fire rapid overlapping page renders (both immediate and staggered across rAF boundaries)
    const calls = [
      renderer.renderPageToCanvas(url, 1, canvas, 1),
      renderer.renderPageToCanvas(url, 2, canvas, 1),
    ];
    await new Promise((r) => setTimeout(r, 4));
    calls.push(renderer.renderPageToCanvas(url, 3, canvas, 1));
    await new Promise((r) => setTimeout(r, 4));
    calls.push(renderer.renderPageToCanvas(url, 4, canvas, 1));
    calls.push(renderer.renderPageToCanvas(url, 5, canvas, 1));

    const results = await Promise.all(calls);
    const finalDims = results[results.length - 1];

    // Final page 5 (800x500 at scale 1) must own the canvas cleanly
    expect(finalDims).toEqual({ width: 800, height: 500 });
    expect(canvas.width).toBe(800);
    expect(canvas.height).toBe(500);
  });

  it('cancels in-flight render cleanly when switching to a different PDF URL on the same canvas', async () => {
    const urlA = writeTempPdf('doc-a.pdf', buildTestPdfBytes([{ width: 612, height: 792 }]));
    const urlB = writeTempPdf('doc-b.pdf', buildTestPdfBytes([{ width: 842, height: 595 }]));

    const renderer = createPdfJsRenderer();
    const canvas = createStubCanvas();

    const first = renderer.renderPageToCanvas(urlA, 1, canvas, 1);
    const second = renderer.renderPageToCanvas(urlB, 1, canvas, 1);

    const [, secondDims] = await Promise.all([first, second]);
    expect(secondDims).toEqual({ width: 842, height: 595 });
    expect(canvas.width).toBe(842);
    expect(canvas.height).toBe(595);
  });

  it('still rejects when the active (non-superseded) PDF render fails on an invalid file', async () => {
    const invalidUrl = writeTempPdf('corrupt.pdf', encoder.encode('not-a-valid-pdf'));
    const renderer = createPdfJsRenderer();
    const canvas = createStubCanvas();

    await expect(renderer.renderPageToCanvas(invalidUrl, 1, canvas, 1)).rejects.toThrow();
  });

  it('prioritizes interactive inspector rendering ahead of queued background thumbnail bursts', async () => {
    const urls = Array.from({ length: 40 }, (_, i) =>
      writeTempPdf(
        `burst-${i}.pdf`,
        buildTestPdfBytes([
          { width: 612, height: 792 },
          { width: 612, height: 792 },
        ])
      )
    );

    const renderer = createPdfJsRenderer();
    const origDocument = (globalThis as Record<string, unknown>).document;
    const hadDocument = 'document' in globalThis;
    (globalThis as Record<string, unknown>).document = {
      createElement: (tag: string) => (tag === 'canvas' ? createStubCanvas() : {}),
    };

    try {
      // Warm PDF.js module once
      await renderer.getPageCount(urls[0]);

      // Queue 40 background thumbnail renders
      const thumbPromises = urls.map((u) => renderer.renderThumbnail(u, 360));

      // Immediately open the last PDF in the inspector while thumbnails are queued
      const tStart = performance.now();
      const count = await renderer.getPageCount(urls[urls.length - 1]);
      const dims = await renderer.renderPageToCanvas(
        urls[urls.length - 1],
        1,
        createStubCanvas(),
        1
      );
      const elapsedMs = performance.now() - tStart;

      expect(count).toBe(2);
      expect(dims).toEqual({ width: 612, height: 792 });
      expect(elapsedMs).toBeLessThan(250);

      await Promise.all(thumbPromises);
    } finally {
      if (hadDocument) {
        (globalThis as Record<string, unknown>).document = origDocument;
      } else {
        delete (globalThis as Record<string, unknown>).document;
      }
    }
  });
});
