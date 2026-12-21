<script lang="ts">
  import {
    AlertCircle,
    AlertTriangle,
    ArrowRight,
    BookOpen,
    Calendar,
    CheckCircle2,
    Folder,
    Info,
    RefreshCw,
    X,
  } from 'lucide-svelte';
  import { useAssetReplacement } from '$lib/context/appContext';
  import { formatAssetKindLabel } from '$lib/utils/assetDisplay';
  import {
    formatPrepResetLabel,
    formatTimetableWeeksSummary,
    shouldShowMultiLessonWarning,
    shouldShowPrepResetOption,
  } from '$lib/utils/assetReplacementDisplay';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { formatBytes } from '$lib/utils/format';

  const replacement = useAssetReplacement();
  const pending = $derived(replacement.pending);
  const preflight = $derived(pending?.preflight ?? null);

  const kindChanged = $derived(
    preflight !== null && preflight.currentKind !== preflight.proposed.kind
  );

  const showMultiLessonWarning = $derived(
    pending !== null && preflight !== null
      ? shouldShowMultiLessonWarning(preflight, pending.contextLessonId)
      : false
  );

  const showPrepResetCheckbox = $derived(
    preflight !== null ? shouldShowPrepResetOption(preflight) : false
  );

  const prepResetLabel = $derived(
    preflight !== null ? formatPrepResetLabel(preflight) : ''
  );

  const hasContextNote = $derived(
    preflight !== null &&
      !preflight.isIdenticalToCurrent &&
      (preflight.groupTitle !== null || preflight.activeTimetableWeekStarts.length > 0)
  );

  const timetableWeeksSummary = $derived(
    preflight ? formatTimetableWeeksSummary(preflight.activeTimetableWeekStarts) : ''
  );

  const isSubmitDisabled = $derived(
    replacement.isReplacing || (preflight?.isIdenticalToCurrent ?? true)
  );

  function handleWindowKeydown(event: KeyboardEvent) {
    if (!pending) {
      return;
    }
    if (event.key === 'Escape' && !replacement.isReplacing) {
      event.preventDefault();
      event.stopPropagation();
      replacement.cancel();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#if pending && preflight}
  <div
    class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4 backdrop-blur-[1px]"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget && !replacement.isReplacing) {
        replacement.cancel();
      }
    }}
  >
    <div
      use:focusTrap={{ trap: true }}
      role="dialog"
      aria-modal="true"
      aria-labelledby="replace-asset-file-modal-title"
      data-testid="replace-asset-file-modal"
      class="lv-modal-enter flex max-h-[85vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
    >
      <!-- Header -->
      <div class="flex items-start justify-between gap-3 border-b border-slate-200 px-5 py-4">
        <div class="flex min-w-0 items-start gap-3">
          <span
            class="mt-0.5 flex h-9 w-9 shrink-0 items-center justify-center rounded-xl {preflight.isIdenticalToCurrent
              ? 'bg-sky-50 text-sky-600'
              : showMultiLessonWarning
                ? 'bg-amber-50 text-amber-600'
                : 'bg-emerald-50 text-emerald-600'}"
          >
            {#if preflight.isIdenticalToCurrent}
              <CheckCircle2 class="h-5 w-5" />
            {:else if showMultiLessonWarning}
              <AlertTriangle class="h-5 w-5" />
            {:else}
              <RefreshCw class="h-4.5 w-4.5" />
            {/if}
          </span>
          <div class="min-w-0">
            <h2
              id="replace-asset-file-modal-title"
              class="text-sm font-semibold text-slate-900"
            >
              Replace Asset File
            </h2>
            <p class="mt-0.5 truncate text-xs text-slate-500" title={preflight.title}>
              {preflight.title}
            </p>
          </div>
        </div>

        <button
          type="button"
          aria-label="Close replace file dialog"
          disabled={replacement.isReplacing}
          onclick={() => replacement.cancel()}
          class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 disabled:opacity-50"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Body -->
      <div class="min-h-0 flex-1 space-y-3.5 overflow-y-auto px-5 py-4">
        <!-- File comparison summary -->
        <div
          data-testid="replace-file-comparison"
          class="rounded-xl border border-slate-200 bg-slate-50/80 px-3.5 py-3"
        >
          <div class="flex flex-wrap items-center gap-2 text-xs">
            <div class="min-w-0 flex-1">
              <p class="text-[10px] font-semibold uppercase tracking-wide text-slate-400">
                Current file
              </p>
              <p
                class="mt-0.5 truncate font-mono text-xs font-medium text-slate-700"
                title={preflight.currentFilename ?? 'Missing file'}
              >
                {preflight.currentFilename ?? 'Missing file'}
              </p>
              <p class="mt-0.5 text-[11px] tabular-nums text-slate-500">
                {#if preflight.currentIsMissing}
                  <span class="font-medium text-amber-700">Missing on disk</span>
                {:else}
                  {formatBytes(preflight.currentSizeBytes)}
                {/if}
              </p>
            </div>

            <ArrowRight class="h-4 w-4 shrink-0 text-slate-400" aria-hidden="true" />

            <div class="min-w-0 flex-1">
              <p class="text-[10px] font-semibold uppercase tracking-wide text-slate-400">
                New file
              </p>
              <p
                class="mt-0.5 truncate font-mono text-xs font-semibold text-slate-900"
                title={preflight.proposed.filename}
              >
                {preflight.proposed.filename}
              </p>
              <p class="mt-0.5 text-[11px] tabular-nums text-slate-500">
                {formatBytes(preflight.proposed.sizeBytes)}
              </p>
            </div>
          </div>

          {#if kindChanged}
            <div class="mt-2.5 flex items-center gap-1.5 border-t border-slate-200/80 pt-2">
              <span
                data-testid="replace-kind-change-badge"
                class="inline-flex items-center gap-1 rounded-full bg-indigo-50 px-2 py-0.5 text-[11px] font-semibold text-indigo-700 ring-1 ring-indigo-200/80"
              >
                <span>{formatAssetKindLabel(preflight.currentKind)}</span>
                <span aria-hidden="true">→</span>
                <span>{formatAssetKindLabel(preflight.proposed.kind)}</span>
              </span>
              <span class="text-[11px] text-slate-500">
                File type will update automatically.
              </span>
            </div>
          {/if}
        </div>

        <!-- Identical file notice -->
        {#if preflight.isIdenticalToCurrent}
          <div
            role="status"
            data-testid="replace-identical-notice"
            class="flex items-start gap-2.5 rounded-xl border border-sky-200 bg-sky-50/80 px-3.5 py-2.5 text-xs text-sky-900"
          >
            <Info class="mt-0.5 h-4 w-4 shrink-0 text-sky-600" aria-hidden="true" />
            <span>This file is identical to the current Asset file — nothing to replace.</span>
          </div>
        {/if}

        <!-- Multi-Lesson amber warning banner -->
        {#if !preflight.isIdenticalToCurrent && showMultiLessonWarning}
          <div
            role="note"
            data-testid="replace-multi-lesson-warning"
            class="rounded-xl border border-amber-200 bg-amber-50/90 px-3.5 py-3 text-xs text-amber-950"
          >
            <div class="flex items-start gap-2">
              <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-600" aria-hidden="true" />
              <div class="min-w-0 flex-1">
                <p class="font-semibold text-amber-950">
                  {#if preflight.affectedLessons.length > 1}
                    Used in {preflight.affectedLessons.length} Lessons — replacing this file updates
                    all of them:
                  {:else}
                    Also used in another Lesson — replacing this file updates it too:
                  {/if}
                </p>
                <ul class="mt-1.5 space-y-1">
                  {#each preflight.affectedLessons as lesson (lesson.lessonId)}
                    <li class="flex items-center gap-1.5 text-[11px] text-amber-900">
                      <BookOpen class="h-3 w-3 shrink-0 text-amber-600" aria-hidden="true" />
                      <span class="truncate font-medium">{lesson.title}</span>
                      {#if lesson.linkedViaGroup && !lesson.linkedDirectly}
                        <span class="shrink-0 text-amber-700/90">(via Asset Group)</span>
                      {/if}
                    </li>
                  {/each}
                </ul>
              </div>
            </div>
          </div>
        {/if}

        <!-- Quiet Asset Group / Timetable context note -->
        {#if hasContextNote}
          <div
            data-testid="replace-context-note"
            class="space-y-1.5 rounded-xl border border-slate-200/80 bg-slate-50/60 px-3.5 py-2.5 text-[11px] text-slate-600"
          >
            {#if preflight.groupTitle}
              <div class="flex items-center gap-2">
                <Folder class="h-3.5 w-3.5 shrink-0 text-slate-400" aria-hidden="true" />
                <span>
                  Belongs to Asset Group <strong class="font-medium text-slate-800"
                    >{preflight.groupTitle}</strong
                  >.
                </span>
              </div>
            {/if}
            {#if preflight.activeTimetableWeekStarts.length > 0}
              <div class="flex items-center gap-2">
                <Calendar class="h-3.5 w-3.5 shrink-0 text-slate-400" aria-hidden="true" />
                <span>
                  Scheduled on Timetable:
                  <strong class="font-medium text-slate-800">{timetableWeeksSummary}</strong>.
                </span>
              </div>
            {/if}
          </div>
        {/if}

        <!-- Non-blocking duplicate match heads-up -->
        {#if !preflight.isIdenticalToCurrent && preflight.matchingOtherAssets.length > 0}
          <div
            data-testid="replace-duplicate-match-note"
            class="flex items-start gap-2 rounded-xl border border-slate-200 bg-white px-3.5 py-2.5 text-[11px] text-slate-600"
          >
            <Info class="mt-0.5 h-3.5 w-3.5 shrink-0 text-slate-400" aria-hidden="true" />
            <div class="min-w-0 flex-1">
              <p class="font-medium text-slate-700">
                {preflight.matchingOtherAssets.length === 1
                  ? 'Another Asset already uses this exact file:'
                  : `${preflight.matchingOtherAssets.length} other Assets already use this exact file:`}
              </p>
              <p class="mt-0.5 text-slate-600">
                {preflight.matchingOtherAssets.map((m) => m.title).join(', ')}
              </p>
            </div>
          </div>
        {/if}

        <!-- Contextual opt-out prep reset checkbox -->
        {#if showPrepResetCheckbox}
          <div class="rounded-xl border border-slate-200 bg-white px-3.5 py-2.5">
            <label class="flex cursor-pointer items-start gap-2.5 text-xs text-slate-800">
              <input
                type="checkbox"
                data-testid="replace-reset-prep-checkbox"
                checked={pending.resetPrepProgress}
                disabled={replacement.isReplacing}
                onchange={(e) =>
                  replacement.setResetPrepProgress((e.currentTarget as HTMLInputElement).checked)}
                class="mt-0.5 h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-500 disabled:opacity-50"
              />
              <span class="min-w-0 flex-1">
                <span class="block font-medium text-slate-800">{prepResetLabel}</span>
                <span class="mt-0.5 block text-[11px] text-slate-500">
                  Past Timetable Weeks are never changed.
                </span>
              </span>
            </label>
          </div>
        {/if}

        {#if replacement.errorMessage}
          <div
            role="alert"
            data-testid="replace-asset-error"
            class="flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-800"
          >
            <AlertCircle class="mt-0.5 h-4 w-4 shrink-0 text-rose-600" aria-hidden="true" />
            <span>{replacement.errorMessage}</span>
          </div>
        {/if}
      </div>

      <!-- Footer -->
      <div class="flex flex-wrap items-center justify-between gap-3 border-t border-slate-200 bg-slate-50 px-5 py-3.5">
        <p class="text-[11px] text-slate-500">
          {#if preflight.isIdenticalToCurrent}
            No files will be changed.
          {:else if pending.source.kind === 'inboxRelativePath'}
            Moves the Inbox file into your Vault; old file goes to Trash.
          {:else}
            Links, notes, and settings stay intact; old file goes to Trash.
          {/if}
        </p>

        <div class="flex items-center gap-2">
          <button
            type="button"
            disabled={replacement.isReplacing}
            onclick={() => replacement.cancel()}
            class="rounded-lg border border-slate-200 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
          >
            Cancel
          </button>
          <button
            type="button"
            data-testid="confirm-replace-asset-file-btn"
            data-autofocus={!preflight.isIdenticalToCurrent ? true : undefined}
            disabled={isSubmitDisabled}
            onclick={() => void replacement.commitReplacement()}
            class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-emerald-700 disabled:cursor-not-allowed disabled:opacity-50"
          >
            {replacement.isReplacing ? 'Replacing…' : 'Replace File'}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}
