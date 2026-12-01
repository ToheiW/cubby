<script lang="ts">
  import { CheckCircle2, X } from 'lucide-svelte';
  import { useAssetImport } from '$lib/context/appContext';
  import TrashOriginalsToast from './TrashOriginalsToast.svelte';

  const assetImport = useAssetImport();
</script>

{#if assetImport.pendingTrashOriginals}
  <TrashOriginalsToast
    pending={assetImport.pendingTrashOriginals}
    isTrashing={assetImport.isTrashingOriginals}
    onTrashOriginals={() => assetImport.trashPendingOriginals()}
    onDismiss={() => assetImport.dismissTrashToast()}
  />
{:else if assetImport.moveNotice}
  <div
    role="status"
    aria-live="polite"
    data-testid="import-move-toast"
    class="fixed bottom-5 right-5 z-40 flex max-w-md items-center gap-3 rounded-2xl border border-amber-500/30 bg-slate-900 px-4 py-3 text-white shadow-xl"
  >
    <CheckCircle2 class="h-5 w-5 shrink-0 text-amber-400" />
    <div class="min-w-0 flex-1">
      <p class="text-xs font-medium text-white">
        Moved {assetImport.moveNotice.importedCount}
        {assetImport.moveNotice.importedCount === 1 ? 'file' : 'files'} into your Vault.
      </p>
      <p class="mt-0.5 text-[11px] text-slate-400">
        {#if assetImport.moveNotice.trashedCount > 0}
          {assetImport.moveNotice.trashedCount}
          {assetImport.moveNotice.trashedCount === 1 ? 'original was' : 'originals were'} moved to
          macOS Trash.
        {:else}
          Files were already inside your Vault and left untouched.
        {/if}
      </p>
    </div>
    <button
      type="button"
      aria-label="Dismiss move confirmation"
      title="Dismiss"
      onclick={() => assetImport.dismissMoveNotice()}
      class="rounded-lg p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
    >
      <X class="h-4 w-4" />
    </button>
  </div>
{/if}
