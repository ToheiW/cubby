<script lang="ts">
  import { Quote, Star, Trophy } from 'lucide-svelte';
  import type { QuickCaptureController } from '$lib/utils/quickCapture.svelte';
  import QuickCaptureGuardrails from './QuickCaptureGuardrails.svelte';

  interface Props {
    controller: QuickCaptureController;
    isLoadingClassroom: boolean;
    hasActiveClass: boolean;
    onOpenClassroom: () => void;
    onApplySuggestion: (index: number) => void;
    onApplyResolvedText: (resolvedText: string) => void;
    onSubmit: () => void;
  }

  let {
    controller,
    isLoadingClassroom,
    hasActiveClass,
    onOpenClassroom,
    onApplySuggestion,
    onApplyResolvedText,
    onSubmit,
  }: Props = $props();
</script>

<div
  data-testid="command-palette-quick-capture-panel"
  class="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-4 py-3.5"
>
  {#if isLoadingClassroom}
    <p class="py-6 text-center text-xs text-slate-500">Loading Classroom…</p>
  {:else if !hasActiveClass}
    <div class="py-6 text-center">
      <p class="text-sm font-medium text-slate-700">No active Class yet</p>
      <p class="mt-1 text-xs text-slate-500">
        Create your Class in Classroom first to log Observations with <code class="font-mono">@</code>.
      </p>
      <button
        type="button"
        onclick={onOpenClassroom}
        class="mt-3 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800"
      >
        Open Classroom
      </button>
    </div>
  {:else}
    <QuickCaptureGuardrails
      {controller}
      {onApplySuggestion}
      {onApplyResolvedText}
      compact={true}
    />

    <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          data-testid="palette-capture-toggle-quote"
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
          data-testid="palette-capture-toggle-milestone"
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
          data-testid="palette-capture-toggle-starred"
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
      </div>

      <button
        type="button"
        data-testid="palette-capture-submit"
        disabled={!controller.canSubmit}
        onclick={onSubmit}
        class="rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-50"
      >
        {controller.isSaving ? 'Logging…' : 'Log Observation ↵'}
      </button>
    </div>
  {/if}
</div>
