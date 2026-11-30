<script lang="ts">
  import {
    AlertCircle,
    AlertTriangle,
    BookOpen,
    Check,
    ChevronLeft,
    ChevronRight,
    ExternalLink,
    File,
    FileAudio,
    FileText,
    FolderOpen,
    Image,
    Plus,
    StickyNote,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { getPdfRenderer } from '$lib/pdf/pdfRenderer';
  import type { Asset, LessonSummary, Tag, Theme, UpdateAssetInput } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatBytes } from '$lib/utils/format';
  import DeleteAssetDialog from './DeleteAssetDialog.svelte';
  import LessonNotesEditor from './LessonNotesEditor.svelte';
  import LessonTagPicker from './LessonTagPicker.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    asset: Asset;
    themes: Theme[];
    allTags: Tag[];
    usedInLessons: LessonSummary[];
    isLoadingLessons: boolean;
    isSaving: boolean;
    saveError: string | null;
    isCoverInActiveLesson?: boolean;
    canSetAsCoverInActiveLesson?: boolean;
    resolveAssetUrl: (relativePath: string) => string;
    onUpdateAsset: (input: UpdateAssetInput) => Promise<Asset | null>;
    onSetAssetThemes: (assetId: string, themeIds: string[]) => Promise<Asset | null>;
    onAttachTag: (assetId: string, name: string) => Promise<Asset | null>;
    onDetachTag: (assetId: string, tagId: string) => Promise<Asset | null>;
    onSetAsCover?: (assetId: string) => Promise<void>;
    onOpenInDefaultApp: (assetId: string) => Promise<void>;
    onRevealInFinder: (assetId: string) => Promise<void>;
    onJumpToLesson: (lessonId: string) => void | Promise<void>;
    onDeleteAsset: (assetId: string) => Promise<boolean>;
    onDismissSaveError: () => void;
    onClose: () => void;
  }

  let {
    asset,
    themes,
    allTags,
    usedInLessons,
    isLoadingLessons,
    isSaving,
    saveError,
    isCoverInActiveLesson = false,
    canSetAsCoverInActiveLesson = false,
    resolveAssetUrl,
    onUpdateAsset,
    onSetAssetThemes,
    onAttachTag,
    onDetachTag,
    onSetAsCover,
    onOpenInDefaultApp,
    onRevealInFinder,
    onJumpToLesson,
    onDeleteAsset,
    onDismissSaveError,
    onClose,
  }: Props = $props();

  const TITLE_DEBOUNCE_MS = 350;

  let draftTitle = $state('');
  let lastSyncedAssetId = $state<string | null>(null);
  let lastPersistedTitle = $state('');
  let themePickerOpen = $state(false);
  let deleteDialogOpen = $state(false);
  let notesEditorRef: LessonNotesEditor | null = $state(null);
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingTitleAssetId: string | null = null;
  let pendingTitle: string | null = null;

  // File preview state (PDF & cover action)
  let currentPage = $state(1);
  let totalPages = $state(0);
  let isLoadingPdf = $state(false);
  let pdfError = $state<string | null>(null);
  let isSettingCover = $state(false);
  let pdfCanvas = $state<HTMLCanvasElement | null>(null);

  const displayName = $derived(asset.title || asset.filename || 'Asset');
  const isVisual = $derived(asset.kind === 'image' || asset.kind === 'pdf');
  const assetUrl = $derived(
    asset.isMissing || !asset.relativePath ? '' : resolveAssetUrl(asset.relativePath)
  );

  const assignedThemes = $derived.by(() => {
    const byId = new Map(themes.map((t) => [t.id, t]));
    return asset.themeIds
      .map((id) => byId.get(id))
      .filter((t): t is Theme => t !== undefined);
  });

  // Sync draftTitle when switching inspected Assets or receiving external updates
  $effect(() => {
    if (asset.id !== lastSyncedAssetId) {
      flushPendingTitle();
      lastSyncedAssetId = asset.id;
      draftTitle = asset.title;
      lastPersistedTitle = asset.title;
      themePickerOpen = false;
      deleteDialogOpen = false;
    } else if (asset.title !== lastPersistedTitle && pendingTitle === null) {
      draftTitle = asset.title;
      lastPersistedTitle = asset.title;
    }
  });

  // Flush pending title edit on unmount
  $effect(() => {
    return () => {
      flushPendingTitle();
    };
  });

  // Load PDF page count when inspecting a PDF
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

  // Render active PDF page to canvas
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

  function clearPendingTimer() {
    if (debounceTimer) {
      clearTimeout(debounceTimer);
      debounceTimer = null;
    }
  }

  function cancelPendingTitle() {
    clearPendingTimer();
    pendingTitleAssetId = null;
    pendingTitle = null;
  }

  function flushPendingTitle() {
    clearPendingTimer();
    if (pendingTitleAssetId === null || pendingTitle === null) {
      return;
    }
    const targetAssetId = pendingTitleAssetId;
    const targetTitle = pendingTitle;
    pendingTitleAssetId = null;
    pendingTitle = null;
    void persistTitle(targetAssetId, targetTitle);
  }

  async function persistTitle(assetId: string, nextTitle: string) {
    if (
      assetId === lastSyncedAssetId &&
      nextTitle.trim() === lastPersistedTitle.trim() &&
      nextTitle.trim().length > 0
    ) {
      return;
    }
    const updated = await onUpdateAsset({ id: assetId, title: nextTitle });
    if (updated && updated.id === lastSyncedAssetId) {
      lastPersistedTitle = updated.title;
    }
  }

  function handleTitleInput(event: Event) {
    const value = (event.currentTarget as HTMLInputElement).value;
    draftTitle = value;
    pendingTitleAssetId = asset.id;
    pendingTitle = value;
    clearPendingTimer();
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      flushPendingTitle();
    }, TITLE_DEBOUNCE_MS);
  }

  function handleTitleBlur() {
    flushPendingTitle();
  }

  async function handleSaveNotes(assetId: string, notesMarkdown: string) {
    await onUpdateAsset({ id: assetId, notesMarkdown });
  }

  async function toggleTheme(themeId: string) {
    const exists = asset.themeIds.includes(themeId);
    const nextIds = exists
      ? asset.themeIds.filter((id) => id !== themeId)
      : [...asset.themeIds, themeId];
    await onSetAssetThemes(asset.id, nextIds);
  }

  async function removeTheme(themeId: string) {
    const nextIds = asset.themeIds.filter((id) => id !== themeId);
    await onSetAssetThemes(asset.id, nextIds);
  }

  async function handleSetAsCover() {
    if (!onSetAsCover) {
      return;
    }
    isSettingCover = true;
    try {
      await onSetAsCover(asset.id);
    } finally {
      isSettingCover = false;
    }
  }

  function handleClose() {
    flushPendingTitle();
    notesEditorRef?.flush();
    onClose();
  }

  async function handleConfirmDelete() {
    cancelPendingTitle();
    notesEditorRef?.cancelPending();
    const deleted = await onDeleteAsset(asset.id);
    if (deleted) {
      deleteDialogOpen = false;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (deleteDialogOpen) {
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      handleClose();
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

  function kindLabel(kind: Asset['kind']): string {
    switch (kind) {
      case 'image':
        return 'Image';
      case 'pdf':
        return 'PDF';
      case 'audio':
        return 'Audio';
      case 'text':
        return 'Text Asset';
      default:
        return 'File';
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<!-- Slide-over backdrop & right-side Asset Inspector drawer (grid stays mounted underneath) -->
<div
  class="fixed inset-0 z-40 flex justify-end bg-slate-950/30 backdrop-blur-[1px]"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      handleClose();
    }
  }}
>
  <div
    role="dialog"
    aria-modal="true"
    aria-label={displayName}
    data-testid="asset-inspector-drawer"
    class="flex h-full w-full max-w-xl flex-col border-l border-slate-200 bg-white shadow-2xl"
  >
    <!-- Drawer header -->
    <header class="flex items-start justify-between gap-3 border-b border-slate-200 px-5 py-4">
      <div class="min-w-0 flex-1">
        <div class="mb-1.5 flex items-center gap-2">
          <span
            class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide {asset.kind ===
            'text'
              ? 'bg-amber-50 text-amber-800 ring-1 ring-amber-200/80'
              : 'bg-slate-100 text-slate-700'}"
          >
            {#if asset.kind === 'text'}
              <StickyNote class="h-3 w-3" />
            {/if}
            <span>{kindLabel(asset.kind)}</span>
          </span>
          {#if isSaving}
            <span role="status" class="text-[11px] text-slate-400">Saving…</span>
          {/if}
        </div>

        <input
          type="text"
          aria-label="Asset title"
          value={draftTitle}
          oninput={handleTitleInput}
          onblur={handleTitleBlur}
          placeholder="Untitled Asset"
          class="w-full border-0 bg-transparent p-0 text-lg font-bold tracking-tight text-slate-900 placeholder:text-slate-300 focus:outline-none focus:ring-0"
        />

        {#if asset.kind !== 'text' && asset.filename}
          <p class="mt-1 truncate font-mono text-[11px] text-slate-500" title={asset.filename}>
            <span>{asset.filename}</span> · {formatBytes(asset.sizeBytes)} · {asset.mimeType}
          </p>
        {/if}
      </div>

      <button
        type="button"
        aria-label="Close preview"
        title="Close Asset Inspector"
        onclick={handleClose}
        class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <!-- Scrollable body -->
    <div class="flex-1 space-y-6 overflow-y-auto px-5 py-5">
      {#if saveError}
        <div
          role="alert"
          class="flex items-center justify-between gap-3 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-800"
        >
          <div class="flex items-center gap-2">
            <AlertCircle class="h-4 w-4 shrink-0 text-amber-600" />
            <span>Save failed: {saveError}</span>
          </div>
          <button
            type="button"
            onclick={onDismissSaveError}
            class="font-medium text-amber-700 hover:text-amber-900"
          >
            Dismiss
          </button>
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
              </div>
            {:else if asset.kind === 'image'}
              <img
                src={assetUrl}
                alt={displayName}
                class="max-h-72 max-w-full rounded-xl bg-white object-contain shadow-xs ring-1 ring-slate-200/80"
              />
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
                  <p class="mt-0.5 text-xs text-slate-500">{formatBytes(asset.sizeBytes)}</p>
                </div>
                <audio controls src={assetUrl} class="w-full"></audio>
              </div>
            {:else}
              <div class="flex w-full max-w-sm flex-col items-center gap-2.5 rounded-xl border border-slate-200 bg-white p-5 text-center shadow-2xs">
                <div
                  class="flex h-12 w-12 items-center justify-center rounded-xl bg-slate-100 text-slate-600 ring-1 ring-slate-200/80"
                >
                  <File class="h-6 w-6" />
                </div>
                <div>
                  <p class="text-sm font-semibold text-slate-900">{displayName}</p>
                  <p class="mt-1 text-xs text-slate-500">
                    Preview not available in-app for this file type ({asset.mimeType}). Use Open in
                    Default App to view or edit it.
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
                {:else if onSetAsCover}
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
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <ExternalLink class="h-3.5 w-3.5" />
                <span>Open in Default App</span>
              </button>
              <button
                type="button"
                disabled={asset.isMissing}
                onclick={() => void onRevealInFinder(asset.id)}
                class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <FolderOpen class="h-3.5 w-3.5" />
                <span>Reveal in Finder</span>
              </button>
            </div>
          </div>
        </section>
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
        <LessonNotesEditor
          bind:this={notesEditorRef}
          lessonId={asset.id}
          markdown={asset.notesMarkdown}
          ariaLabel="Asset notes"
          testId="asset-notes-editor"
          placeholder="Add usage instructions, age suitability, craft steps, or game rules… (Markdown shortcuts supported)"
          onSave={handleSaveNotes}
        />
      </section>

      <!-- Themes & Shared Tags -->
      <section aria-label="Themes and Tags" class="space-y-3 border-t border-slate-100 pt-4">
        <div class="flex flex-wrap items-center gap-2">
          <span class="text-xs font-medium text-slate-400">Themes:</span>

          {#each assignedThemes as theme (theme.id)}
            {@const colorOption = getThemeColorOption(theme.color)}
            <span
              class="inline-flex items-center gap-1.5 rounded-full py-1 pl-2.5 pr-1.5 text-xs font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
            >
              <ThemeIcon icon={theme.icon} class="h-3.5 w-3.5 shrink-0" />
              <span>{theme.name}</span>
              <button
                type="button"
                aria-label="Remove Theme {theme.name}"
                onclick={() => void removeTheme(theme.id)}
                class="rounded-full p-0.5 transition hover:bg-black/10"
              >
                <X class="h-3 w-3" />
              </button>
            </span>
          {/each}

          <div class="relative">
            <button
              type="button"
              aria-haspopup="menu"
              aria-expanded={themePickerOpen}
              onclick={() => (themePickerOpen = !themePickerOpen)}
              class="inline-flex items-center gap-1 rounded-full border border-dashed border-slate-300 px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-900"
            >
              <Plus class="h-3 w-3" />
              <span>Add Theme</span>
            </button>

            {#if themePickerOpen}
              <div
                role="menu"
                aria-label="Assign Themes"
                class="absolute left-0 top-full z-20 mt-1.5 w-56 rounded-xl border border-slate-200 bg-white p-1.5 shadow-lg"
              >
                {#if themes.length === 0}
                  <p class="px-2.5 py-2 text-xs text-slate-400">
                    No Themes yet. Create one in the sidebar.
                  </p>
                {:else}
                  {#each themes as theme (theme.id)}
                    {@const isSelected = asset.themeIds.includes(theme.id)}
                    {@const colorOption = getThemeColorOption(theme.color)}
                    <button
                      type="button"
                      role="menuitemcheckbox"
                      aria-checked={isSelected}
                      onclick={() => void toggleTheme(theme.id)}
                      class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium transition hover:bg-slate-100"
                    >
                      <span class="flex min-w-0 items-center gap-2">
                        <ThemeIcon
                          icon={theme.icon}
                          class="h-3.5 w-3.5 shrink-0 {colorOption.iconClass}"
                        />
                        <span class="truncate text-slate-800">{theme.name}</span>
                      </span>
                      {#if isSelected}
                        <Check class="h-3.5 w-3.5 shrink-0 text-emerald-600" />
                      {/if}
                    </button>
                  {/each}
                {/if}
              </div>
            {/if}
          </div>
        </div>

        <LessonTagPicker
          attachedTags={asset.tags}
          {allTags}
          onAttachTag={async (name) => {
            await onAttachTag(asset.id, name);
          }}
          onDetachTag={async (tagId) => {
            await onDetachTag(asset.id, tagId);
          }}
        />
      </section>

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
          {#if usedInLessons.length > 0}
            <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500">
              {usedInLessons.length}
            </span>
          {/if}
        </div>

        {#if isLoadingLessons}
          <p class="text-xs text-slate-400">Loading linked Lessons…</p>
        {:else if usedInLessons.length === 0}
          <p class="rounded-xl border border-slate-100 bg-slate-50/70 px-3.5 py-2.5 text-xs text-slate-500">
            Not used in any Lessons yet.
          </p>
        {:else}
          <ul class="space-y-1.5">
            {#each usedInLessons as lesson (lesson.id)}
              <li>
                <button
                  type="button"
                  onclick={() => void onJumpToLesson(lesson.id)}
                  class="flex w-full items-center justify-between gap-2 rounded-xl border border-slate-200/80 bg-white px-3.5 py-2 text-left text-xs font-medium text-slate-800 transition hover:border-slate-300 hover:bg-slate-50"
                >
                  <span class="flex min-w-0 items-center gap-2">
                    <BookOpen class="h-3.5 w-3.5 shrink-0 text-slate-400" />
                    <span class="truncate">{lesson.title}</span>
                  </span>
                  <span class="shrink-0 text-[11px] text-slate-400">Open →</span>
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
    affectedLessons={usedInLessons}
    {isLoadingLessons}
    onConfirm={handleConfirmDelete}
    onClose={() => (deleteDialogOpen = false)}
  />
{/if}
