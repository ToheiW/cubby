<script lang="ts">
  import { untrack } from 'svelte';
  import {
    Activity,
    AlertCircle,
    Check,
    Clock,
    Copy,
    Sparkles,
    X,
  } from 'lucide-svelte';
  import { useClassroomStore, useVaultStore } from '$lib/context/appContext';
  import type { ClassPulse } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import {
    CLASS_PULSE_MAX_BODY_CHARS,
    CLASS_PULSE_MAX_FOCUS_CHARS,
    CLASS_PULSE_SOFT_WORD_LIMIT,
    REFRESH_CLASS_PULSE_PROMPT,
    countWords,
    formatPulseUpdatedLabel,
  } from '$lib/utils/lessonReflections';

  interface Props {
    onClose: () => void;
  }

  let { onClose }: Props = $props();

  const classroom = useClassroomStore();
  const vaultStore = useVaultStore();

  const activeClass = $derived(classroom.activeClass);
  const pulse = $derived<ClassPulse | null>(classroom.classPulse);

  let selectedThemeId = $state<string>('');
  let themeFocusNote = $state('');
  let bodyMarkdown = $state('');
  let isDirty = $state(false);
  let isSaving = $state(false);
  let saveError = $state<string | null>(null);
  let savedFlash = $state(false);
  let copiedPrompt = $state(false);
  let lastBoundClassId = $state<string | null>(untrack(() => classroom.activeClass?.id ?? null));
  let savedTimer: ReturnType<typeof setTimeout> | null = null;
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  function hydrateFromPulse(source: ClassPulse | null) {
    selectedThemeId = source?.currentThemeId ?? '';
    themeFocusNote = source?.themeFocusNote ?? '';
    bodyMarkdown = source?.bodyMarkdown ?? '';
    isDirty = false;
    saveError = null;
  }

  // Hydrate initially, and on class switch; preserve dirty drafts across same-class refreshes.
  $effect(() => {
    const classId = activeClass?.id ?? null;
    const currentPulse = pulse;
    if (classId !== lastBoundClassId) {
      lastBoundClassId = classId;
      hydrateFromPulse(currentPulse);
      return;
    }
    if (!isDirty) {
      selectedThemeId = currentPulse?.currentThemeId ?? '';
      themeFocusNote = currentPulse?.themeFocusNote ?? '';
      bodyMarkdown = currentPulse?.bodyMarkdown ?? '';
    }
  });

  $effect(() => {
    return () => {
      if (savedTimer) clearTimeout(savedTimer);
      if (copiedTimer) clearTimeout(copiedTimer);
    };
  });

  const wordCount = $derived(countWords(bodyMarkdown));
  const hasBody = $derived((pulse?.bodyMarkdown.trim().length ?? 0) > 0);
  const overSoftGuidance = $derived(wordCount > CLASS_PULSE_SOFT_WORD_LIMIT);

  async function handleSave(event: SubmitEvent) {
    event.preventDefault();
    if (!activeClass || isSaving) {
      return;
    }
    const targetClassId = activeClass.id;
    const nextThemeId = selectedThemeId.trim() ? selectedThemeId.trim() : null;
    const nextFocus = themeFocusNote.trim() ? themeFocusNote.trim() : null;
    isSaving = true;
    saveError = null;
    savedFlash = false;
    try {
      const updated = await classroom.upsertClassPulse({
        classId: targetClassId,
        bodyMarkdown: bodyMarkdown.trim(),
        currentThemeId: nextThemeId,
        clearCurrentTheme: nextThemeId === null,
        themeFocusNote: nextFocus,
        clearThemeFocusNote: nextFocus === null,
        source: 'teacher',
      });
      if (!updated) {
        saveError = classroom.errorMessage ?? 'Could not save Class Pulse.';
        return;
      }
      if (activeClass?.id === targetClassId) {
        hydrateFromPulse(updated);
        savedFlash = true;
        if (savedTimer) clearTimeout(savedTimer);
        savedTimer = setTimeout(() => {
          savedFlash = false;
          savedTimer = null;
        }, 2500);
      }
    } finally {
      isSaving = false;
    }
  }

  async function handleCopyPromptName() {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(REFRESH_CLASS_PULSE_PROMPT);
      }
      copiedPrompt = true;
      if (copiedTimer) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => {
        copiedPrompt = false;
        copiedTimer = null;
      }, 2000);
    } catch {
      // Clipboard may be unavailable in non-secure test contexts; keep silent.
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
  class="fixed inset-0 z-40 flex justify-end bg-slate-900/20 backdrop-blur-[1px]"
  onclick={(e) => {
    if (e.target === e.currentTarget && !isSaving) onClose();
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="class-pulse-drawer-title"
    data-testid="class-pulse-drawer"
    class="flex h-full w-full max-w-md flex-col border-l border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <div class="flex items-start justify-between gap-3 border-b border-slate-200 px-5 py-4">
      <div class="min-w-0">
        <div class="flex items-center gap-2">
          <span
            class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-700"
          >
            <Activity class="h-4 w-4" aria-hidden="true" />
          </span>
          <h2 id="class-pulse-drawer-title" class="text-sm font-semibold text-slate-900">
            Class Pulse
          </h2>
          {#if activeClass}
            <span
              class="truncate rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600"
            >
              {activeClass.name}
            </span>
          {/if}
        </div>
        <p class="mt-1 text-xs text-slate-500">
          Lightweight planning context shared with AI as soft hints.
        </p>
      </div>
      <button
        type="button"
        aria-label="Close Class Pulse"
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        <X class="h-4 w-4" aria-hidden="true" />
      </button>
    </div>

    <!-- Body -->
    <form onsubmit={handleSave} class="flex min-h-0 flex-1 flex-col overflow-y-auto px-5 py-4">
      <div class="space-y-4">
        <!-- Status & freshness badges -->
        {#if pulse && hasBody}
          <div class="flex flex-wrap items-center gap-2">
            <span
              data-testid="class-pulse-age-badge"
              class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium {pulse.isStale
                ? 'bg-amber-50 text-amber-900 ring-1 ring-amber-200'
                : 'bg-slate-100 text-slate-600'}"
            >
              <Clock class="h-3 w-3" aria-hidden="true" />
              <span>{formatPulseUpdatedLabel(pulse.ageDays)}</span>
            </span>

            <span
              data-testid="class-pulse-source-badge"
              class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600"
            >
              {pulse.teacherEdited ? 'Teacher edited' : 'AI refreshed'}
            </span>
          </div>

          {#if pulse.isStale}
            <div
              data-testid="class-pulse-stale-nudge"
              role="status"
              class="flex items-start gap-2 rounded-xl border border-amber-200 bg-amber-50 px-3 py-2.5 text-xs text-amber-900"
            >
              <AlertCircle class="mt-0.5 h-4 w-4 shrink-0 text-amber-600" aria-hidden="true" />
              <span>
                Over 3 weeks old — consider a quick refresh from recent Observations and Lesson Reflections.
              </span>
            </div>
          {/if}
        {/if}

        <!-- Pinned Active Theme -->
        <div class="space-y-2.5 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5">
          <div>
            <label
              for="class-pulse-theme-select"
              class="block text-xs font-semibold text-slate-800"
            >
              Active Theme
            </label>
            <p class="mt-0.5 text-[11px] text-slate-500">
              Stays pinned across routine pulse refreshes.
            </p>
            <select
              id="class-pulse-theme-select"
              aria-label="Active Theme"
              bind:value={selectedThemeId}
              onchange={() => (isDirty = true)}
              disabled={isSaving}
              class="mt-1.5 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-600/30 disabled:opacity-60"
            >
              <option value="">None</option>
              {#each vaultStore.themes as theme (theme.id)}
                <option value={theme.id}>{theme.name}</option>
              {/each}
            </select>
          </div>

          <div>
            <label
              for="class-pulse-focus-note"
              class="block text-xs font-medium text-slate-700"
            >
              Theme focus note
            </label>
            <input
              id="class-pulse-focus-note"
              type="text"
              aria-label="Theme focus note"
              maxlength={CLASS_PULSE_MAX_FOCUS_CHARS}
              bind:value={themeFocusNote}
              oninput={() => (isDirty = true)}
              disabled={isSaving}
              placeholder="e.g. Week 3 of 8 — insects & garden habitats"
              class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-600/30 disabled:opacity-60"
            />
          </div>
        </div>

        <!-- Markdown Class Pulse editor -->
        <div>
          <div class="mb-1 flex items-baseline justify-between gap-2">
            <label
              for="class-pulse-body"
              class="text-xs font-semibold text-slate-800"
            >
              Current snapshot (Markdown)
            </label>
            <span
              class="text-[11px] tabular-nums {overSoftGuidance
                ? 'font-medium text-amber-700'
                : 'text-slate-500'}"
            >
              {wordCount} / ~{CLASS_PULSE_SOFT_WORD_LIMIT} words
            </span>
          </div>
          <textarea
            id="class-pulse-body"
            aria-label="Class Pulse Markdown"
            rows="8"
            maxlength={CLASS_PULSE_MAX_BODY_CHARS}
            bind:value={bodyMarkdown}
            oninput={() => (isDirty = true)}
            disabled={isSaving}
            placeholder="- Engaged by hands-on sorting and movement songs&#10;- Attention sweet spot: ~10 minutes seated, best before snack&#10;- Emerging skills: counting 1–5 aloud, scissor snipping&#10;- Recent tweak: break multi-step crafts into two short sittings"
            class="w-full resize-y rounded-xl border border-slate-200 bg-white px-3 py-2.5 font-mono text-xs leading-relaxed text-slate-800 placeholder:text-slate-400 focus:border-emerald-500 focus:outline-none focus:ring-2 focus:ring-emerald-600/30 disabled:opacity-60"
          ></textarea>
          <p class="mt-1.5 text-[11px] leading-relaxed text-slate-500">
            Aim for 5–8 short, class-level bullets (~150 words) on interests, pacing sweet spot,
            emerging skills, and recent teaching takeaways. Avoid individual student names.
          </p>
        </div>

        <!-- Desktop MCP refresh tip -->
        <div
          data-testid="class-pulse-mcp-tip"
          class="rounded-xl border border-slate-200/80 bg-slate-50 px-3 py-2.5 text-[11px] leading-relaxed text-slate-600"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="flex items-start gap-1.5">
              <Sparkles class="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-600" aria-hidden="true" />
              <span>
                To refresh from recent Observations &amp; Lesson Reflections via Desktop MCP, run
                the <code class="rounded bg-white px-1 py-0.5 font-mono text-[11px] text-slate-800 ring-1 ring-slate-200">{REFRESH_CLASS_PULSE_PROMPT}</code>
                prompt.
              </span>
            </div>
            <button
              type="button"
              aria-label="Copy refresh-class-pulse prompt name"
              onclick={() => void handleCopyPromptName()}
              class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-white px-1.5 py-0.5 text-[11px] font-medium text-slate-700 transition hover:bg-slate-100"
            >
              {#if copiedPrompt}
                <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
                <span>Copied</span>
              {:else}
                <Copy class="h-3 w-3" aria-hidden="true" />
                <span>Copy</span>
              {/if}
            </button>
          </div>
        </div>

        {#if saveError}
          <div
            role="alert"
            class="flex items-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
          >
            <AlertCircle class="h-4 w-4 shrink-0 text-rose-600" aria-hidden="true" />
            <span>{saveError}</span>
          </div>
        {/if}
      </div>

      <!-- Footer -->
      <div class="mt-auto flex items-center justify-between gap-3 border-t border-slate-200 pt-4">
        <span role="status" aria-live="polite" class="inline-flex items-center gap-1 text-xs">
          {#if savedFlash}
            <Check class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
            <span class="font-medium text-emerald-700">Saved</span>
          {/if}
        </span>

        <div class="flex items-center gap-2">
          <button
            type="button"
            disabled={isSaving}
            onclick={onClose}
            class="rounded-lg px-3 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900"
          >
            Close
          </button>
          <button
            type="submit"
            disabled={isSaving || !activeClass}
            class="rounded-lg bg-emerald-700 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1 disabled:opacity-50"
          >
            {isSaving ? 'Saving…' : 'Save Class Pulse'}
          </button>
        </div>
      </div>
    </form>
  </div>
</div>
