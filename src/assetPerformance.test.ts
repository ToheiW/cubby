import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';
import App from './App.svelte';
import {
  createCachedPdfRenderer,
  type PdfPageDimensions,
  type PdfRenderer,
  type PdfThumbnailOptions,
} from '$lib/pdf/pdfRenderer';
import { reconcileListByKey } from '$lib/store/storeUtils';
import { createTestVault, openLibraryAll } from './test/testVaultHarness';

class ControllableViewportObserver {
  static instances: ControllableViewportObserver[] = [];
  readonly observed: Element[] = [];
  private readonly cb: IntersectionObserverCallback;

  constructor(cb: IntersectionObserverCallback) {
    this.cb = cb;
    ControllableViewportObserver.instances.push(this);
  }

  observe(target: Element): void {
    this.observed.push(target);
  }

  unobserve(target: Element): void {
    const idx = this.observed.indexOf(target);
    if (idx >= 0) {
      this.observed.splice(idx, 1);
    }
  }

  disconnect(): void {
    this.observed.length = 0;
  }

  takeRecords(): IntersectionObserverEntry[] {
    return [];
  }

  emit(target: Element, isIntersecting: boolean): void {
    this.cb(
      [
        {
          target,
          isIntersecting,
          intersectionRatio: isIntersecting ? 1 : 0,
        } as IntersectionObserverEntry,
      ],
      this as unknown as IntersectionObserver
    );
  }

  readonly root = null;
  readonly rootMargin = '';
  readonly thresholds = [0];
}

describe('Asset Grid scale & responsiveness regressions', () => {
  const originalIO = globalThis.IntersectionObserver;

  afterEach(() => {
    cleanup();
    globalThis.IntersectionObserver = originalIO;
    ControllableViewportObserver.instances = [];
  });

  function installViewportObserver(): { getObserver: () => ControllableViewportObserver } {
    let instance: ControllableViewportObserver | null = null;
    class TestViewportObserver extends ControllableViewportObserver {
      constructor(cb: IntersectionObserverCallback) {
        super(cb);
        instance = this;
      }
    }
    globalThis.IntersectionObserver =
      TestViewportObserver as unknown as typeof IntersectionObserver;
    return {
      getObserver() {
        if (!instance) {
          throw new Error('Expected IntersectionObserver to be instantiated');
        }
        return instance;
      },
    };
  }

  it('lazy-loads only viewport PDFs, avoids card-click/focus re-renders, and omits per-card backdrop-blur layers', async () => {
    const ASSET_COUNT = 80;
    const VISIBLE_CARDS = 12;

    const ctx = await createTestVault({ vaultName: 'ScaleVault' });
    const sourcePaths: string[] = [];
    for (let i = 0; i < ASSET_COUNT; i += 1) {
      const p = await ctx.createFixtureFile(`batch/worksheet-${String(i).padStart(3, '0')}.pdf`, {
        content: `%PDF-1.4\n% fixture ${i}\n`,
      });
      sourcePaths.push(p);
    }

    await ctx.bridge.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths,
        themeIds: [],
        tagNames: ['Worksheet'],
        lessonId: null,
        moveOriginals: false,
      },
    });

    const snap = await ctx.vault.query({ op: 'getVaultSnapshot' });
    expect(snap.assetLibraryItems.length).toBe(ASSET_COUNT);

    const { getObserver } = installViewportObserver();

    let renderCalls = 0;
    let abortedCalls = 0;
    const rawPdf: PdfRenderer = {
      renderThumbnail(url: string, maxWidth = 360, opts?: PdfThumbnailOptions): Promise<string> {
        renderCalls += 1;
        return new Promise<string>((resolve, reject) => {
          const timer = setTimeout(() => {
            resolve(`data:image/png;base64,thumb:${url}:${maxWidth}`);
          }, 40);
          opts?.signal?.addEventListener(
            'abort',
            () => {
              clearTimeout(timer);
              abortedCalls += 1;
              const err = new Error('aborted');
              err.name = 'AbortError';
              reject(err);
            },
            { once: true }
          );
        });
      },
      async getPageCount(): Promise<number> {
        return 2;
      },
      async renderPageToCanvas(): Promise<PdfPageDimensions> {
        return { width: 612, height: 792 };
      },
      clearCache() {},
    };
    const pdf = createCachedPdfRenderer(rawPdf);

    render(App, {
      props: {
        vault: ctx.vault,
        shell: ctx.shell,
        pdf,
      },
    });
    await openLibraryAll();

    const assetsTab = await screen.findByRole('tab', { name: /Assets/i });
    await fireEvent.click(assetsTab);
    const gridEl = await screen.findByTestId('asset-grid');

    // No card should mount a backdrop-blur compositing layer, and cards use virtualized CSS containment
    expect(gridEl.querySelectorAll('[class*="backdrop-blur"]').length).toBe(0);
    expect(gridEl.querySelectorAll('.grid-card-virtual').length).toBe(ASSET_COUNT);

    // Before anything intersects the viewport, zero PDF renders should fire
    expect(renderCalls).toBe(0);

    const observer = getObserver();
    expect(observer.observed.length).toBe(ASSET_COUNT);

    // Reveal only the first VISIBLE_CARDS in the viewport
    for (let i = 0; i < VISIBLE_CARDS; i += 1) {
      observer.emit(observer.observed[i], true);
    }

    await waitFor(() => {
      expect(renderCalls).toBe(VISIBLE_CARDS);
    });

    // Scroll the last 2 of those back out while their async renders are still in flight
    observer.emit(observer.observed[VISIBLE_CARDS - 1], false);
    observer.emit(observer.observed[VISIBLE_CARDS - 2], false);

    await waitFor(() => {
      expect(abortedCalls).toBe(2);
    });

    // Wait for remaining 10 visible renders to settle
    await new Promise((r) => setTimeout(r, 60));

    // Clicking a card to open the inspector must NOT re-trigger grid PDF thumbnails
    const callsBeforeClick = renderCalls;
    const firstCard = screen.getByTestId(`asset-card-${snap.assets[0].id}`);
    const inspectBtn = firstCard.querySelector<HTMLButtonElement>('button[aria-label^="Inspect "]')!;
    await fireEvent.click(inspectBtn);
    await screen.findByTestId('asset-inspector-drawer');
    await new Promise((r) => setTimeout(r, 30));
    expect(renderCalls).toBe(callsBeforeClick);

    // Window focus (triggered on macOS fullscreen transition) must NOT re-trigger PDF thumbnails
    window.dispatchEvent(new Event('focus'));
    await new Promise((r) => setTimeout(r, 30));
    expect(renderCalls).toBe(callsBeforeClick);
  });

  it('defers offscreen Office thumbnails on mount and on window focus revalidation', async () => {
    const ctx = await createTestVault({
      vaultName: 'OfficeLazyVault',
      seed: {
        fileAssets: Array.from({ length: 12 }, (_, i) => ({
          key: `doc-${i}`,
          filename: `lesson-${i}.docx`,
          title: `Lesson Doc ${i}`,
        })),
      },
    });

    const { getObserver } = installViewportObserver();

    render(App, {
      props: {
        vault: ctx.vault,
        shell: ctx.shell,
        pdf: ctx.pdf,
      },
    });
    await openLibraryAll();

    await fireEvent.click(await screen.findByRole('tab', { name: /Assets/i }));
    await screen.findByTestId('asset-grid');

    expect(ctx.shell.getOfficeThumbnailCalls().length).toBe(0);

    const observer = getObserver();
    expect(observer.observed.length).toBe(12);

    // Only mark first 3 cards visible
    for (let i = 0; i < 3; i += 1) {
      observer.emit(observer.observed[i], true);
    }

    await waitFor(() => {
      expect(ctx.shell.getOfficeThumbnailCalls().length).toBe(3);
    });

    // Focus revalidation should only revalidate the 3 visible cards, not all 12
    const callsBeforeFocus = ctx.shell.getOfficeThumbnailCalls().length;
    window.dispatchEvent(new Event('focus'));
    await waitFor(() => {
      expect(ctx.shell.getOfficeThumbnailCalls().length).toBe(callsBeforeFocus + 3);
    });
  });

  it('reconcileListByKey preserves references for unchanged items and updates mutated items', () => {
    const a1 = { id: 'a', title: 'Alpha', tags: [{ id: 't1', name: 'Song' }] };
    const b1 = { id: 'b', title: 'Beta', tags: [] };
    const prev = [a1, b1];

    // Identical snapshot returns exact same array reference
    const identical = reconcileListByKey(
      prev,
      [
        { id: 'a', title: 'Alpha', tags: [{ id: 't1', name: 'Song' }] },
        { id: 'b', title: 'Beta', tags: [] },
      ],
      (x) => x.id
    );
    expect(identical).toBe(prev);

    // Single mutated item preserves unchanged sibling reference
    const b2 = { id: 'b', title: 'Beta Edited', tags: [] };
    const updated = reconcileListByKey(
      prev,
      [{ id: 'a', title: 'Alpha', tags: [{ id: 't1', name: 'Song' }] }, b2],
      (x) => x.id
    );
    expect(updated).not.toBe(prev);
    expect(updated[0]).toBe(a1);
    expect(updated[1]).toBe(b2);
  });
});
