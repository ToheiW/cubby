<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { MessageSquarePlus, MessageSquareText, Pencil, Trash2 } from 'lucide-svelte';
  import { useClassroomStore, useLessonEditor, useVaultStore } from '$lib/context/appContext';
  import type { LessonReflection } from '$lib/types';
  import { formatError } from '$lib/store/storeUtils';
  import {
    formatShortIsoDate,
    getLessonReflectionSignalMeta,
    getTodayIsoDate,
  } from '$lib/utils/lessonReflections';
  import LessonReflectionComposer, {
    type LessonReflectionDraft,
  } from './LessonReflectionComposer.svelte';

  interface Props {
    lessonId: string;
    reflectionCount: number;
  }

  let { lessonId, reflectionCount }: Props = $props();

  const vaultStore = useVaultStore();
  const lessonEditor = useLessonEditor();
  const classroom = useClassroomStore();

  type ComposerMode =
    | { kind: 'none' }
    | { kind: 'add'; sessionKey: number }
    | { kind: 'edit'; reflectionId: string; sessionKey: number };

  let reflections = $state<LessonReflection[]>([]);
  let isLoading = $state(false);
  let loadError = $state<string | null>(null);
  let mode = $state<ComposerMode>({ kind: 'none' });
  let isSaving = $state(false);
  let formError = $state<string | null>(null);
  let confirmingDeleteId = $state<string | null>(null);
  let isDeletingId = $state<string | null>(null);
  let sessionCounter = 0;
  let loadSeq = 0;
  let destroyed = false;
  let lastLessonId = $state(untrack(() => lessonId));

  onDestroy(() => {
    destroyed = true;
    loadSeq += 1;
  });

  const classById = $derived(new Map(classroom.classes.map((c) => [c.id, c])));
  const displayedCount = $derived(Math.max(reflectionCount, reflections.length));

  async function ensureClassesLoaded() {
    if (!classroom.hasLoaded && !classroom.isLoading) {
      await classroom.loadWorkspace();
    }
  }

  async function fetchReflections(targetLessonId: string, generation: number) {
    const seq = ++loadSeq;
    isLoading = true;
    loadError = null;
    try {
      const items = await lessonEditor.listReflections({ lessonId: targetLessonId });
      if (
        destroyed ||
        seq !== loadSeq ||
        generation !== vaultStore.vaultGeneration ||
        lastLessonId !== targetLessonId
      ) {
        return;
      }
      reflections = items;
    } catch (err) {
      if (
        !destroyed &&
        seq === loadSeq &&
        generation === vaultStore.vaultGeneration &&
        lastLessonId === targetLessonId
      ) {
        loadError = formatError(err);
      }
    } finally {
      if (!destroyed && seq === loadSeq) {
        isLoading = false;
      }
    }
  }

  $effect(() => {
    const currentLessonId = lessonId;
    const generation = vaultStore.vaultGeneration;
    // Also re-fetch when snapshot count changes externally while preserving active composer drafts.
    const _count = reflectionCount;
    if (currentLessonId !== lastLessonId) {
      lastLessonId = currentLessonId;
      mode = { kind: 'none' };
      formError = null;
      confirmingDeleteId = null;
      reflections = [];
    }
    void ensureClassesLoaded();
    void fetchReflections(currentLessonId, generation);
    void _count;
  });

  function openAddComposer() {
    formError = null;
    confirmingDeleteId = null;
    mode = { kind: 'add', sessionKey: ++sessionCounter };
  }

  function openEditComposer(reflection: LessonReflection) {
    formError = null;
    confirmingDeleteId = null;
    mode = { kind: 'edit', reflectionId: reflection.id, sessionKey: ++sessionCounter };
  }

  function closeComposer() {
    formError = null;
    mode = { kind: 'none' };
  }

  async function handleCreate(draft: LessonReflectionDraft) {
    const originLessonId = lessonId;
    const originGen = vaultStore.vaultGeneration;
    isSaving = true;
    formError = null;
    try {
      const created = await lessonEditor.createReflection({
        lessonId: originLessonId,
        classId: draft.classId,
        taughtOn: draft.taughtOn,
        signals: draft.signals,
        notes: draft.notes,
      });
      if (destroyed || originGen !== vaultStore.vaultGeneration || lastLessonId !== originLessonId) {
        return;
      }
      if (created) {
        mode = { kind: 'none' };
        await fetchReflections(originLessonId, originGen);
      }
    } catch (err) {
      if (!destroyed && originGen === vaultStore.vaultGeneration && lastLessonId === originLessonId) {
        formError = formatError(err);
      }
    } finally {
      if (!destroyed) {
        isSaving = false;
      }
    }
  }

  async function handleUpdate(reflection: LessonReflection, draft: LessonReflectionDraft) {
    const originLessonId = lessonId;
    const originGen = vaultStore.vaultGeneration;
    isSaving = true;
    formError = null;
    try {
      const updated = await lessonEditor.updateReflection({
        id: reflection.id,
        classId: draft.classId,
        clearClassId: draft.classId === null,
        taughtOn: draft.taughtOn,
        signals: draft.signals,
        notes: draft.notes,
      });
      if (destroyed || originGen !== vaultStore.vaultGeneration || lastLessonId !== originLessonId) {
        return;
      }
      if (updated) {
        mode = { kind: 'none' };
        await fetchReflections(originLessonId, originGen);
      }
    } catch (err) {
      if (!destroyed && originGen === vaultStore.vaultGeneration && lastLessonId === originLessonId) {
        formError = formatError(err);
      }
    } finally {
      if (!destroyed) {
        isSaving = false;
      }
    }
  }

  async function handleConfirmDelete(reflectionId: string) {
    const originLessonId = lessonId;
    const originGen = vaultStore.vaultGeneration;
    isDeletingId = reflectionId;
    loadError = null;
    try {
      await lessonEditor.deleteReflection(reflectionId);
      if (destroyed || originGen !== vaultStore.vaultGeneration || lastLessonId !== originLessonId) {
        return;
      }
      confirmingDeleteId = null;
      await fetchReflections(originLessonId, originGen);
    } catch (err) {
      if (!destroyed && originGen === vaultStore.vaultGeneration && lastLessonId === originLessonId) {
        loadError = formatError(err);
      }
    } finally {
      if (!destroyed) {
        isDeletingId = null;
      }
    }
  }
</script>

<section
  aria-labelledby="section-reflections-heading"
  data-slot="lesson-reflections"
  data-testid="lesson-reflections-section"
>
  <div class="mb-2.5 flex items-center justify-between gap-2">
    <div class="flex items-center gap-2">
      <MessageSquareText class="h-4 w-4 text-slate-400" aria-hidden="true" />
      <h2
        id="section-reflections-heading"
        class="text-xs font-semibold uppercase tracking-wider text-slate-500"
      >
        Reflections
      </h2>
      {#if displayedCount > 0}
        <span
          data-testid="lesson-reflections-count-badge"
          class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium tabular-nums text-slate-600"
        >
          {displayedCount}
        </span>
      {/if}
    </div>

    {#if mode.kind !== 'add'}
      <button
        type="button"
        data-testid="add-reflection-btn"
        onclick={openAddComposer}
        class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 transition hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <MessageSquarePlus class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Add reflection</span>
      </button>
    {/if}
  </div>

  <div class="space-y-2.5">
    {#if mode.kind === 'add'}
      {#key mode.sessionKey}
        <LessonReflectionComposer
          initialTaughtOn={getTodayIsoDate()}
          initialClassId={classroom.activeClass?.id ?? null}
          classes={classroom.classes}
          submitLabel="Save Reflection"
          {isSaving}
          externalError={formError}
          autoFocus={true}
          testId="lesson-reflection-add-composer"
          onSubmit={handleCreate}
          onCancel={closeComposer}
        />
      {/key}
    {/if}

    {#if loadError}
      <div
        role="alert"
        class="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
      >
        {loadError}
      </div>
    {/if}

    {#if isLoading && reflections.length === 0}
      <p class="text-xs text-slate-500">Loading reflections…</p>
    {:else if reflections.length === 0 && mode.kind !== 'add'}
      <p class="rounded-xl border border-dashed border-slate-200 bg-slate-50/50 px-3.5 py-3 text-xs text-slate-500">
        No reflections yet. Add a quick note after teaching to capture what worked and what to tweak.
      </p>
    {:else if reflections.length > 0}
      <ul data-testid="lesson-reflections-list" class="space-y-2">
        {#each reflections as reflection (reflection.id)}
          {@const linkedClass = reflection.classId ? classById.get(reflection.classId) : null}
          <li
            data-testid="lesson-reflection-item"
            data-reflection-id={reflection.id}
            class="rounded-xl border border-slate-200/90 bg-white px-3.5 py-2.5"
          >
            {#if mode.kind === 'edit' && mode.reflectionId === reflection.id}
              {#key mode.sessionKey}
                <LessonReflectionComposer
                  initialTaughtOn={reflection.taughtOn}
                  initialClassId={reflection.classId}
                  initialSignals={reflection.signals}
                  initialNotes={reflection.notes}
                  classes={classroom.classes}
                  submitLabel="Save Changes"
                  {isSaving}
                  externalError={formError}
                  autoFocus={true}
                  testId="lesson-reflection-edit-composer"
                  onSubmit={(draft) => handleUpdate(reflection, draft)}
                  onCancel={closeComposer}
                />
              {/key}
            {:else}
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-xs font-semibold tabular-nums text-slate-800">
                    {formatShortIsoDate(reflection.taughtOn)}
                  </span>
                  {#if linkedClass}
                    <span
                      class="rounded-full px-2 py-0.5 text-[11px] font-medium {linkedClass.archived
                        ? 'bg-slate-100 text-slate-500'
                        : 'bg-emerald-50 text-emerald-800 ring-1 ring-emerald-200/80'}"
                    >
                      {linkedClass.name}{linkedClass.archived ? ' · Archived' : ''}
                    </span>
                  {:else if reflection.classId}
                    <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600">
                      Linked Class
                    </span>
                  {:else}
                    <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500">
                      Unlinked
                    </span>
                  {/if}
                </div>

                <div class="flex items-center gap-1">
                  {#if confirmingDeleteId === reflection.id}
                    <span class="mr-1 text-[11px] font-medium text-rose-700">Delete?</span>
                    <button
                      type="button"
                      disabled={isDeletingId === reflection.id}
                      onclick={() => void handleConfirmDelete(reflection.id)}
                      class="rounded-md bg-rose-600 px-2 py-0.5 text-[11px] font-semibold text-white hover:bg-rose-700 disabled:opacity-60"
                    >
                      Delete
                    </button>
                    <button
                      type="button"
                      disabled={isDeletingId === reflection.id}
                      onclick={() => (confirmingDeleteId = null)}
                      class="rounded-md px-2 py-0.5 text-[11px] font-medium text-slate-600 hover:bg-slate-100"
                    >
                      Cancel
                    </button>
                  {:else}
                    <button
                      type="button"
                      aria-label="Edit reflection from {reflection.taughtOn}"
                      onclick={() => openEditComposer(reflection)}
                      class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                    >
                      <Pencil class="h-3.5 w-3.5" aria-hidden="true" />
                    </button>
                    <button
                      type="button"
                      aria-label="Delete reflection from {reflection.taughtOn}"
                      onclick={() => (confirmingDeleteId = reflection.id)}
                      class="rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
                    >
                      <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
                    </button>
                  {/if}
                </div>
              </div>

              {#if reflection.signals.length > 0}
                <div class="mt-2 flex flex-wrap items-center gap-1.5">
                  {#each reflection.signals as signal (signal)}
                    {@const meta = getLessonReflectionSignalMeta(signal)}
                    <span
                      class="rounded-full px-2 py-0.5 text-[11px] font-medium {meta.badgeClass}"
                    >
                      {meta.label}
                    </span>
                  {/each}
                </div>
              {/if}

              {#if reflection.notes}
                <p class="mt-2 whitespace-pre-wrap text-xs leading-relaxed text-slate-700">
                  {reflection.notes}
                </p>
              {/if}
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>
