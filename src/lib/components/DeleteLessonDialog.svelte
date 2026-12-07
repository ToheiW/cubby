<script lang="ts">
  import { Trash2, X } from 'lucide-svelte';
  import { focusTrap } from '$lib/utils/focusTrap';

  interface Props {
    lessonTitle: string;
    onConfirm: () => Promise<void>;
    onClose: () => void;
  }

  let { lessonTitle, onConfirm, onClose }: Props = $props();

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
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="delete-lesson-title"
    class="lv-modal-enter w-full max-w-sm rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl"
  >
    <div class="flex items-start justify-between gap-3">
      <div class="flex items-center gap-3">
        <div
          class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-rose-50 text-rose-600"
        >
          <Trash2 class="h-5 w-5" />
        </div>
        <div>
          <h2 id="delete-lesson-title" class="text-base font-semibold text-slate-900">
            Delete Lesson
          </h2>
          <p class="mt-0.5 text-xs text-slate-500">"{lessonTitle}"</p>
        </div>
      </div>
      <button
        type="button"
        aria-label="Close"
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <p class="mt-4 text-sm text-slate-600">
      This removes only this Lesson from your Vault. All linked Assets will remain intact in your
      Vault and will not be deleted.
    </p>

    <div class="mt-5 flex items-center justify-end gap-2">
      <button
        type="button"
        onclick={onClose}
        disabled={isDeleting}
        class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
      >
        Cancel
      </button>
      <button
        type="button"
        onclick={handleConfirm}
        disabled={isDeleting}
        class="rounded-xl bg-rose-600 px-4 py-2 text-xs font-semibold text-white transition hover:bg-rose-700 disabled:opacity-60"
      >
        Delete Lesson
      </button>
    </div>
  </div>
</div>
