<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { AlertCircle } from 'lucide-svelte';
  import type { Class, LessonReflectionSignal } from '$lib/types';
  import {
    LESSON_REFLECTION_SIGNALS,
    isLessonReflectionDraftValid,
    sortSignalsCanonical,
  } from '$lib/utils/lessonReflections';

  export interface LessonReflectionDraft {
    taughtOn: string;
    classId: string | null;
    signals: LessonReflectionSignal[];
    notes: string;
  }

  interface Props {
    initialTaughtOn: string;
    initialClassId: string | null;
    initialSignals?: readonly LessonReflectionSignal[];
    initialNotes?: string;
    classes: Class[];
    submitLabel?: string;
    isSaving?: boolean;
    externalError?: string | null;
    autoFocus?: boolean;
    testId?: string;
    onSubmit: (draft: LessonReflectionDraft) => Promise<void> | void;
    onCancel: () => void;
  }

  let {
    initialTaughtOn,
    initialClassId,
    initialSignals = [],
    initialNotes = '',
    classes,
    submitLabel = 'Save Reflection',
    isSaving = false,
    externalError = null,
    autoFocus = false,
    testId = 'lesson-reflection-composer',
    onSubmit,
    onCancel,
  }: Props = $props();

  let taughtOn = $state(untrack(() => initialTaughtOn));
  let classId = $state<string>(untrack(() => initialClassId ?? ''));
  let classTouched = $state(false);
  let signals = $state<LessonReflectionSignal[]>(untrack(() => sortSignalsCanonical(initialSignals)));
  let notes = $state(untrack(() => initialNotes));
  let validationError = $state<string | null>(null);
  let notesEl = $state<HTMLTextAreaElement | null>(null);

  const sortedClasses = $derived.by(() => {
    const active = classes.filter((c) => !c.archived);
    const archived = classes.filter((c) => c.archived);
    return [...active, ...archived];
  });

  const isValid = $derived(isLessonReflectionDraftValid(signals, notes));
  const displayedError = $derived(externalError ?? validationError);

  $effect(() => {
    if (!classTouched && classId === '' && initialClassId) {
      classId = initialClassId;
    }
  });

  $effect(() => {
    if (autoFocus) {
      void tick().then(() => {
        notesEl?.focus();
      });
    }
  });

  function toggleSignal(signal: LessonReflectionSignal) {
    validationError = null;
    if (signals.includes(signal)) {
      signals = signals.filter((s) => s !== signal);
    } else {
      signals = sortSignalsCanonical([...signals, signal]);
    }
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!isLessonReflectionDraftValid(signals, notes)) {
      validationError = 'Select at least one signal chip or add a short note.';
      return;
    }
    validationError = null;
    await onSubmit({
      taughtOn: taughtOn.trim(),
      classId: classId.trim() ? classId.trim() : null,
      signals: sortSignalsCanonical(signals),
      notes: notes.trim(),
    });
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onCancel();
    } else if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      if (!isSaving && isLessonReflectionDraftValid(signals, notes)) {
        void onSubmit({
          taughtOn: taughtOn.trim(),
          classId: classId.trim() ? classId.trim() : null,
          signals: sortSignalsCanonical(signals),
          notes: notes.trim(),
        });
      }
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form
  data-testid={testId}
  onsubmit={handleSubmit}
  onkeydown={handleKeydown}
  class="space-y-3 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5"
>
  <!-- Quick signal chips -->
  <div>
    <div class="mb-1.5 text-[11px] font-medium text-slate-600">Quick signals</div>
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Reflection signals">
      {#each LESSON_REFLECTION_SIGNALS as meta (meta.id)}
        {@const active = signals.includes(meta.id)}
        <button
          type="button"
          aria-pressed={active}
          disabled={isSaving}
          onclick={() => toggleSignal(meta.id)}
          class="rounded-full border px-2.5 py-1 text-xs font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-60 {active
            ? meta.chipActiveClass
            : meta.chipIdleClass}"
        >
          {meta.label}
        </button>
      {/each}
    </div>
  </div>

  <!-- Date & optional Class -->
  <div class="flex flex-wrap items-center gap-3">
    <label class="flex items-center gap-1.5 text-xs font-medium text-slate-600">
      <span>Taught on</span>
      <input
        type="date"
        aria-label="Taught on"
        bind:value={taughtOn}
        disabled={isSaving}
        required
        class="rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-600/30 disabled:opacity-60"
      />
    </label>

    <label class="flex min-w-0 items-center gap-1.5 text-xs font-medium text-slate-600">
      <span>Class</span>
      <select
        aria-label="Class"
        bind:value={classId}
        onchange={() => (classTouched = true)}
        disabled={isSaving}
        class="max-w-[200px] rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-600/30 disabled:opacity-60"
      >
        <option value="">Unlinked</option>
        {#each sortedClasses as cls (cls.id)}
          <option value={cls.id}>
            {cls.name}{cls.archived ? ' (Archived)' : ''}
          </option>
        {/each}
      </select>
    </label>
  </div>

  <!-- Freeform reflection notes -->
  <div>
    <label class="sr-only" for="{testId}-notes">Reflection notes</label>
    <textarea
      bind:this={notesEl}
      id="{testId}-notes"
      aria-label="Reflection notes"
      rows="3"
      disabled={isSaving}
      bind:value={notes}
      oninput={() => {
        if (validationError && isLessonReflectionDraftValid(signals, notes)) {
          validationError = null;
        }
      }}
      placeholder="What landed, or what to tweak next time?"
      class="w-full resize-y rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs leading-relaxed text-slate-800 placeholder:text-slate-400 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-600/30 disabled:opacity-60"
    ></textarea>
  </div>

  {#if displayedError}
    <div
      role="alert"
      class="flex items-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs text-rose-800"
    >
      <AlertCircle class="h-3.5 w-3.5 shrink-0 text-rose-600" aria-hidden="true" />
      <span>{displayedError}</span>
    </div>
  {/if}

  <div class="flex items-center justify-between gap-2 pt-0.5">
    <p class="text-[11px] text-slate-500">
      Pick at least one signal or write a short note.
    </p>
    <div class="flex shrink-0 items-center gap-2">
      <button
        type="button"
        disabled={isSaving}
        onclick={onCancel}
        class="rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-200/70 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-60"
      >
        Cancel
      </button>
      <button
        type="submit"
        disabled={isSaving || !isValid}
        class="rounded-lg bg-emerald-700 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1 disabled:cursor-not-allowed disabled:opacity-50"
      >
        {isSaving ? 'Saving…' : submitLabel}
      </button>
    </div>
  </div>
</form>
