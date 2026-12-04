<script lang="ts">
  import { BookOpen, Check, Hash, PackagePlus } from 'lucide-svelte';
  import type { LessonSummary, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import AssetThumbnail from './AssetThumbnail.svelte';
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

  function handleCardKeydown(event: KeyboardEvent, lessonId: string) {
    if (event.target !== event.currentTarget) {
      return;
    }
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      onOpenLesson(lessonId);
    }
  }
</script>

<div
  data-testid="lesson-grid"
  class="grid grid-cols-1 gap-5 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4"
>
  {#each lessons as lesson (lesson.id)}
    {@const assignedThemes = resolveThemes(lesson.themeIds)}
    {@const inBundle = bundleIdSet.has(lesson.id)}
    <div
      role="button"
      tabindex="0"
      onclick={() => onOpenLesson(lesson.id)}
      onkeydown={(e) => handleCardKeydown(e, lesson.id)}
      class="grid-card-virtual group flex cursor-pointer flex-col overflow-hidden rounded-xl border border-slate-200/90 bg-white text-left shadow-xs transition duration-150 hover:-translate-y-0.5 hover:border-slate-300 hover:shadow-md focus:outline-none focus:ring-2 focus:ring-emerald-500/40"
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
            class="flex h-11 w-11 items-center justify-center rounded-xl bg-white/80 text-slate-300 shadow-xs ring-1 ring-slate-200/70 transition group-hover:scale-105 group-hover:text-slate-400"
          >
            <BookOpen class="h-5 w-5" />
          </div>
        {/if}

        <!-- Quick one-click Bundle toggle -->
        <button
          type="button"
          aria-label={inBundle
            ? `Remove ${lesson.title} from Bundle`
            : `Add ${lesson.title} to Bundle`}
          aria-pressed={inBundle}
          title={inBundle ? 'In Weekly Bundle (click to remove)' : 'Add to Weekly Bundle'}
          onclick={(e) => {
            e.stopPropagation();
            void onToggleLessonInBundle(lesson);
          }}
          class="absolute right-2.5 top-2.5 inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-semibold shadow-sm transition {inBundle
            ? 'bg-emerald-500 text-white hover:bg-emerald-600'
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
      </div>

      <!-- Card body -->
      <div class="flex flex-1 flex-col justify-between gap-3 p-4">
        <h3 class="line-clamp-2 text-sm font-semibold leading-snug text-slate-900 group-hover:text-slate-950">
          {lesson.title}
        </h3>

        <div class="space-y-2">
          <!-- Theme badges -->
          <div class="flex flex-wrap items-center gap-1.5">
            {#if assignedThemes.length === 0}
              <span
                class="inline-flex items-center rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500"
              >
                Unassigned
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

          <!-- Tag pills (distinct bordered amber pills, clickable to filter) -->
          {#if lesson.tags.length > 0}
            <div class="flex flex-wrap items-center gap-1.5">
              {#each lesson.tags as tag (tag.id)}
                {@const isActive = activeTagId === tag.id}
                <button
                  type="button"
                  aria-label="Filter by Tag {tag.name}"
                  aria-pressed={isActive}
                  onclick={(e) => {
                    e.stopPropagation();
                    onSelectTag(tag.id);
                  }}
                  class="inline-flex items-center gap-0.5 rounded-md border px-1.5 py-0.5 text-[11px] font-medium transition {isActive
                    ? 'border-amber-400 bg-amber-100 text-amber-900 ring-1 ring-amber-400/50'
                    : 'border-amber-200/90 bg-amber-50/80 text-amber-800 hover:border-amber-300 hover:bg-amber-100'}"
                >
                  <Hash class="h-2.5 w-2.5 shrink-0 text-amber-500" />
                  <span class="max-w-[130px] truncate">{tag.name}</span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      </div>
    </div>
  {/each}
</div>
