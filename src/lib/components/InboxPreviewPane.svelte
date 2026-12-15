<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    ChevronLeft,
    ChevronRight,
    ExternalLink,
    Eye,
    File,
    FileAudio,
    Folder,
    FolderOpen,
  } from 'lucide-svelte';
  import {
    useImageThumbnailCache,
    useOfficeThumbnailCache,
    usePdfRenderer,
    useInboxStore,
    useVaultStore,
  } from '$lib/context/appContext';
  import { createInboxImageThumbnailLoader } from '$lib/images/imageThumbnailLoader.svelte';
  import { createInboxOfficeThumbnailLoader } from '$lib/office/officeThumbnailLoader.svelte';
  import { shouldTriggerInboxQuickLookSpace } from '$lib/office/quickLookGuards';
  import type { InboxItem } from '$lib/types';
  import { formatAssetBadgeLabel, getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import { formatBytes } from '$lib/utils/format';
  import InboxTriagePanel from './InboxTriagePanel.svelte';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  interface Props {
    item: InboxItem;
  }

  let { item }: Props = $props();

  const vaultStore = useVaultStore();
  const inbox = useInboxStore();
  const pdfRenderer = usePdfRenderer();
  const officeThumbnails = useOfficeThumbnailCache();
  const imageThumbnails = useImageThumbnailCache();
  const officePreview = createInboxOfficeThumbnailLoader(
    officeThumbnails,
    'inspector',
    () => item
  );

  let paneEl = $state<HTMLElement | null>(null);
  let currentPage = $state(1);
  let totalPages = $state(0);
  let isLoadingPdf = $state(false);
  let pdfError = $state<string | null>(null);
  let pdfCanvas = $state<HTMLCanvasElement | null>(null);
  let quickLookActive = false;
  let syncedQuickLookPath: string | null = null;

  const itemKind = $derived(item.kind);
  const fileUrl = $derived(inbox.resolveItemUrl(item.relativePath));
  const imagePreview = createInboxImageThumbnailLoader(
    imageThumbnails,
    'inspector',
    () => item,
    () => fileUrl
  );
  const officeMeta = $derived(
    getOfficeFormatMeta({
      kind: item.kind,
      filename: item.filename,
      mimeType: item.mimeType,
    })
  );
  const badgeLabel = $derived(
    formatAssetBadgeLabel({
      kind: item.kind,
      filename: item.filename,
      mimeType: item.mimeType,
    })
  );

  // Synchronize native Quick Look when switching active Inbox items
  $effect(() => {
    const currentPath = item.relativePath;

    if (syncedQuickLookPath === null) {
      syncedQuickLookPath = currentPath;
      return;
    }

    if (currentPath === syncedQuickLookPath) {
      return;
    }

    syncedQuickLookPath = currentPath;
    if (quickLookActive) {
      void inbox.openQuickLook(currentPath, 'sync').then((opened) => {
        if (!opened) {
          quickLookActive = false;
        }
      });
    }
  });

  onDestroy(() => {
    quickLookActive = false;
    void vaultStore.closeAssetQuickLook();
  });

  async function handleOpenQuickLook() {
    const opened = await inbox.openQuickLook(item.relativePath, 'open');
    quickLookActive = opened;
  }

  async function handleToggleQuickLook() {
    const opened = await inbox.openQuickLook(item.relativePath, 'toggle');
    quickLookActive = opened;
  }

  const EDITABLE_KEY_TARGET_SELECTOR = [
    'input',
    'textarea',
    'select',
    '[contenteditable="true"]',
    '[contenteditable=""]',
    '[role="textbox"]',
    '[role="combobox"]',
    '[role="listbox"]',
    '[role="menu"]',
  ].join(', ');

  function isEditableKeyTarget(node: EventTarget | null): boolean {
    if (!(node instanceof HTMLElement)) {
      return false;
    }
    return node.isContentEditable || node.closest(EDITABLE_KEY_TARGET_SELECTOR) !== null;
  }

  function hasOpenModalDialog(): boolean {
    return (
      typeof document !== 'undefined' &&
      document.querySelector('[role="dialog"][aria-modal="true"]') !== null
    );
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (
      shouldTriggerInboxQuickLookSpace(event, {
        hasActivePreview: true,
        containerEl: paneEl,
      })
    ) {
      event.preventDefault();
      void handleToggleQuickLook();
      return;
    }

    if (
      item.kind === 'pdf' &&
      totalPages > 1 &&
      !isLoadingPdf &&
      !pdfError &&
      (event.key === 'ArrowLeft' || event.key === 'ArrowRight') &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.altKey &&
      !event.defaultPrevented &&
      !hasOpenModalDialog() &&
      !isEditableKeyTarget(event.target) &&
      !isEditableKeyTarget(typeof document !== 'undefined' ? document.activeElement : null)
    ) {
      event.preventDefault();
      if (event.key === 'ArrowRight') {
        currentPage = Math.min(totalPages, currentPage + 1);
      } else {
        currentPage = Math.max(1, currentPage - 1);
      }
    }
  }

  // Load PDF page count when active Inbox item is a PDF
  $effect(() => {
    const url = fileUrl;
    const kind = itemKind;

    currentPage = 1;
    totalPages = 0;
    pdfError = null;

    if (kind !== 'pdf' || !url) {
      isLoadingPdf = false;
      return;
    }

    let cancelled = false;
    isLoadingPdf = true;

    void pdfRenderer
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

  // Render active PDF page to canvas
  $effect(() => {
    const url = fileUrl;
    const canvas = pdfCanvas;
    const page = currentPage;
    const pages = totalPages;

    if (itemKind !== 'pdf' || !url || !canvas || pages === 0) {
      return;
    }

    let cancelled = false;
    pdfError = null;

    void pdfRenderer.renderPageToCanvas(url, page, canvas).catch((err) => {
      if (!cancelled) {
        pdfError = err instanceof Error ? err.message : 'Unable to render PDF page.';
      }
    });

    return () => {
      cancelled = true;
    };
  });

  function formatModifiedDate(iso: string): string {
    if (!iso) {
      return '';
    }
    const parsed = new Date(iso);
    if (Number.isNaN(parsed.getTime())) {
      return '';
    }
    return parsed.toLocaleDateString(undefined, {
      year: 'numeric',
      month: 'short',
      day: 'numeric',
    });
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<section
  bind:this={paneEl}
  data-testid="inbox-preview-pane"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[#f5f6f8]"
>
  <!-- Item header & OS actions -->
  <div
    class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 bg-white px-6 py-3.5"
  >
    <div class="min-w-0">
      {#if item.subfolder}
        <div class="mb-1 flex items-center gap-1.5 text-xs font-medium text-slate-500">
          <Folder class="h-3.5 w-3.5 shrink-0 text-amber-500" />
          <span class="truncate">{item.subfolder}</span>
        </div>
      {/if}
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="truncate text-sm font-semibold text-slate-900">{item.filename}</h2>
        <span
          class="rounded-md bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-slate-600"
        >
          {badgeLabel}
        </span>
        <span class="text-xs text-slate-400">{formatBytes(item.sizeBytes)}</span>
        {#if formatModifiedDate(item.modifiedAt)}
          <span class="text-xs text-slate-400">· {formatModifiedDate(item.modifiedAt)}</span>
        {/if}
      </div>
    </div>

    <div class="flex shrink-0 items-center gap-2">
      <button
        type="button"
        title="Quick Look (Space)"
        onclick={() => void handleOpenQuickLook()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
      >
        <Eye class="h-3.5 w-3.5 text-slate-400" />
        <span>Quick Look</span>
      </button>
      <button
        type="button"
        onclick={() => void inbox.openFileInDefaultApp(item.relativePath)}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
      >
        <ExternalLink class="h-3.5 w-3.5 text-slate-400" />
        <span>Open in Default App</span>
      </button>
      <button
        type="button"
        onclick={() => void inbox.revealFileInFinder(item.relativePath)}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
      >
        <FolderOpen class="h-3.5 w-3.5 text-slate-400" />
        <span>Reveal in Finder</span>
      </button>
    </div>
  </div>

  <!-- Live preview stage -->
  <div class="flex min-h-0 flex-1 flex-col items-center justify-center overflow-y-auto p-6">
    {#if item.kind === 'pdf'}
      <div class="flex w-full max-w-4xl flex-col items-center gap-3">
        {#if isLoadingPdf}
          <div class="rounded-xl border border-slate-200 bg-white px-6 py-12 text-xs text-slate-500">
            Loading PDF preview…
          </div>
        {:else if pdfError}
          <div class="rounded-xl border border-rose-200 bg-rose-50 px-6 py-4 text-xs text-rose-700">
            {pdfError}
          </div>
        {:else}
          <div class="overflow-hidden rounded-xl border border-slate-200 bg-white p-3 shadow-xs">
            <canvas bind:this={pdfCanvas} class="max-h-[68vh] max-w-full"></canvas>
          </div>
          {#if totalPages > 0}
            <div
              class="inline-flex items-center gap-2 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs text-slate-700 shadow-2xs"
            >
              <button
                type="button"
                aria-label="Previous page"
                disabled={currentPage <= 1}
                onclick={() => (currentPage = Math.max(1, currentPage - 1))}
                class="rounded p-1 transition hover:bg-slate-100 disabled:opacity-40"
              >
                <ChevronLeft class="h-3.5 w-3.5" />
              </button>
              <span class="min-w-[84px] text-center font-medium">
                Page {currentPage} of {totalPages}
              </span>
              <button
                type="button"
                aria-label="Next page"
                disabled={currentPage >= totalPages}
                onclick={() => (currentPage = Math.min(totalPages, currentPage + 1))}
                class="rounded p-1 transition hover:bg-slate-100 disabled:opacity-40"
              >
                <ChevronRight class="h-3.5 w-3.5" />
              </button>
            </div>
          {/if}
        {/if}
      </div>
    {:else if item.kind === 'image'}
      <div class="overflow-hidden rounded-xl border border-slate-200 bg-white p-3 shadow-xs">
        {#if imagePreview.url}
          <img
            src={imagePreview.url}
            alt={item.filename}
            decoding="async"
            onerror={() => imagePreview.markImageError()}
            class="max-h-[72vh] max-w-full rounded-lg object-contain"
          />
        {:else}
          <div class="h-64 w-64 rounded-lg bg-slate-100"></div>
        {/if}
      </div>
    {:else if item.kind === 'audio'}
      <div
        class="flex w-full max-w-lg flex-col items-center gap-4 rounded-2xl border border-slate-200 bg-white p-8 shadow-xs"
      >
        <div
          class="flex h-14 w-14 items-center justify-center rounded-2xl bg-violet-50 text-violet-600"
        >
          <FileAudio class="h-7 w-7" />
        </div>
        <div class="text-center">
          <div class="text-sm font-semibold text-slate-900">{item.filename}</div>
          <div class="mt-0.5 text-xs text-slate-500">{formatBytes(item.sizeBytes)}</div>
        </div>
        <audio controls src={fileUrl} class="w-full">
          <track kind="captions" />
        </audio>
      </div>
    {:else if item.kind === 'office' && officeMeta}
      {#if officePreview.isLoading}
        <div class="rounded-xl border border-slate-200 bg-white px-6 py-12 text-xs text-slate-500">
          Loading preview…
        </div>
      {:else if officePreview.url && !officePreview.hasError}
        <button
          type="button"
          aria-label="Preview {item.filename}"
          title="Click or press Space for Quick Look"
          onclick={() => void handleOpenQuickLook()}
          class="group flex max-w-full cursor-pointer flex-col items-center rounded-xl focus:outline-none focus:ring-2 focus:ring-slate-900/20"
        >
          <div class="overflow-hidden rounded-xl border border-slate-200 bg-white p-3 shadow-xs transition-colors group-hover:border-slate-300">
            <img
              src={officePreview.url}
              alt={item.filename}
              onerror={() => officePreview.markImageError()}
              class="max-h-[68vh] max-w-full rounded-lg object-contain"
            />
          </div>
          <span
            aria-hidden="true"
            class="mt-3 inline-flex items-center gap-1.5 rounded-full bg-white/95 px-3 py-1 text-[11px] font-medium text-slate-600 shadow-2xs ring-1 ring-slate-200/80 transition group-hover:bg-slate-900 group-hover:text-white group-hover:ring-slate-900"
          >
            <Eye class="h-3 w-3" />
            <span>Click or press Space for Quick Look</span>
          </span>
        </button>
      {:else}
        <div
          class="flex w-full max-w-md flex-col items-center gap-4 rounded-2xl border border-slate-200 bg-white p-8 text-center shadow-xs"
        >
          <div
            data-office-format={officeMeta.format}
            class="flex h-14 w-14 items-center justify-center rounded-2xl ring-1 {officeMeta.tileClasses}"
          >
            <OfficeFormatIcon format={officeMeta.format} class="h-7 w-7" />
          </div>
          <div>
            <div class="text-sm font-semibold text-slate-900">{item.filename}</div>
            <div class="mt-1 text-xs text-slate-500">
              {officeMeta.badgeLabel} · {formatBytes(item.sizeBytes)}
            </div>
          </div>
          <p class="text-xs text-slate-500">
            Inline thumbnail preview isn&rsquo;t available for this {officeMeta.badgeLabel}
            document. Use Quick Look or Open in Default App to view or edit it.
          </p>
          {#if officePreview.hasError}
            <button
              type="button"
              onclick={() => officePreview.retry()}
              class="inline-flex items-center rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
            >
              Retry preview
            </button>
          {/if}
        </div>
      {/if}
    {:else}
      <div
        class="flex w-full max-w-md flex-col items-center gap-4 rounded-2xl border border-slate-200 bg-white p-8 text-center shadow-xs"
      >
        <div
          class="flex h-14 w-14 items-center justify-center rounded-2xl bg-slate-100 text-slate-500"
        >
          <File class="h-7 w-7" />
        </div>
        <div>
          <div class="text-sm font-semibold text-slate-900">{item.filename}</div>
          <div class="mt-1 text-xs text-slate-500">
            {item.mimeType} · {formatBytes(item.sizeBytes)}
          </div>
        </div>
        <p class="text-xs text-slate-500">
          Inline preview is not available for this file type. Use Quick Look, open it in its default
          app, or reveal it in Finder.
        </p>
      </div>
    {/if}
  </div>

  <!-- Single-item rapid triage controls -->
  <InboxTriagePanel {item} />
</section>
