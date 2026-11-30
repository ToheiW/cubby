<script lang="ts">
  import { BookOpen, Check, ChevronRight, Hash, PackagePlus } from 'lucide-svelte';
  import type { LessonSummary, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    lessons: LessonSummary[];
    themes: Theme[];
    activeTagId: string | null;
    bundleLessonIds: string[];
    onOpenLesson: (id: string) => void;
    onSelectTag: (tagId: string) => void;
    onToggleLessonInBundle: (lesson: LessonSummary) => void | Promise<void>;
  }

  let {
    lessons,
    themes,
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

  function handleRowKeydown(event: KeyboardEvent, lessonId: string) {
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
  data-testid="lesson-list"
  class="overflow-hidden rounded-xl border border-slate-200/90 bg-white shadow-xs divide-y divide-slate-100"
>
  {#each lessons as lesson (lesson.id)}
    {@const assignedThemes = resolveThemes(lesson.themeIds)}
    {@const inBundle = bundleIdSet.has(lesson.id)}
    <div
      role="button"
      tabindex="0"
      onclick={() => onOpenLesson(lesson.id)}
      onkeydown={(e) => handleRowKeydown(e, lesson.id)}
      class="group flex w-full cursor-pointer items-center gap-4 px-4 py-3 text-left transition hover:bg-slate-50/90 focus:bg-slate-50 focus:outline-none"
    >
      <!-- Compact cover placeholder -->
      <div
        class="flex h-10 w-14 shrink-0 items-center justify-center rounded-lg border border-slate-200/80 bg-slate-50 text-slate-300"
      >
        <BookOpen class="h-4 w-4" />
      </div>

      <!-- Title & Tag pills -->
      <div class="min-w-0 flex-1">
        <div class="truncate text-sm font-semibold text-slate-900 group-hover:text-slate-950">
          {lesson.title}
        </div>
        {#if lesson.tags.length > 0}
          <div class="mt-1 flex flex-wrap items-center gap-1">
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

      <!-- Assigned Theme badges -->
      <div class="hidden flex-wrap items-center justify-end gap-1.5 sm:flex">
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
        class="inline-flex shrink-0 items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-semibold transition {inBundle
          ? 'bg-emerald-500 text-white hover:bg-emerald-600'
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
      <div class="w-16 shrink-0 text-right text-xs text-slate-400">
        {formatDate(lesson.updatedAt)}
      </div>

      <ChevronRight class="h-4 w-4 shrink-0 text-slate-300 transition group-hover:text-slate-500" />
    </div>
  {/each}
</div>
