<script lang="ts">
  import {
    AlertTriangle,
    ExternalLink,
    FileText,
    FolderOpen,
    Image,
    Link2,
    StickyNote,
    Unlink,
    Upload,
  } from 'lucide-svelte';
  import type {
    Asset,
    FileDropEvent,
    ImportAssetsResult,
    LessonDetail,
    ListAssetsOptions,
    NavSelection,
    Tag,
    Theme,
  } from '$lib/types';
  import { formatBytes } from '$lib/utils/format';
  import AddFilesSplitButton from './AddFilesSplitButton.svelte';
  import AssetThumbnail from './AssetThumbnail.svelte';
  import FileDropOverlay from './FileDropOverlay.svelte';
  import LinkExistingAssetModal from './LinkExistingAssetModal.svelte';

  interface Props {
    lessonId: string;
    lessonThemeIds: string[];
    themes: Theme[];
    assets: Asset[];
    coverAssetId: string | null;
    isImporting: boolean;
    resolveAssetUrl: (relativePath: string) => string;
    onPickAndImportAssets: (
      lessonId: string,
      moveOriginals?: boolean
    ) => Promise<ImportAssetsResult | null>;
    onImportAssets: (
      lessonId: string,
      sourcePaths: string[],
      moveOriginals?: boolean
    ) => Promise<ImportAssetsResult | null>;
    onListAssetsForPicker: (options: ListAssetsOptions) => Promise<Asset[]>;
    onListScopedAssetTagsForPicker: (filter: NavSelection) => Promise<Tag[]>;
    onLinkAssets: (lessonId: string, assetIds: string[]) => Promise<LessonDetail | null>;
    onOpenNewTextAsset: () => void;
    onInspectAsset: (asset: Asset) => void;
    onSetCoverAsset: (lessonId: string, assetId: string | null) => Promise<LessonDetail | null>;
    onUnlinkAsset: (lessonId: string, assetId: string) => Promise<boolean>;
    onOpenAssetInDefaultApp: (assetId: string) => Promise<void>;
    onRevealAssetInFinder: (assetId: string) => Promise<void>;
    onSubscribeFileDrop: (handler: (event: FileDropEvent) => void) => Promise<() => void>;
    onIsCommandKeyPressed: () => Promise<boolean>;
  }

  let {
    lessonId,
    lessonThemeIds,
    themes,
    assets,
    coverAssetId,
    isImporting,
    resolveAssetUrl,
    onPickAndImportAssets,
    onImportAssets,
    onListAssetsForPicker,
    onListScopedAssetTagsForPicker,
    onLinkAssets,
    onOpenNewTextAsset,
    onInspectAsset,
    onSetCoverAsset,
    onUnlinkAsset,
    onOpenAssetInDefaultApp,
    onRevealAssetInFinder,
    onSubscribeFileDrop,
    onIsCommandKeyPressed,
  }: Props = $props();

  let unlinkingAssetId = $state<string | null>(null);
  let settingCoverAssetId = $state<string | null>(null);
  let linkModalOpen = $state(false);
  let lastLessonId = $state<string | null>(null);

  // Close link modal when navigating to a different Lesson
  $effect(() => {
    if (lessonId !== lastLessonId) {
      lastLessonId = lessonId;
      linkModalOpen = false;
    }
  });

  function isVisualAsset(asset: Asset): boolean {
    return asset.kind === 'image' || asset.kind === 'pdf';
  }

  function notesExcerpt(markdown: string): string {
    const plain = markdown
      .replace(/[#*_`>[\]]+/g, '')
      .replace(/\s+/g, ' ')
      .trim();
    if (plain.length <= 90) {
      return plain;
    }
    return `${plain.slice(0, 87)}…`;
  }

  async function handleSetCover(assetId: string) {
    settingCoverAssetId = assetId;
    try {
      await onSetCoverAsset(lessonId, assetId);
    } finally {
      settingCoverAssetId = null;
    }
  }

  async function handleUnlink(assetId: string) {
    unlinkingAssetId = assetId;
    try {
      await onUnlinkAsset(lessonId, assetId);
    } finally {
      unlinkingAssetId = null;
    }
  }
</script>

<div class="space-y-4">
  <!-- Drop zone + native file picker -->
  <div
    data-testid="asset-drop-zone"
    class="flex flex-col items-center justify-between gap-3 rounded-xl border-2 border-dashed border-slate-200 bg-slate-50/60 px-5 py-5 transition hover:border-slate-300 sm:flex-row"
  >
    <div class="flex items-center gap-3 text-left">
      <div
        class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-white text-slate-500 ring-1 ring-slate-200"
      >
        <Upload class="h-4 w-4" />
      </div>
      <div>
        <p class="text-sm font-medium text-slate-800">
          {#if isImporting}
            Importing files into Vault…
          {:else}
            Drop worksheets, images, PDFs, or audio clips here
          {/if}
        </p>
        <p class="text-xs text-slate-500">
          Copies into your Vault by default. Hold ⌘ while dropping or clicking to move originals to
          macOS Trash.
        </p>
      </div>
    </div>

    <div class="flex shrink-0 flex-wrap items-center gap-2">
      <button
        type="button"
        disabled={isImporting}
        onclick={() => (linkModalOpen = true)}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900 disabled:opacity-60"
      >
        <Link2 class="h-3.5 w-3.5" />
        <span>Link Existing Asset…</span>
      </button>

      <button
        type="button"
        onclick={onOpenNewTextAsset}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-amber-200 bg-amber-50/70 px-3 py-2 text-xs font-semibold text-amber-900 shadow-2xs transition hover:border-amber-300 hover:bg-amber-50"
      >
        <StickyNote class="h-3.5 w-3.5 text-amber-600" />
        <span>New Text Asset</span>
      </button>

      <AddFilesSplitButton
        disabled={isImporting}
        variant="secondary"
        onPickFiles={(moveOriginals) => onPickAndImportAssets(lessonId, moveOriginals)}
      />
    </div>
  </div>

  <FileDropOverlay
    scopeLabel="this Lesson"
    {onSubscribeFileDrop}
    {onIsCommandKeyPressed}
    onDropFiles={(paths, moveOriginals) => onImportAssets(lessonId, paths, moveOriginals)}
  />

  <!-- Asset tiles grid -->
  {#if assets.length > 0}
    <ul class="grid grid-cols-1 gap-3 sm:grid-cols-2">
      {#each assets as asset (asset.id)}
        {@const displayName = asset.title || asset.filename || 'Asset'}
        {@const hasNotes = asset.notesMarkdown.trim().length > 0}
        {@const isCurrentCover = coverAssetId === asset.id}
        {@const canSetAsCover = isVisualAsset(asset) && !asset.isMissing && !isCurrentCover}
        <li
          data-testid="asset-tile-{asset.id}"
          class="flex items-start justify-between gap-3 rounded-xl border bg-white p-3.5 shadow-2xs transition {asset.isMissing
            ? 'border-amber-200 bg-amber-50/30'
            : asset.kind === 'text'
              ? 'border-amber-200/70 bg-amber-50/20 hover:border-amber-300'
              : 'border-slate-200/90 hover:border-slate-300'}"
        >
          <button
            type="button"
            aria-label="Preview {displayName}"
            onclick={() => onInspectAsset(asset)}
            class="flex min-w-0 flex-1 items-start gap-3 text-left focus:outline-none"
          >
            <div class="h-12 w-12 shrink-0 overflow-hidden rounded-lg">
              <AssetThumbnail {asset} {resolveAssetUrl} variant="tile" maxWidth={200} />
            </div>

            <div class="min-w-0 flex-1">
              <p class="truncate text-sm font-medium text-slate-900" title={displayName}>
                {displayName}
              </p>
              {#if asset.kind === 'text' && hasNotes}
                <p class="mt-0.5 line-clamp-2 text-xs text-slate-600">
                  {notesExcerpt(asset.notesMarkdown)}
                </p>
              {/if}
              <div class="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-slate-500">
                {#if asset.kind === 'text'}
                  <span class="font-medium text-amber-800">Activity note</span>
                {:else}
                  <span>{formatBytes(asset.sizeBytes)}</span>
                {/if}
                {#if asset.kind !== 'text' && hasNotes}
                  <span
                    title="Has notes"
                    aria-label="Has notes"
                    class="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200/70"
                  >
                    <FileText class="h-2.5 w-2.5" />
                    <span>Notes</span>
                  </span>
                {/if}
                {#if isCurrentCover && !asset.isMissing}
                  <span
                    class="inline-flex items-center rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 ring-1 ring-emerald-200/70"
                  >
                    Cover
                  </span>
                {/if}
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
          </button>

          <div class="flex shrink-0 items-center gap-1">
            {#if canSetAsCover}
              <button
                type="button"
                disabled={settingCoverAssetId === asset.id}
                aria-label="Set {displayName} as Cover"
                title="Set as Cover"
                onclick={() => void handleSetCover(asset.id)}
                class="rounded-lg p-1.5 text-slate-500 transition hover:bg-emerald-50 hover:text-emerald-700 disabled:opacity-40"
              >
                <Image class="h-4 w-4" />
              </button>
            {/if}
            {#if asset.kind !== 'text'}
              <button
                type="button"
                disabled={asset.isMissing || !asset.relativePath}
                aria-label="Open {displayName} in Default App"
                title={asset.isMissing ? 'File is missing from disk' : 'Open in Default App'}
                onclick={() => void onOpenAssetInDefaultApp(asset.id)}
                class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <ExternalLink class="h-4 w-4" />
              </button>
              <button
                type="button"
                disabled={asset.isMissing || !asset.relativePath}
                aria-label="Reveal {displayName} in Finder"
                title={asset.isMissing ? 'File is missing from disk' : 'Reveal in Finder'}
                onclick={() => void onRevealAssetInFinder(asset.id)}
                class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <FolderOpen class="h-4 w-4" />
              </button>
            {/if}
            <button
              type="button"
              disabled={unlinkingAssetId === asset.id}
              aria-label="Unlink {displayName} from Lesson"
              title="Unlink from Lesson"
              onclick={() => void handleUnlink(asset.id)}
              class="rounded-lg p-1.5 text-slate-400 transition hover:bg-amber-50 hover:text-amber-700 disabled:opacity-40"
            >
              <Unlink class="h-4 w-4" />
            </button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</div>
{#if linkModalOpen}
  <LinkExistingAssetModal
    {themes}
    defaultThemeId={lessonThemeIds[0] ?? null}
    linkedAssetIds={assets.map((asset) => asset.id)}
    {resolveAssetUrl}
    onListAssets={onListAssetsForPicker}
    onListScopedAssetTags={onListScopedAssetTagsForPicker}
    onConfirm={async (assetIds) => {
      const updated = await onLinkAssets(lessonId, assetIds);
      return updated !== null;
    }}
    onClose={() => (linkModalOpen = false)}
  />
{/if}
