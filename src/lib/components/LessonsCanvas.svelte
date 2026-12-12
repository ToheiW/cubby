<script lang="ts">
  import { BookOpen, Layers, Plus, Search, X } from 'lucide-svelte';
  import { useBundleQueue, useLessonEditor, useVaultStore } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import {
    getActiveScopeLabel,
    getSectionHeading,
    isLessonScopedFilter,
  } from '$lib/utils/vaultScope';
  import LessonGrid from './LessonGrid.svelte';
  import LessonList from './LessonList.svelte';

  const vaultStore = useVaultStore();
  const lessonEditor = useLessonEditor();
  const bundle = useBundleQueue();
  const shellModals = useShellModals();

  const sectionHeading = $derived(
    getSectionHeading(vaultStore.navSelection, vaultStore.activeTheme)
  );
  const trimmedSearch = $derived(vaultStore.searchQuery.trim());
  const hasActiveSearch = $derived(trimmedSearch.length > 0);
  const isScopedFilter = $derived(
    isLessonScopedFilter(vaultStore.navSelection, vaultStore.activeTag)
  );
  const activeScopeLabel = $derived(getActiveScopeLabel(vaultStore, 'lessons'));
</script>

{#if vaultStore.lessons.length > 0}
  {#if vaultStore.viewMode === 'grid'}
    <LessonGrid
      lessons={vaultStore.lessons}
      themes={vaultStore.themes}
      resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
      bundleLessonIds={bundle.lessonIds}
      activeTagId={vaultStore.activeTag?.id ?? null}
      onOpenLesson={(id) => void lessonEditor.open(id)}
      onSelectTag={(tagId) => void vaultStore.selectTagFilter(tagId)}
      onToggleLessonInBundle={(lesson) => bundle.toggleLesson(lesson)}
    />
  {:else}
    <LessonList
      lessons={vaultStore.lessons}
      themes={vaultStore.themes}
      resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
      bundleLessonIds={bundle.lessonIds}
      activeTagId={vaultStore.activeTag?.id ?? null}
      onOpenLesson={(id) => void lessonEditor.open(id)}
      onSelectTag={(tagId) => void vaultStore.selectTagFilter(tagId)}
      onToggleLessonInBundle={(lesson) => bundle.toggleLesson(lesson)}
    />
  {/if}
{:else}
  <!-- Clean empty state canvas -->
  <div class="flex h-full min-h-[360px] flex-col items-center justify-center p-4">
    <div class="max-w-md text-center">
      <div
        class="mx-auto mb-4 flex h-14 w-14 items-center justify-center rounded-2xl bg-white text-slate-400 shadow-sm ring-1 ring-slate-200"
      >
        {#if hasActiveSearch}
          <Search class="h-7 w-7" />
        {:else}
          <BookOpen class="h-7 w-7" />
        {/if}
      </div>
      {#if hasActiveSearch && isScopedFilter}
        <h2 class="text-lg font-semibold text-slate-900">
          No matching Lessons in {activeScopeLabel}
        </h2>
        <p class="mt-1.5 text-sm text-slate-500">
          No Lessons matching "{trimmedSearch}" were found in {activeScopeLabel}. Try broadening
          your search across All Lessons.
        </p>
      {:else if hasActiveSearch}
        <h2 class="text-lg font-semibold text-slate-900">No matching Lessons in your Vault</h2>
        <p class="mt-1.5 text-sm text-slate-500">
          No Lessons matching "{trimmedSearch}" were found across titles, notes, Props, Tags, or
          Assets.
        </p>
      {:else if vaultStore.activeTag}
        <h2 class="text-lg font-semibold text-slate-900">
          No Lessons tagged with #{vaultStore.activeTag.name}
        </h2>
        <p class="mt-1.5 text-sm text-slate-500">
          There are no matching Lessons in {sectionHeading} with this Tag.
        </p>
      {:else if (vaultStore.activeVault?.lessonCount ?? 0) === 0 && vaultStore.navSelection.kind === 'all'}
        <h2 class="text-lg font-semibold text-slate-900">Your Vault is empty</h2>
        <p class="mt-1.5 text-sm text-slate-500">
          This Vault is stored locally in <span class="font-medium text-slate-700"
            >{vaultStore.activeVault?.name ?? ''}</span
          >. Create your first Theme and Lesson to start organizing teaching notes, Props, and
          Assets.
        </p>
      {:else if vaultStore.navSelection.kind === 'unassigned'}
        <h2 class="text-lg font-semibold text-slate-900">Nothing here yet</h2>
        <p class="mt-1.5 text-sm text-slate-500">
          Every Lesson is currently organized under a Theme, or create a quick draft Lesson here.
        </p>
      {:else}
        <h2 class="text-lg font-semibold text-slate-900">No Lessons in {sectionHeading} yet</h2>
        <p class="mt-1.5 text-sm text-slate-500">
          Create a new Lesson to automatically link it to {sectionHeading}.
        </p>
      {/if}

      <div class="mt-5 flex flex-wrap items-center justify-center gap-2.5">
        {#if hasActiveSearch}
          {#if isScopedFilter}
            <button
              type="button"
              onclick={() => void vaultStore.searchAllLessons()}
              class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-slate-800"
            >
              <Layers class="h-3.5 w-3.5" />
              Search All Lessons
            </button>
          {/if}
          <button
            type="button"
            onclick={() => void vaultStore.clearSearch()}
            class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
          >
            <X class="h-3.5 w-3.5" />
            Clear Search
          </button>
        {:else if vaultStore.activeTag}
          <button
            type="button"
            onclick={() => void vaultStore.clearTagFilter()}
            class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
          >
            <X class="h-3.5 w-3.5" />
            Clear Tag Filter
          </button>
        {:else}
          {#if vaultStore.themes.length === 0}
            <button
              type="button"
              onclick={() => shellModals.openCreateTheme()}
              class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-4 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:bg-slate-50"
            >
              <Plus class="h-3.5 w-3.5" />
              Create First Theme
            </button>
          {/if}
          <button
            type="button"
            onclick={() => void lessonEditor.create()}
            class="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-slate-800"
          >
            <Plus class="h-3.5 w-3.5" />
            Create First Lesson
          </button>
        {/if}
      </div>
    </div>
  </div>
{/if}
