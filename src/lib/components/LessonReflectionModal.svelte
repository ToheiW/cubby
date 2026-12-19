<script lang="ts">
  import { MessageSquarePlus, X } from 'lucide-svelte';
  import { useClassroomStore, useLessonEditor, useVaultStore } from '$lib/context/appContext';
  import type { LessonSummary } from '$lib/types';
  import { formatError } from '$lib/store/storeUtils';
  import { focusTrap } from '$lib/utils/focusTrap';
  import LessonReflectionComposer, {
    type LessonReflectionDraft,
  } from './LessonReflectionComposer.svelte';

  interface Props {
    lesson: LessonSummary;
    taughtOn: string;
    onSaved: (lessonTitle: string) => void;
    onClose: () => void;
  }

  let { lesson, taughtOn, onSaved, onClose }: Props = $props();

  const vaultStore = useVaultStore();
  const lessonEditor = useLessonEditor();
  const classroom = useClassroomStore();

  let isSaving = $state(false);
  let formError = $state<string | null>(null);

  $effect(() => {
    if (!classroom.hasLoaded && !classroom.isLoading) {
      void classroom.loadWorkspace();
    }
  });

  async function handleSubmit(draft: LessonReflectionDraft) {
    const originLessonId = lesson.id;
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
      if (originGen !== vaultStore.vaultGeneration) {
        return;
      }
      if (created) {
        onSaved(lesson.title);
      }
    } catch (err) {
      if (originGen === vaultStore.vaultGeneration) {
        formError = formatError(err);
      }
    } finally {
      isSaving = false;
    }
  }

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget && !isSaving) {
      onClose();
    }
  }
  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !isSaving) {
      event.preventDefault();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/35 p-4 backdrop-blur-[1px]"
  onclick={handleBackdropClick}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="lesson-reflection-modal-title"
    data-testid="lesson-reflection-modal"
    class="w-full max-w-lg rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl"
  >
    <div class="mb-3 flex items-start justify-between gap-3">
      <div class="min-w-0">
        <div class="flex items-center gap-2">
          <span
            class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-700"
          >
            <MessageSquarePlus class="h-4 w-4" aria-hidden="true" />
          </span>
          <h2
            id="lesson-reflection-modal-title"
            class="truncate text-sm font-semibold text-slate-900"
          >
            Reflect on {lesson.title}
          </h2>
        </div>
        <p class="mt-1 text-xs text-slate-500">
          Capture a quick post-teaching note to gently inform future planning.
        </p>
      </div>
      <button
        type="button"
        aria-label="Close reflection composer"
        disabled={isSaving}
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <X class="h-4 w-4" aria-hidden="true" />
      </button>
    </div>

    <LessonReflectionComposer
      initialTaughtOn={taughtOn}
      initialClassId={classroom.activeClass?.id ?? null}
      classes={classroom.classes}
      submitLabel="Save Reflection"
      {isSaving}
      externalError={formError}
      autoFocus={true}
      testId="timetable-reflection-composer"
      onSubmit={handleSubmit}
      onCancel={onClose}
    />
  </div>
</div>
