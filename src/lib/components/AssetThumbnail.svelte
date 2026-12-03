<script lang="ts">
  import {
    AlertTriangle,
    File,
    FileAudio,
    FileImage,
    FileText,
    StickyNote,
  } from 'lucide-svelte';
  import { useOfficeThumbnailCache, usePdfRenderer } from '$lib/context/appContext';
  import { createOfficeThumbnailLoader } from '$lib/office/officeThumbnailLoader.svelte';
  import type { Asset } from '$lib/types';
  import { getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  interface Props {
    asset: Asset;
    resolveAssetUrl: (relativePath: string) => string;
    variant?: 'cover' | 'tile';
    maxWidth?: number;
  }

  let { asset, resolveAssetUrl, variant = 'tile', maxWidth = 360 }: Props = $props();

  const pdfRenderer = usePdfRenderer();
  const officeThumbnails = useOfficeThumbnailCache();
  const officeThumb = createOfficeThumbnailLoader(officeThumbnails, 'thumbnail', () => asset);

  let pdfDataUrl = $state<string | null>(null);
  let imageError = $state(false);
  let pdfError = $state(false);

  const assetUrl = $derived(
    asset.isMissing || !asset.relativePath ? '' : resolveAssetUrl(asset.relativePath)
  );
  const officeMeta = $derived(getOfficeFormatMeta(asset));

  $effect(() => {
    const currentUrl = assetUrl;
    const currentKind = asset.kind;
    const isMissing = asset.isMissing;
    const targetWidth = maxWidth;

    imageError = false;
    pdfError = false;

    if (isMissing || currentKind !== 'pdf' || !currentUrl) {
      pdfDataUrl = null;
      return;
    }

    let cancelled = false;
    pdfDataUrl = null;

    void pdfRenderer
      .renderThumbnail(currentUrl, targetWidth)
      .then((dataUrl) => {
        if (!cancelled) {
          pdfDataUrl = dataUrl;
        }
      })
      .catch(() => {
        if (!cancelled) {
          pdfError = true;
        }
      });

    return () => {
      cancelled = true;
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

{#if asset.isMissing}
  <div
    class="flex h-full w-full items-center justify-center bg-amber-50 text-amber-600 {variant === 'tile'
      ? 'rounded-lg ring-1 ring-amber-200/80'
      : ''}"
  >
    <AlertTriangle class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
  </div>
{:else if asset.kind === 'image' && assetUrl && !imageError}
  <img
    src={assetUrl}
    alt={asset.title || asset.filename || 'Image Asset'}
    loading="lazy"
    draggable="false"
    onerror={() => (imageError = true)}
    class="h-full w-full object-cover"
  />
{:else if asset.kind === 'pdf' && pdfDataUrl && !pdfError}
  <img
    src={pdfDataUrl}
    alt={asset.title || asset.filename || 'PDF Asset'}
    draggable="false"
    class="h-full w-full object-cover object-top bg-white"
  />
{:else if asset.kind === 'office' && officeThumb.url && !officeThumb.hasError}
  <img
    src={officeThumb.url}
    alt={asset.title || asset.filename || 'Office Asset'}
    draggable="false"
    onerror={() => officeThumb.markImageError()}
    class="h-full w-full object-cover object-top bg-white"
  />
{:else if asset.kind === 'office' && officeMeta}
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
      ? `rounded-lg ring-1 ${kindBadgeClasses(asset.kind)}`
      : 'bg-gradient-to-br from-slate-100 via-slate-50 to-slate-100/80 text-slate-400'}"
  >
    {#if asset.kind === 'image'}
      <FileImage class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
    {:else if asset.kind === 'pdf'}
      <FileText class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
    {:else if asset.kind === 'audio'}
      <FileAudio class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
    {:else if asset.kind === 'text'}
      <StickyNote class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
    {:else}
      <File class={variant === 'cover' ? 'h-6 w-6' : 'h-5 w-5'} />
    {/if}
  </div>
{/if}
