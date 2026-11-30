<script lang="ts">
  import { AlertTriangle, FileText, Hash, StickyNote, Trash2 } from 'lucide-svelte';
  import type { Asset, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import AssetThumbnail from './AssetThumbnail.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    assets: Asset[];
    themes: Theme[];
    selectedAssetIds?: string[];
    onToggleAssetSelection?: (assetId: string) => void;
    resolveAssetUrl: (relativePath: string) => string;
    onInspectAsset: (asset: Asset) => void;
    onRequestDeleteAsset: (asset: Asset) => void;
  }

  let {
    assets,
    themes,
    selectedAssetIds = [],
    onToggleAssetSelection,
    resolveAssetUrl,
    onInspectAsset,
    onRequestDeleteAsset,
  }: Props = $props();

  const themeById = $derived(new Map(themes.map((t) => [t.id, t])));
  const selectedSet = $derived(new Set(selectedAssetIds));

  function getThemesForAsset(asset: Asset): Theme[] {
    return asset.themeIds
      .map((id) => themeById.get(id))
      .filter((t): t is Theme => t !== undefined);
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
        return 'Text';
      default:
        return 'File';
    }
  }

  function notesExcerpt(markdown: string): string {
    const plain = markdown
      .replace(/[#*_`>[\]]+/g, '')
      .replace(/\s+/g, ' ')
      .trim();
    if (plain.length <= 120) {
      return plain;
    }
    return `${plain.slice(0, 117)}…`;
  }
</script>

<div
  data-testid="asset-grid"
  class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4"
>
  {#each assets as asset (asset.id)}
    {@const assetThemes = getThemesForAsset(asset)}
    {@const hasNotes = asset.notesMarkdown.trim().length > 0}
    {@const lessonCount = asset.lessonIds.length}
    {@const isSelected = selectedSet.has(asset.id)}
    <article
      data-testid="asset-card-{asset.id}"
      class="group relative flex flex-col overflow-hidden rounded-2xl border bg-white shadow-2xs transition hover:border-slate-300 hover:shadow-sm {isSelected
        ? 'border-emerald-400 ring-2 ring-emerald-200/70'
        : asset.isMissing
          ? 'border-amber-200'
          : 'border-slate-200/90'}"
    >
      <!-- Selection checkbox (sibling of inspect button for valid HTML & a11y) -->
      <label
        class="absolute left-2.5 top-2.5 z-10 flex h-5 w-5 cursor-pointer items-center justify-center rounded-md bg-white/95 shadow-2xs ring-1 transition {isSelected
          ? 'ring-emerald-500'
          : 'ring-slate-300/90 opacity-90 group-hover:opacity-100'}"
      >
        <input
          type="checkbox"
          aria-label="Select {asset.title}"
          checked={isSelected}
          onclick={(e) => e.stopPropagation()}
          onchange={() => onToggleAssetSelection?.(asset.id)}
          class="h-3.5 w-3.5 cursor-pointer rounded border-slate-300 accent-emerald-600"
        />
      </label>

      <!-- Clickable main preview + title area -->
      <button
        type="button"
        aria-label="Inspect {asset.title}"
        onclick={() => onInspectAsset(asset)}
        class="flex flex-1 flex-col text-left focus:outline-none"
      >
        <!-- Visual preview or text-note card header -->
        <div class="relative h-36 w-full overflow-hidden border-b border-slate-100 bg-slate-50">
          {#if asset.kind === 'text'}
            <div class="flex h-full w-full flex-col justify-between bg-amber-50/50 p-3.5 text-left">
              <div class="flex items-center gap-1.5 pl-6 text-[11px] font-semibold text-amber-800">
                <StickyNote class="h-3.5 w-3.5 shrink-0 text-amber-600" />
                <span>Activity Note</span>
              </div>
              <p class="line-clamp-4 text-xs leading-relaxed text-slate-700">
                {hasNotes ? notesExcerpt(asset.notesMarkdown) : 'No instructions written yet.'}
              </p>
            </div>
          {:else}
            <AssetThumbnail {asset} {resolveAssetUrl} variant="cover" maxWidth={360} />
          {/if}

          <!-- Kind badge -->
          <span
            class="absolute left-9 top-2.5 rounded-md bg-white/90 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-slate-700 shadow-2xs ring-1 ring-slate-200/80 backdrop-blur-xs"
          >
            {kindLabel(asset.kind)}
          </span>

          <!-- Notes indicator on file Assets -->
          {#if asset.kind !== 'text' && hasNotes}
            <span
              title="Has notes"
              aria-label="Has notes"
              class="absolute right-2.5 top-2.5 inline-flex items-center gap-1 rounded-md bg-amber-50/95 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 shadow-2xs ring-1 ring-amber-200/80"
            >
              <FileText class="h-3 w-3" />
              <span>Notes</span>
            </span>
          {/if}

          {#if asset.isMissing}
            <span
              class="absolute bottom-2 left-2.5 inline-flex items-center gap-1 rounded-full bg-amber-100/95 px-2 py-0.5 text-[10px] font-semibold text-amber-900"
            >
              <AlertTriangle class="h-3 w-3" />
              <span>Missing file</span>
            </span>
          {/if}
        </div>

        <!-- Card body -->
        <div class="flex flex-1 flex-col p-3.5 pb-2.5">
          <h3 class="truncate text-sm font-semibold text-slate-900" title={asset.title}>
            {asset.title}
          </h3>

          {#if assetThemes.length > 0}
            <div class="mt-2 flex flex-wrap gap-1.5">
              {#each assetThemes as theme (theme.id)}
                {@const colorOption = getThemeColorOption(theme.color)}
                <span
                  class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                >
                  <ThemeIcon icon={theme.icon} class="h-3 w-3 shrink-0" />
                  <span class="max-w-[110px] truncate">{theme.name}</span>
                </span>
              {/each}
            </div>
          {/if}

          {#if asset.tags.length > 0}
            <div class="mt-2 flex flex-wrap gap-1">
              {#each asset.tags as tag (tag.id)}
                <span
                  class="inline-flex items-center gap-0.5 rounded-md border border-slate-200 bg-slate-50 px-1.5 py-0.5 text-[11px] font-medium text-slate-600"
                >
                  <Hash class="h-2.5 w-2.5 text-slate-400" />
                  <span>{tag.name}</span>
                </span>
              {/each}
            </div>
          {/if}
        </div>
      </button>

      <!-- Card footer -->
      <div class="flex items-center justify-between border-t border-slate-100 px-3.5 py-2 text-[11px]">
        <span
          class="inline-flex items-center rounded-full px-2 py-0.5 font-medium {lessonCount > 0
            ? 'bg-emerald-50 text-emerald-700'
            : 'bg-slate-100 text-slate-500'}"
        >
          {lessonCount === 0
            ? 'Unused'
            : `${lessonCount} ${lessonCount === 1 ? 'Lesson' : 'Lessons'}`}
        </span>

        <button
          type="button"
          aria-label="Delete {asset.title}"
          title="Delete Asset"
          onclick={() => onRequestDeleteAsset(asset)}
          class="rounded-md p-1 text-slate-400 opacity-0 transition hover:bg-rose-50 hover:text-rose-600 focus:opacity-100 group-hover:opacity-100"
        >
          <Trash2 class="h-3.5 w-3.5" />
        </button>
      </div>
    </article>
  {/each}
</div>
