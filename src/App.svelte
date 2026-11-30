<script lang="ts">
  import { onMount } from 'svelte';
  import { createTauriVaultAdapter } from '$lib/adapter/tauriVaultAdapter';
  import type { VaultAdapter } from '$lib/adapter/vaultAdapter';
  import AppShell from '$lib/components/AppShell.svelte';
  import VaultPicker from '$lib/components/VaultPicker.svelte';
  import { createVaultStore } from '$lib/store/vaultStore.svelte';

  interface Props {
    adapter?: VaultAdapter;
  }

  let { adapter }: Props = $props();

  const resolvedAdapter = (() => adapter ?? createTauriVaultAdapter())();
  const vaultStore = createVaultStore(resolvedAdapter);

  onMount(() => {
    void vaultStore.initialize();
  });
</script>

{#if vaultStore.status === 'loading'}
  <div class="flex h-full min-h-screen items-center justify-center bg-[#1e232a] text-sm text-slate-400">
    Opening Vault…
  </div>
{:else if vaultStore.status === 'ready' && vaultStore.activeVault}
  <AppShell
    vault={vaultStore.activeVault}
    themes={vaultStore.themes}
    activeTheme={vaultStore.activeTheme}
    navSelection={vaultStore.navSelection}
    errorMessage={vaultStore.errorMessage}
    isBusy={vaultStore.isBusy}
    onSelectNav={(selection) => vaultStore.selectNav(selection)}
    onOpenVault={() => vaultStore.openExistingVault()}
    onCreateVault={() => vaultStore.createNewVault()}
    onCreateTheme={(input) => vaultStore.createTheme(input)}
    onUpdateTheme={(input) => vaultStore.updateTheme(input)}
    onReorderThemes={(orderedIds) => vaultStore.reorderThemes(orderedIds)}
    onDeleteTheme={(id) => vaultStore.deleteTheme(id)}
    onDismissError={() => vaultStore.clearError()}
  />
{:else}
  <VaultPicker
    missingVaultPath={vaultStore.missingVaultPath}
    errorMessage={vaultStore.errorMessage}
    isBusy={vaultStore.isBusy}
    onCreateVault={() => void vaultStore.createNewVault()}
    onOpenVault={() => void vaultStore.openExistingVault()}
    onDismissError={() => vaultStore.clearError()}
  />
{/if}
