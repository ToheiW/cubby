<script lang="ts">
  import { BookOpen, ChevronRight } from 'lucide-svelte';
  import type { LessonSummary, Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    lessons: LessonSummary[];
    themes: Theme[];
    onOpenLesson: (id: string) => void;
  }

  let { lessons, themes, onOpenLesson }: Props = $props();

  const themeById = $derived(new Map(themes.map((theme) => [theme.id, theme])));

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

<div
  data-testid="lesson-list"
  class="overflow-hidden rounded-xl border border-slate-200/90 bg-white shadow-xs divide-y divide-slate-100"
>
  {#each lessons as lesson (lesson.id)}
    {@const assignedThemes = resolveThemes(lesson.themeIds)}
    <button
      type="button"
      onclick={() => onOpenLesson(lesson.id)}
      class="group flex w-full items-center gap-4 px-4 py-3 text-left transition hover:bg-slate-50/90 focus:bg-slate-50 focus:outline-none"
    >
      <!-- Compact cover placeholder -->
      <div
        class="flex h-10 w-14 shrink-0 items-center justify-center rounded-lg border border-slate-200/80 bg-slate-50 text-slate-300"
      >
        <BookOpen class="h-4 w-4" />
      </div>

      <!-- Title -->
      <div class="min-w-0 flex-1">
        <div class="truncate text-sm font-semibold text-slate-900 group-hover:text-slate-950">
          {lesson.title}
        </div>
      </div>

      <!-- Assigned Theme pills -->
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

      <!-- Updated date -->
      <div class="w-16 shrink-0 text-right text-xs text-slate-400">
        {formatDate(lesson.updatedAt)}
      </div>

      <ChevronRight class="h-4 w-4 shrink-0 text-slate-300 transition group-hover:text-slate-500" />
    </button>
  {/each}
</div>
