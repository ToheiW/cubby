<script lang="ts">
  import { Printer, SlidersHorizontal, X } from 'lucide-svelte';
  import PrintProfilesSettings from './PrintProfilesSettings.svelte';
  import PrintersSettings from './PrintersSettings.svelte';

  export type SettingsTab = 'printProfiles' | 'printers';

  interface Props {
    initialTab?: SettingsTab;
    onClose: () => void;
  }

  let { initialTab = 'printProfiles', onClose }: Props = $props();
  let activeTab = $state<SettingsTab>('printProfiles');

  $effect(() => {
    activeTab = initialTab;
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.stopPropagation();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/50 p-4 backdrop-blur-[1px]"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      onClose();
    }
  }}
>
  <div
    role="dialog"
    aria-modal="true"
    aria-labelledby="settings-modal-title"
    data-testid="settings-modal"
    class="flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <header class="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
      <div class="flex items-center gap-2.5">
        <h2 id="settings-modal-title" class="text-base font-semibold text-slate-900">Settings</h2>
      </div>
      <button
        type="button"
        aria-label="Close Settings"
        onclick={onClose}
        class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <div class="border-b border-slate-200 bg-slate-50/70 px-5">
      <div role="tablist" aria-label="Settings sections" class="flex items-center gap-1">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'printProfiles'}
          onclick={() => (activeTab = 'printProfiles')}
          class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2.5 text-xs font-semibold transition {activeTab ===
          'printProfiles'
            ? 'border-slate-900 text-slate-900'
            : 'border-transparent text-slate-500 hover:text-slate-800'}"
        >
          <SlidersHorizontal class="h-3.5 w-3.5" />
          <span>Print Profiles</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'printers'}
          onclick={() => (activeTab = 'printers')}
          class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2.5 text-xs font-semibold transition {activeTab ===
          'printers'
            ? 'border-slate-900 text-slate-900'
            : 'border-transparent text-slate-500 hover:text-slate-800'}"
        >
          <Printer class="h-3.5 w-3.5" />
          <span>Printers</span>
        </button>
      </div>
    </div>

    <div class="flex-1 overflow-y-auto p-5">
      {#if activeTab === 'printProfiles'}
        <PrintProfilesSettings />
      {:else if activeTab === 'printers'}
        <PrintersSettings />
      {/if}
    </div>
  </div>
</div>
