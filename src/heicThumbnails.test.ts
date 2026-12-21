import { cleanup, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderLibraryApp as renderApp } from './test/testVaultHarness';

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

describe('HEIC cached JPEG thumbnails (desktop scrolling stability)', () => {
  const originalIO = globalThis.IntersectionObserver;

  afterEach(() => {
    cleanup();
    globalThis.IntersectionObserver = originalIO;
    ControllableViewportObserver.instances = [];
  });

  function installViewportObserver(): void {
    class TestViewportObserver extends ControllableViewportObserver {}
    globalThis.IntersectionObserver =
      TestViewportObserver as unknown as typeof IntersectionObserver;
  }

  function emitAllObserved(isIntersecting: boolean): void {
    for (const observer of ControllableViewportObserver.instances) {
      for (const el of [...observer.observed]) {
        observer.emit(el, isIntersecting);
      }
    }
  }

  it('serves cached JPEG thumbnails for HEIC classroom photos, never mounts raw HEIC while pending, stays sticky on scroll-out, and falls back on null', async () => {
    installViewportObserver();
    const user = userEvent.setup();

    let resolveHeicThumb!: (url: string | null) => void;
    const ctx = await renderApp(App, {
      vaultName: 'HeicPhotoThumbVault',
      shellOptions: {
        classroomPhotoThumbnailResolver: (relativePath, bucket) => {
          if (relativePath.endsWith('IMG_1001.heic')) {
            return new Promise<string | null>((resolve) => {
              resolveHeicThumb = resolve;
            });
          }
          if (relativePath.endsWith('IMG_1002.heic')) {
            return null;
          }
          return `asset://localhost/%2Fcache%2F${bucket}__${encodeURIComponent(relativePath)}.jpg`;
        },
      },
    });

    const createdClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const semester = await ctx.bridge.mutate({
      op: 'createSemester',
      input: { name: '2026–27 Fall', startDate: '2026-09-01', endDate: '2027-01-31' },
    });
    const activity = await ctx.bridge.mutate({
      op: 'createPhotoActivity',
      input: {
        classId: createdClass.id,
        semesterId: semester.id,
        name: 'Garden Walk',
        activityDate: '2026-10-12',
      },
    });

    const p1 = await ctx.createFixtureFile('IMG_1001.heic', { content: 'heic-one' });
    const p2 = await ctx.createFixtureFile('IMG_1002.heic', { content: 'heic-two' });
    const imported = await ctx.bridge.mutate({
      op: 'importClassroomPhotos',
      sourcePaths: [p1, p2],
      activityId: activity.id,
    });
    const photo1 = imported.imported[0];
    const photo2 = imported.imported[1];

    // Open Photo Activities and click into the activity
    await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.keyboard('g');
    await user.keyboard('p');

    const activityCard = await screen.findByTestId(`photo-activity-card-${activity.id}`);
    await user.click(activityCard);
    await screen.findByTestId('photo-activity-workspace');

    const card1 = await screen.findByTestId(`activity-photo-card-${photo1.id}`);
    const card2 = await screen.findByTestId(`activity-photo-card-${photo2.id}`);

    // Before entering viewport, thumbnailer is not called and raw HEIC is never fed into <img>
    expect(within(card1).queryByRole('img')).not.toBeInTheDocument();
    expect(within(card2).queryByRole('img')).not.toBeInTheDocument();

    // Scroll cards into viewport -> requests cached JPEG thumbnails
    emitAllObserved(true);

    await waitFor(() => {
      expect(
        ctx.shell
          .getClassroomPhotoThumbnailCalls()
          .some((c) => c.key === photo1.relativePath && c.bucket === 'thumbnail')
      ).toBe(true);
    });

    // While IMG_1001 thumbnail is still pending, raw .heic is NOT mounted into <img>
    expect(within(card1).queryByRole('img')).not.toBeInTheDocument();

    // IMG_1002 returned null -> gracefully falls back to original URL
    const img2 = await within(card2).findByRole('img', { name: 'IMG_1002.heic' });
    expect(decodeURIComponent(img2.getAttribute('src') ?? '')).toContain(photo2.relativePath);

    // Resolve IMG_1001 cached JPEG thumbnail
    const cachedUrl = 'asset://localhost/%2Fcache%2Fphoto-1__thumbnail__abc.jpg';
    resolveHeicThumb(cachedUrl);

    const img1 = await within(card1).findByRole('img', { name: 'IMG_1001.heic' });
    expect(img1.getAttribute('src')).toBe(cachedUrl);
    expect(img1.getAttribute('loading')).toBeNull();

    // Scrolling away and back keeps the cached JPEG mounted with zero pop-out or re-fetch
    const callsBeforeScroll = ctx.shell.getClassroomPhotoThumbnailCalls().length;
    emitAllObserved(false);
    expect(within(card1).getByRole('img', { name: 'IMG_1001.heic' }).getAttribute('src')).toBe(
      cachedUrl
    );
    emitAllObserved(true);
    expect(within(card1).getByRole('img', { name: 'IMG_1001.heic' }).getAttribute('src')).toBe(
      cachedUrl
    );
    expect(ctx.shell.getClassroomPhotoThumbnailCalls().length).toBe(callsBeforeScroll);
  });

  it('uses cached JPEG thumbnails for HEIC image Assets while keeping small PNG Assets direct', async () => {
    installViewportObserver();
    const user = userEvent.setup();

    const ctx = await renderApp(App, {
      vaultName: 'HeicAssetThumbVault',
      shellOptions: {
        imageAssetThumbnailResolver: (assetId, bucket) =>
          `asset://localhost/%2Fcache%2F${assetId}__${bucket}.jpg`,
      },
    });

    const heicPath = await ctx.createFixtureFile('leaf_craft.heic', {
      content: 'heic-asset-bytes',
    });
    const pngPath = await ctx.createFixtureFile('sun_icon.png', { content: 'png-icon-bytes' });

    const imported = await ctx.bridge.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [heicPath, pngPath],
        lessonId: null,
        groupId: null,
        themeIds: [],
        tagNames: [],
        moveOriginals: false,
      },
    });
    const heicAsset = imported.assets.find((a) => a.filename === 'leaf_craft.heic')!;
    const pngAsset = imported.assets.find((a) => a.filename === 'sun_icon.png')!;

    await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(screen.getByRole('tab', { name: /^assets/i }));

    const heicCard = await screen.findByTestId(`asset-card-${heicAsset.id}`);
    const pngCard = await screen.findByTestId(`asset-card-${pngAsset.id}`);

    // Small PNG renders immediately without invoking the JPEG thumbnailer
    const pngImg = within(pngCard).getByRole('img', { name: /sun_icon/i });
    expect(decodeURIComponent(pngImg.getAttribute('src') ?? '')).toContain('sun_icon.png');

    // Scroll HEIC card into viewport -> loads cached JPEG thumbnail
    emitAllObserved(true);

    const heicImg = await within(heicCard).findByRole('img', { name: /leaf_craft/i });
    expect(heicImg.getAttribute('src')).toBe(
      `asset://localhost/%2Fcache%2F${heicAsset.id}__thumbnail.jpg`
    );
    expect(heicImg.getAttribute('loading')).toBeNull();
    expect(ctx.shell.getImageAssetThumbnailCalls()).toEqual([
      { key: heicAsset.id, bucket: 'thumbnail' },
    ]);
  });
});
