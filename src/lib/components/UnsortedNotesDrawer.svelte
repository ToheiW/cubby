<script lang="ts">
  import {
    ArrowRightLeft,
    ChevronDown,
    ChevronRight,
    ClipboardPaste,
    Inbox,
    Split,
    Trash2,
  } from 'lucide-svelte';
  import { tick, untrack } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import {
    formatUnsortedSourceLabel,
    formatUnsortedTimestamp,
  } from '$lib/utils/dailyLogFormat';
  import UnsortedNoteTriageEditor from './UnsortedNoteTriageEditor.svelte';

  interface Props {
    pasteOpen?: boolean;
  }

  let { pasteOpen = $bindable(false) }: Props = $props();

  const classroom = useClassroomStore();

  let collapsedByUser = $state(true);
  let confirmId = $state<string | null>(null);
  let cancelDelete = $state<HTMLButtonElement>();
  let deleteTrigger: HTMLButtonElement;
  let pasteText = $state('');
  let pasteError = $state<string | null>(null);
  let isSavingPaste = $state(false);
  let pasteInputEl = $state<HTMLTextAreaElement | null>(null);

  let activeTriage = $state<{ noteId: string; mode: 'convert' | 'split' } | null>(null);
  let dismissingId = $state<string | null>(null);

  const waitingNotes = $derived(classroom.dailyLog.unsortedNotes);
  const showDrawer = $derived(waitingNotes.length > 0 || pasteOpen);
  const isExpanded = $derived(pasteOpen || !collapsedByUser);

  // Auto-expand and focus textarea when Paste Raw Note opens
  $effect(() => {
    if (pasteOpen) {
      collapsedByUser = false;
      void tick().then(() => {
        pasteInputEl?.focus();
      });
    }
  });

  // Reset paste draft and active triage when switching active Class
  let lastClassId = untrack(() => classroom.activeClass?.id ?? null);
  $effect(() => {
    const nextClassId = classroom.activeClass?.id ?? null;
    if (nextClassId !== lastClassId) {
      lastClassId = nextClassId;
      collapsedByUser = true;
      confirmId = null;
      pasteText = '';
      pasteError = null;
      pasteOpen = false;
      activeTriage = null;
    }
  });

  // If the triaged note was removed externally via live sync, clear activeTriage cleanly
  $effect(() => {
    if (confirmId && !waitingNotes.some(n => n.id === confirmId)) confirmId = null;
    if (activeTriage && !waitingNotes.some((n) => n.id === activeTriage?.noteId)) {
      activeTriage = null;
    }
  });

  async function handlePasteSubmit(event: SubmitEvent) {
    event.preventDefault();
    const activeClass = classroom.activeClass;
    if (!activeClass || isSavingPaste) {
      return;
    }
    const trimmed = pasteText.trim();
    if (!trimmed) {
      pasteError = 'Paste or type a raw note before saving.';
      return;
    }

    pasteError = null;
    isSavingPaste = true;
    try {
      const created = await classroom.dailyLog.createUnsortedNote(
        {
          classId: activeClass.id,
          rawText: trimmed,
          source: 'manual_paste',
        },
        { toastLabel: 'Saved pasted note to Unsorted Notes' }
      );
      if (!created) {
        pasteError = classroom.errorMessage ?? 'Could not save Unsorted Note.';
        classroom.clearError();
        return;
      }
      pasteText = '';
      pasteOpen = false;
      collapsedByUser = false;
    } finally {
      isSavingPaste = false;
    }
  }

  function closePasteForm() {
    pasteOpen = false;
    pasteError = null;
  }

  function openTriage(noteId: string, mode: 'convert' | 'split') {
    confirmId = null;
    if (activeTriage?.noteId === noteId && activeTriage.mode === mode) {
      activeTriage = null;
      return;
    }
    activeTriage = { noteId, mode };
  }

  function cancelConfirmation() {
    confirmId = null;
    deleteTrigger?.focus();
  }

  async function handleDismiss(noteId: string) {
    if (dismissingId || confirmId !== noteId) {
      return;
    }
    dismissingId = noteId;
    try {
      const ok = await classroom.dailyLog.dismissUnsortedNote(noteId);
      if (ok && activeTriage?.noteId === noteId) {
        activeTriage = null;
      }
    } finally {
      dismissingId = null;
    }
  }
</script>

{#if showDrawer}
  <section
    data-testid="unsorted-notes-drawer"
    data-expanded={isExpanded ? 'true' : 'false'}
    aria-label="Unsorted Notes Triage"
    class="overflow-hidden rounded-2xl border border-amber-300/80 bg-amber-50/75 shadow-2xs"
  >
    <!-- Collapsible amber banner header -->
    <div class="flex items-center justify-between gap-3 px-4 py-2.5">
      <button
        type="button"
        data-testid="unsorted-drawer-toggle"
        aria-expanded={isExpanded}
        onclick={() => {
          if (isExpanded) {
            pasteOpen = false;
            confirmId = null;
            collapsedByUser = true;
          } else {
            collapsedByUser = false;
          }
        }}
        class="flex min-w-0 flex-1 items-center gap-2.5 text-left"
      >
        <span
          class="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg bg-amber-500/20 text-amber-800"
        >
          <Inbox class="h-3.5 w-3.5" aria-hidden="true" />
        </span>
        <span class="text-xs font-semibold text-amber-950">Unsorted Notes</span>
        {#if waitingNotes.length > 0}
          <span
            data-testid="unsorted-drawer-count"
            class="inline-flex min-w-[20px] items-center justify-center rounded-full bg-amber-500/90 px-1.5 py-0.5 text-[11px] font-bold leading-none tabular-nums text-slate-950"
          >
            {waitingNotes.length}
          </span>
          <span class="ml-auto text-xs font-semibold text-amber-900">
            {isExpanded ? 'Hide' : 'Review'}
          </span>
        {/if}
        <span class="text-amber-700">
          {#if isExpanded}
            <ChevronDown class="h-4 w-4" aria-hidden="true" />
          {:else}
            <ChevronRight class="h-4 w-4" aria-hidden="true" />
          {/if}
        </span>
      </button>
    </div>

    {#if isExpanded}
      <div class="space-y-3 border-t border-amber-200/80 px-4 py-3">
        <!-- Inline Paste Raw Note form -->
        {#if pasteOpen}
          <form
            data-testid="paste-raw-note-form"
            onsubmit={handlePasteSubmit}
            class="flex flex-col gap-2 rounded-xl border border-amber-300/80 bg-white p-3 shadow-2xs"
          >
            <div class="flex items-center gap-2 text-xs font-semibold text-slate-800">
              <ClipboardPaste class="h-3.5 w-3.5 text-amber-700" aria-hidden="true" />
              <span>Paste Raw Note</span>
              <span class="font-normal text-slate-500">
                Save raw text or multi-Student brain-dumps to triage later.
              </span>
            </div>

            <textarea
              bind:this={pasteInputEl}
              data-testid="paste-raw-note-input"
              aria-label="Raw note text"
              rows="3"
              bind:value={pasteText}
              onkeydown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  closePasteForm();
                } else if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
                  e.preventDefault();
                  void handlePasteSubmit(new SubmitEvent('submit'));
                }
              }}
              placeholder="Paste raw classroom notes, voice transcripts, or multi-student jottings…"
              class="w-full resize-none rounded-lg border border-slate-200 bg-slate-50/50 px-3 py-2 text-xs text-slate-900 placeholder:text-slate-400 focus:border-amber-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-amber-500/20"
            ></textarea>

            {#if pasteError}
              <p role="alert" class="text-xs text-rose-600">{pasteError}</p>
            {/if}

            <div class="flex items-center justify-end gap-2">
              <button
                type="button"
                onclick={closePasteForm}
                disabled={isSavingPaste}
                class="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-600 hover:bg-slate-50"
              >
                Cancel
              </button>
              <button
                type="submit"
                data-testid="paste-raw-note-submit"
                disabled={isSavingPaste || pasteText.trim().length === 0}
                class="rounded-lg bg-amber-600 px-3 py-1 text-xs font-semibold text-white transition hover:bg-amber-700 disabled:cursor-not-allowed disabled:opacity-50"
              >
                {isSavingPaste ? 'Saving…' : 'Save to Unsorted'}
              </button>
            </div>
          </form>
        {/if}

        <!-- Waiting Unsorted Notes queue -->
        {#each waitingNotes as note (note.id)}
          {@const isTriaging = activeTriage?.noteId === note.id}
          <article
            data-testid={`unsorted-note-card-${note.id}`}
            class="rounded-xl border border-amber-200/90 bg-white/95 px-3.5 py-2.5 shadow-2xs"
          >
            <div class="flex flex-wrap items-start justify-between gap-3">
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span
                    data-testid={`unsorted-note-source-${note.id}`}
                    class="inline-flex items-center rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-semibold text-amber-900"
                  >
                    {formatUnsortedSourceLabel(note.source)}
                  </span>
                  <span
                    data-testid={`unsorted-note-timestamp-${note.id}`}
                    class="text-[11px] tabular-nums text-slate-500"
                  >
                    {formatUnsortedTimestamp(note.capturedAt)}
                  </span>
                </div>

                <p
                  data-testid={`unsorted-note-text-${note.id}`}
                  class="mt-1.5 whitespace-pre-wrap text-xs leading-relaxed text-slate-800"
                >
                  {note.rawText}
                </p>
              </div>

              <div class="flex shrink-0 items-center gap-1.5">
                <button
                  type="button"
                  data-testid={`unsorted-convert-btn-${note.id}`}
                  aria-pressed={isTriaging && activeTriage?.mode === 'convert'}
                  onclick={() => openTriage(note.id, 'convert')}
                  class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-xs font-semibold transition {isTriaging &&
                  activeTriage?.mode === 'convert'
                    ? 'border-emerald-400 bg-emerald-50 text-emerald-800'
                    : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'}"
                >
                  <ArrowRightLeft class="h-3 w-3" aria-hidden="true" />
                  <span>Convert</span>
                </button>

                <button
                  type="button"
                  data-testid={`unsorted-split-btn-${note.id}`}
                  aria-pressed={isTriaging && activeTriage?.mode === 'split'}
                  onclick={() => openTriage(note.id, 'split')}
                  class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-xs font-semibold transition {isTriaging &&
                  activeTriage?.mode === 'split'
                    ? 'border-emerald-400 bg-emerald-50 text-emerald-800'
                    : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'}"
                >
                  <Split class="h-3 w-3" aria-hidden="true" />
                  <span>Split</span>
                </button>

                <button
                  type="button"
                  data-testid={`unsorted-dismiss-btn-${note.id}`}
                  disabled={!!dismissingId}
                  aria-expanded={confirmId === note.id}
                  onclick={(event) => {
                    deleteTrigger = event.currentTarget;
                    confirmId = note.id;
                    void tick().then(() => cancelDelete?.focus());
                  }}
                  class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:border-rose-200 hover:bg-rose-50 hover:text-rose-700 disabled:opacity-50"
                >
                  <Trash2 class="h-3 w-3" aria-hidden="true" />
                  <span>Delete note</span>
                </button>
              </div>
            </div>

            {#if confirmId === note.id}
              <div role="alertdialog" tabindex="-1" aria-label="Delete this note permanently?"
                onkeydown={(event) => {
                  if (event.key === 'Escape' && !dismissingId) {
                    event.stopPropagation();
                    cancelConfirmation();
                  }
                }}
                class="mt-3 flex flex-wrap items-center gap-2 rounded-lg bg-rose-50 p-3 text-xs text-rose-950">
                <span class="mr-auto font-medium">Delete this note permanently?</span>
                <button type="button" bind:this={cancelDelete} disabled={!!dismissingId}
                  onclick={cancelConfirmation} class="rounded-lg bg-white px-3 py-1.5 font-semibold">Cancel</button>
                <button type="button" disabled={!!dismissingId} onclick={() => void handleDismiss(note.id)}
                  class="rounded-lg bg-rose-700 px-3 py-1.5 font-semibold text-white">Delete permanently</button>
              </div>
            {/if}

            {#if isTriaging && activeTriage}
              <UnsortedNoteTriageEditor
                {note}
                mode={activeTriage?.mode ?? 'convert'}
                onClose={() => (activeTriage = null)}
              />
            {/if}
          </article>
        {/each}
      </div>
    {/if}
  </section>
{/if}
