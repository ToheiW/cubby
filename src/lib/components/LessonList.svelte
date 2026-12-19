<script lang="ts">
  import { BookOpen, Check, ChevronRight, MessageSquareText, PackagePlus } from 'lucide-svelte';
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

  function formatDate(iso: string): string {
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) {
      return '';
    }
    return date.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
  }
</script>

<ul
  data-testid="lesson-list"
  class="overflow-hidden rounded-xl border border-slate-200/90 bg-white shadow-2xs divide-y divide-slate-100"
>
  {#each lessons as lesson (lesson.id)}
    {@const assignedThemes = resolveThemes(lesson.themeIds)}
    {@const inBundle = bundleIdSet.has(lesson.id)}
    <li
      class="group relative flex w-full items-center gap-4 px-4 py-3 text-left hover:bg-slate-50/90 focus-within:bg-slate-50/70"
    >
      <!-- Compact cover thumbnail or placeholder -->
      <div
        class="flex h-10 w-14 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-slate-200/80 bg-slate-50 text-slate-300"
      >
        {#if lesson.coverAsset && !lesson.coverAsset.isMissing}
          <AssetThumbnail
            asset={lesson.coverAsset}
            {resolveAssetUrl}
            variant="cover"
            maxWidth={160}
          />
        {:else}
          <BookOpen class="h-4 w-4" />
        {/if}
      </div>

      <!-- Title (stretched main row button) & Tag pills (siblings at z-10) -->
      <div class="min-w-0 flex-1">
        <button
          type="button"
          aria-label="Open {lesson.title}"
          onclick={() => onOpenLesson(lesson.id)}
          class="block max-w-full cursor-pointer truncate rounded text-left text-sm font-semibold text-slate-900 after:absolute after:inset-0 group-hover:text-slate-950 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1"
        >
          {lesson.title}
        </button>
        {#if lesson.tags.length > 0}
          <div class="mt-1 flex flex-wrap items-center gap-1">
            {#each lesson.tags as tag (tag.id)}
              <TagPill
                name={tag.name}
                active={activeTagId === tag.id}
                onclick={() => onSelectTag(tag.id)}
                class="relative z-10"
              />
            {/each}
          </div>
        {/if}
      </div>

      <!-- Assigned Theme badges -->
      <div class="hidden flex-wrap items-center justify-end gap-1.5 sm:flex">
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

      <!-- Quick one-click Bundle toggle (sibling at z-10) -->
      {#if lesson.reflectionCount > 0}
        <span
          data-testid="lesson-reflection-count"
          title="{lesson.reflectionCount} {lesson.reflectionCount === 1 ? 'reflection' : 'reflections'}"
          class="hidden shrink-0 items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium tabular-nums text-slate-600 sm:inline-flex"
        >
          <MessageSquareText class="h-3 w-3 text-slate-400" aria-hidden="true" />
          <span>{lesson.reflectionCount}</span>
        </span>
      {/if}

      <button
        type="button"
        aria-label={inBundle
          ? `Remove ${lesson.title} from Bundle`
          : `Add ${lesson.title} to Bundle`}
        aria-pressed={inBundle}
        title={inBundle ? 'In Weekly Bundle (click to remove)' : 'Add to Weekly Bundle'}
        onclick={() => void onToggleLessonInBundle(lesson)}
        class="relative z-10 inline-flex shrink-0 items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1 {inBundle
          ? 'bg-emerald-700 text-white hover:bg-emerald-800'
          : 'border border-slate-200 bg-white text-slate-600 hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-700'}"
      >
        {#if inBundle}
          <Check class="h-3.5 w-3.5" />
          <span>In Bundle</span>
        {:else}
          <PackagePlus class="h-3.5 w-3.5" />
          <span>Bundle</span>
        {/if}
      </button>

      <!-- Updated date -->
      <div class="w-16 shrink-0 text-right text-xs tabular-nums text-slate-600">
        {formatDate(lesson.updatedAt)}
      </div>

      <ChevronRight class="h-4 w-4 shrink-0 text-slate-300 transition group-hover:text-slate-500" />
    </li>
  {/each}
</ul>
