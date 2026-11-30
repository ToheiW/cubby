<script lang="ts">
  import {
    AlertTriangle,
    ExternalLink,
    File,
    FileAudio,
    FileImage,
    FileText,
    FolderOpen,
    Trash2,
    Upload,
  } from 'lucide-svelte';
  import type { Asset, FileDropEvent, ImportAssetsResult } from '$lib/types';

  interface Props {
    lessonId: string;
    assets: Asset[];
    isImporting: boolean;
    onPickAndImportAssets: (lessonId: string) => Promise<ImportAssetsResult | null>;
    onImportAssets: (lessonId: string, sourcePaths: string[]) => Promise<ImportAssetsResult | null>;
    onDeleteAsset: (assetId: string) => Promise<boolean>;
    onOpenAssetInDefaultApp: (assetId: string) => Promise<void>;
    onRevealAssetInFinder: (assetId: string) => Promise<void>;
    onSubscribeFileDrop: (handler: (event: FileDropEvent) => void) => Promise<() => void>;
  }

  let {
    lessonId,
    assets,
    isImporting,
    onPickAndImportAssets,
    onImportAssets,
    onDeleteAsset,
    onOpenAssetInDefaultApp,
    onRevealAssetInFinder,
    onSubscribeFileDrop,
  }: Props = $props();

  let isDragOver = $state(false);
  let deletingAssetId = $state<string | null>(null);

  $effect(() => {
    const activeLessonId = lessonId;
    let disposed = false;
    let unlisten: (() => void) | null = null;

    void onSubscribeFileDrop((event) => {
      if (disposed) {
        return;
      }
      if (event.type === 'enter' || event.type === 'over') {
        isDragOver = true;
      } else if (event.type === 'leave') {
        isDragOver = false;
      } else if (event.type === 'drop') {
        isDragOver = false;
        if (event.paths.length > 0) {
          void onImportAssets(activeLessonId, event.paths);
        }
      }
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      disposed = true;
      isDragOver = false;
      if (unlisten) {
        unlisten();
      }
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

  function kindBadgeClasses(kind: Asset['kind']): string {
    switch (kind) {
      case 'image':
        return 'bg-sky-50 text-sky-600 ring-sky-200/70';
      case 'pdf':
        return 'bg-rose-50 text-rose-600 ring-rose-200/70';
      case 'audio':
        return 'bg-violet-50 text-violet-600 ring-violet-200/70';
      default:
        return 'bg-slate-100 text-slate-600 ring-slate-200/80';
    }
  }

  async function handleDelete(assetId: string) {
    deletingAssetId = assetId;
    try {
      await onDeleteAsset(assetId);
    } finally {
      deletingAssetId = null;
    }
  }
</script>

<div class="space-y-4">
  <!-- Drop zone + native file picker -->
  <div
    data-testid="asset-drop-zone"
    class="flex flex-col items-center justify-between gap-3 rounded-xl border-2 border-dashed px-5 py-5 transition sm:flex-row {isDragOver
      ? 'border-emerald-400 bg-emerald-50/70'
      : 'border-slate-200 bg-slate-50/60 hover:border-slate-300'}"
  >
    <div class="flex items-center gap-3 text-left">
      <div
        class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl {isDragOver
          ? 'bg-emerald-100 text-emerald-700'
          : 'bg-white text-slate-500 ring-1 ring-slate-200'}"
      >
        <Upload class="h-4 w-4" />
      </div>
      <div>
        <p class="text-sm font-medium text-slate-800">
          {#if isImporting}
            Copying files into Vault…
          {:else if isDragOver}
            Drop files to copy into this Lesson
          {:else}
            Drop worksheets, images, PDFs, or audio clips here
          {/if}
        </p>
        <p class="text-xs text-slate-500">
          Files are safely copied into your Vault with automatic duplicate renaming.
        </p>
      </div>
    </div>

    <button
      type="button"
      disabled={isImporting}
      onclick={() => void onPickAndImportAssets(lessonId)}
      class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900 disabled:opacity-60"
    >
      <Upload class="h-3.5 w-3.5" />
      <span>Add Files…</span>
    </button>
  </div>

  <!-- Asset tiles grid -->
  {#if assets.length > 0}
    <ul class="grid grid-cols-1 gap-3 sm:grid-cols-2">
      {#each assets as asset (asset.id)}
        <li
          data-testid="asset-tile-{asset.id}"
          class="flex items-start justify-between gap-3 rounded-xl border bg-white p-3.5 shadow-2xs transition {asset.isMissing
            ? 'border-amber-200 bg-amber-50/30'
            : 'border-slate-200/90 hover:border-slate-300'}"
        >
          <div class="flex min-w-0 items-start gap-3">
            <div
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg ring-1 {kindBadgeClasses(
                asset.kind
              )}"
            >
              {#if asset.kind === 'image'}
                <FileImage class="h-5 w-5" />
              {:else if asset.kind === 'pdf'}
                <FileText class="h-5 w-5" />
              {:else if asset.kind === 'audio'}
                <FileAudio class="h-5 w-5" />
              {:else}
                <File class="h-5 w-5" />
              {/if}
            </div>

            <div class="min-w-0">
              <p class="truncate text-sm font-medium text-slate-900" title={asset.filename}>
                {asset.filename}
              </p>
              <div class="mt-1 flex flex-wrap items-center gap-2 text-xs text-slate-500">
                <span>{formatBytes(asset.sizeBytes)}</span>
                {#if asset.isMissing}
                  <span
                    class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-medium text-amber-800"
                  >
                    <AlertTriangle class="h-3 w-3 shrink-0" />
                    <span>Missing file</span>
                  </span>
                {/if}
              </div>
            </div>
          </div>

          <div class="flex shrink-0 items-center gap-1">
            <button
              type="button"
              disabled={asset.isMissing}
              aria-label="Open {asset.filename} in Default App"
              title={asset.isMissing ? 'File is missing from disk' : 'Open in Default App'}
              onclick={() => void onOpenAssetInDefaultApp(asset.id)}
              class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
            >
              <ExternalLink class="h-4 w-4" />
            </button>
            <button
              type="button"
              disabled={asset.isMissing}
              aria-label="Reveal {asset.filename} in Finder"
              title={asset.isMissing ? 'File is missing from disk' : 'Reveal in Finder'}
              onclick={() => void onRevealAssetInFinder(asset.id)}
              class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
            >
              <FolderOpen class="h-4 w-4" />
            </button>
            <button
              type="button"
              disabled={deletingAssetId === asset.id}
              aria-label="Delete {asset.filename}"
              title="Move Asset to Trash"
              onclick={() => void handleDelete(asset.id)}
              class="rounded-lg p-1.5 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600 disabled:opacity-40"
            >
              <Trash2 class="h-4 w-4" />
            </button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</div>
