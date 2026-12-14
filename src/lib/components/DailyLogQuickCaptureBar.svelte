<script lang="ts">
  import { Calendar, Clock, Plus, Quote, Star, Trophy } from 'lucide-svelte';
  import { tick } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import { QuickCaptureController } from '$lib/utils/quickCapture.svelte';
  import QuickCaptureGuardrails from './QuickCaptureGuardrails.svelte';

  const classroom = useClassroomStore();
  const controller = new QuickCaptureController({
    classroom,
    toastOnSave: false,
  });

  let expanded = $state(false);
  let showDateTime = $state(false);
  let inputEl = $state<HTMLTextAreaElement | null>(null);
  let lastPrefillSeq = 0;

  // Handle "+ Log for [Name]" prefill requests from Student Peek
  $effect(() => {
    const prefill = classroom.inlineComposerPrefill;
    if (!prefill || prefill.seq === lastPrefillSeq) {
      return;
    }
    lastPrefillSeq = prefill.seq;
    classroom.consumeInlineComposerPrefill(prefill.seq);
    expanded = true;
    controller.updateInput(prefill.text, prefill.text.length);
    void tick().then(() => {
      if (inputEl) {
        inputEl.focus();
        inputEl.setSelectionRange(prefill.text.length, prefill.text.length);
      }
    });
  });

  function expandComposer() {
    if (!expanded) {
      expanded = true;
      void tick().then(() => {
        inputEl?.focus();
      });
    }
  }

  function collapseIfClean() {
    if (
      controller.rawText.trim().length === 0 &&
      controller.contextText.trim().length === 0 &&
      !controller.isQuote &&
      !controller.isMilestone &&
      !controller.starred &&
      !controller.observedDate
    ) {
      expanded = false;
      showDateTime = false;
    }
  }

  function applySuggestion(index: number) {
    const applied = controller.applySuggestion(index);
    if (!applied) {
      return;
    }
    void tick().then(() => {
      if (inputEl) {
        inputEl.focus();
        inputEl.setSelectionRange(applied.cursorUtf16, applied.cursorUtf16);
      }
    });
  }

  function applyResolvedText(resolvedText: string) {
    const applied = controller.applyResolvedText(resolvedText);
    void tick().then(() => {
      if (inputEl) {
        inputEl.focus();
        inputEl.setSelectionRange(applied.cursorUtf16, applied.cursorUtf16);
      }
    });
  }

  async function handleSubmit() {
    const result = await controller.submit();
    if (result) {
      showDateTime = false;
      void tick().then(() => {
        inputEl?.focus();
      });
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.isComposing || event.keyCode === 229) {
      return;
    }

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
        applySuggestion(controller.clampedSuggestionIndex);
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
      if (controller.rawText.trim().length === 0) {
        expanded = false;
        showDateTime = false;
        inputEl?.blur();
      } else {
        controller.dismissAutocomplete();
      }
      return;
    }

    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      void handleSubmit();
    }
  }
</script>

<section
  data-testid="daily-log-quick-capture"
  data-expanded={expanded ? 'true' : 'false'}
  aria-label="Quick Observation Capture"
  class="rounded-2xl border bg-white shadow-2xs transition {expanded
    ? 'border-emerald-300/80 ring-2 ring-emerald-500/10'
    : 'border-slate-200 hover:border-slate-300'}"
>
  {#if !expanded}
    <button
      type="button"
      data-testid="daily-log-composer-collapsed"
      onclick={expandComposer}
      class="flex w-full items-center justify-between gap-3 px-4 py-3 text-left"
    >
      <span class="flex min-w-0 items-center gap-2.5 text-sm text-slate-400">
        <span
          class="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
        >
          <Plus class="h-3.5 w-3.5" aria-hidden="true" />
        </span>
        <span class="truncate">
          Log an observation… type <span class="font-mono text-slate-500">@Student</span> or
          <span class="font-mono text-slate-500">#domain</span>
        </span>
      </span>
      <span class="hidden shrink-0 items-center gap-1 text-[11px] text-slate-400 sm:inline-flex">
        <kbd class="rounded border border-slate-200 bg-slate-50 px-1.5 py-0.5 font-mono text-[10px] text-slate-500">⌘J</kbd>
        <span>anywhere</span>
      </span>
    </button>
  {:else}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void handleSubmit();
      }}
      class="flex flex-col gap-2.5 p-3.5"
    >
      <textarea
        bind:this={inputEl}
        data-testid="daily-log-composer-input"
        aria-label="Log an observation"
        rows="2"
        value={controller.rawText}
        oninput={(e) => {
          const target = e.currentTarget;
          controller.updateInput(target.value, target.selectionStart ?? target.value.length);
        }}
        onclick={(e) => {
          const target = e.currentTarget;
          controller.updateCursor(target.selectionStart ?? target.value.length);
        }}
        onkeyup={(e) => {
          if (
            e.key === 'ArrowLeft' ||
            e.key === 'ArrowRight' ||
            e.key === 'Home' ||
            e.key === 'End'
          ) {
            const target = e.currentTarget;
            controller.updateCursor(target.selectionStart ?? target.value.length);
          }
        }}
        onkeydown={handleKeydown}
        placeholder="@Maya counted blocks to 20 #Numeracy (omit @ for a whole-Class note)"
        class="w-full resize-none rounded-xl border border-slate-200 bg-slate-50/40 px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-500/20"
      ></textarea>

      <QuickCaptureGuardrails
        {controller}
        onApplySuggestion={applySuggestion}
        onApplyResolvedText={applyResolvedText}
        compact={true}
      />

      <!-- Compact controls row -->
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          data-testid="inline-capture-toggle-quote"
          aria-pressed={controller.isQuote}
          onclick={() => (controller.isQuote = !controller.isQuote)}
          class="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-xs font-medium transition {controller.isQuote
            ? 'border-violet-300 bg-violet-50 text-violet-800'
            : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
        >
          <Quote class="h-3 w-3" aria-hidden="true" />
          <span>Quote</span>
        </button>

        <button
          type="button"
          data-testid="inline-capture-toggle-milestone"
          aria-pressed={controller.isMilestone}
          onclick={() => (controller.isMilestone = !controller.isMilestone)}
          class="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-xs font-medium transition {controller.isMilestone
            ? 'border-amber-300 bg-amber-50 text-amber-800'
            : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
        >
          <Trophy class="h-3 w-3" aria-hidden="true" />
          <span>Milestone</span>
        </button>

        <button
          type="button"
          data-testid="inline-capture-toggle-starred"
          aria-pressed={controller.starred}
          onclick={() => (controller.starred = !controller.starred)}
          class="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-xs font-medium transition {controller.starred
            ? 'border-amber-300 bg-amber-50 text-amber-800'
            : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
        >
          <Star
            class="h-3 w-3 {controller.starred ? 'fill-amber-400 text-amber-500' : ''}"
            aria-hidden="true"
          />
          <span>Star</span>
        </button>

        <input
          type="text"
          data-testid="inline-capture-context-input"
          aria-label="Context"
          placeholder="Context (optional)"
          bind:value={controller.contextText}
          class="min-w-[140px] flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs text-slate-800 placeholder:text-slate-400 focus:border-emerald-500 focus:outline-none"
        />

        <button
          type="button"
          aria-expanded={showDateTime}
          onclick={() => (showDateTime = !showDateTime)}
          class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs font-medium text-slate-600 hover:bg-slate-50"
        >
          <Calendar class="h-3 w-3 text-slate-400" aria-hidden="true" />
          <span>{controller.observedDate || 'Now'}</span>
        </button>

        <button
          type="button"
          onclick={() => {
            controller.reset();
            collapseIfClean();
          }}
          class="rounded-lg px-2 py-1 text-xs font-medium text-slate-500 hover:bg-slate-100 hover:text-slate-700"
        >
          Cancel
        </button>

        <button
          type="submit"
          data-testid="daily-log-composer-submit"
          disabled={!controller.canSubmit}
          class="inline-flex items-center gap-1 rounded-lg bg-slate-900 px-3 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <span>{controller.isSaving ? 'Saving…' : 'Log Observation'}</span>
        </button>
      </div>

      {#if showDateTime}
        <div class="flex flex-wrap items-center gap-2 rounded-xl border border-slate-200 bg-slate-50/70 px-3 py-2">
          <label class="flex items-center gap-1.5 text-xs text-slate-600">
            <Calendar class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
            <span>Date</span>
            <input
              type="date"
              aria-label="Observation date"
              bind:value={controller.observedDate}
              class="rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
            />
          </label>
          <label class="flex items-center gap-1.5 text-xs text-slate-600">
            <Clock class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
            <span>Time</span>
            <input
              type="time"
              aria-label="Observation time"
              bind:value={controller.observedTime}
              class="rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800"
            />
          </label>
        </div>
      {/if}
    </form>
  {/if}
</section>
