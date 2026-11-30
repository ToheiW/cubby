<script lang="ts">
  import {
    AlertTriangle,
    Check,
    ChevronLeft,
    ChevronRight,
    ExternalLink,
    File,
    FileAudio,
    FolderOpen,
    Image,
    X,
  } from 'lucide-svelte';
  import { getPdfRenderer } from '$lib/pdf/pdfRenderer';
  import type { Asset } from '$lib/types';

  interface Props {
    asset: Asset;
    isCover: boolean;
    resolveAssetUrl: (relativePath: string) => string;
    onSetAsCover: (assetId: string) => Promise<void>;
    onOpenInDefaultApp: (assetId: string) => Promise<void>;
    onRevealInFinder: (assetId: string) => Promise<void>;
    onClose: () => void;
  }

  let {
    asset,
    isCover,
    resolveAssetUrl,
    onSetAsCover,
    onOpenInDefaultApp,
    onRevealInFinder,
    onClose,
  }: Props = $props();

  let currentPage = $state(1);
  let totalPages = $state(0);
  let isLoadingPdf = $state(false);
  let pdfError = $state<string | null>(null);
  let isSettingCover = $state(false);
  let pdfCanvas = $state<HTMLCanvasElement | null>(null);

  const isVisual = $derived(asset.kind === 'image' || asset.kind === 'pdf');
  const assetUrl = $derived(asset.isMissing ? '' : resolveAssetUrl(asset.relativePath));

  // Load PDF page count when previewing a PDF
  $effect(() => {
    const url = assetUrl;
    const kind = asset.kind;
    const isMissing = asset.isMissing;

    currentPage = 1;
    totalPages = 0;
    pdfError = null;

    if (isMissing || kind !== 'pdf' || !url) {
      isLoadingPdf = false;
      return;
    }

    let cancelled = false;
    isLoadingPdf = true;

    void getPdfRenderer()
      .getPageCount(url)
      .then((count) => {
        if (!cancelled) {
          totalPages = Math.max(1, count);
          isLoadingPdf = false;
        }
      })
      .catch((err) => {
        if (!cancelled) {
          pdfError = err instanceof Error ? err.message : 'Unable to load PDF preview.';
          isLoadingPdf = false;
        }
      });

    return () => {
      cancelled = true;
    };
  });

  // Render the active PDF page to canvas whenever page or canvas changes
  $effect(() => {
    const url = assetUrl;
    const canvas = pdfCanvas;
    const page = currentPage;
    const pages = totalPages;

    if (asset.kind !== 'pdf' || asset.isMissing || !url || !canvas || pages === 0) {
      return;
    }

    let cancelled = false;
    pdfError = null;

    void getPdfRenderer()
      .renderPageToCanvas(url, page, canvas)
      .catch((err) => {
        if (!cancelled) {
          pdfError = err instanceof Error ? err.message : 'Unable to render PDF page.';
        }
      });

    return () => {
      cancelled = true;
    };
  });

  function formatBytes(bytes: number): string {
    if (bytes < 1024) {
      return `${bytes} B`;
    }
    const kb = bytes / 1024;
    if (kb < 1024) {
      return `${kb >= 100 ? Math.round(kb) : kb.toFixed(1)} KB`;
    }
    const mb = kb / 1024;
    if (mb < 1024) {
      return `${mb >= 100 ? Math.round(mb) : mb.toFixed(1)} MB`;
    }
    const gb = mb / 1024;
    return `${gb.toFixed(2)} GB`;
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    } else if (asset.kind === 'pdf' && totalPages > 1) {
      if (event.key === 'ArrowRight' && currentPage < totalPages) {
        event.preventDefault();
        currentPage += 1;
      } else if (event.key === 'ArrowLeft' && currentPage > 1) {
        event.preventDefault();
        currentPage -= 1;
      }
    }
  }

  async function handleSetAsCover() {
    isSettingCover = true;
    try {
      await onSetAsCover(asset.id);
    } finally {
      isSettingCover = false;
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/65 p-4 backdrop-blur-xs"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      onClose();
    }
  }}
>
  <div
    role="dialog"
    aria-modal="true"
    aria-label={asset.filename}
    class="flex max-h-[90vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <header class="flex items-center justify-between gap-4 border-b border-slate-200 px-5 py-3.5">
      <div class="min-w-0">
        <h2 class="truncate text-sm font-semibold text-slate-900" title={asset.filename}>
          {asset.filename}
        </h2>
        <p class="mt-0.5 text-xs text-slate-500">
          {formatBytes(asset.sizeBytes)} · {asset.mimeType}
        </p>
      </div>

      <button
        type="button"
        aria-label="Close preview"
        onclick={onClose}
        class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <!-- Preview Stage -->
    <div
      class="flex min-h-[280px] flex-1 flex-col items-center justify-center overflow-auto bg-[#f5f6f8] p-6"
    >
      {#if asset.isMissing}
        <div class="max-w-sm rounded-2xl border border-amber-200 bg-white p-6 text-center shadow-xs">
          <div
            class="mx-auto mb-3 flex h-12 w-12 items-center justify-center rounded-xl bg-amber-50 text-amber-600"
          >
            <AlertTriangle class="h-6 w-6" />
          </div>
          <p class="text-sm font-semibold text-slate-900">Missing file</p>
          <p class="mt-1 text-xs text-slate-500">
            This Asset could not be found in your Vault folder. It may have been moved or deleted in
            Finder.
          </p>
        </div>
      {:else if asset.kind === 'image'}
        <img
          src={assetUrl}
          alt={asset.filename}
          class="max-h-[62vh] max-w-full rounded-xl bg-white object-contain shadow-sm ring-1 ring-slate-200/80"
        />
      {:else if asset.kind === 'pdf'}
        <div class="flex w-full flex-col items-center gap-4">
          {#if pdfError}
            <div class="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-xs text-rose-700">
              {pdfError}
            </div>
          {:else}
            {#if totalPages > 0}
              <div
                class="inline-flex items-center gap-2 rounded-full border border-slate-200 bg-white px-3 py-1 text-xs font-medium text-slate-700 shadow-2xs"
              >
                <button
                  type="button"
                  aria-label="Previous page"
                  disabled={currentPage <= 1}
                  onclick={() => (currentPage = Math.max(1, currentPage - 1))}
                  class="rounded-full p-1 text-slate-600 transition hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <ChevronLeft class="h-4 w-4" />
                </button>
                <span class="min-w-[84px] text-center tabular-nums">
                  Page {currentPage} of {totalPages}
                </span>
                <button
                  type="button"
                  aria-label="Next page"
                  disabled={currentPage >= totalPages}
                  onclick={() => (currentPage = Math.min(totalPages, currentPage + 1))}
                  class="rounded-full p-1 text-slate-600 transition hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <ChevronRight class="h-4 w-4" />
                </button>
              </div>
            {:else if isLoadingPdf}
              <p class="text-xs text-slate-500">Loading PDF…</p>
            {/if}

            <div class="max-h-[58vh] overflow-auto rounded-xl bg-white p-2 shadow-sm ring-1 ring-slate-200/80">
              <canvas bind:this={pdfCanvas} class="block max-w-full"></canvas>
            </div>
          {/if}
        </div>
      {:else if asset.kind === 'audio'}
        <div class="flex w-full max-w-md flex-col items-center gap-4 rounded-2xl border border-slate-200 bg-white p-6 text-center shadow-xs">
          <div
            class="flex h-14 w-14 items-center justify-center rounded-2xl bg-violet-50 text-violet-600 ring-1 ring-violet-200/70"
          >
            <FileAudio class="h-7 w-7" />
          </div>
          <div class="w-full">
            <p class="truncate text-sm font-semibold text-slate-900">{asset.filename}</p>
            <p class="mt-0.5 text-xs text-slate-500">{formatBytes(asset.sizeBytes)}</p>
          </div>
          <audio controls src={assetUrl} class="w-full"></audio>
        </div>
      {:else}
        <div class="flex w-full max-w-md flex-col items-center gap-3 rounded-2xl border border-slate-200 bg-white p-6 text-center shadow-xs">
          <div
            class="flex h-14 w-14 items-center justify-center rounded-2xl bg-slate-100 text-slate-600 ring-1 ring-slate-200/80"
          >
            <File class="h-7 w-7" />
          </div>
          <div>
            <p class="text-sm font-semibold text-slate-900">{asset.filename}</p>
            <p class="mt-1 text-xs text-slate-500">
              Preview not available in-app for this file type ({asset.mimeType}). Use Open in
              Default App to view or edit it.
            </p>
          </div>
        </div>
      {/if}
    </div>

    <!-- Action Footer -->
    <footer class="flex flex-wrap items-center justify-between gap-3 border-t border-slate-200 bg-white px-5 py-3">
      <div>
        {#if isVisual && !asset.isMissing}
          {#if isCover}
            <span
              class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-50 px-3 py-1.5 text-xs font-semibold text-emerald-700 ring-1 ring-emerald-200/70"
            >
              <Check class="h-3.5 w-3.5" />
              <span>Current Cover</span>
            </span>
          {:else}
            <button
              type="button"
              disabled={isSettingCover}
              onclick={() => void handleSetAsCover()}
              class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 disabled:opacity-60"
            >
              <Image class="h-3.5 w-3.5" />
              <span>Set as Cover</span>
            </button>
          {/if}
        {/if}
      </div>

      <div class="flex items-center gap-2">
        <button
          type="button"
          disabled={asset.isMissing}
          onclick={() => void onOpenInDefaultApp(asset.id)}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <ExternalLink class="h-3.5 w-3.5" />
          <span>Open in Default App</span>
        </button>
        <button
          type="button"
          disabled={asset.isMissing}
          onclick={() => void onRevealInFinder(asset.id)}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
        >
          <FolderOpen class="h-3.5 w-3.5" />
          <span>Reveal in Finder</span>
        </button>
      </div>
    </footer>
  </div>
</div>
