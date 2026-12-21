<script lang="ts">
  import {
    AlertTriangle,
    File,
    FileAudio,
    FileImage,
    FileText,
    StickyNote,
  } from 'lucide-svelte';
  import {
    useImageThumbnailCache,
    useOfficeThumbnailCache,
    usePdfRenderer,
    useVaultStore,
  } from '$lib/context/appContext';
  import { createImageAssetThumbnailLoader } from '$lib/images/imageThumbnailLoader.svelte';
  import { appendCacheBustVersion } from '$lib/office/officeThumbnailCache.svelte';
  import { createOfficeThumbnailLoader } from '$lib/office/officeThumbnailLoader.svelte';
  import { isPdfRenderAbortedError } from '$lib/pdf/pdfRenderer';
  import type { Asset } from '$lib/types';
  import { getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import { buildAssetFileCacheKey } from '$lib/utils/assetReplacementDisplay';
  import { observeViewport } from '$lib/utils/viewportObserver';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  interface Props {
    asset: Asset;
    resolveAssetUrl: (relativePath: string) => string;
    variant?: 'cover' | 'tile';
    maxWidth?: number;
  }

  let { asset, resolveAssetUrl, variant = 'tile', maxWidth = 360 }: Props = $props();

  const vaultStore = useVaultStore();
  const pdfRenderer = usePdfRenderer();
  const officeThumbnails = useOfficeThumbnailCache();
  const imageThumbnails = useImageThumbnailCache();

  let containerEl = $state<HTMLDivElement | null>(null);
  let isNearViewport = $state(false);
  let pdfDataUrl = $state<string | null>(null);
  let imageError = $state(false);
  let pdfError = $state(false);
  let loadedPdfKey: string | null = null;

  const assetId = $derived(asset.id);
  const assetKind = $derived(asset.kind);
  const assetIsMissing = $derived(asset.isMissing);
  const fileRevision = $derived(vaultStore.getAssetFileRevision(asset.id));
  const fileCacheKey = $derived(buildAssetFileCacheKey(asset, fileRevision));
  const assetUrl = $derived(
    assetIsMissing || !asset.relativePath
      ? ''
      : appendCacheBustVersion(resolveAssetUrl(asset.relativePath), fileRevision)
  );
  const officeMeta = $derived(getOfficeFormatMeta(asset));

  const officeThumb = createOfficeThumbnailLoader(
    officeThumbnails,
    'thumbnail',
    () => asset,
    () => isNearViewport,
    () => fileRevision
  );
  const imageThumb = createImageAssetThumbnailLoader(
    imageThumbnails,
    'thumbnail',
    () => asset,
    () => assetUrl,
    () => isNearViewport,
    () => fileRevision
  );

  $effect(() => {
    const el = containerEl;
    if (!el) {
      return;
    }
    return observeViewport(el, (visible) => {
      isNearViewport = visible;
    });
  });

  // Reset image error only when the underlying image URL or missing status actually changes
  $effect(() => {
    void assetUrl;
    void assetKind;
    void assetIsMissing;
    imageError = false;
  });

  // Lazy-load PDF thumbnails only when near the viewport, without flashing or re-fetching on unchanged snapshots
  $effect(() => {
    const currentId = assetId;
    const currentUrl = assetUrl;
    const currentCacheKey = fileCacheKey;
    const currentKind = assetKind;
    const isMissing = assetIsMissing;
    const targetWidth = maxWidth;
    const visible = isNearViewport;

    if (isMissing || currentKind !== 'pdf' || !currentUrl) {
      loadedPdfKey = null;
      pdfDataUrl = null;
      pdfError = false;
      return;
    }

    const requestKey = `${currentUrl}::${targetWidth}::${currentCacheKey}`;
    if (loadedPdfKey === requestKey) {
      return;
    }

    loadedPdfKey = null;
    pdfDataUrl = null;
    pdfError = false;

    const cached = pdfRenderer.getCachedThumbnail?.(currentUrl, targetWidth, currentCacheKey) ?? null;
    if (cached) {
      loadedPdfKey = requestKey;
      pdfDataUrl = cached;
      pdfError = false;
      return;
    }

    if (!visible) {
      return;
    }

    let cancelled = false;
    const controller = new AbortController();

    void pdfRenderer
      .renderThumbnail(currentUrl, targetWidth, {
        signal: controller.signal,
        assetId: currentId,
        cacheKey: currentCacheKey,
      })
      .then((dataUrl) => {
        if (!cancelled) {
          loadedPdfKey = requestKey;
          pdfDataUrl = dataUrl;
          pdfError = false;
        }
      })
      .catch((err) => {
        if (!cancelled && !isPdfRenderAbortedError(err)) {
          pdfError = true;
        }
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  });

  function kindBadgeClasses(kind: Asset['kind']): string {
    switch (kind) {
      case 'image':
        return 'bg-sky-50 text-sky-600 ring-sky-200/70';
      case 'pdf':
        return 'bg-rose-50 text-rose-600 ring-rose-200/70';
      case 'audio':
        return 'bg-violet-50 text-violet-600 ring-violet-200/70';
      case 'text':
        return 'bg-amber-50 text-amber-600 ring-amber-200/70';
      default:
        return 'bg-slate-100 text-slate-600 ring-slate-200/80';
    }
  }
</script>

<div bind:this={containerEl} class="h-full w-full">
  {#if assetIsMissing}
    <div
      class="flex h-full w-full items-center justify-center bg-amber-50 text-amber-600 {variant === 'tile'
        ? 'rounded-lg ring-1 ring-amber-200/80'
        : ''}"
    >
      <AlertTriangle class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
    </div>
  {:else if assetKind === 'image' && imageThumb.url && !imageError}
    <img
      src={imageThumb.url}
      alt={asset.title || asset.filename || 'Image Asset'}
      loading={imageThumb.isThumbnail ? undefined : 'lazy'}
      decoding="async"
      draggable="false"
      onerror={() => {
        if (imageThumb.isThumbnail) {
          imageThumb.markImageError();
        } else {
          imageError = true;
        }
      }}
      class="h-full w-full object-cover"
    />
  {:else if assetKind === 'image' && imageThumb.isPending}
    <div class="h-full w-full bg-slate-100"></div>
  {:else if assetKind === 'pdf' && pdfDataUrl && !pdfError}
    <img
      src={pdfDataUrl}
      alt={asset.title || asset.filename || 'PDF Asset'}
      decoding="async"
      draggable="false"
      class="h-full w-full object-cover object-top bg-white"
    />
  {:else if assetKind === 'office' && officeThumb.url && !officeThumb.hasError}
    <img
      src={officeThumb.url}
      alt={asset.title || asset.filename || 'Office Asset'}
      decoding="async"
      draggable="false"
      onerror={() => officeThumb.markImageError()}
      class="h-full w-full object-cover object-top bg-white"
    />
  {:else if assetKind === 'office' && officeMeta}
    <div
      data-office-format={officeMeta.format}
      class="flex h-full w-full items-center justify-center {variant === 'tile'
        ? `rounded-lg ring-1 ${officeMeta.tileClasses}`
        : officeMeta.coverClasses}"
    >
      <OfficeFormatIcon format={officeMeta.format} class={variant === 'cover' ? 'h-7 w-7' : 'h-5 w-5'} />
    </div>
  {:else}
    <div
      class="flex h-full w-full items-center justify-center {variant === 'tile'
        ? `rounded-lg ring-1 ${kindBadgeClasses(assetKind)}`
        : 'bg-gradient-to-br from-slate-100 via-slate-50 to-slate-100/80 text-slate-400'}"
    >
      {#if assetKind === 'image'}
        <FileImage class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
      {:else if assetKind === 'pdf'}
        <FileText class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
      {:else if assetKind === 'audio'}
        <FileAudio class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
      {:else if assetKind === 'text'}
        <StickyNote class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
      {:else}
        <File class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
      {/if}
    </div>
  {/if}
</div>
