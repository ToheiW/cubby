<script lang="ts">
  import { AlertTriangle, FileText, Hash, Trash2 } from 'lucide-svelte';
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

  function notesExcerpt(markdown: string): string {
    const plain = markdown
      .replace(/[#*_`>[\]]+/g, '')
      .replace(/\s+/g, ' ')
      .trim();
    if (plain.length <= 100) {
      return plain;
    }
    return `${plain.slice(0, 97)}…`;
  }
</script>

<div
  data-testid="asset-list"
  class="overflow-hidden rounded-2xl border border-slate-200/90 bg-white shadow-2xs"
>
  <ul class="divide-y divide-slate-100">
    {#each assets as asset (asset.id)}
      {@const assetThemes = getThemesForAsset(asset)}
      {@const hasNotes = asset.notesMarkdown.trim().length > 0}
      {@const lessonCount = asset.lessonIds.length}
      {@const isSelected = selectedSet.has(asset.id)}
      <li
        data-testid="asset-row-{asset.id}"
        class="group flex flex-wrap items-center justify-between gap-3 px-4 py-3 transition {isSelected
          ? 'bg-emerald-50/50 hover:bg-emerald-50/70'
          : 'hover:bg-slate-50/80'}"
      >
        <label class="flex shrink-0 cursor-pointer items-center justify-center">
          <input
            type="checkbox"
            aria-label="Select {asset.title}"
            checked={isSelected}
            onclick={(e) => e.stopPropagation()}
            onchange={() => onToggleAssetSelection?.(asset.id)}
            class="h-4 w-4 cursor-pointer rounded border-slate-300 accent-emerald-600"
          />
        </label>

        <button
          type="button"
          aria-label="Inspect {asset.title}"
          onclick={() => onInspectAsset(asset)}
          class="flex min-w-0 flex-1 items-center gap-3 text-left focus:outline-none"
        >
          <div class="h-10 w-10 shrink-0 overflow-hidden rounded-lg">
            <AssetThumbnail {asset} {resolveAssetUrl} variant="tile" maxWidth={120} />
          </div>

          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2">
              <span class="truncate text-sm font-semibold text-slate-900" title={asset.title}>
                {asset.title}
              </span>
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
              {#if asset.isMissing}
                <span
                  class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-medium text-amber-800"
                >
                  <AlertTriangle class="h-3 w-3" />
                  <span>Missing file</span>
                </span>
              {/if}
            </div>

            {#if asset.kind === 'text' && hasNotes}
              <p class="mt-0.5 truncate text-xs text-slate-500">
                {notesExcerpt(asset.notesMarkdown)}
              </p>
            {/if}

            <div class="mt-1 flex flex-wrap items-center gap-1.5">
              {#each assetThemes as theme (theme.id)}
                {@const colorOption = getThemeColorOption(theme.color)}
                <span
                  class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                >
                  <ThemeIcon icon={theme.icon} class="h-3 w-3 shrink-0" />
                  <span>{theme.name}</span>
                </span>
              {/each}

              {#each asset.tags as tag (tag.id)}
                <span
                  class="inline-flex items-center gap-0.5 rounded-md border border-slate-200 bg-slate-50 px-1.5 py-0.5 text-[11px] font-medium text-slate-600"
                >
                  <Hash class="h-2.5 w-2.5 text-slate-400" />
                  <span>{tag.name}</span>
                </span>
              {/each}
            </div>
          </div>
        </button>

        <div class="flex shrink-0 items-center gap-2">
          <span
            class="inline-flex items-center rounded-full px-2.5 py-0.5 text-[11px] font-medium {lessonCount > 0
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
            class="rounded-md p-1.5 text-slate-400 opacity-0 transition hover:bg-rose-50 hover:text-rose-600 focus:opacity-100 group-hover:opacity-100"
          >
            <Trash2 class="h-3.5 w-3.5" />
          </button>
        </div>
      </li>
    {/each}
  </ul>
</div>
