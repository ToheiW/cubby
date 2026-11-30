<script lang="ts">
  import {
    AlertCircle,
    ArrowLeft,
    Check,
    FileText,
    Package,
    PackagePlus,
    Paperclip,
    Plus,
    Trash2,
    X,
  } from 'lucide-svelte';
  import type {
    Asset,
    FileDropEvent,
    ImportAssetsResult,
    LessonDetail,
    ListAssetsOptions,
    NavSelection,
    PropItem,
    Tag,
    Theme,
    UpdateLessonInput,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import DeleteLessonDialog from './DeleteLessonDialog.svelte';
  import LessonAssetsZone from './LessonAssetsZone.svelte';
  import LessonNotesEditor from './LessonNotesEditor.svelte';
  import LessonPropsList from './LessonPropsList.svelte';
  import LessonTagPicker from './LessonTagPicker.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    lesson: LessonDetail;
    themes: Theme[];
    tags: Tag[];
    backLabel: string;
    isSaving: boolean;
    isImportingAssets: boolean;
    saveError: string | null;
    onBack: () => void;
    onUpdateLesson: (input: UpdateLessonInput) => Promise<LessonDetail | null>;
    onSetLessonThemes: (lessonId: string, themeIds: string[]) => Promise<LessonDetail | null>;
    onAttachTag: (lessonId: string, name: string) => Promise<LessonDetail | null>;
    onDetachTag: (lessonId: string, tagId: string) => Promise<LessonDetail | null>;
    onDeleteLesson: (id: string) => Promise<boolean>;
    onAddProp: (lessonId: string, label: string) => Promise<PropItem | null>;
    onUpdateProp: (id: string, label: string) => Promise<PropItem | null>;
    onReorderProps: (lessonId: string, orderedIds: string[]) => Promise<boolean>;
    onDeleteProp: (id: string) => Promise<boolean>;
    onPickAndImportAssets: (
      lessonId: string,
      moveOriginals?: boolean
    ) => Promise<ImportAssetsResult | null>;
    onImportAssets: (
      lessonId: string,
      sourcePaths: string[],
      moveOriginals?: boolean
    ) => Promise<ImportAssetsResult | null>;
    onListAssetsForPicker: (options: ListAssetsOptions) => Promise<Asset[]>;
    onListScopedAssetTagsForPicker: (filter: NavSelection) => Promise<Tag[]>;
    onLinkAssets: (lessonId: string, assetIds: string[]) => Promise<LessonDetail | null>;
    onOpenNewTextAssetForLesson: () => void;
    onInspectAsset: (asset: Asset) => void;
    onSetLessonCoverAsset: (lessonId: string, assetId: string | null) => Promise<LessonDetail | null>;
    onUnlinkAsset: (lessonId: string, assetId: string) => Promise<boolean>;
    onOpenAssetInDefaultApp: (assetId: string) => Promise<void>;
    onRevealAssetInFinder: (assetId: string) => Promise<void>;
    onSubscribeFileDrop: (handler: (event: FileDropEvent) => void) => Promise<() => void>;
    onIsCommandKeyPressed: () => Promise<boolean>;
    resolveAssetUrl: (relativePath: string) => string;
    isInBundle: boolean;
    onToggleInBundle: () => void | Promise<void>;
    onDismissSaveError: () => void;
  }

  let {
    lesson,
    themes,
    tags,
    backLabel,
    isSaving,
    isImportingAssets,
    saveError,
    onBack,
    onUpdateLesson,
    onSetLessonThemes,
    onAttachTag,
    onDetachTag,
    onDeleteLesson,
    onAddProp,
    onUpdateProp,
    onReorderProps,
    onDeleteProp,
    onPickAndImportAssets,
    onImportAssets,
    onListAssetsForPicker,
    onListScopedAssetTagsForPicker,
    onLinkAssets,
    onOpenNewTextAssetForLesson,
    onInspectAsset,
    onSetLessonCoverAsset,
    onUnlinkAsset,
    onOpenAssetInDefaultApp,
    onRevealAssetInFinder,
    onSubscribeFileDrop,
    onIsCommandKeyPressed,
    resolveAssetUrl,
    isInBundle,
    onToggleInBundle,
    onDismissSaveError,
  }: Props = $props();

  const TITLE_DEBOUNCE_MS = 350;

  let draftTitle = $state('');
  let lastSyncedLessonId = $state<string | null>(null);
  let lastPersistedTitle = $state('');
  let themePickerOpen = $state(false);
  let deleteDialogOpen = $state(false);
  let notesEditorRef: LessonNotesEditor | null = $state(null);
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingTitleLessonId: string | null = null;
  let pendingTitle: string | null = null;

  // Keep draftTitle synced whenever the user opens a different Lesson
  $effect(() => {
    if (lesson.id !== lastSyncedLessonId) {
      flushPendingTitle();
      lastSyncedLessonId = lesson.id;
      draftTitle = lesson.title;
      lastPersistedTitle = lesson.title;
      themePickerOpen = false;
    } else if (lesson.title !== lastPersistedTitle && pendingTitle === null) {
      draftTitle = lesson.title;
      lastPersistedTitle = lesson.title;
    }
  });

  // Flush any pending title edit on unmount (unless cancelled by explicit Lesson deletion)
  $effect(() => {
    return () => {
      flushPendingTitle();
    };
  });

  const assignedThemes = $derived.by(() => {
    const byId = new Map(themes.map((t) => [t.id, t]));
    return lesson.themeIds
      .map((id) => byId.get(id))
      .filter((t): t is Theme => t !== undefined);
  });

  function clearPendingTimer() {
    if (debounceTimer) {
      clearTimeout(debounceTimer);
      debounceTimer = null;
    }
  }

  function cancelPendingTitle() {
    clearPendingTimer();
    pendingTitleLessonId = null;
    pendingTitle = null;
  }

  function flushPendingTitle() {
    clearPendingTimer();
    if (pendingTitleLessonId === null || pendingTitle === null) {
      return;
    }
    const targetLessonId = pendingTitleLessonId;
    const targetTitle = pendingTitle;
    pendingTitleLessonId = null;
    pendingTitle = null;
    void persistTitle(targetLessonId, targetTitle);
  }

  async function persistTitle(lessonId: string, nextTitle: string) {
    if (
      lessonId === lastSyncedLessonId &&
      nextTitle.trim() === lastPersistedTitle.trim() &&
      nextTitle.trim().length > 0
    ) {
      return;
    }
    const updated = await onUpdateLesson({ id: lessonId, title: nextTitle });
    if (updated && updated.id === lastSyncedLessonId) {
      lastPersistedTitle = updated.title;
    }
  }

  function handleTitleInput(event: Event) {
    const value = (event.currentTarget as HTMLInputElement).value;
    draftTitle = value;
    pendingTitleLessonId = lesson.id;
    pendingTitle = value;
    clearPendingTimer();
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      flushPendingTitle();
    }, TITLE_DEBOUNCE_MS);
  }

  function handleTitleBlur() {
    flushPendingTitle();
  }

  async function toggleTheme(themeId: string) {
    const exists = lesson.themeIds.includes(themeId);
    const nextIds = exists
      ? lesson.themeIds.filter((id) => id !== themeId)
      : [...lesson.themeIds, themeId];
    await onSetLessonThemes(lesson.id, nextIds);
  }

  async function removeTheme(themeId: string) {
    const nextIds = lesson.themeIds.filter((id) => id !== themeId);
    await onSetLessonThemes(lesson.id, nextIds);
  }

  async function handleSaveNotes(lessonId: string, aimsMarkdown: string) {
    await onUpdateLesson({ id: lessonId, aimsMarkdown });
  }

  function handleBack() {
    flushPendingTitle();
    notesEditorRef?.flush();
    onBack();
  }

  async function handleConfirmDelete() {
    cancelPendingTitle();
    notesEditorRef?.cancelPending();
    const deleted = await onDeleteLesson(lesson.id);
    if (deleted) {
      deleteDialogOpen = false;
    }
  }
</script>

<div class="mx-auto flex w-full max-w-4xl flex-col gap-6">
  <!-- Detail toolbar -->
  <div class="flex items-center justify-between gap-3">
    <button
      type="button"
      onclick={handleBack}
      class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-200/70 hover:text-slate-900"
    >
      <ArrowLeft class="h-3.5 w-3.5" />
      <span>Back to {backLabel}</span>
    </button>

    <div class="flex items-center gap-2.5">
      {#if isSaving}
        <span role="status" class="text-xs text-slate-400">Saving…</span>
      {/if}
      <button
        type="button"
        aria-label={isInBundle
          ? `Remove ${lesson.title} from Bundle`
          : `Add ${lesson.title} to Bundle`}
        aria-pressed={isInBundle}
        onclick={() => void onToggleInBundle()}
        class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-semibold transition {isInBundle
          ? 'bg-emerald-500 text-white shadow-xs hover:bg-emerald-600'
          : 'border border-slate-200 bg-white text-slate-700 hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-700'}"
      >
        {#if isInBundle}
          <Check class="h-3.5 w-3.5" />
          <span>In Bundle</span>
        {:else}
          <PackagePlus class="h-3.5 w-3.5" />
          <span>Add to Bundle</span>
        {/if}
      </button>
      <button
        type="button"
        onclick={() => (deleteDialogOpen = true)}
        class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-500 transition hover:bg-rose-50 hover:text-rose-600"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>Delete Lesson</span>
      </button>
    </div>
  </div>

  {#if saveError}
    <div
      role="alert"
      class="flex items-center justify-between gap-3 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-800"
    >
      <div class="flex items-center gap-2">
        <AlertCircle class="h-4 w-4 shrink-0 text-amber-600" />
        <span>Save failed: {saveError}</span>
      </div>
      <button
        type="button"
        onclick={onDismissSaveError}
        class="font-medium text-amber-700 hover:text-amber-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  <!-- Main Lesson sheet -->
  <div class="rounded-2xl border border-slate-200/90 bg-white p-6 shadow-xs sm:p-8">
    <!-- Inline editable title -->
    <div>
      <input
        type="text"
        aria-label="Lesson title"
        value={draftTitle}
        oninput={handleTitleInput}
        onblur={handleTitleBlur}
        placeholder="Untitled Lesson"
        class="w-full border-0 bg-transparent p-0 text-2xl font-bold tracking-tight text-slate-900 placeholder:text-slate-300 focus:outline-none focus:ring-0"
      />
    </div>

    <!-- M:N Theme assignment chips + picker & freeform Tags picker -->
    <div class="mt-4 space-y-3 border-b border-slate-100 pb-5">
      <div class="flex flex-wrap items-center gap-2">
        <span class="text-xs font-medium text-slate-400">Themes:</span>

        {#each assignedThemes as theme (theme.id)}
          {@const colorOption = getThemeColorOption(theme.color)}
          <span
            class="inline-flex items-center gap-1.5 rounded-full py-1 pl-2.5 pr-1.5 text-xs font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
          >
            <ThemeIcon icon={theme.icon} class="h-3.5 w-3.5 shrink-0" />
            <span>{theme.name}</span>
            <button
              type="button"
              aria-label="Remove Theme {theme.name}"
              onclick={() => void removeTheme(theme.id)}
              class="rounded-full p-0.5 transition hover:bg-black/10"
            >
              <X class="h-3 w-3" />
            </button>
          </span>
        {/each}

        <!-- Add Theme dropdown -->
        <div class="relative">
          <button
            type="button"
            aria-haspopup="menu"
            aria-expanded={themePickerOpen}
            onclick={() => (themePickerOpen = !themePickerOpen)}
            class="inline-flex items-center gap-1 rounded-full border border-dashed border-slate-300 px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-900"
          >
            <Plus class="h-3 w-3" />
            <span>Add Theme</span>
          </button>

          {#if themePickerOpen}
            <div
              role="menu"
              aria-label="Assign Themes"
              class="absolute left-0 top-full z-20 mt-1.5 w-56 rounded-xl border border-slate-200 bg-white p-1.5 shadow-lg"
            >
              {#if themes.length === 0}
                <p class="px-2.5 py-2 text-xs text-slate-400">
                  No Themes yet. Create one in the sidebar.
                </p>
              {:else}
                {#each themes as theme (theme.id)}
                  {@const isSelected = lesson.themeIds.includes(theme.id)}
                  {@const colorOption = getThemeColorOption(theme.color)}
                  <button
                    type="button"
                    role="menuitemcheckbox"
                    aria-checked={isSelected}
                    onclick={() => void toggleTheme(theme.id)}
                    class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium transition hover:bg-slate-100"
                  >
                    <span class="flex min-w-0 items-center gap-2">
                      <ThemeIcon icon={theme.icon} class="h-3.5 w-3.5 shrink-0 {colorOption.iconClass}" />
                      <span class="truncate text-slate-800">{theme.name}</span>
                    </span>
                    {#if isSelected}
                      <Check class="h-3.5 w-3.5 shrink-0 text-emerald-600" />
                    {/if}
                  </button>
                {/each}
              {/if}
            </div>
          {/if}
        </div>
      </div>

      <LessonTagPicker
        attachedTags={lesson.tags}
        allTags={tags}
        onAttachTag={async (name) => {
          await onAttachTag(lesson.id, name);
        }}
        onDetachTag={async (tagId) => {
          await onDetachTag(lesson.id, tagId);
        }}
      />
    </div>

    <!-- Placeholder regions cleanly structured for Tickets 04, 05, 06, 07 -->
    <div class="mt-6 space-y-8">
      <!-- Learning Aims & Notes (TipTap WYSIWYG Markdown editor) -->
      <section aria-labelledby="section-aims-heading" data-slot="lesson-aims">
        <div class="mb-2.5 flex items-center gap-2">
          <FileText class="h-4 w-4 text-slate-400" />
          <h2 id="section-aims-heading" class="text-xs font-semibold uppercase tracking-wider text-slate-500">
            Learning Aims &amp; Notes
          </h2>
        </div>
        <LessonNotesEditor
          bind:this={notesEditorRef}
          lessonId={lesson.id}
          markdown={lesson.aimsMarkdown}
          onSave={handleSaveNotes}
        />
      </section>

      <!-- Physical Props (Ticket 05: stateless Props list — no persistent checkboxes) -->
      <section aria-labelledby="section-props-heading" data-slot="lesson-props">
        <div class="mb-2.5 flex items-center gap-2">
          <Package class="h-4 w-4 text-slate-400" />
          <h2 id="section-props-heading" class="text-xs font-semibold uppercase tracking-wider text-slate-500">
            Physical Props
          </h2>
        </div>
        <LessonPropsList
          lessonId={lesson.id}
          propsList={lesson.props}
          {onAddProp}
          {onUpdateProp}
          {onReorderProps}
          {onDeleteProp}
        />
      </section>

      <!-- Assets (Ticket 07: Drag & Drop Asset Zone + tiles) -->
      <section aria-labelledby="section-assets-heading" data-slot="lesson-assets">
        <div class="mb-2.5 flex items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Paperclip class="h-4 w-4 text-slate-400" />
            <h2 id="section-assets-heading" class="text-xs font-semibold uppercase tracking-wider text-slate-500">
              Assets
            </h2>
            {#if lesson.assets.length > 0}
              <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500">
                {lesson.assets.length}
              </span>
            {/if}
          </div>
        </div>
        <LessonAssetsZone
          lessonId={lesson.id}
          lessonThemeIds={lesson.themeIds}
          {themes}
          assets={lesson.assets}
          coverAssetId={lesson.coverAsset?.id ?? null}
          isImporting={isImportingAssets}
          {resolveAssetUrl}
          {onPickAndImportAssets}
          {onImportAssets}
          {onListAssetsForPicker}
          {onListScopedAssetTagsForPicker}
          {onLinkAssets}
          onOpenNewTextAsset={onOpenNewTextAssetForLesson}
          {onInspectAsset}
          onSetCoverAsset={onSetLessonCoverAsset}
          {onUnlinkAsset}
          {onOpenAssetInDefaultApp}
          {onRevealAssetInFinder}
          {onSubscribeFileDrop}
          {onIsCommandKeyPressed}
        />
      </section>
    </div>
  </div>
</div>

{#if deleteDialogOpen}
  <DeleteLessonDialog
    lessonTitle={lesson.title}
    onConfirm={handleConfirmDelete}
    onClose={() => (deleteDialogOpen = false)}
  />
{/if}
