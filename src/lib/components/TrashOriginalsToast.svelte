<script lang="ts">
  import { CheckCircle2, Trash2, X } from 'lucide-svelte';
  import type { PendingTrashOriginals } from '$lib/types';

  interface Props {
    pending: PendingTrashOriginals;
    isTrashing: boolean;
    onTrashOriginals: () => Promise<boolean>;
    onDismiss: () => void;
  }

  let { pending, isTrashing, onTrashOriginals, onDismiss }: Props = $props();

  const fileCountLabel = $derived(
    pending.importedCount === 1 ? '1 file' : `${pending.importedCount} files`
  );
</script>

<div
  role="status"
  aria-live="polite"
  class="fixed bottom-5 right-5 z-50 flex max-w-md items-center gap-3 rounded-2xl border border-slate-200 bg-slate-900 px-4 py-3 text-white shadow-xl"
>
  <CheckCircle2 class="h-5 w-5 shrink-0 text-emerald-400" />

  <div class="min-w-0 flex-1">
    <p class="text-xs font-medium text-white">
      Copied {fileCountLabel} into your Vault.
    </p>
    <p class="mt-0.5 text-[11px] text-slate-400">
      Original files are untouched unless you move them to Trash.
    </p>
  </div>

  <button
    type="button"
    disabled={isTrashing}
    onclick={() => void onTrashOriginals()}
    class="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-emerald-500 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-600 disabled:opacity-60"
  >
    <Trash2 class="h-3.5 w-3.5" />
    <span>{isTrashing ? 'Moving…' : 'Move originals to Trash?'}</span>
  </button>

  <button
    type="button"
    aria-label="Dismiss trash toast"
    title="Dismiss"
    onclick={onDismiss}
    class="rounded-lg p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
  >
    <X class="h-4 w-4" />
  </button>
</div>
