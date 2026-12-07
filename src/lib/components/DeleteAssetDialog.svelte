<script lang="ts">
  import { AlertTriangle, BookOpen, Trash2 } from 'lucide-svelte';
  import type { Asset, LessonSummary } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';

  interface Props {
    asset: Asset;
    affectedLessons: LessonSummary[];
    isLoadingLessons?: boolean;
    onConfirm: () => Promise<void>;
    onClose: () => void;
  }

  let {
    asset,
    affectedLessons,
    isLoadingLessons = false,
    onConfirm,
    onClose,
  }: Props = $props();

  let isDeleting = $state(false);

  async function handleConfirm() {
    isDeleting = true;
    try {
      await onConfirm();
    } finally {
      isDeleting = false;
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !isDeleting) {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4 backdrop-blur-xs"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget && !isDeleting) {
      onClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-label="Delete Asset"
    class="lv-modal-enter w-full max-w-md rounded-2xl border border-slate-200 bg-white p-6 shadow-2xl"
  >
    <div class="flex items-start gap-3">
      <div
        class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-rose-50 text-rose-600"
      >
        <AlertTriangle class="h-5 w-5" />
      </div>
      <div class="min-w-0 flex-1">
        <h2 class="text-base font-semibold text-slate-900">Delete Asset?</h2>
        <p class="mt-1 text-sm text-slate-600">
          Are you sure you want to permanently remove
          <span class="font-semibold text-slate-900">"{asset.title}"</span> from your Vault?
        </p>
        <p class="mt-1.5 text-xs text-slate-500">
          {#if asset.kind === 'text'}
            This Text Asset and its notes will be removed from the Vault database.
          {:else}
            The file <span class="font-mono text-slate-700">{asset.filename}</span> will be moved to
            macOS Trash and its record will be removed from the Vault.
          {/if}
        </p>
      </div>
    </div>

    {#if isLoadingLessons}
      <p class="mt-4 text-xs text-slate-600">Checking linked Lessons…</p>
    {:else if affectedLessons.length > 0}
      <div class="mt-4 rounded-xl border border-amber-200 bg-amber-50/70 p-3.5">
        <p class="text-xs font-semibold text-amber-900">
          Currently used in {affectedLessons.length}
          {affectedLessons.length === 1 ? 'Lesson' : 'Lessons'}:
        </p>
        <ul class="mt-2 max-h-36 space-y-1 overflow-y-auto text-xs text-amber-900">
          {#each affectedLessons as lesson (lesson.id)}
            <li class="flex items-center gap-1.5">
              <BookOpen class="h-3.5 w-3.5 shrink-0 text-amber-700" />
              <span class="truncate font-medium">{lesson.title}</span>
            </li>
          {/each}
        </ul>
        <p class="mt-2 text-[11px] text-amber-800">
          Deleting this Asset will remove it from {affectedLessons.length === 1
            ? 'this Lesson'
            : 'all of these Lessons'}.
        </p>
      </div>
    {:else}
      <p class="mt-4 rounded-xl border border-slate-100 bg-slate-50 px-3.5 py-2.5 text-xs text-slate-500">
        Not currently used in any Lessons.
      </p>
    {/if}

    <div class="mt-6 flex items-center justify-end gap-2">
      <button
        type="button"
        disabled={isDeleting}
        onclick={onClose}
        class="rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
      >
        Cancel
      </button>
      <button
        type="button"
        disabled={isDeleting}
        onclick={() => void handleConfirm()}
        class="lv-press inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3.5 py-2 text-xs font-semibold text-white shadow-xs hover:bg-rose-700 disabled:opacity-50"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>{isDeleting ? 'Deleting…' : 'Delete Asset'}</span>
      </button>
    </div>
  </div>
</div>
