<script lang="ts">
  import {
    AlertTriangle,
    BookOpen,
    CheckCircle2,
    Download,
    GripVertical,
    Loader2,
    Package,
    Trash2,
    X,
  } from 'lucide-svelte';
  import type {
    BundleExportResult,
    BundleSizeEstimate,
    BundleSizeTier,
    LessonSummary,
  } from '$lib/types';
  import AssetThumbnail from './AssetThumbnail.svelte';

  interface Props {
    items: LessonSummary[];
    estimate: BundleSizeEstimate;
    sizeTier: BundleSizeTier;
    isEstimating: boolean;
    isExporting: boolean;
    lastExport: BundleExportResult | null;
    exportError: string | null;
    resolveAssetUrl: (relativePath: string) => string;
    onReorder: (orderedIds: string[]) => void;
    onRemove: (lessonId: string) => void | Promise<void>;
    onClearAll: () => void;
    onExport: () => Promise<BundleExportResult | null>;
    onClose: () => void;
    onDismissExportResult: () => void;
    onClearExportError: () => void;
  }

  let {
    items,
    estimate,
    sizeTier,
    isEstimating,
    isExporting,
    lastExport,
    exportError,
    resolveAssetUrl,
    onReorder,
    onRemove,
    onClearAll,
    onExport,
    onClose,
    onDismissExportResult,
    onClearExportError,
  }: Props = $props();

  let draggedLessonId = $state<string | null>(null);
  let dragOverLessonId = $state<string | null>(null);

  function formatBytes(bytes: number): string {
    if (bytes <= 0) {
      return '0 B';
    }
    if (bytes < 1024) {
      return `${bytes} B`;
    }
    if (bytes < 1024 * 1024) {
      return `${(bytes / 1024).toFixed(1)} KB`;
    }
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  const tierMeta = $derived.by(() => {
    if (sizeTier === 'red') {
      return {
        containerClass: 'border-rose-200 bg-rose-50 text-rose-900',
        badgeClass: 'bg-rose-100 text-rose-700',
        label: 'Over 200 MB WeChat limit',
        hint: 'Large for a single WeChat transfer — you can still export now.',
      };
    }
    if (sizeTier === 'amber') {
      return {
        containerClass: 'border-amber-200 bg-amber-50 text-amber-900',
        badgeClass: 'bg-amber-100 text-amber-800',
        label: 'Approaching WeChat limit',
        hint: 'Between 100–200 MB — double-check before sending via WeChat.',
      };
    }
    return {
      containerClass: 'border-emerald-200 bg-emerald-50/80 text-emerald-900',
      badgeClass: 'bg-emerald-100 text-emerald-800',
      label: 'WeChat ready',
      hint: 'Under 100 MB — ideal size for WeChat transfer.',
    };
  });

  const activeMissingWarnings = $derived(
    lastExport && lastExport.missingAssets.length > 0
      ? lastExport.missingAssets
      : estimate.missingAssets
  );

  function handleDragStart(event: DragEvent, lessonId: string) {
    draggedLessonId = lessonId;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', lessonId);
    }
  }

  function handleDragOver(event: DragEvent, targetLessonId: string) {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    if (dragOverLessonId !== targetLessonId) {
      dragOverLessonId = targetLessonId;
    }
  }

  function handleDrop(event: DragEvent, targetLessonId: string) {
    event.preventDefault();
    const sourceId = draggedLessonId ?? event.dataTransfer?.getData('text/plain') ?? null;
    draggedLessonId = null;
    dragOverLessonId = null;

    if (!sourceId || sourceId === targetLessonId) {
      return;
    }

    const ids = items.map((item) => item.id);
    const fromIndex = ids.indexOf(sourceId);
    const toIndex = ids.indexOf(targetLessonId);
    if (fromIndex === -1 || toIndex === -1) {
      return;
    }

    const nextIds = [...ids];
    const [moved] = nextIds.splice(fromIndex, 1);
    nextIds.splice(toIndex, 0, moved);
    onReorder(nextIds);
  }

  function handleDragEnd() {
    draggedLessonId = null;
    dragOverLessonId = null;
  }
</script>

<aside
  data-testid="bundle-drawer"
  aria-label="Weekly Bundle"
  class="flex w-80 shrink-0 flex-col border-l border-slate-200 bg-white"
>
  <!-- Drawer header -->
  <div class="flex items-center justify-between gap-2 border-b border-slate-200 px-4 py-3">
    <div class="flex min-w-0 items-center gap-2">
      <div
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
      >
        <Package class="h-4 w-4" />
      </div>
      <div class="min-w-0">
        <h2 class="truncate text-sm font-semibold text-slate-900">Weekly Bundle</h2>
        <p class="text-[11px] text-slate-500">
          {items.length} {items.length === 1 ? 'Lesson' : 'Lessons'} queued
        </p>
      </div>
    </div>

    <div class="flex shrink-0 items-center gap-1">
      {#if items.length > 0}
        <button
          type="button"
          onclick={onClearAll}
          class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium text-slate-500 transition hover:bg-slate-100 hover:text-slate-800"
        >
          <Trash2 class="h-3 w-3" />
          <span>Clear all</span>
        </button>
      {/if}
      <button
        type="button"
        aria-label="Close Bundle drawer"
        onclick={onClose}
        class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </div>
  </div>

  <!-- Queued Lessons list -->
  <div class="flex-1 overflow-y-auto p-3">
    {#if items.length === 0}
      <div class="flex h-full min-h-[200px] flex-col items-center justify-center px-4 text-center">
        <div
          class="mb-3 flex h-11 w-11 items-center justify-center rounded-xl bg-slate-100 text-slate-400"
        >
          <Package class="h-5 w-5" />
        </div>
        <p class="text-xs font-semibold text-slate-800">Your Weekly Bundle is empty</p>
        <p class="mt-1 text-[11px] leading-relaxed text-slate-500">
          Add Lessons from any Theme using the Bundle button on cards, list rows, or inside a Lesson.
        </p>
      </div>
    {:else}
      <p class="mb-2 px-1 text-[11px] text-slate-400">
        Drag to reorder your teaching sequence (01_, 02_, …)
      </p>
      <ul class="space-y-2">
        {#each items as lesson, index (lesson.id)}
          <li
            data-testid="bundle-queue-item"
            data-lesson-id={lesson.id}
            draggable="true"
            ondragstart={(e) => handleDragStart(e, lesson.id)}
            ondragover={(e) => handleDragOver(e, lesson.id)}
            ondrop={(e) => handleDrop(e, lesson.id)}
            ondragend={handleDragEnd}
            class="group flex items-center gap-2.5 rounded-xl border border-slate-200/90 bg-slate-50/60 p-2 transition hover:border-slate-300 hover:bg-white {dragOverLessonId ===
              lesson.id && draggedLessonId !== lesson.id
              ? 'ring-2 ring-emerald-400/70'
              : ''} {draggedLessonId === lesson.id ? 'opacity-50' : ''}"
          >
            <div class="flex shrink-0 items-center gap-1 text-slate-400 cursor-grab active:cursor-grabbing">
              <GripVertical class="h-3.5 w-3.5" />
              <span class="w-5 text-center font-mono text-[11px] font-semibold text-slate-500">
                {String(index + 1).padStart(2, '0')}
              </span>
            </div>

            <!-- Cover thumbnail -->
            <div
              class="flex h-10 w-12 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-slate-200/80 bg-white text-slate-300"
            >
              {#if lesson.coverAsset && !lesson.coverAsset.isMissing}
                <AssetThumbnail
                  asset={lesson.coverAsset}
                  {resolveAssetUrl}
                  variant="cover"
                  maxWidth={120}
                />
              {:else}
                <BookOpen class="h-4 w-4" />
              {/if}
            </div>

            <div class="min-w-0 flex-1">
              <div class="truncate text-xs font-semibold text-slate-900" title={lesson.title}>
                {lesson.title}
              </div>
            </div>

            <button
              type="button"
              aria-label="Remove {lesson.title} from Bundle"
              title="Remove from Bundle"
              onclick={() => void onRemove(lesson.id)}
              class="shrink-0 rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600"
            >
              <X class="h-3.5 w-3.5" />
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <!-- Footer: size tier, warnings, export status & primary green Export button -->
  <div class="space-y-3 border-t border-slate-200 bg-slate-50/70 p-4">
    {#if items.length > 0}
      <!-- Live WeChat size indicator -->
      <div
        data-testid="bundle-size-indicator"
        data-tier={sizeTier}
        class="rounded-xl border px-3 py-2.5 text-xs transition {tierMeta.containerClass}"
      >
        <div class="flex items-center justify-between gap-2">
          <span class="font-semibold">
            {#if isEstimating}
              Calculating size…
            {:else}
              Est. {formatBytes(estimate.totalBytes)}
            {/if}
          </span>
          <span class="rounded-full px-2 py-0.5 text-[10px] font-semibold {tierMeta.badgeClass}">
            {tierMeta.label}
          </span>
        </div>
        <p class="mt-1 text-[11px] opacity-85">{tierMeta.hint}</p>
      </div>
    {/if}

    {#if activeMissingWarnings.length > 0}
      <div
        role="alert"
        data-testid="bundle-missing-warnings"
        class="rounded-xl border border-amber-300 bg-amber-50 px-3 py-2.5 text-xs text-amber-900"
      >
        <div class="flex items-center gap-1.5 font-semibold">
          <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600" />
          <span>
            {activeMissingWarnings.length} missing {activeMissingWarnings.length === 1 ? 'file' : 'files'} skipped
          </span>
        </div>
        <ul class="mt-1.5 space-y-0.5 text-[11px] text-amber-800">
          {#each activeMissingWarnings as warning (warning.assetId)}
            <li class="truncate" title="{warning.lessonTitle}: {warning.filename}">
              <span class="font-medium">{warning.filename}</span>
              <span class="opacity-75"> ({warning.lessonTitle})</span>
            </li>
          {/each}
        </ul>
      </div>
    {/if}

    {#if exportError}
      <div
        role="alert"
        class="flex items-start justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
      >
        <span>{exportError}</span>
        <button
          type="button"
          onclick={onClearExportError}
          class="shrink-0 font-medium text-rose-700 hover:text-rose-900"
        >
          Dismiss
        </button>
      </div>
    {/if}

    {#if lastExport}
      <div
        role="status"
        data-testid="bundle-export-success"
        class="flex items-start justify-between gap-2 rounded-xl border border-emerald-200 bg-emerald-50 px-3 py-2.5 text-xs text-emerald-900"
      >
        <div class="flex min-w-0 items-start gap-2">
          <CheckCircle2 class="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-600" />
          <div class="min-w-0">
            <div class="truncate font-semibold" title={lastExport.zipFilename}>
              Exported {lastExport.zipFilename}
            </div>
            <div class="text-[11px] text-emerald-700">
              Saved to Downloads &amp; revealed in Finder.
            </div>
          </div>
        </div>
        <button
          type="button"
          aria-label="Dismiss export notification"
          onclick={onDismissExportResult}
          class="shrink-0 rounded p-0.5 text-emerald-700 hover:bg-emerald-100"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
    {/if}

    <!-- Prominent green primary Export button (never disabled by > 200 MB warning) -->
    <button
      type="button"
      disabled={items.length === 0 || isExporting}
      onclick={() => void onExport()}
      class="flex w-full items-center justify-center gap-2 rounded-xl bg-emerald-500 px-4 py-2.5 text-xs font-semibold text-white shadow-sm transition hover:bg-emerald-600 disabled:cursor-not-allowed disabled:opacity-50"
    >
      {#if isExporting}
        <Loader2 class="h-4 w-4 animate-spin" />
        <span>Exporting .ZIP…</span>
      {:else}
        <Download class="h-4 w-4" />
        <span>Export .ZIP for WeChat</span>
      {/if}
    </button>
  </div>
</aside>
