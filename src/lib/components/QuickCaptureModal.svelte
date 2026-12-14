<script lang="ts">
  import {
    Calendar,
    Clock,
    Inbox,
    Quote,
    Sparkles,
    Star,
    Trophy,
    X,
  } from 'lucide-svelte';
  import { tick, untrack } from 'svelte';
  import { useClassroomStore, useVaultStore } from '$lib/context/appContext';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { QuickCaptureController, type QuickCaptureMode } from '$lib/utils/quickCapture.svelte';
  import QuickCaptureGuardrails from './QuickCaptureGuardrails.svelte';

  interface Props {
    initialText?: string;
    initialMode?: QuickCaptureMode;
    onClose: () => void;
  }

  let { initialText = '', initialMode = 'observation', onClose }: Props = $props();

  const vaultStore = useVaultStore();
  const classroom = useClassroomStore();

  const controller = new QuickCaptureController({
    classroom,
    initialText: untrack(() => initialText),
    initialMode: untrack(() => initialMode),
    toastOnSave: true,
  });

  let textareaEl = $state<HTMLTextAreaElement | null>(null);
  let showDateTimeOverride = $state(false);

  $effect(() => {
    if (!classroom.hasLoaded && !classroom.isLoading) {
      void classroom.loadWorkspace();
    }
  });

  $effect(() => {
    if (
      classroom.activeClass &&
      controller.mode === 'observation' &&
      controller.rawText.length > 0 &&
      !controller.isAnalyzing &&
      controller.lastAnalyzedText !== controller.rawText
    ) {
      void controller.analyzeNow();
    }
  });

  function applySuggestion(index: number) {
    const applied = controller.applySuggestion(index);
    if (!applied) {
      return;
    }
    void tick().then(() => {
      if (textareaEl) {
        textareaEl.focus();
        textareaEl.setSelectionRange(applied.cursorUtf16, applied.cursorUtf16);
      }
    });
  }

  function applyResolvedText(resolvedText: string) {
    const applied = controller.applyResolvedText(resolvedText);
    void tick().then(() => {
      if (textareaEl) {
        textareaEl.focus();
        textareaEl.setSelectionRange(applied.cursorUtf16, applied.cursorUtf16);
      }
    });
  }

  async function handleSave() {
    const result = await controller.submit();
    if (result) {
      onClose();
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
      event.stopPropagation();
      onClose();
      return;
    }

    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      void handleSave();
    }
  }
</script>

<div
  class="fixed inset-0 z-50 flex items-start justify-center bg-slate-950/40 px-4 pt-[10vh] backdrop-blur-[1px]"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget && !controller.isSaving) {
      onClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-label="Quick Capture"
    tabindex="-1"
    data-testid="quick-capture-modal"
    onkeydown={handleKeydown}
    class="flex w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl ring-1 ring-slate-900/5"
  >
    <!-- Header -->
    <div class="flex items-center justify-between gap-3 border-b border-slate-100 px-5 py-3.5">
      <div class="flex items-center gap-2.5">
        <span
          class="flex h-7 w-7 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
        >
          <Sparkles class="h-4 w-4" aria-hidden="true" />
        </span>
        <div>
          <h2 class="text-sm font-semibold text-slate-900">Quick Capture</h2>
          <p class="text-[11px] text-slate-500">
            Use <code class="font-mono text-slate-700">@Student</code> &amp;
            <code class="font-mono text-slate-700">#domain</code>, or leave out
            <code class="font-mono text-slate-700">@</code> for a whole-Class note.
          </p>
        </div>
      </div>

      <div class="flex items-center gap-2">
        <!-- Observation vs Unsorted mode toggle (ready for Ticket 03) -->
        <div
          role="group"
          aria-label="Capture mode"
          class="inline-flex rounded-lg bg-slate-100 p-0.5 text-[11px] font-semibold"
        >
          <button
            type="button"
            data-testid="quick-capture-mode-observation"
            aria-pressed={controller.mode === 'observation'}
            onclick={() => controller.setMode('observation')}
            class="rounded-md px-2.5 py-1 transition {controller.mode === 'observation'
              ? 'bg-white text-slate-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            Observation
          </button>
          <button
            type="button"
            data-testid="quick-capture-mode-unsorted"
            aria-pressed={controller.mode === 'unsorted'}
            onclick={() => controller.setMode('unsorted')}
            class="inline-flex items-center gap-1 rounded-md px-2.5 py-1 transition {controller.mode === 'unsorted'
              ? 'bg-amber-100 text-amber-900 shadow-2xs'
              : 'text-slate-600 hover:text-slate-900'}"
          >
            <Inbox class="h-3 w-3" aria-hidden="true" />
            <span>Unsorted</span>
          </button>
        </div>

        <button
          type="button"
          aria-label="Close Quick Capture"
          onclick={onClose}
          class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
        >
          <X class="h-4 w-4" aria-hidden="true" />
        </button>
      </div>
    </div>

    <!-- Body -->
    {#if !classroom.hasLoaded && classroom.isLoading}
      <div class="px-5 py-10 text-center text-sm text-slate-500">Loading Classroom…</div>
    {:else if !classroom.activeClass}
      <div class="px-5 py-8 text-center">
        <p class="text-sm font-medium text-slate-800">No active Class yet</p>
        <p class="mt-1 text-xs text-slate-500">
          Set up your Class in Classroom first to start logging Observations.
        </p>
        <button
          type="button"
          onclick={() => {
            onClose();
            void vaultStore.selectNav({ kind: 'classroom' });
          }}
          class="mt-4 inline-flex items-center rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-slate-800"
        >
          Open Classroom Setup
        </button>
      </div>
    {:else}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void handleSave();
        }}
        class="flex flex-col gap-3 px-5 py-4"
      >
        <textarea
          bind:this={textareaEl}
          data-autofocus
          data-testid="quick-capture-modal-input"
          aria-label={controller.mode === 'unsorted'
            ? 'Unsorted note text'
            : 'Observation text'}
          rows="3"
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
          placeholder={controller.mode === 'unsorted'
            ? 'Dump a quick unattributed thought or paste raw classroom notes for later triage…'
            : '@Maya shared blocks with @Leo during free play #Social'}
          class="w-full resize-none rounded-xl border border-slate-200 bg-slate-50/50 px-3.5 py-2.5 text-sm text-slate-900 placeholder:text-slate-400 focus:border-emerald-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-500/20"
        ></textarea>

        <QuickCaptureGuardrails
          {controller}
          onApplySuggestion={applySuggestion}
          onApplyResolvedText={applyResolvedText}
        />

        {#if controller.mode === 'observation'}
          <!-- Metadata toggles & Context -->
          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              data-testid="quick-capture-toggle-quote"
              aria-pressed={controller.isQuote}
              onclick={() => (controller.isQuote = !controller.isQuote)}
              class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition {controller.isQuote
                ? 'border-violet-300 bg-violet-50 text-violet-800'
                : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
            >
              <Quote class="h-3.5 w-3.5" aria-hidden="true" />
              <span>Quote</span>
            </button>

            <button
              type="button"
              data-testid="quick-capture-toggle-milestone"
              aria-pressed={controller.isMilestone}
              onclick={() => (controller.isMilestone = !controller.isMilestone)}
              class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition {controller.isMilestone
                ? 'border-amber-300 bg-amber-50 text-amber-800'
                : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
            >
              <Trophy class="h-3.5 w-3.5" aria-hidden="true" />
              <span>Milestone</span>
            </button>

            <button
              type="button"
              data-testid="quick-capture-toggle-starred"
              aria-pressed={controller.starred}
              onclick={() => (controller.starred = !controller.starred)}
              class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs font-medium transition {controller.starred
                ? 'border-amber-300 bg-amber-50 text-amber-800'
                : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
            >
              <Star
                class="h-3.5 w-3.5 {controller.starred ? 'fill-amber-400 text-amber-500' : ''}"
                aria-hidden="true"
              />
              <span>Starred</span>
            </button>

            <button
              type="button"
              data-testid="quick-capture-toggle-datetime"
              aria-expanded={showDateTimeOverride}
              onclick={() => (showDateTimeOverride = !showDateTimeOverride)}
              class="ml-auto inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-50"
            >
              <Calendar class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
              <span>{controller.observedDate ? controller.observedDate : 'Date & time'}</span>
            </button>
          </div>

          <input
            type="text"
            data-testid="quick-capture-context-input"
            aria-label="Context (optional)"
            placeholder="Context (optional, e.g. Circle Time, Outdoor Play, Art Table)"
            bind:value={controller.contextText}
            class="w-full rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-500/20"
          />
        {:else}
          <div class="flex items-center justify-between text-xs text-slate-500">
            <span>Saved raw to Unsorted Notes so you can convert or split it later.</span>
            <button
              type="button"
              onclick={() => (showDateTimeOverride = !showDateTimeOverride)}
              class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs font-medium text-slate-600 hover:bg-slate-50"
            >
              <Calendar class="h-3 w-3 text-slate-400" aria-hidden="true" />
              <span>{controller.observedDate || 'Timestamp'}</span>
            </button>
          </div>
        {/if}

        {#if showDateTimeOverride}
          <div
            data-testid="quick-capture-datetime-fields"
            class="flex flex-wrap items-center gap-2 rounded-xl border border-slate-200 bg-slate-50/70 px-3 py-2"
          >
            <label class="flex items-center gap-1.5 text-xs text-slate-600">
              <Calendar class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
              <span>Date</span>
              <input
                type="date"
                aria-label="Observation date"
                bind:value={controller.observedDate}
                class="rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none"
              />
            </label>
            <label class="flex items-center gap-1.5 text-xs text-slate-600">
              <Clock class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
              <span>Time</span>
              <input
                type="time"
                aria-label="Observation time"
                bind:value={controller.observedTime}
                class="rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none"
              />
            </label>
            {#if controller.observedDate || controller.observedTime}
              <button
                type="button"
                onclick={() => {
                  controller.observedDate = '';
                  controller.observedTime = '';
                }}
                class="ml-auto text-xs font-medium text-slate-500 hover:text-slate-800"
              >
                Reset to now
              </button>
            {/if}
          </div>
        {/if}

        <!-- Footer -->
        <div class="flex items-center justify-between gap-3 border-t border-slate-100 pt-3">
          <span class="text-[11px] text-slate-400">
            <kbd class="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 font-mono text-[10px] text-slate-600">⌘↵</kbd>
            to save ·
            <kbd class="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 font-mono text-[10px] text-slate-600">Esc</kbd>
            to close
          </span>

          <div class="flex items-center gap-2">
            <button
              type="button"
              onclick={onClose}
              class="rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
            >
              Cancel
            </button>
            <button
              type="submit"
              data-testid="quick-capture-modal-submit"
              disabled={!controller.canSubmit}
              class="rounded-xl px-3.5 py-1.5 text-xs font-semibold text-white transition disabled:cursor-not-allowed disabled:opacity-50 {controller.mode === 'unsorted'
                ? 'bg-amber-600 hover:bg-amber-700'
                : 'bg-slate-900 hover:bg-slate-800'}"
            >
              {controller.isSaving
                ? 'Saving…'
                : controller.mode === 'unsorted'
                  ? 'Save Unsorted Note'
                  : 'Log Observation'}
            </button>
          </div>
        </div>
      </form>
    {/if}
  </div>
</div>
