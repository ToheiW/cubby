<script lang="ts">
  import {
    Archive,
    ArrowRightLeft,
    ChevronDown,
    GripVertical,
    Layers,
    MessageSquarePlus,
    Package,
    X,
  } from 'lucide-svelte';
  import type {
    Asset,
    LessonDetail,
    LessonReflectionSummary,
    LessonSummary,
    PrepChecklistAssetItem,
    Theme,
    TimetableItemTarget,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { getLessonReflectionSignalMeta } from '$lib/utils/lessonReflections';
  import { parseSafeMarkdownBlocks, type SafeInlineRun } from '$lib/utils/safeMarkdown';
  import { getTargetPrimaryTheme } from '$lib/utils/timetableDayDisplay';
  import type { TimetablePrep } from '$lib/utils/timetablePrep.svelte';
  import TimetableDayAssetRow from './TimetableDayAssetRow.svelte';

  interface Props {
    placementId: string;
    lesson: LessonSummary;
    detail: LessonDetail | null;
    latestReflection: LessonReflectionSummary | null;
    themesById: ReadonlyMap<string, Theme>;
    prepAssetsById: ReadonlyMap<string, PrepChecklistAssetItem>;
    prep: TimetablePrep;
    isExpanded: boolean;
    playingAssetId: string | null;
    onToggleExpanded: () => void;
    onInspectItem: (target: TimetableItemTarget) => void;
    onInspectAsset: (asset: Asset) => void;
    onReflect: (lesson: LessonSummary, triggerEl: HTMLElement | null) => void;
    onMoveToTray?: () => void;
    onOpenMoveMenu?: (triggerEl: HTMLElement) => void;
    onRemove: () => void;
    onToggleAudio: (asset: Asset) => void;
    onQuickLook: (asset: Asset) => void;
  }

  let {
    placementId,
    lesson,
    detail,
    latestReflection,
    themesById,
    prepAssetsById,
    prep,
    isExpanded,
    playingAssetId,
    onToggleExpanded,
    onInspectItem,
    onInspectAsset,
    onReflect,
    onMoveToTray,
    onOpenMoveMenu,
    onRemove,
    onToggleAudio,
    onQuickLook,
  }: Props = $props();

  const primaryTheme = $derived(getTargetPrimaryTheme(lesson.themeIds, themesById));

  const themeSwatchClass = $derived(
    primaryTheme ? getThemeColorOption(primaryTheme.color).swatchClass : 'bg-slate-300'
  );
  const themeBadgeClass = $derived(
    primaryTheme
      ? (() => {
          const opt = getThemeColorOption(primaryTheme.color);
          return `${opt.badgeBgClass} ${opt.badgeTextClass}`;
        })()
      : 'bg-slate-100 text-slate-600'
  );

  const aimsMarkdown = $derived(detail?.aimsMarkdown ?? lesson.aimsMarkdown ?? '');
  const aimBlocks = $derived(parseSafeMarkdownBlocks(aimsMarkdown));
  const propsList = $derived(detail?.props ?? []);
  const directAssets = $derived(detail?.assets ?? []);
  const linkedGroups = $derived(detail?.assetGroups ?? []);
  const totalAssetCount = $derived(
    directAssets.length + linkedGroups.reduce((sum, group) => sum + group.assets.length, 0)
  );
  const firstAimSnippet = $derived.by(() => {
    const firstLine = aimsMarkdown
      .replace(/\r\n?/g, '\n')
      .split('\n')
      .map((line) => line.replace(/^[-*+#>\s]+/, '').trim())
      .find((line) => line.length > 0);
    return firstLine ?? null;
  });
</script>

{#snippet inlineRuns(runs: SafeInlineRun[])}
  {#each runs as run, idx (idx)}
    {#if run.kind === 'strong'}
      <strong class="font-semibold text-slate-900">{run.text}</strong>
    {:else if run.kind === 'em'}
      <em class="italic">{run.text}</em>
    {:else if run.kind === 'code'}
      <code class="rounded bg-slate-100 px-1 py-0.5 font-mono text-[11px] text-slate-800">{run.text}</code>
    {:else}
      {run.text}
    {/if}
  {/each}
{/snippet}

<div
  data-testid="day-lesson-card"
  data-placement-id={placementId}
  data-lesson-id={lesson.id}
  class="rounded-xl border border-slate-200 bg-white p-3.5 transition hover:border-slate-300"
>
  <div class="flex items-start justify-between gap-3">
    <div class="min-w-0 flex-1">
      <div class="flex flex-wrap items-center gap-2">
        <span
          aria-hidden="true"
          class="hidden sm:inline-flex cursor-grab text-slate-300 hover:text-slate-500 active:cursor-grabbing"
          title="Drag to reorder or move to another Slot"
        >
          <GripVertical class="h-3.5 w-3.5" />
        </span>
        <span
          aria-hidden="true"
          class="h-2.5 w-2.5 shrink-0 rounded-full {themeSwatchClass}"
          title={primaryTheme?.name}
        ></span>
        <button
          type="button"
          data-testid="day-lesson-title-btn"
          onclick={() =>
            onInspectItem({
              itemKind: 'lesson',
              lesson,
              propCount: propsList.length,
              propLabels: propsList.map((p) => p.label),
            })}
          class="text-left text-sm font-semibold text-slate-900 hover:text-emerald-700 focus-visible:outline-none focus-visible:underline"
        >
          {lesson.title}
        </button>
        {#if primaryTheme}
          <span class="rounded-md px-1.5 py-0.5 text-[11px] font-medium {themeBadgeClass}">
            {primaryTheme.name}
          </span>
        {/if}
        {#each lesson.tags as tag (tag.id)}
          <span class="rounded-md bg-slate-100 px-1.5 py-0.5 text-[11px] font-medium text-slate-600">
            {tag.name}
          </span>
        {/each}
      </div>
    </div>

    <div class="flex shrink-0 items-center gap-1">
      <button
        type="button"
        data-testid="day-lesson-toggle-expand"
        aria-expanded={isExpanded}
        onclick={onToggleExpanded}
        class="rounded-md px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        {isExpanded ? 'Collapse' : 'Details'}
      </button>
      <button
        type="button"
        data-testid="day-lesson-reflect-btn"
        title="Add Lesson Reflection"
        onclick={(event) => onReflect(lesson, event.currentTarget)}
        class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <MessageSquarePlus class="h-3.5 w-3.5" aria-hidden="true" />
        <span class="hidden sm:inline">Reflect</span>
      </button>
      {#if onOpenMoveMenu}
        <button
          type="button"
          aria-label="Move {lesson.title} to another Slot"
          title="Move to Slot…"
          onclick={(event) => onOpenMoveMenu(event.currentTarget)}
          class="inline-flex items-center gap-0.5 rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <ArrowRightLeft class="h-3.5 w-3.5" aria-hidden="true" />
          <ChevronDown class="h-3 w-3" aria-hidden="true" />
        </button>
      {/if}
      {#if onMoveToTray}
        <button
          type="button"
          aria-label="Move {lesson.title} to Unscheduled Tray"
          title="Move to Unscheduled Tray"
          onclick={onMoveToTray}
          class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
        >
          <Archive class="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      {/if}
      <button
        type="button"
        aria-label="Remove {lesson.title} from Slot"
        title="Remove from Slot"
        onclick={onRemove}
        class="rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <X class="h-3.5 w-3.5" aria-hidden="true" />
      </button>
    </div>
  </div>

  {#if isExpanded}
    <div class="mt-3 space-y-3 border-t border-slate-100 pt-3">
      {#if aimBlocks.length > 0}
        <div
          data-testid="day-lesson-aims"
          class="max-w-[68ch] space-y-1.5 text-xs leading-relaxed text-slate-700"
        >
          {#each aimBlocks as block, blockIdx (blockIdx)}
            {#if block.kind === 'heading'}
              <p class="font-semibold text-slate-900">{@render inlineRuns(block.runs)}</p>
            {:else if block.kind === 'ul'}
              <ul class="list-disc space-y-1 pl-4 marker:text-slate-300">
                {#each block.items as itemRuns, itemIdx (itemIdx)}
                  <li>{@render inlineRuns(itemRuns)}</li>
                {/each}
              </ul>
            {:else if block.kind === 'ol'}
              <ol class="list-decimal space-y-1 pl-4 marker:text-slate-400">
                {#each block.items as itemRuns, itemIdx (itemIdx)}
                  <li>{@render inlineRuns(itemRuns)}</li>
                {/each}
              </ol>
            {:else if block.kind === 'blockquote'}
              <blockquote class="rounded-md bg-slate-50 px-2.5 py-1.5 text-slate-600 italic">
                {@render inlineRuns(block.runs)}
              </blockquote>
            {:else}
              <p>{@render inlineRuns(block.runs)}</p>
            {/if}
          {/each}
        </div>
      {/if}

      {#if latestReflection}
        <div
          data-testid="day-lesson-latest-reflection"
          class="flex items-start gap-2 rounded-lg bg-slate-50 px-3 py-2 text-xs text-slate-600"
        >
          <MessageSquarePlus class="mt-0.5 h-3.5 w-3.5 shrink-0 text-slate-400" aria-hidden="true" />
          <div class="min-w-0 space-y-1">
            <div class="flex flex-wrap items-center gap-1.5">
              <span class="font-semibold text-slate-700">Last reflection</span>
              <span class="text-[11px] text-slate-500">{latestReflection.relativeAge}</span>
              {#each latestReflection.signals as signal (signal)}
                {@const meta = getLessonReflectionSignalMeta(signal)}
                <span class="rounded-full px-1.5 py-0.5 text-[10px] font-semibold {meta.badgeClass}">
                  {meta.label}
                </span>
              {/each}
            </div>
            {#if latestReflection.notes.trim().length > 0}
              <p class="leading-snug text-slate-700">{latestReflection.notes}</p>
            {/if}
          </div>
        </div>
      {/if}

      {#if propsList.length > 0}
        <div data-testid="day-lesson-props" class="flex flex-wrap items-center gap-1.5">
          <span class="mr-1 inline-flex items-center gap-1 text-[11px] font-semibold text-slate-500">
            <Package class="h-3 w-3" aria-hidden="true" />
            <span>Props:</span>
          </span>
          {#each propsList as prop (prop.id)}
            <span class="rounded-md border border-slate-200 bg-white px-2 py-0.5 text-xs text-slate-700">
              {prop.label}
            </span>
          {/each}
        </div>
      {/if}

      {#if directAssets.length > 0 || linkedGroups.length > 0}
        <div data-testid="day-lesson-assets" class="space-y-1.5">
          {#each directAssets as asset (asset.id)}
            <TimetableDayAssetRow
              {asset}
              prepItem={prepAssetsById.get(asset.id) ?? null}
              {prep}
              isPlaying={playingAssetId === asset.id}
              {onToggleAudio}
              {onQuickLook}
              {onInspectAsset}
            />
          {/each}

          {#each linkedGroups as group (group.id)}
            <div class="rounded-lg border border-slate-200/80 bg-slate-50/40 p-2 space-y-1.5">
              <div class="flex items-center gap-1.5 text-xs">
                <Layers class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
                <button
                  type="button"
                  onclick={() => onInspectItem({ itemKind: 'assetGroup', group })}
                  class="truncate font-semibold text-slate-800 hover:text-emerald-700 hover:underline"
                >
                  {group.title}
                </button>
                <span class="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600">
                  Asset Group · {group.assets.length}
                </span>
              </div>
              <div class="space-y-1.5">
                {#each group.assets as asset (asset.id)}
                  <TimetableDayAssetRow
                    {asset}
                    prepItem={prepAssetsById.get(asset.id) ?? null}
                    {prep}
                    isPlaying={playingAssetId === asset.id}
                    {onToggleAudio}
                    {onQuickLook}
                    {onInspectAsset}
                  />
                {/each}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {:else}
    <div class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-slate-500">
      {#if propsList.length > 0}
        <span>{propsList.length} {propsList.length === 1 ? 'Prop' : 'Props'}</span>
      {/if}
      {#if totalAssetCount > 0}
        <span>{totalAssetCount} {totalAssetCount === 1 ? 'Asset' : 'Assets'}</span>
      {/if}
      {#if firstAimSnippet}
        <span class="max-w-md truncate text-slate-500">· {firstAimSnippet}</span>
      {/if}
    </div>
  {/if}
</div>
