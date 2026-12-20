<script lang="ts">
  import { Calendar, Clock, Plus, Quote, Star, Trash2, Trophy } from 'lucide-svelte';
  import { tick, untrack } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { TriageObservationDraft, UnsortedNote } from '$lib/types';
  import { suggestSplitLines } from '$lib/utils/dailyLogFormat';
  import { QuickCaptureController } from '$lib/utils/quickCapture.svelte';
  import QuickCaptureGuardrails from './QuickCaptureGuardrails.svelte';

  interface Props {
    note: UnsortedNote;
    mode: 'convert' | 'split';
    onClose: () => void;
  }

  interface DraftEntry {
    key: number;
    controller: QuickCaptureController;
    showDateTime: boolean;
  }

  let { note, mode, onClose }: Props = $props();

  const classroom = useClassroomStore();

  let nextDraftKey = 1;
  let isDestroyed = false;
  let textareaEls = $state<Record<number, HTMLTextAreaElement | null>>({});
  let isSubmitting = $state(false);
  let submitError = $state<string | null>(null);

  $effect(() => {
    return () => {
      isDestroyed = true;
    };
  });

  function createDraftEntry(initialText: string): DraftEntry {
    const controller = new QuickCaptureController({
      classroom,
      initialText,
      initialMode: 'observation',
      toastOnSave: false,
    });
    if (initialText.trim().length > 0 && classroom.activeClass) {
      void controller.analyzeNow();
    }
    return {
      key: nextDraftKey++,
      controller,
      showDateTime: false,
    };
  }

  let drafts = $state<DraftEntry[]>(
    untrack(() =>
      mode === 'convert'
        ? [createDraftEntry(note.rawText)]
        : suggestSplitLines(note.rawText).map((line) => createDraftEntry(line))
    )
  );

  // Re-initialize only when the target note or triage mode explicitly changes
  let boundNoteId = untrack(() => note.id);
  let boundMode = untrack(() => mode);
  $effect(() => {
    if (note.id !== boundNoteId || mode !== boundMode) {
      boundNoteId = note.id;
      boundMode = mode;
      submitError = null;
      drafts =
        mode === 'convert'
          ? [createDraftEntry(note.rawText)]
          : suggestSplitLines(note.rawText).map((line) => createDraftEntry(line));
    }
  });

  // Re-analyze all Split/Convert drafts whenever Learning Domains change (e.g. creating an unknown #domain in one Split draft unblocks sibling drafts)
  let lastDomainSignature = untrack(() =>
    classroom.learningDomains.map((d) => `${d.id}:${d.name}`).join('\0')
  );
  $effect(() => {
    const nextSignature = classroom.learningDomains.map((d) => `${d.id}:${d.name}`).join('\0');
    if (nextSignature !== lastDomainSignature) {
      lastDomainSignature = nextSignature;
      for (const entry of untrack(() => drafts)) {
        if (entry.controller.rawText.trim().length > 0 && classroom.activeClass) {
          void entry.controller.analyzeNow();
        }
      }
    }
  });

  const canCommit = $derived.by(() => {
    if (isSubmitting || !classroom.activeClass) {
      return false;
    }
    if (mode === 'convert' && drafts.length !== 1) {
      return false;
    }
    if (mode === 'split' && drafts.length < 2) {
      return false;
    }
    return drafts.every((entry) => {
      const c = entry.controller;
      if (c.isAnalyzing || c.rawText.trim().length === 0 || c.hasBlockingIssues) {
        return false;
      }
      if (!c.analysis || c.lastAnalyzedText !== c.rawText) {
        return false;
      }
      return c.analysis.parse.body.trim().length > 0;
    });
  });

  function focusDraftAt(key: number, cursorUtf16?: number) {
    void tick().then(() => {
      const el = textareaEls[key];
      if (el) {
        el.focus();
        if (typeof cursorUtf16 === 'number') {
          el.setSelectionRange(cursorUtf16, cursorUtf16);
        }
      }
    });
  }

  function addSplitDraft() {
    const entry = createDraftEntry('');
    drafts = [...drafts, entry];
    submitError = null;
    focusDraftAt(entry.key, 0);
  }

  function removeSplitDraft(key: number) {
    if (drafts.length <= 2) {
      return;
    }
    drafts = drafts.filter((d) => d.key !== key);
    submitError = null;
  }

  function applySuggestion(entry: DraftEntry, index: number) {
    const applied = entry.controller.applySuggestion(index);
    if (!applied) {
      return;
    }
    focusDraftAt(entry.key, applied.cursorUtf16);
  }

  function applyResolvedText(entry: DraftEntry, resolvedText: string) {
    const applied = entry.controller.applyResolvedText(resolvedText);
    focusDraftAt(entry.key, applied.cursorUtf16);
  }

  function handleDraftKeydown(event: KeyboardEvent, entry: DraftEntry) {
    if (event.isComposing || event.keyCode === 229) {
      return;
    }
    const controller = entry.controller;
    if (controller.suggestions.length > 0) {
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        controller.moveSuggestion(1);
        return;
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        controller.moveSuggestion(-1);
        return;
      }
      if (event.key === 'Tab' || (event.key === 'Enter' && !event.metaKey && !event.ctrlKey)) {
        event.preventDefault();
        applySuggestion(entry, controller.clampedSuggestionIndex);
        return;
      }
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        controller.dismissAutocomplete();
        return;
      }
    }

    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      return;
    }

    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter' && canCommit) {
      event.preventDefault();
      void handleCommit();
    }
  }

  async function handleCommit() {
    if (isSubmitting) {
      return;
    }
    if (mode === 'split' && drafts.length < 2) {
      submitError = 'Split requires at least 2 observation drafts.';
      return;
    }

    const targetNoteId = note.id;
    const targetMode = mode;
    const generation = classroom.getVaultGeneration();
    submitError = null;
    isSubmitting = true;
    try {
      const snapshotDrafts = [...drafts];
      const payloadDrafts: TriageObservationDraft[] = [];
      for (let i = 0; i < snapshotDrafts.length; i += 1) {
        const resolved = await snapshotDrafts[i].controller.resolveValidatedObservationDraft();
        if (
          isDestroyed ||
          note.id !== targetNoteId ||
          mode !== targetMode ||
          classroom.getVaultGeneration() !== generation
        ) {
          return;
        }
        if (!resolved) {
          submitError =
            snapshotDrafts[i].controller.errorMessage ??
            `Draft ${i + 1} is incomplete or has unresolved mentions.`;
          return;
        }
        payloadDrafts.push(resolved.draft);
      }

      const toastLabel =
        targetMode === 'convert'
          ? 'Converted Unsorted Note to Observation'
          : `Split Unsorted Note into ${payloadDrafts.length} Observations`;

      const created = await classroom.dailyLog.triageUnsortedNote(targetNoteId, payloadDrafts, {
        toastLabel,
      });
      if (
        isDestroyed ||
        note.id !== targetNoteId ||
        mode !== targetMode ||
        classroom.getVaultGeneration() !== generation
      ) {
        return;
      }
      if (!created) {
        if (classroom.errorMessage) {
          submitError = classroom.errorMessage;
          classroom.clearError();
        } else {
          submitError = 'Failed to triage Unsorted Note.';
        }
        return;
      }
      onClose();
    } finally {
      isSubmitting = false;
    }
  }
</script>

<form
  data-testid={mode === 'convert' ? 'unsorted-convert-editor' : 'unsorted-split-editor'}
  onsubmit={(e) => {
    e.preventDefault();
    void handleCommit();
  }}
  class="mt-3 flex flex-col gap-3 rounded-xl border border-amber-200/90 bg-white p-3 shadow-2xs"
>
  <div class="flex items-center justify-between gap-2">
    <p class="text-xs font-semibold text-slate-800">
      {#if mode === 'convert'}
        Convert to Observation
      {:else}
        Split into {drafts.length} Observations (atomic transaction)
      {/if}
    </p>
    <span class="text-[11px] text-slate-500">
      Use <code class="font-mono">@Student</code> &amp; <code class="font-mono">#domain</code>
    </span>
  </div>

  <div class="space-y-3">
    {#each drafts as entry, idx (entry.key)}
      <div
        data-testid={`triage-draft-card-${idx}`}
        class="flex flex-col gap-2 rounded-xl border border-slate-200/90 bg-slate-50/40 p-2.5"
      >
        {#if mode === 'split'}
          <div class="flex items-center justify-between gap-2">
            <span class="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
              Observation {idx + 1}
            </span>
            {#if drafts.length > 2}
              <button
                type="button"
                data-testid={`unsorted-split-remove-${idx}`}
                onclick={() => removeSplitDraft(entry.key)}
                class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-slate-500 transition hover:bg-rose-50 hover:text-rose-600"
              >
                <Trash2 class="h-3 w-3" aria-hidden="true" />
                <span>Remove</span>
              </button>
            {/if}
          </div>
        {/if}

        <textarea
          bind:this={textareaEls[entry.key]}
          data-testid={`triage-draft-input-${idx}`}
          aria-label={mode === 'convert'
            ? 'Converted observation text'
            : `Split observation ${idx + 1} text`}
          rows="2"
          value={entry.controller.rawText}
          oninput={(e) => {
            const target = e.currentTarget;
            entry.controller.updateInput(target.value, target.selectionStart ?? target.value.length);
          }}
          onclick={(e) => {
            const target = e.currentTarget;
            entry.controller.updateCursor(target.selectionStart ?? target.value.length);
          }}
          onkeyup={(e) => {
            if (
              e.key === 'ArrowLeft' ||
              e.key === 'ArrowRight' ||
              e.key === 'Home' ||
              e.key === 'End'
            ) {
              const target = e.currentTarget;
              entry.controller.updateCursor(target.selectionStart ?? target.value.length);
            }
          }}
          onkeydown={(e) => handleDraftKeydown(e, entry)}
          placeholder="@Maya shared blocks with @Leo #Social"
          class="w-full resize-none rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-500/20"
        ></textarea>

        <QuickCaptureGuardrails
          controller={entry.controller}
          onApplySuggestion={(sIdx) => applySuggestion(entry, sIdx)}
          onApplyResolvedText={(resolved) => applyResolvedText(entry, resolved)}
          compact={true}
        />

        <div class="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            data-testid={`triage-toggle-quote-${idx}`}
            aria-pressed={entry.controller.isQuote}
            onclick={() => (entry.controller.isQuote = !entry.controller.isQuote)}
            class="inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[11px] font-medium transition {entry.controller.isQuote
              ? 'border-violet-300 bg-violet-50 text-violet-800'
              : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
          >
            <Quote class="h-3 w-3" aria-hidden="true" />
            <span>Quote</span>
          </button>

          <button
            type="button"
            data-testid={`triage-toggle-milestone-${idx}`}
            aria-pressed={entry.controller.isMilestone}
            onclick={() => (entry.controller.isMilestone = !entry.controller.isMilestone)}
            class="inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[11px] font-medium transition {entry.controller.isMilestone
              ? 'border-amber-300 bg-amber-50 text-amber-800'
              : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
          >
            <Trophy class="h-3 w-3" aria-hidden="true" />
            <span>Milestone</span>
          </button>

          <button
            type="button"
            data-testid={`triage-toggle-starred-${idx}`}
            aria-pressed={entry.controller.starred}
            onclick={() => (entry.controller.starred = !entry.controller.starred)}
            class="inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[11px] font-medium transition {entry.controller.starred
              ? 'border-amber-300 bg-amber-50 text-amber-800'
              : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
          >
            <Star
              class="h-3 w-3 {entry.controller.starred ? 'fill-amber-400 text-amber-500' : ''}"
              aria-hidden="true"
            />
            <span>Star</span>
          </button>

          <input
            type="text"
            aria-label="Context"
            placeholder="Context (optional)"
            bind:value={entry.controller.contextText}
            class="min-w-[120px] flex-1 rounded-lg border border-slate-200 bg-white px-2 py-0.5 text-[11px] text-slate-800 placeholder:text-slate-400 focus:border-emerald-500 focus:outline-none"
          />

          <button
            type="button"
            aria-expanded={entry.showDateTime}
            onclick={() => (entry.showDateTime = !entry.showDateTime)}
            class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-600 hover:bg-slate-50"
          >
            <Calendar class="h-3 w-3 text-slate-400" aria-hidden="true" />
            <span>{entry.controller.observedDate || 'Keep timestamp'}</span>
          </button>
        </div>

        {#if entry.showDateTime}
          <div class="flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5">
            <label class="flex items-center gap-1 text-[11px] text-slate-600">
              <Calendar class="h-3 w-3 text-slate-400" aria-hidden="true" />
              <span>Date</span>
              <input
                type="date"
                aria-label="Observation date"
                bind:value={entry.controller.observedDate}
                class="rounded border border-slate-200 bg-white px-1.5 py-0.5 text-[11px] text-slate-800"
              />
            </label>
            <label class="flex items-center gap-1 text-[11px] text-slate-600">
              <Clock class="h-3 w-3 text-slate-400" aria-hidden="true" />
              <span>Time</span>
              <input
                type="time"
                aria-label="Observation time"
                bind:value={entry.controller.observedTime}
                class="rounded border border-slate-200 bg-white px-1.5 py-0.5 text-[11px] text-slate-800"
              />
            </label>
          </div>
        {/if}
      </div>
    {/each}
  </div>

  {#if submitError}
    <div
      role="alert"
      data-testid="unsorted-triage-error"
      class="rounded-lg border border-rose-200 bg-rose-50 px-3 py-1.5 text-xs text-rose-700"
    >
      {submitError}
    </div>
  {/if}

  <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
    <div>
      {#if mode === 'split'}
        <button
          type="button"
          data-testid="unsorted-split-add-draft"
          onclick={addSplitDraft}
          class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
        >
          <Plus class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
          <span>Add Observation</span>
        </button>
      {/if}
    </div>

    <div class="flex items-center gap-2">
      <button
        type="button"
        onclick={onClose}
        disabled={isSubmitting}
        class="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-50"
      >
        Cancel
      </button>
      <button
        type="submit"
        data-testid={mode === 'convert' ? 'unsorted-convert-submit' : 'unsorted-split-submit'}
        disabled={!canCommit}
        class="rounded-lg bg-slate-900 px-3 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-50"
      >
        {#if isSubmitting}
          Saving…
        {:else if mode === 'convert'}
          Convert to Observation
        {:else}
          Commit {drafts.length} Observations
        {/if}
      </button>
    </div>
  </div>
</form>
