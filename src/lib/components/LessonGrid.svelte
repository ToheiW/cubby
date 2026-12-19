<script lang="ts">
  import { BookOpen, Check, MessageSquareText, PackagePlus } from 'lucide-svelte';
  import type { LessonSummary, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import AssetThumbnail from './AssetThumbnail.svelte';
  import TagPill from './TagPill.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    lessons: LessonSummary[];
    themes: Theme[];
    resolveAssetUrl: (relativePath: string) => string;
    activeTagId: string | null;
    bundleLessonIds: string[];
    onOpenLesson: (id: string) => void;
    onSelectTag: (tagId: string) => void;
    onToggleLessonInBundle: (lesson: LessonSummary) => void | Promise<void>;
  }

  let {
    lessons,
    themes,
    resolveAssetUrl,
    activeTagId,
    bundleLessonIds,
    onOpenLesson,
    onSelectTag,
    onToggleLessonInBundle,
  }: Props = $props();

  const themeById = $derived(new Map(themes.map((theme) => [theme.id, theme])));
  const bundleIdSet = $derived(new Set(bundleLessonIds));

  function resolveThemes(themeIds: string[]): Theme[] {
    const resolved: Theme[] = [];
    for (const id of themeIds) {
      const theme = themeById.get(id);
      if (theme) {
        resolved.push(theme);
      }
    }
    return resolved;
  }
</script>

<div
  data-testid="lesson-grid"
  class="grid grid-cols-1 gap-4 @md:grid-cols-2 @2xl:grid-cols-3 @4xl:grid-cols-4"
>
  {#each lessons as lesson (lesson.id)}
    {@const assignedThemes = resolveThemes(lesson.themeIds)}
    {@const inBundle = bundleIdSet.has(lesson.id)}
    <article
      class="grid-card-virtual group relative flex flex-col overflow-hidden rounded-xl border border-slate-200/90 bg-white text-left shadow-2xs transition-colors duration-150 hover:border-slate-300"
    >
      <!-- Clickable main cover + title + themes area -->
      <button
        type="button"
        aria-label="Open {lesson.title}"
        onclick={() => onOpenLesson(lesson.id)}
        class="flex w-full min-w-0 flex-1 cursor-pointer flex-col text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-emerald-600 {lesson.tags.length > 0
          ? 'rounded-t-xl'
          : 'rounded-xl'}"
      >
        <!-- 16:10 cover thumbnail or clean empty placeholder -->
        <div
          class="relative flex aspect-[16/10] w-full items-center justify-center overflow-hidden border-b border-slate-100 bg-gradient-to-br from-slate-100 via-slate-50 to-slate-100/80"
        >
          {#if lesson.coverAsset && !lesson.coverAsset.isMissing}
            <AssetThumbnail
              asset={lesson.coverAsset}
              {resolveAssetUrl}
              variant="cover"
              maxWidth={480}
            />
          {:else}
            <div
              class="flex h-11 w-11 items-center justify-center rounded-xl bg-white/80 text-slate-300 shadow-xs ring-1 ring-slate-200/70 transition-colors group-hover:text-slate-400"
            >
              <BookOpen class="h-5 w-5" />
            </div>
          {/if}
        </div>

        <!-- Card body -->
        <div
          class="flex w-full flex-1 flex-col justify-between gap-3 p-4 {lesson.tags.length > 0
            ? 'pb-2'
            : ''}"
        >
          <h3 class="line-clamp-2 text-sm font-semibold leading-snug text-slate-900 group-hover:text-slate-950">
            {lesson.title}
          </h3>

          <!-- Theme badges + subtle reflection count -->
          <div class="flex flex-wrap items-center justify-between gap-1.5">
            <div class="flex flex-wrap items-center gap-1.5">
              {#if assignedThemes.length === 0}
                <span
                  class="inline-flex items-center rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500"
                >
                  No Theme
                </span>
              {:else}
                {#each assignedThemes as theme (theme.id)}
                  {@const colorOption = getThemeColorOption(theme.color)}
                  <span
                    class="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
                  >
                    <ThemeIcon icon={theme.icon} class="h-3 w-3 shrink-0" />
                    <span class="max-w-[120px] truncate">{theme.name}</span>
                  </span>
                {/each}
              {/if}
            </div>
            {#if lesson.reflectionCount > 0}
              <span
                data-testid="lesson-reflection-count"
                title="{lesson.reflectionCount} {lesson.reflectionCount === 1 ? 'reflection' : 'reflections'}"
                class="inline-flex shrink-0 items-center gap-1 rounded-full bg-slate-100 px-1.5 py-0.5 text-[11px] font-medium tabular-nums text-slate-600"
              >
                <MessageSquareText class="h-3 w-3 text-slate-400" aria-hidden="true" />
                <span>{lesson.reflectionCount}</span>
              </span>
            {/if}
          </div>
        </div>
      </button>

      <!-- Quick one-click Bundle toggle (sibling of main open button for valid HTML & a11y) -->
      <button
        type="button"
        aria-label={inBundle
          ? `Remove ${lesson.title} from Bundle`
          : `Add ${lesson.title} to Bundle`}
        aria-pressed={inBundle}
        title={inBundle ? 'In Weekly Bundle (click to remove)' : 'Add to Weekly Bundle'}
        onclick={() => void onToggleLessonInBundle(lesson)}
        class="absolute right-2.5 top-2.5 z-10 inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-semibold shadow-sm transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1 {inBundle
          ? 'bg-emerald-700 text-white hover:bg-emerald-800'
          : 'bg-white/95 text-slate-700 ring-1 ring-slate-200/80 hover:bg-white hover:text-emerald-700'}"
      >
        {#if inBundle}
          <Check class="h-3.5 w-3.5" />
          <span>In Bundle</span>
        {:else}
          <PackagePlus class="h-3.5 w-3.5" />
          <span>Bundle</span>
        {/if}
      </button>

      <!-- Tag pills (sibling of main open button, clickable to filter) -->
      {#if lesson.tags.length > 0}
        <div class="flex flex-wrap items-center gap-1.5 px-4 pb-4 pt-0">
          {#each lesson.tags as tag (tag.id)}
            <TagPill
              name={tag.name}
              active={activeTagId === tag.id}
              onclick={() => onSelectTag(tag.id)}
            />
          {/each}
        </div>
      {/if}
    </article>
  {/each}
</div>
