<script lang="ts">
  import {
    AlertCircle,
    ArrowLeft,
    Check,
    FileText,
    Package,
    PackagePlus,
    Paperclip,
    Printer,
    Trash2,
  } from 'lucide-svelte';
  import { useBundleQueue, useLessonEditor, useVaultStore } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import type { LessonDetail } from '$lib/types';
  import { getSectionHeading } from '$lib/utils/vaultScope';
  import { createSaveFeedback } from '$lib/utils/saveFeedback.svelte';
  import AutosaveTitle from './AutosaveTitle.svelte';
  import DeleteLessonDialog from './DeleteLessonDialog.svelte';
  import LessonAssetsZone from './LessonAssetsZone.svelte';
  import LessonPropsList from './LessonPropsList.svelte';
  import LessonReflectionsSection from './LessonReflectionsSection.svelte';
  import NotesEditor from './NotesEditor.svelte';
  import TagPicker from './TagPicker.svelte';
  import ThemePicker from './ThemePicker.svelte';

  interface Props {
    lesson: LessonDetail;
  }

  let { lesson }: Props = $props();

  const vaultStore = useVaultStore();
  const lessonEditor = useLessonEditor();
  const bundle = useBundleQueue();
  const shellModals = tryUseShellModals();

  let deleteDialogOpen = $state(false);
  let titleInputRef: AutosaveTitle | null = $state(null);
  let notesEditorRef: NotesEditor | null = $state(null);

  const backLabel = $derived(getSectionHeading(vaultStore.navSelection, vaultStore.activeTheme));
  const isInBundle = $derived(bundle.lessonIds.includes(lesson.id));
  const saveFeedback = createSaveFeedback({
    getEntityId: () => lesson.id,
    getIsSaving: () => lessonEditor.isSaving,
    getError: () => lessonEditor.saveError,
  });

  async function handleSaveTitle(lessonId: string, nextTitle: string): Promise<string | null> {
    const updated = await lessonEditor.update({ id: lessonId, title: nextTitle });
    return updated?.title ?? null;
  }

  async function handleSaveNotes(lessonId: string, aimsMarkdown: string) {
    await lessonEditor.update({ id: lessonId, aimsMarkdown });
  }

  function handleBack() {
    titleInputRef?.flush();
    notesEditorRef?.flush();
    lessonEditor.close();
  }

  async function handleConfirmDelete() {
    titleInputRef?.cancelPending();
    notesEditorRef?.cancelPending();
    const deleted = await lessonEditor.delete(lesson.id);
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
      class="inline-flex min-w-0 items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-200/70 hover:text-slate-900"
    >
      <ArrowLeft class="h-3.5 w-3.5 shrink-0" />
      <span class="min-w-0 truncate">Back to {backLabel}</span>
    </button>

    <div class="flex items-center gap-2.5">
      <span role="status" aria-live="polite" class="inline-flex items-center gap-1 text-xs">
        {#if lessonEditor.isSaving}
          <span class="text-slate-600">Saving…</span>
        {:else if saveFeedback.showSaved}
          <Check class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
          <span class="font-medium text-emerald-700">Saved</span>
        {/if}
      </span>
      <button
        type="button"
        data-testid="print-lesson-btn"
        aria-label="Print {lesson.title}"
        onclick={() => shellModals?.openPrintBatch({ kind: 'lesson', lessonId: lesson.id })}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 hover:text-slate-900"
      >
        <Printer class="h-3.5 w-3.5" />
        <span>Print</span>
      </button>
      <button
        type="button"
        aria-label={isInBundle
          ? `Remove ${lesson.title} from Bundle`
          : `Add ${lesson.title} to Bundle`}
        aria-pressed={isInBundle}
        onclick={() => void bundle.toggleLesson(lesson)}
        class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-semibold transition {isInBundle
          ? 'bg-emerald-700 text-white shadow-xs hover:bg-emerald-800'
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

  {#if lessonEditor.saveError}
    <div
      role="alert"
      class="flex items-center justify-between gap-3 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-800"
    >
      <div class="flex items-center gap-2">
        <AlertCircle class="h-4 w-4 shrink-0 text-amber-600" />
        <span>Save failed: {lessonEditor.saveError}</span>
      </div>
      <div class="flex shrink-0 items-center gap-2">
        <button
          type="button"
          onclick={() => void lessonEditor.retryLastSave()}
          class="rounded-md border border-amber-300 bg-white px-2 py-0.5 font-semibold text-amber-800 transition hover:bg-amber-100"
        >
          Retry
        </button>
        <button
          type="button"
          onclick={() => lessonEditor.clearSaveError()}
          class="font-medium text-amber-700 hover:text-amber-900"
        >
          Dismiss
        </button>
      </div>
    </div>
  {/if}

  <!-- Main Lesson sheet -->
  <div class="rounded-2xl border border-slate-200/90 bg-white p-6 shadow-xs sm:p-8">
    <!-- Inline editable title -->
    <div>
      <AutosaveTitle
        bind:this={titleInputRef}
        documentId={lesson.id}
        title={lesson.title}
        ariaLabel="Lesson title"
        placeholder="Untitled Lesson"
        onSave={handleSaveTitle}
        class="w-full rounded-md border-0 bg-transparent p-0 text-2xl font-bold tracking-tight text-slate-900 placeholder:text-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
      />
    </div>

    <!-- M:N Theme assignment chips + picker & freeform Tags picker -->
    <div class="mt-4 space-y-3 border-b border-slate-100 pb-5">
      <ThemePicker
        themes={vaultStore.themes}
        selectedThemeIds={lessonEditor.selectedThemeIds(lesson)}
        resetKey={lesson.id}
        onChange={async (nextThemeIds) => {
          await lessonEditor.setThemes(lesson.id, nextThemeIds);
        }}
      />

      <TagPicker
        selectedTags={lesson.tags}
        allTags={vaultStore.tags}
        onAddTag={async (name) => {
          await lessonEditor.attachTag(lesson.id, name);
        }}
        onRemoveTag={async (tagId) => {
          await lessonEditor.detachTag(lesson.id, tagId);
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
        <NotesEditor
          bind:this={notesEditorRef}
          documentId={lesson.id}
          markdown={lesson.aimsMarkdown}
          ariaLabel="Learning Aims & Notes"
          testId="lesson-notes-editor"
          placeholder="Write learning aims, activity steps, and teaching notes… (Markdown shortcuts supported)"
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
          onAddProp={(lessonId, label) => lessonEditor.addProp(lessonId, label)}
          onUpdateProp={(id, label) => lessonEditor.updateProp(id, label)}
          onReorderProps={(lessonId, orderedIds) => lessonEditor.reorderProps(lessonId, orderedIds)}
          onDeleteProp={(id) => lessonEditor.deleteProp(id)}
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
            {#if lesson.assets.length + lesson.assetGroups.length > 0}
              <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium tabular-nums text-slate-500">
                {lesson.assets.length + lesson.assetGroups.length}
              </span>
            {/if}
          </div>
        </div>
        <LessonAssetsZone {lesson} />
      </section>

      <!-- Lesson Reflections (ADR-0021: dated post-teaching notes, excluded from Bundles & search) -->
      <LessonReflectionsSection lessonId={lesson.id} reflectionCount={lesson.reflectionCount} />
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
