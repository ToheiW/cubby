<script lang="ts">
  import { onMount } from 'svelte';
  import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
  import { createTauriDesktopShellAdapter } from '$lib/adapter/tauriDesktopShell';
  import type { VaultClient } from '$lib/adapter/vaultClient';
  import AppShell from '$lib/components/AppShell.svelte';
  import VaultPicker from '$lib/components/VaultPicker.svelte';
  import { setAppContext } from '$lib/context/appContext';
  import { createImageThumbnailCache } from '$lib/images/imageThumbnailCache.svelte';
  import { createOfficeThumbnailCache } from '$lib/office/officeThumbnailCache.svelte';
  import { createPdfJsRenderer, type PdfRenderer } from '$lib/pdf/pdfRenderer';
  import { createVaultStore } from '$lib/store/vaultStore.svelte';

  interface Props {
    vault?: VaultClient;
    shell?: DesktopShellAdapter;
    pdf?: PdfRenderer;
  }

  let { vault, shell, pdf }: Props = $props();

  const effectiveShell = (() => shell ?? createTauriDesktopShellAdapter())();
  const effectivePdf = (() =>
    pdf ??
    createPdfJsRenderer({
      nativeThumbnailResolver: effectiveShell.getPdfThumbnailUrl
        ? (assetId) => effectiveShell.getPdfThumbnailUrl!(assetId, 'thumbnail')
        : undefined,
    }))();
  const officeThumbnails = (() => createOfficeThumbnailCache(effectiveShell))();
  const imageThumbnails = (() => createImageThumbnailCache(effectiveShell))();
  const vaultStore = (() => createVaultStore({ vault, shell: effectiveShell }))();
  setAppContext({
    store: vaultStore,
    shell: effectiveShell,
    pdf: effectivePdf,
    officeThumbnails,
    imageThumbnails,
  });

  const FOCUS_REFRESH_COOLDOWN_MS = 1000;

  let lastClearedGeneration = 0;
  let lastHandledMediaRevision = 0;
  let lastFocusRevalidatedMediaRevision = 0;
  let lastFocusRefreshAt = 0;
  let isRefreshingOnFocus = false;

  $effect(() => {
    const generation = vaultStore.vaultGeneration;
    if (generation > lastClearedGeneration) {
      const hadPreviousVault = lastClearedGeneration > 0;
      lastClearedGeneration = generation;
      lastFocusRefreshAt = 0;
      effectivePdf.clearCache();
      officeThumbnails.clearCache();
      imageThumbnails.clearCache();
      if (hadPreviousVault) {
        void effectiveShell.closeAssetQuickLook().catch(() => {});
      }
    }
  });

  $effect(() => {
    const mediaRevision = vaultStore.assetMediaRevision;
    if (mediaRevision > lastHandledMediaRevision) {
      lastHandledMediaRevision = mediaRevision;
      const invalidatedIds = vaultStore.consumeInvalidatedAssetIds();
      for (const assetId of invalidatedIds) {
        effectivePdf.invalidateAsset?.(assetId);
      }
      if (!isRefreshingOnFocus && mediaRevision > lastFocusRevalidatedMediaRevision) {
        officeThumbnails.revalidate();
        imageThumbnails.revalidate();
      }
    }
  });

  function handleWindowFocus(): void {
    if (vaultStore.status !== 'ready' || !vaultStore.activeVault || isRefreshingOnFocus) {
      return;
    }
    const now = Date.now();
    if (now - lastFocusRefreshAt < FOCUS_REFRESH_COOLDOWN_MS) {
      return;
    }
    lastFocusRefreshAt = now;
    isRefreshingOnFocus = true;
    const generation = vaultStore.vaultGeneration;

    void (async () => {
      try {
        await vaultStore.refreshSnapshot();
        if (
          vaultStore.status === 'ready' &&
          vaultStore.activeVault &&
          vaultStore.vaultGeneration === generation
        ) {
          lastFocusRevalidatedMediaRevision = vaultStore.assetMediaRevision;
          officeThumbnails.revalidate();
          imageThumbnails.revalidate();
        }
      } finally {
        isRefreshingOnFocus = false;
      }
    })();
  }

  onMount(() => {
    let disposed = false;
    let unlistenDockDrops: (() => void) | null = null;

    void effectiveShell
      .onDockFilesDropped((event) => {
        if (!disposed) {
          void vaultStore.handleDockFilesDropped(event.paths, event.coldLaunch);
        }
      })
      .then((unlisten) => {
        if (disposed) {
          unlisten();
        } else {
          unlistenDockDrops = unlisten;
        }
      })
      .catch(() => {});

    void vaultStore.initialize();
    const unsubscribeInbox = vaultStore.subscribeToInboxChanges();
    const unsubscribeVault = vaultStore.subscribeToVaultChanges();
    window.addEventListener('focus', handleWindowFocus);
    return () => {
      disposed = true;
      unsubscribeInbox();
      unsubscribeVault();
      window.removeEventListener('focus', handleWindowFocus);
      if (unlistenDockDrops) {
        unlistenDockDrops();
      }
    };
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
