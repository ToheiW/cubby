<script lang="ts">
  import { FolderOpen, FolderPlus, AlertTriangle, BookOpen, Inbox } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';

  const vaultStore = useVaultStore();
</script>

<div class="flex min-h-full items-center justify-center bg-[#1e232a] p-6 text-slate-100">
  <div class="w-full max-w-lg rounded-2xl border border-white/10 bg-[#252b34] p-8 shadow-2xl">
    <div class="mb-6 flex items-center gap-3.5">
      <div
        class="flex h-12 w-12 items-center justify-center rounded-xl bg-emerald-500/15 text-emerald-400 ring-1 ring-emerald-500/30"
      >
        <BookOpen class="h-6 w-6" />
      </div>
      <div>
        <h1 class="text-xl font-semibold tracking-tight text-white">Lesson Asset &amp; Prep Vault</h1>
        <p class="text-sm text-slate-400">
          Your self-contained local folder for Themes, Lessons, Props, and Assets.
        </p>
      </div>
    </div>

    {#if vaultStore.pendingDockDropPaths.length > 0}
      {@const pendingCount = vaultStore.pendingDockDropPaths.length}
      <div
        role="status"
        data-testid="pending-dock-drops-banner"
        class="mb-5 flex items-start gap-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-4 py-3 text-sm text-emerald-100"
      >
        <Inbox class="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
        <div class="min-w-0">
          <p class="font-medium text-emerald-50">
            {pendingCount} {pendingCount === 1 ? 'item' : 'items'} waiting for Inbox…
          </p>
          <p class="mt-0.5 text-xs text-emerald-200/80">
            Open or create a Vault below to add them to your Inbox automatically.
          </p>
        </div>
      </div>
    {/if}

    {#if vaultStore.missingVaultPath}
      <div
        role="alert"
        class="mb-5 flex items-start gap-3 rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-3 text-sm text-amber-200"
      >
        <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
        <div class="min-w-0">
          <p class="font-medium text-amber-100">Your previous Vault folder could not be found.</p>
          <p class="mt-1 truncate font-mono text-xs text-amber-200/80" title={vaultStore.missingVaultPath}>
            {vaultStore.missingVaultPath}
          </p>
          <p class="mt-1 text-xs text-amber-200/80">
            Open its new location or create a brand-new Vault folder below.
          </p>
        </div>
      </div>
    {/if}

    {#if vaultStore.errorMessage}
      <div
        role="alert"
        class="mb-5 flex items-start justify-between gap-3 rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-3 text-sm text-rose-200"
      >
        <span>{vaultStore.errorMessage}</span>
        <button
          type="button"
          onclick={() => vaultStore.clearError()}
          class="shrink-0 text-xs font-medium text-rose-300 hover:text-white"
        >
          Dismiss
        </button>
      </div>
    {/if}

    <div class="space-y-3">
      <button
        type="button"
        disabled={vaultStore.isBusy}
        onclick={() => void vaultStore.createNewVault()}
        class="flex w-full items-center justify-between rounded-xl bg-emerald-500 px-5 py-4 text-left text-white transition hover:bg-emerald-400 disabled:cursor-not-allowed disabled:opacity-60"
      >
        <div class="flex items-center gap-3.5">
          <FolderPlus class="h-5 w-5 shrink-0" />
          <div>
            <div class="font-semibold">Create New Vault</div>
            <div class="text-xs text-emerald-50/90">
              Start a clean empty Vault in any folder on your Mac or iCloud Drive.
            </div>
          </div>
        </div>
      </button>

      <button
        type="button"
        disabled={vaultStore.isBusy}
        onclick={() => void vaultStore.openExistingVault()}
        class="flex w-full items-center justify-between rounded-xl border border-white/10 bg-white/5 px-5 py-4 text-left text-slate-100 transition hover:bg-white/10 disabled:cursor-not-allowed disabled:opacity-60"
      >
        <div class="flex items-center gap-3.5">
          <FolderOpen class="h-5 w-5 shrink-0 text-slate-300" />
          <div>
            <div class="font-semibold">Open Existing Vault</div>
            <div class="text-xs text-slate-400">
              Load an existing Vault folder containing your Lessons and Assets.
            </div>
          </div>
        </div>
      </button>
    </div>
  </div>
</div>
