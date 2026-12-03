<script lang="ts">
  import { FolderOpen, Inbox, SearchX } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import FileDropOverlay from './FileDropOverlay.svelte';
  import InboxBatchTriagePanel from './InboxBatchTriagePanel.svelte';
  import InboxPreviewPane from './InboxPreviewPane.svelte';
  import InboxQueue from './InboxQueue.svelte';

  const vaultStore = useVaultStore();
</script>

<FileDropOverlay
  scopeLabel="Inbox"
  allowCommandMove={false}
  onDropFiles={(paths) => vaultStore.addToInbox(paths, { source: 'in-app' })}
/>

{#if vaultStore.inboxItems.length === 0}
  <div class="flex h-full flex-1 flex-col items-center justify-center p-8 text-center">
    <div
      class="flex h-14 w-14 items-center justify-center rounded-2xl bg-emerald-50 text-emerald-600"
    >
      <Inbox class="h-7 w-7" />
    </div>
    <h2 class="mt-4 text-base font-semibold text-slate-900">Your Inbox is empty</h2>
    <p class="mt-1.5 max-w-md text-sm text-slate-500">
      Drag files or folders onto this window, drop them onto the Dock icon, or save directly into your Vault's <code class="rounded bg-slate-100 px-1.5 py-0.5 text-xs text-slate-700">inbox/</code> folder to triage them here.
    </p>
    <button
      type="button"
      onclick={() => void vaultStore.openInboxFolderInFinder()}
      class="mt-5 inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
    >
      <FolderOpen class="h-4 w-4 text-slate-400" />
      <span>Open Folder in Finder</span>
    </button>
  </div>
{:else if vaultStore.filteredInboxItems.length === 0}
  <div class="flex h-full flex-1 flex-col items-center justify-center p-8 text-center">
    <div class="flex h-12 w-12 items-center justify-center rounded-2xl bg-slate-100 text-slate-400">
      <SearchX class="h-6 w-6" />
    </div>
    <h2 class="mt-4 text-sm font-semibold text-slate-900">
      No Inbox items match your current search or filter
    </h2>
    <p class="mt-1 text-xs text-slate-500">
      Try a different filename, folder path, or file type filter.
    </p>
    <button
      type="button"
      onclick={() => vaultStore.clearInboxFilters()}
      class="mt-4 inline-flex items-center rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:bg-slate-50"
    >
      Clear filters
    </button>
  </div>
{:else}
  <div class="flex h-full min-h-0 w-full flex-1 overflow-hidden">
    <InboxQueue />
    {#if vaultStore.selectedInboxItems.length > 0}
      <InboxBatchTriagePanel items={vaultStore.selectedInboxItems} />
    {:else if vaultStore.activeInboxItem}
      <InboxPreviewPane item={vaultStore.activeInboxItem} />
    {/if}
  </div>
{/if}
