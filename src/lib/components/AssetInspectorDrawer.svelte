<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import {
    AlertCircle,
    AlertTriangle,
    ArrowLeft,
    BookOpen,
    Check,
    ChevronLeft,
    ChevronRight,
    ExternalLink,
    Eye,
    File,
    FileAudio,
    FileText,
    FolderOpen,
    Image,
    Printer,
    RefreshCw,
    StickyNote,
    Trash2,
    X,
  } from 'lucide-svelte';
  import {
    useAssetInspector,
    useAssetReplacement,
    useImageThumbnailCache,
    useOfficeThumbnailCache,
    usePdfRenderer,
    useLessonEditor,
    useVaultStore,
  } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import { createImageAssetThumbnailLoader } from '$lib/images/imageThumbnailLoader.svelte';
  import { appendCacheBustVersion } from '$lib/office/officeThumbnailCache.svelte';
  import { createOfficeThumbnailLoader } from '$lib/office/officeThumbnailLoader.svelte';
  import { shouldTriggerInspectorQuickLookSpace } from '$lib/office/quickLookGuards';
  import type { Asset } from '$lib/types';
  import {
    formatAssetBadgeLabel,
    getOfficeFormatMeta,
    isVisualAssetKind,
  } from '$lib/utils/assetDisplay';
  import { buildAssetFileCacheKey } from '$lib/utils/assetReplacementDisplay';
  import { formatBytes } from '$lib/utils/format';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { isPrintableAssetKind } from '$lib/utils/printSettingsFormat';
  import { createSaveFeedback } from '$lib/utils/saveFeedback.svelte';
  import AssetPrepSettingsSection from './AssetPrepSettingsSection.svelte';
  import AssetPrintSettingsSection from './AssetPrintSettingsSection.svelte';
  import AssetShareActions from './AssetShareActions.svelte';
  import AutosaveTitle from './AutosaveTitle.svelte';
  import DeleteAssetDialog from './DeleteAssetDialog.svelte';
  import NotesEditor from './NotesEditor.svelte';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';
  import TagPicker from './TagPicker.svelte';
  import ThemePicker from './ThemePicker.svelte';

  interface Props {
    asset: Asset;
  }

  let { asset }: Props = $props();

  const inspector = useAssetInspector();
  const replacement = useAssetReplacement();
  const vaultStore = useVaultStore();
  const lessonEditor = useLessonEditor();
  const pdfRenderer = usePdfRenderer();
  const officeThumbnails = useOfficeThumbnailCache();
  const imageThumbnails = useImageThumbnailCache();
  const shellModals = tryUseShellModals();
  const fileRevision = $derived(vaultStore.getAssetFileRevision(asset.id));
  const fileCacheKey = $derived(buildAssetFileCacheKey(asset, fileRevision));
  const officePreview = createOfficeThumbnailLoader(
    officeThumbnails,
    'inspector',
    () => asset,
    () => true,
    () => fileRevision
  );

  let lastAssetId = $state<string | null>(null);
  let deleteDialogOpen = $state(false);
  let drawerEl = $state<HTMLDivElement | null>(null);
  let titleInputRef: AutosaveTitle | null = $state(null);
  let notesEditorRef: NotesEditor | null = $state(null);
  let printSettingsRef: AssetPrintSettingsSection | null = $state(null);

  // File preview state (PDF & cover action)
  let currentPage = $state(1);
  let totalPages = $state(0);
  let isLoadingPdf = $state(false);
  let pdfError = $state<string | null>(null);
  let isSettingCover = $state(false);
  let pdfCanvas = $state<HTMLCanvasElement | null>(null);
  let quickLookActive = false;
  let closedQuickLookForExit = false;
  let syncedQuickLookAssetId: string | null = null;
  let syncedQuickLookMissing: boolean | null = null;

  const activeLesson = $derived(lessonEditor.activeLesson);
  const saveFeedback = createSaveFeedback({
    getEntityId: () => asset.id,
    getIsSaving: () => inspector.isSaving,
    getError: () => inspector.saveError,
  });
  const isSharedAcrossLessons = $derived(
    !inspector.isLoadingLessons &&
      (inspector.lessons.length > 1 ||
        (activeLesson !== null && inspector.lessons.some((l) => l.id !== activeLesson.id)))
  );
  const canSetAsCoverInActiveLesson = $derived(
    activeLesson !== null &&
      (activeLesson.assets.some((a) => a.id === asset.id) ||
        activeLesson.assetGroups.some((g) => g.assets.some((a) => a.id === asset.id)))
  );
  const isCoverInActiveLesson = $derived(
    activeLesson !== null && activeLesson.coverAsset?.id === asset.id
  );
  const displayName = $derived(asset.title || asset.filename || 'Asset');
  const isVisual = $derived(isVisualAssetKind(asset.kind));
  const isPrintableKind = $derived(isPrintableAssetKind(asset.kind));
  const officeMeta = $derived(getOfficeFormatMeta(asset));
  const assetKind = $derived(asset.kind);
  const assetIsMissing = $derived(asset.isMissing);
  const assetUrl = $derived(
    asset.isMissing || !asset.relativePath
      ? ''
      : appendCacheBustVersion(vaultStore.resolveAssetUrl(asset.relativePath), fileRevision)
  );
  const imagePreview = createImageAssetThumbnailLoader(
    imageThumbnails,
    'inspector',
    () => asset,
    () => assetUrl,
    () => true,
    () => fileRevision
  );

  // Reset transient drawer UI state when switching inspected Assets
  $effect(() => {
    if (asset.id !== lastAssetId) {
      lastAssetId = asset.id;
      deleteDialogOpen = false;
    }
  });

  // Scroll directly to a requested section (e.g. Prep Steps opened from TimetablePrepDrawer)
  $effect(() => {
    const targetSection = inspector.pendingScrollSection;
    const currentAssetId = asset.id;
    const container = drawerEl;
    if (!targetSection || !currentAssetId || !container) {
      return;
    }
    let cancelled = false;
    void tick().then(() => {
      if (cancelled) {
        return;
      }
      const sectionEl = container.querySelector<HTMLElement>(
        `[data-section="${targetSection}"]`
      );
      inspector.clearPendingScrollSection();
      if (!sectionEl || typeof sectionEl.scrollIntoView !== 'function') {
        return;
      }
      const prefersReducedMotion =
        typeof window !== 'undefined' &&
        typeof window.matchMedia === 'function' &&
        window.matchMedia('(prefers-reduced-motion: reduce)').matches;
      sectionEl.scrollIntoView({
        behavior: prefersReducedMotion ? 'auto' : 'smooth',
        block: 'nearest',
      });
    });
    return () => {
      cancelled = true;
    };
  });

  // Synchronize or close the native Quick Look panel when the inspected Asset changes
  $effect(() => {
    const currentId = asset.id;
    const currentKind = asset.kind;
    const currentMissing = asset.isMissing;

    if (syncedQuickLookAssetId === null) {
      syncedQuickLookAssetId = currentId;
      syncedQuickLookMissing = currentMissing;
      return;
    }

    const assetChanged = currentId !== syncedQuickLookAssetId;
    const becameMissing = !assetChanged && currentMissing && syncedQuickLookMissing === false;

    syncedQuickLookAssetId = currentId;
    syncedQuickLookMissing = currentMissing;

    if (!assetChanged && !becameMissing) {
      return;
    }

    if (currentKind === 'text' || currentMissing) {
      quickLookActive = false;
      void vaultStore.closeAssetQuickLook();
    } else if (quickLookActive) {
      closedQuickLookForExit = false;
      void vaultStore.openAssetQuickLook(currentId, 'sync').then((opened) => {
        if (!opened) {
          quickLookActive = false;
        }
      });
    }
  });

  onDestroy(() => {
    quickLookActive = false;
    if (!closedQuickLookForExit) {
      void vaultStore.closeAssetQuickLook();
    }
  });

  // Load PDF page count when inspecting a PDF
  $effect(() => {
    const url = assetUrl;
    const cacheKey = fileCacheKey;
    const kind = assetKind;
    const isMissing = assetIsMissing;

    currentPage = 1;
    totalPages = 0;
    pdfError = null;

    if (isMissing || kind !== 'pdf' || !url) {
      isLoadingPdf = false;
      return;
    }

    let cancelled = false;
    isLoadingPdf = true;

    const revision = fileRevision;
    const pageCountPromise =
      revision > 0 ? pdfRenderer.getPageCount(url, { cacheKey }) : pdfRenderer.getPageCount(url);
    void pageCountPromise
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
    const url = assetUrl;
    const cacheKey = fileCacheKey;
    const canvas = pdfCanvas;
    const page = currentPage;
    const pages = totalPages;

    if (assetKind !== 'pdf' || assetIsMissing || !url || !canvas || pages === 0) {
      return;
    }

    let cancelled = false;
    pdfError = null;

    const revision = fileRevision;
    const renderPromise =
      revision > 0
        ? pdfRenderer.renderPageToCanvas(url, page, canvas, undefined, { cacheKey })
        : pdfRenderer.renderPageToCanvas(url, page, canvas);
    void renderPromise
      .catch((err) => {
        if (!cancelled) {
          pdfError = err instanceof Error ? err.message : 'Unable to render PDF page.';
        }
      });

    return () => {
      cancelled = true;
    };
  });

  async function handleSaveTitle(assetId: string, nextTitle: string): Promise<string | null> {
    const updated = await inspector.updateAsset({ id: assetId, title: nextTitle });
    return updated?.title ?? null;
  }

  async function handleSaveNotes(assetId: string, notesMarkdown: string) {
    await inspector.updateAsset({ id: assetId, notesMarkdown });
  }

  async function handleSetAsCover() {
    if (!activeLesson) {
      return;
    }
    isSettingCover = true;
    try {
      await lessonEditor.setCoverAsset(activeLesson.id, asset.id);
    } finally {
      isSettingCover = false;
    }
  }

  async function handleOpenQuickLook() {
    if (asset.kind === 'text' || asset.isMissing) {
      return;
    }
    closedQuickLookForExit = false;
    const opened = await vaultStore.openAssetQuickLook(asset.id, 'open');
    quickLookActive = opened;
  }

  async function handleToggleQuickLook() {
    if (asset.kind === 'text' || asset.isMissing) {
      return;
    }
    closedQuickLookForExit = false;
    const opened = await vaultStore.openAssetQuickLook(asset.id, 'toggle');
    quickLookActive = opened;
  }

  async function handleClose() {
    titleInputRef?.flush();
    notesEditorRef?.flush();
    if (printSettingsRef?.hasPendingChanges()) {
      await printSettingsRef.flush();
    }
    inspector.close();
  }

  async function handleBackToParentGroup() {
    titleInputRef?.flush();
    notesEditorRef?.flush();
    if (printSettingsRef?.hasPendingChanges()) {
      await printSettingsRef.flush();
    }
    void inspector.backToParentGroup();
  }

  async function handleConfirmDelete() {
    titleInputRef?.cancelPending();
    notesEditorRef?.cancelPending();
    printSettingsRef?.cancelPending();
    quickLookActive = false;
    closedQuickLookForExit = true;
    await vaultStore.closeAssetQuickLook();
    const deleted = await vaultStore.deleteAsset(asset.id);
    if (deleted) {
      deleteDialogOpen = false;
    } else {
      closedQuickLookForExit = false;
    }
  }

  async function handleReplaceFile() {
    if (asset.kind === 'text') {
      return;
    }
    titleInputRef?.flush();
    notesEditorRef?.flush();
    if (printSettingsRef?.hasPendingChanges()) {
      await printSettingsRef.flush();
    }
    await replacement.pickAndInspectForAsset(asset.id, {
      contextLessonId: activeLesson?.id ?? null,
    });
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (deleteDialogOpen || replacement.pending !== null) {
      return;
    }
    const hasOtherOpenModal = Array.from(
      document.querySelectorAll('[role="dialog"][aria-modal="true"]')
    ).some((el) => el !== drawerEl);
    if (hasOtherOpenModal) {
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      void handleClose();
    } else if (
      shouldTriggerInspectorQuickLookSpace(event, {
        asset,
        deleteDialogOpen,
        drawerEl,
      })
    ) {
      event.preventDefault();
      void handleToggleQuickLook();
    } else if (asset.kind === 'pdf' && totalPages > 1) {
      const target = event.target as HTMLElement | null;
      const isEditing =
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.isContentEditable);
      if (!isEditing) {
        if (event.key === 'ArrowRight' && currentPage < totalPages) {
          event.preventDefault();
          currentPage += 1;
        } else if (event.key === 'ArrowLeft' && currentPage > 1) {
          event.preventDefault();
          currentPage -= 1;
        }
      }
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<!-- Slide-over backdrop & right-side Asset Inspector drawer (grid stays mounted underneath) -->
<div
  class="lv-backdrop-enter fixed inset-0 z-40 flex justify-end bg-slate-950/35"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      handleClose();
    }
  }}
>
  <div
    bind:this={drawerEl}
    use:focusTrap={{ trap: !deleteDialogOpen && replacement.pending === null }}
    role="dialog"
    aria-modal="true"
    aria-label={displayName}
    data-testid="asset-inspector-drawer"
    class="lv-drawer-right-enter flex h-full w-full max-w-xl flex-col border-l border-slate-200 bg-white shadow-2xl"
  >
    <!-- Drawer header -->
    <header class="flex items-start justify-between gap-3 border-b border-slate-200 px-5 py-4">
      <div class="min-w-0 flex-1">
        {#if inspector.group}
          <button
            type="button"
            onclick={handleBackToParentGroup}
            class="mb-2 inline-flex max-w-full min-w-0 items-center gap-1.5 rounded-md px-1.5 py-1 text-xs font-semibold text-indigo-700 transition hover:bg-indigo-50 hover:text-indigo-900"
          >
            <ArrowLeft class="h-3.5 w-3.5 shrink-0" />
            <span class="truncate">Back to {inspector.group.title}</span>
          </button>
        {/if}

        <div class="mb-1.5 flex items-center gap-2">
          <span
            class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide {asset.kind ===
            'text'
              ? 'bg-amber-50 text-amber-800 ring-1 ring-amber-200/80'
              : officeMeta
                ? officeMeta.pillClasses
                : 'bg-slate-100 text-slate-700'}"
          >
            {#if asset.kind === 'text'}
              <StickyNote class="h-3 w-3" />
            {/if}
            <span>{formatAssetBadgeLabel(asset, { textLabel: 'Text Asset' })}</span>
          </span>
          <span role="status" aria-live="polite" class="inline-flex items-center gap-1 text-[11px]">
            {#if inspector.isSaving}
              <span class="text-slate-600">Saving…</span>
            {:else if saveFeedback.showSaved}
              <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
              <span class="font-medium text-emerald-700">Saved</span>
            {/if}
          </span>
        </div>

        <AutosaveTitle
          bind:this={titleInputRef}
          documentId={asset.id}
          title={asset.title}
          ariaLabel="Asset title"
          placeholder="Untitled Asset"
          onSave={handleSaveTitle}
          class="w-full rounded-md border-0 bg-transparent p-0 text-lg font-bold tracking-tight text-slate-900 placeholder:text-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
        />

        {#if asset.kind !== 'text' && asset.filename}
          <p class="mt-1 truncate font-mono text-[11px] tabular-nums text-slate-500" title={asset.filename}>
            <span>{asset.filename}</span> · {formatBytes(asset.sizeBytes)} · {formatAssetBadgeLabel(asset)}
          </p>
        {/if}
      </div>

      <button
        type="button"
        aria-label="Close Asset Inspector"
        title="Close Asset Inspector"
        onclick={handleClose}
        class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <!-- Scrollable body -->
    <div class="flex-1 space-y-6 overflow-y-auto px-5 py-5">
      {#if inspector.saveError}
        <div
          role="alert"
          class="flex items-center justify-between gap-3 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-800"
        >
          <div class="flex items-center gap-2">
            <AlertCircle class="h-4 w-4 shrink-0 text-amber-600" />
            <span>Save failed: {inspector.saveError}</span>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onclick={() => void inspector.retryLastAction()}
              class="rounded-md border border-amber-300 bg-white px-2 py-0.5 font-semibold text-amber-800 transition hover:bg-amber-100"
            >
              Retry
            </button>
            <button
              type="button"
              onclick={() => inspector.clearSaveError()}
              class="font-medium text-amber-700 hover:text-amber-900"
            >
              Dismiss
            </button>
          </div>
        </div>
      {/if}

      {#if isSharedAcrossLessons}
        <div
          data-testid="shared-asset-warning"
          role="note"
          class="flex items-center gap-2 rounded-xl border border-amber-200 bg-amber-50/80 px-3.5 py-2.5 text-xs text-amber-900"
        >
          <BookOpen class="h-4 w-4 shrink-0 text-amber-700" aria-hidden="true" />
          <span>
            {#if inspector.lessons.length > 1}
              Shared across {inspector.lessons.length} Lessons — edits here update all of them.
            {:else}
              Shared with another Lesson — edits here update all of them.
            {/if}
          </span>
        </div>
      {/if}

      <!-- File Preview stage (file-backed Assets only) -->
      {#if asset.kind !== 'text'}
        <section aria-label="File preview" class="space-y-3">
          <div
            class="flex min-h-[200px] flex-col items-center justify-center overflow-hidden rounded-2xl border border-slate-200/90 bg-[#f5f6f8] p-4"
          >
            {#if asset.isMissing}
              <div class="max-w-sm rounded-xl border border-amber-200 bg-white p-5 text-center shadow-2xs">
                <div
                  class="mx-auto mb-2.5 flex h-10 w-10 items-center justify-center rounded-xl bg-amber-50 text-amber-600"
                >
                  <AlertTriangle class="h-5 w-5" />
                </div>
                <p class="text-sm font-semibold text-slate-900">Missing file</p>
                <p class="mt-1 text-xs text-slate-500">
                  This Asset could not be found in your Vault folder. It may have been moved or
                  deleted in Finder.
                </p>
                <div class="mt-3.5 flex flex-wrap justify-center gap-2">
                  <button
                    type="button"
                    disabled={replacement.isInspecting || replacement.isReplacing}
                    onclick={() => void handleReplaceFile()}
                    class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-700 disabled:opacity-50"
                  >
                    <RefreshCw class="h-3.5 w-3.5" />
                    <span>Replace File…</span>
                  </button>
                  <button
                    type="button"
                    onclick={() => (deleteDialogOpen = true)}
                    class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50 px-3 py-1.5 text-xs font-semibold text-rose-700 transition hover:bg-rose-100"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                    <span>Delete Broken Record</span>
                  </button>
                </div>
              </div>
            {:else if asset.kind === 'image'}
              {#if imagePreview.url}
                <img
                  src={imagePreview.url}
                  alt={displayName}
                  decoding="async"
                  onerror={() => imagePreview.markImageError()}
                  class="max-h-72 max-w-full rounded-xl bg-white object-contain shadow-xs ring-1 ring-slate-200/80"
                />
              {:else}
                <div class="h-52 w-full rounded-xl bg-slate-100"></div>
              {/if}
            {:else if asset.kind === 'pdf'}
              <div class="flex w-full flex-col items-center gap-3">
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

                  <div class="max-h-72 overflow-auto rounded-xl bg-white p-2 shadow-xs ring-1 ring-slate-200/80">
                    <canvas bind:this={pdfCanvas} class="block max-w-full"></canvas>
                  </div>
                {/if}
              </div>
            {:else if asset.kind === 'audio'}
              <div class="flex w-full max-w-sm flex-col items-center gap-3 rounded-xl border border-slate-200 bg-white p-5 text-center shadow-2xs">
                <div
                  class="flex h-12 w-12 items-center justify-center rounded-xl bg-violet-50 text-violet-600 ring-1 ring-violet-200/70"
                >
                  <FileAudio class="h-6 w-6" />
                </div>
                <div class="w-full">
                  <p class="truncate text-sm font-semibold text-slate-900">{displayName}</p>
                  <p class="mt-0.5 text-xs tabular-nums text-slate-500">{formatBytes(asset.sizeBytes)}</p>
                </div>
                <audio controls src={assetUrl} class="w-full"></audio>
              </div>
            {:else if asset.kind === 'office' && officeMeta}
              {#if officePreview.isLoading}
                <p class="text-xs text-slate-500">Loading preview…</p>
              {:else if officePreview.url && !officePreview.hasError}
                <button
                  type="button"
                  aria-label="Preview {displayName}"
                  title="Click or press Space for Quick Look"
                  onclick={() => void handleOpenQuickLook()}
                  class="group flex max-w-full cursor-pointer flex-col items-center rounded-xl focus:outline-none focus:ring-2 focus:ring-slate-900/20"
                >
                  <img
                    src={officePreview.url}
                    alt={displayName}
                    onerror={() => officePreview.markImageError()}
                    class="max-h-72 max-w-full rounded-xl bg-white object-contain shadow-xs ring-1 ring-slate-200/80 transition-colors group-hover:ring-slate-300"
                  />
                  <span
                    aria-hidden="true"
                    class="mt-2 inline-flex items-center gap-1.5 rounded-full bg-white/95 px-2.5 py-1 text-[11px] font-medium text-slate-600 shadow-2xs ring-1 ring-slate-200/80 transition group-hover:bg-slate-900 group-hover:text-white group-hover:ring-slate-900"
                  >
                    <Eye class="h-3 w-3" />
                    <span>Click or press Space for Quick Look</span>
                  </span>
                </button>
              {:else}
                <div class="flex w-full max-w-sm flex-col items-center gap-2.5 rounded-xl border border-slate-200 bg-white p-5 text-center shadow-2xs">
                  <div
                    data-office-format={officeMeta.format}
                    class="flex h-12 w-12 items-center justify-center rounded-xl ring-1 {officeMeta.tileClasses}"
                  >
                    <OfficeFormatIcon format={officeMeta.format} class="h-6 w-6" />
                  </div>
                  <div class="w-full min-w-0">
                    <p class="truncate text-sm font-semibold text-slate-900" title={displayName}>
                      {displayName}
                    </p>
                    <p class="mt-1 text-xs text-slate-500">
                      Inline thumbnail preview isn&rsquo;t available for this {officeMeta.badgeLabel}
                      document. Use Quick Look or Open in Default App to view or edit it.
                    </p>
                  </div>
                </div>
              {/if}
            {:else}
              <div class="flex w-full max-w-sm flex-col items-center gap-2.5 rounded-xl border border-slate-200 bg-white p-5 text-center shadow-2xs">
                <div
                  class="flex h-12 w-12 items-center justify-center rounded-xl bg-slate-100 text-slate-600 ring-1 ring-slate-200/80"
                >
                  <File class="h-6 w-6" />
                </div>
                <div class="w-full min-w-0">
                  <p class="truncate text-sm font-semibold text-slate-900" title={displayName}>
                    {displayName}
                  </p>
                  <p class="mt-1 text-xs text-slate-500">
                    Preview not available in-app for this file type ({formatAssetBadgeLabel(asset)}).
                    Use Quick Look or Open in Default App to view or edit it.
                  </p>
                </div>
              </div>
            {/if}
          </div>

          <!-- File actions row -->
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              {#if isVisual && !asset.isMissing && (isCoverInActiveLesson || canSetAsCoverInActiveLesson)}
                {#if isCoverInActiveLesson}
                  <span
                    class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-50 px-3 py-1.5 text-xs font-semibold text-emerald-700 ring-1 ring-emerald-200/70"
                  >
                    <Check class="h-3.5 w-3.5" />
                    <span>Current Cover</span>
                  </span>
                {:else if activeLesson}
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

            <div class="flex flex-wrap items-center gap-2">
              {#if isPrintableKind}
                <button
                  type="button"
                  data-testid="print-asset-btn"
                  disabled={asset.isMissing}
                  aria-label="Print {asset.title}"
                  onclick={async () => {
                    if (printSettingsRef?.hasPendingChanges()) {
                      await printSettingsRef.flush();
                    }
                    shellModals?.openPrintBatch({ kind: 'asset', assetId: asset.id });
                  }}
                  class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <Printer class="h-3.5 w-3.5" aria-hidden="true" />
                  <span>Print</span>
                </button>
              {/if}
              <AssetShareActions target={{ kind: 'asset', asset }} variant="labeled" />
              <button
                type="button"
                disabled={asset.isMissing}
                onclick={() => void handleOpenQuickLook()}
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <Eye class="h-3.5 w-3.5" />
                <span>Quick Look</span>
              </button>
              <button
                type="button"
                disabled={asset.isMissing}
                onclick={() => void vaultStore.openAssetInDefaultApp(asset.id)}
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <ExternalLink class="h-3.5 w-3.5" />
                <span>Open in Default App</span>
              </button>
              <button
                type="button"
                data-testid="replace-asset-file-btn"
                disabled={replacement.isInspecting || replacement.isReplacing}
                onclick={() => void handleReplaceFile()}
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <RefreshCw class="h-3.5 w-3.5" aria-hidden="true" />
                <span>Replace File…</span>
              </button>
              <button
                type="button"
                disabled={asset.isMissing}
                onclick={() => void vaultStore.revealAssetInFinder(asset.id)}
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <FolderOpen class="h-3.5 w-3.5" />
                <span>Reveal in Finder</span>
              </button>
            </div>
          </div>
        </section>
      {:else}
        <div class="flex flex-wrap items-center justify-end gap-2">
          <AssetShareActions target={{ kind: 'asset', asset }} variant="labeled" />
        </div>
      {/if}

      <!-- Notes & Instructions (reused TipTap Markdown editor) -->
      <section aria-labelledby="inspector-notes-heading">
        <div class="mb-2 flex items-center gap-2">
          <FileText class="h-4 w-4 text-slate-400" />
          <h3
            id="inspector-notes-heading"
            class="text-xs font-semibold uppercase tracking-wider text-slate-500"
          >
            Notes &amp; Instructions
          </h3>
        </div>
        <NotesEditor
          bind:this={notesEditorRef}
          documentId={asset.id}
          markdown={asset.notesMarkdown}
          ariaLabel="Asset notes"
          testId="asset-notes-editor"
          placeholder="Add usage instructions, age suitability, craft steps, or game rules… (Markdown shortcuts supported)"
          onSave={handleSaveNotes}
        />
      </section>

      <!-- Themes & Shared Tags -->
      <section aria-label="Themes and Tags" class="space-y-3 border-t border-slate-100 pt-4">
        {#if asset.groupId}
          <p class="rounded-xl border border-indigo-100 bg-indigo-50/60 px-3.5 py-2.5 text-xs text-indigo-800">
            Themes and Tags are managed on this Asset&rsquo;s parent Asset Group.
          </p>
        {:else}
          <ThemePicker
            themes={vaultStore.themes}
            selectedThemeIds={asset.themeIds}
            resetKey={asset.id}
            onChange={async (nextThemeIds) => {
              await inspector.setThemes(asset.id, nextThemeIds);
            }}
          />

          <TagPicker
            selectedTags={asset.tags}
            allTags={vaultStore.tags}
            onAddTag={async (name) => {
              await inspector.attachTag(asset.id, name);
            }}
            onRemoveTag={async (tagId) => {
              await inspector.detachTag(asset.id, tagId);
            }}
          />
        {/if}
      </section>

      <!-- Prep Steps & Already Made (printable Assets only: PDF, image, Office) -->
      {#if isPrintableKind}
        <AssetPrepSettingsSection {asset} />
      {/if}

      <!-- Print Settings (printable Assets only: PDF, image, Office) -->
      {#if isPrintableKind}
        <AssetPrintSettingsSection
          bind:this={printSettingsRef}
          {asset}
          pdfPageCount={asset.kind === 'pdf' && totalPages > 0 ? totalPages : null}
        />
      {/if}

      <!-- Used in Lessons -->
      <section aria-labelledby="inspector-lessons-heading" class="border-t border-slate-100 pt-4">
        <div class="mb-2.5 flex items-center gap-2">
          <BookOpen class="h-4 w-4 text-slate-400" />
          <h3
            id="inspector-lessons-heading"
            class="text-xs font-semibold uppercase tracking-wider text-slate-500"
          >
            Used in Lessons
          </h3>
          {#if inspector.lessons.length > 0}
            <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium tabular-nums text-slate-500">
              {inspector.lessons.length}
            </span>
          {/if}
        </div>

        {#if inspector.isLoadingLessons}
          <p class="text-xs text-slate-600">Loading linked Lessons…</p>
        {:else if inspector.lessons.length === 0}
          <p class="rounded-xl border border-slate-100 bg-slate-50/70 px-3.5 py-2.5 text-xs text-slate-500">
            Not used in any Lessons yet.
          </p>
        {:else}
          <ul class="space-y-1.5">
            {#each inspector.lessons as lesson (lesson.id)}
              <li>
                <button
                  type="button"
                  onclick={() => void inspector.jumpToLesson(lesson.id)}
                  class="flex w-full items-center justify-between gap-2 rounded-xl border border-slate-200/80 bg-white px-3.5 py-2 text-left text-xs font-medium text-slate-800 transition hover:border-slate-300 hover:bg-slate-50"
                >
                  <span class="flex min-w-0 items-center gap-2">
                    <BookOpen class="h-3.5 w-3.5 shrink-0 text-slate-400" />
                    <span class="truncate">{lesson.title}</span>
                  </span>
                  <span class="shrink-0 text-[11px] text-slate-600">Open →</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    </div>

    <!-- Drawer footer -->
    <footer class="flex items-center justify-between border-t border-slate-200 bg-slate-50/70 px-5 py-3">
      <button
        type="button"
        onclick={() => (deleteDialogOpen = true)}
        class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-rose-600 transition hover:bg-rose-50 hover:text-rose-700"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>Delete Asset</span>
      </button>

      <button
        type="button"
        onclick={handleClose}
        class="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
      >
        Done
      </button>
    </footer>
  </div>
</div>

{#if deleteDialogOpen}
  <DeleteAssetDialog
    {asset}
    affectedLessons={inspector.lessons}
    isLoadingLessons={inspector.isLoadingLessons}
    onConfirm={handleConfirmDelete}
    onClose={() => (deleteDialogOpen = false)}
  />
{/if}
