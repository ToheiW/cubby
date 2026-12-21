<script lang="ts">
  import {
    Eye,
    File,
    FileAudio,
    FileText,
    Image,
    Play,
    Square,
    StickyNote,
  } from 'lucide-svelte';
  import type { Asset, PrepChecklistAssetItem } from '$lib/types';
  import { getOfficeFormatMeta, notesExcerpt } from '$lib/utils/assetDisplay';
  import type { TimetablePrep } from '$lib/utils/timetablePrep.svelte';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';
  import TimetableDayPrepStepPills from './TimetableDayPrepStepPills.svelte';

  interface Props {
    asset: Asset;
    prepItem: PrepChecklistAssetItem | null;
    prep: TimetablePrep;
    isPlaying: boolean;
    onToggleAudio: (asset: Asset) => void;
    onQuickLook: (asset: Asset) => void;
    onInspectAsset: (asset: Asset) => void;
  }

  let {
    asset,
    prepItem,
    prep,
    isPlaying,
    onToggleAudio,
    onQuickLook,
    onInspectAsset,
  }: Props = $props();

  const officeMeta = $derived(getOfficeFormatMeta(asset));
  const title = $derived(asset.title || asset.filename || 'Asset');
  const isAudio = $derived(asset.kind === 'audio');
  const isText = $derived(asset.kind === 'text');
  const isQuickLookable = $derived(!isAudio && !isText);
  const textPreview = $derived(
    isText && asset.notesMarkdown ? notesExcerpt(asset.notesMarkdown, 140) : null
  );
  const showPrep = $derived(
    Boolean(prepItem && !prepItem.prepNoPrepNeeded && (prepItem.alreadyMade || prepItem.steps.length > 0))
  );
</script>

<div
  data-testid="day-asset-row"
  data-asset-id={asset.id}
  data-asset-kind={asset.kind}
  class="group/asset flex items-center justify-between gap-2 rounded-lg border border-slate-200/80 bg-slate-50/70 px-2.5 py-1.5 transition hover:border-slate-300 hover:bg-white"
>
  <div class="flex min-w-0 items-start gap-2">
    {#if isAudio}
      <button
        type="button"
        data-testid="day-asset-audio-toggle"
        aria-pressed={isPlaying}
        aria-label={isPlaying ? `Stop ${title}` : `Play ${title}`}
        title={isPlaying ? 'Stop audio' : 'Play audio'}
        onclick={() => onToggleAudio(asset)}
        class="lv-press mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-md transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 {isPlaying
          ? 'bg-emerald-600 text-white'
          : 'bg-sky-100 text-sky-700 hover:bg-sky-200'}"
      >
        {#if isPlaying}
          <Square class="h-2.5 w-2.5 fill-current" aria-hidden="true" />
        {:else}
          <Play class="h-3 w-3 fill-current" aria-hidden="true" />
        {/if}
      </button>
    {:else}
      <span
        aria-hidden="true"
        class="mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-slate-200/80 bg-white"
      >
        {#if asset.kind === 'pdf'}
          <FileText class="h-3.5 w-3.5 text-rose-600" />
        {:else if asset.kind === 'image'}
          <Image class="h-3.5 w-3.5 text-violet-600" />
        {:else if asset.kind === 'office' && officeMeta}
          <OfficeFormatIcon format={officeMeta.format} class="h-3.5 w-3.5 text-amber-600" />
        {:else if asset.kind === 'text'}
          <StickyNote class="h-3.5 w-3.5 text-emerald-600" />
        {:else if asset.kind === 'other'}
          <File class="h-3.5 w-3.5 text-slate-500" />
        {:else}
          <FileAudio class="h-3.5 w-3.5 text-sky-600" />
        {/if}
      </span>
    {/if}

    <div class="min-w-0">
      <div class="flex items-center gap-1.5">
        <button
          type="button"
          data-testid="day-asset-inspect-btn"
          onclick={() => onInspectAsset(asset)}
          class="truncate text-left text-xs font-medium text-slate-800 hover:text-emerald-700 hover:underline focus-visible:outline-none focus-visible:underline"
          {title}
        >
          {title}
        </button>
        {#if isPlaying}
          <span
            data-testid="day-asset-playing-indicator"
            class="ml-0.5 inline-flex h-3 items-end gap-0.5"
            aria-label="Playing"
          >
            <span class="h-full w-0.5 animate-pulse rounded-full bg-emerald-600"></span>
            <span class="h-2/3 w-0.5 animate-pulse rounded-full bg-emerald-600"></span>
            <span class="h-full w-0.5 animate-pulse rounded-full bg-emerald-600"></span>
          </span>
        {/if}
      </div>
      {#if textPreview}
        <p class="mt-0.5 line-clamp-2 text-xs leading-snug text-slate-600">{textPreview}</p>
      {/if}
    </div>
  </div>

  <div class="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
    {#if showPrep && prepItem}
      <TimetableDayPrepStepPills {prepItem} {prep} testId="day-asset-prep-step" compact={true} />
    {/if}

    {#if isQuickLookable}
      <button
        type="button"
        data-testid="day-asset-quicklook-btn"
        aria-label="Quick Look {title}"
        title="Quick Look preview"
        onclick={() => onQuickLook(asset)}
        class="rounded-md p-1 text-slate-500 transition hover:bg-slate-200/70 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <Eye class="h-3.5 w-3.5" aria-hidden="true" />
      </button>
    {/if}
  </div>
</div>
