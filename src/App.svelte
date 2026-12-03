<script lang="ts">
  import { onMount } from 'svelte';
  import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
  import { createTauriDesktopShellAdapter } from '$lib/adapter/tauriDesktopShell';
  import type { VaultClient } from '$lib/adapter/vaultClient';
  import AppShell from '$lib/components/AppShell.svelte';
  import VaultPicker from '$lib/components/VaultPicker.svelte';
  import { setAppContext } from '$lib/context/appContext';
  import { createOfficeThumbnailCache } from '$lib/office/officeThumbnailCache';
  import { createPdfJsRenderer, type PdfRenderer } from '$lib/pdf/pdfRenderer';
  import { createVaultStore } from '$lib/store/vaultStore.svelte';

  interface Props {
    vault?: VaultClient;
    shell?: DesktopShellAdapter;
    pdf?: PdfRenderer;
  }

  let { vault, shell, pdf }: Props = $props();

  const effectiveShell = (() => shell ?? createTauriDesktopShellAdapter())();
  const effectivePdf = (() => pdf ?? createPdfJsRenderer())();
  const officeThumbnails = (() => createOfficeThumbnailCache(effectiveShell))();
  const vaultStore = (() => createVaultStore({ vault, shell: effectiveShell }))();
  setAppContext({
    store: vaultStore,
    shell: effectiveShell,
    pdf: effectivePdf,
    officeThumbnails,
  });

  let lastClearedGeneration = 0;
  $effect(() => {
    const generation = vaultStore.vaultGeneration;
    if (generation > lastClearedGeneration) {
      const hadPreviousVault = lastClearedGeneration > 0;
      lastClearedGeneration = generation;
      effectivePdf.clearCache();
      officeThumbnails.clearCache();
      if (hadPreviousVault) {
        void effectiveShell.closeAssetQuickLook().catch(() => {});
      }
    }
  });

  onMount(() => {
    void vaultStore.initialize();
  });
</script>

{#if vaultStore.status === 'loading'}
  <div class="flex h-full min-h-screen items-center justify-center bg-[#1e232a] text-sm text-slate-400">
    Opening Vault…
  </div>
{:else if vaultStore.status === 'ready' && vaultStore.activeVault}
  {#key vaultStore.activeVault.path}
    <AppShell />
  {/key}
{:else}
  <VaultPicker />
{/if}
