<script lang="ts">
  import { Check, Copy, Share } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type { Asset, AssetGroup } from '$lib/types';
  import {
    canShareAsset,
    canShareAssetGroup,
    getShareAnchorFromEvent,
    shareTargetKey,
  } from '$lib/utils/shareFeedback';

  type ShareTarget =
    | { kind: 'asset'; asset: Asset }
    | { kind: 'group'; group: AssetGroup };

  interface Props {
    target: ShareTarget;
    variant: 'labeled' | 'icon' | 'card';
    iconSize?: 'sm' | 'md';
  }

  let { target, variant, iconSize = 'sm' }: Props = $props();

  const vaultStore = useVaultStore();

  const targetKey = $derived(
    target.kind === 'asset'
      ? shareTargetKey('asset', target.asset.id)
      : shareTargetKey('group', target.group.id)
  );
  const displayName = $derived(
    target.kind === 'asset'
      ? target.asset.title || target.asset.filename || 'Asset'
      : target.group.title || 'Asset Group'
  );
  const canShare = $derived(
    target.kind === 'asset' ? canShareAsset(target.asset) : canShareAssetGroup(target.group)
  );
  const isCopied = $derived(vaultStore.isCopiedTarget(targetKey));

  const disabledReason = $derived.by(() => {
    if (canShare) {
      return null;
    }
    if (target.kind === 'asset') {
      return target.asset.kind === 'text'
        ? 'No text content to share'
        : 'File is missing from disk';
    }
    return 'No available files or text in this Asset Group';
  });

  const copyTitle = $derived(
    disabledReason
      ? disabledReason
      : isCopied
        ? 'Copied to clipboard'
        : target.kind === 'asset' && target.asset.kind === 'text'
          ? 'Copy text to clipboard'
          : 'Copy to clipboard (paste into WeChat)'
  );

  const shareTitle = $derived(disabledReason ?? 'Share…');

  const iconClass = $derived(iconSize === 'md' ? 'h-4 w-4' : 'h-3.5 w-3.5');

  function handleCopy(event: MouseEvent) {
    event.stopPropagation();
    if (!canShare) {
      return;
    }
    if (target.kind === 'asset') {
      void vaultStore.copyAssetToClipboard(target.asset.id);
    } else {
      void vaultStore.copyAssetGroupToClipboard(target.group.id);
    }
  }

  function handleShare(event: MouseEvent) {
    event.stopPropagation();
    if (!canShare) {
      return;
    }
    const anchor = getShareAnchorFromEvent(event);
    if (target.kind === 'asset') {
      void vaultStore.shareAsset(target.asset.id, anchor);
    } else {
      void vaultStore.shareAssetGroup(target.group.id, anchor);
    }
  }
</script>

{#if variant === 'labeled'}
  <button
    type="button"
    disabled={!canShare}
    title={copyTitle}
    onclick={handleCopy}
    class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition disabled:cursor-not-allowed disabled:opacity-40 {isCopied
      ? 'border-emerald-300 bg-emerald-50 text-emerald-700'
      : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50 hover:text-slate-900'}"
  >
    {#if isCopied}
      <Check class="h-3.5 w-3.5 text-emerald-600" />
      <span>Copied</span>
    {:else}
      <Copy class="h-3.5 w-3.5" />
      <span>Copy</span>
    {/if}
  </button>
  <button
    type="button"
    disabled={!canShare}
    title={shareTitle}
    onclick={handleShare}
    class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
  >
    <Share class="h-3.5 w-3.5" />
    <span>Share</span>
  </button>
{:else if variant === 'icon'}
  <button
    type="button"
    disabled={!canShare}
    aria-label="Copy {displayName}"
    title={copyTitle}
    onclick={handleCopy}
    class="rounded-lg p-1.5 transition disabled:cursor-not-allowed disabled:opacity-40 {isCopied
      ? 'bg-emerald-50 text-emerald-700'
      : 'text-slate-500 hover:bg-slate-200/70 hover:text-slate-900'}"
  >
    {#if isCopied}
      <Check class={iconClass} />
    {:else}
      <Copy class={iconClass} />
    {/if}
  </button>
  <button
    type="button"
    disabled={!canShare}
    aria-label="Share {displayName}"
    title={shareTitle}
    onclick={handleShare}
    class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-200/70 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
  >
    <Share class={iconClass} />
  </button>
{:else}
  <button
    type="button"
    data-no-drag="true"
    draggable="false"
    disabled={!canShare}
    aria-label="Copy {displayName}"
    title={copyTitle}
    onclick={handleCopy}
    class="rounded-md p-1 transition-[opacity,background-color,color] focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-0 disabled:group-hover:opacity-35 {isCopied
      ? 'bg-emerald-50 text-emerald-700 opacity-100'
      : 'text-slate-400 opacity-0 hover:bg-slate-100 hover:text-slate-700'}"
  >
    {#if isCopied}
      <Check class="h-3.5 w-3.5" />
    {:else}
      <Copy class="h-3.5 w-3.5" />
    {/if}
  </button>
  <button
    type="button"
    data-no-drag="true"
    draggable="false"
    disabled={!canShare}
    aria-label="Share {displayName}"
    title={shareTitle}
    onclick={handleShare}
    class="rounded-md p-1 text-slate-400 opacity-0 transition-[opacity,background-color,color] hover:bg-slate-100 hover:text-slate-700 focus:opacity-100 group-hover:opacity-100 disabled:cursor-not-allowed disabled:opacity-0 disabled:group-hover:opacity-35"
  >
    <Share class="h-3.5 w-3.5" />
  </button>
{/if}
