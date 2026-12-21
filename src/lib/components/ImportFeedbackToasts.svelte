<script lang="ts">
  import { AlertCircle, CheckCircle2, Inbox, Info, X } from 'lucide-svelte';
  import {
    useAssetImport,
    useAssetReplacement,
    useInboxStore,
    useSharing,
    useVaultStore,
  } from '$lib/context/appContext';
  import TrashOriginalsToast from './TrashOriginalsToast.svelte';

  const assetImport = useAssetImport();
  const replacement = useAssetReplacement();
  const sharing = useSharing();
  const vaultStore = useVaultStore();
  const inbox = useInboxStore();
</script>

{#if replacement.toast || sharing.toast || inbox.warmToast || assetImport.pendingTrashOriginals || assetImport.moveNotice}
  <div class="fixed bottom-5 right-5 z-50 flex flex-col items-end gap-2.5">
    {#if replacement.toast}
      {@const toast = replacement.toast}
      <div
        role={toast.tone === 'error' ? 'alert' : 'status'}
        aria-live="polite"
        data-testid="replace-asset-feedback-toast"
        class="lv-toast-enter flex max-w-md items-center gap-3 rounded-2xl border bg-slate-900 px-4 py-3 text-white shadow-xl {toast.tone ===
        'error'
          ? 'border-rose-500/40'
          : toast.tone === 'info'
            ? 'border-sky-500/35'
            : 'border-emerald-500/30'}"
      >
        {#if toast.tone === 'error'}
          <AlertCircle class="h-5 w-5 shrink-0 text-rose-400" />
        {:else if toast.tone === 'info'}
          <Info class="h-5 w-5 shrink-0 text-sky-400" />
        {:else}
          <CheckCircle2 class="h-5 w-5 shrink-0 text-emerald-400" />
        {/if}
        <div class="min-w-0 flex-1">
          <p class="text-xs font-medium text-white">{toast.title}</p>
          {#if toast.detail}
            <p class="mt-0.5 text-[11px] text-slate-400">{toast.detail}</p>
          {/if}
        </div>
        <button
          type="button"
          aria-label="Dismiss notification"
          title="Dismiss"
          onclick={() => replacement.dismissToast()}
          class="rounded-lg p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
        >
          <X class="h-4 w-4" />
        </button>
      </div>
    {/if}
    {#if sharing.toast}
      {@const toast = sharing.toast}
      <div
        role={toast.tone === 'error' ? 'alert' : 'status'}
        aria-live="polite"
        data-testid="share-feedback-toast"
        class="lv-toast-enter flex max-w-md items-center gap-3 rounded-2xl border bg-slate-900 px-4 py-3 text-white shadow-xl {toast.tone ===
        'error'
          ? 'border-rose-500/40'
          : 'border-emerald-500/30'}"
      >
        {#if toast.tone === 'error'}
          <AlertCircle class="h-5 w-5 shrink-0 text-rose-400" />
        {:else}
          <CheckCircle2 class="h-5 w-5 shrink-0 text-emerald-400" />
        {/if}
        <div class="min-w-0 flex-1">
          <p class="text-xs font-medium text-white">{toast.title}</p>
          {#if toast.detail}
            <p class="mt-0.5 text-[11px] text-slate-400">{toast.detail}</p>
          {/if}
        </div>
        <button
          type="button"
          aria-label="Dismiss notification"
          title="Dismiss"
          onclick={() => sharing.dismissToast()}
          class="rounded-lg p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
        >
          <X class="h-4 w-4" />
        </button>
      </div>
    {/if}
    {#if inbox.warmToast}
      {@const toast = inbox.warmToast}
      <div
        role="status"
        aria-live="polite"
        data-testid="warm-dock-inbox-toast"
        class="lv-toast-enter flex max-w-md items-center gap-3 rounded-2xl border border-emerald-500/30 bg-slate-900 px-4 py-3 text-white shadow-xl"
      >
        <Inbox class="h-5 w-5 shrink-0 text-emerald-400" />
        <div class="min-w-0 flex-1">
          <p class="text-xs font-medium text-white">
            {#if toast.addedCount > 0}
              Added {toast.addedCount} {toast.addedCount === 1 ? 'file' : 'files'} to Inbox.
            {:else}
              Dropped items were already in Inbox.
            {/if}
          </p>
          <p class="mt-0.5 text-[11px] text-slate-400">
            Ready to triage whenever you want.
          </p>
        </div>
        <button
          type="button"
          onclick={() => void vaultStore.openInboxFromWarmToast()}
          class="lv-press inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-emerald-700 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-800"
        >
          <span>View Inbox</span>
        </button>
        <button
          type="button"
          aria-label="Dismiss Inbox toast"
          title="Dismiss"
          onclick={() => inbox.dismissWarmToast()}
          class="rounded-lg p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
        >
          <X class="h-4 w-4" />
        </button>
      </div>
    {/if}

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
        class="lv-toast-enter flex max-w-md items-center gap-3 rounded-2xl border border-amber-500/30 bg-slate-900 px-4 py-3 text-white shadow-xl"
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
  </div>
{/if}
