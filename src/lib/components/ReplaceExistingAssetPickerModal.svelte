<script lang="ts">
  import { CheckCircle2, RefreshCw, Search, X } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type { Asset, AssetFilterKind, InboxItem } from '$lib/types';
  import { formatAssetBadgeLabel, formatAssetKindLabel } from '$lib/utils/assetDisplay';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { formatBytes } from '$lib/utils/format';
  import AssetThumbnail from './AssetThumbnail.svelte';

  interface Props {
    inboxItem: InboxItem;
    onSelectAsset: (asset: Asset) => void;
    onClose: () => void;
  }

  let { inboxItem, onSelectAsset, onClose }: Props = $props();

  const vaultStore = useVaultStore();

  const FILE_KIND_OPTIONS: ReadonlyArray<{ value: AssetFilterKind | null; label: string }> = [
    { value: null, label: 'All' },
    { value: 'pdf', label: 'PDF' },
    { value: 'office', label: 'Office' },
    { value: 'image', label: 'Image' },
    { value: 'audio', label: 'Audio' },
    { value: 'other', label: 'Other' },
  ];

  let searchQuery = $state('');
  let selectedKind = $state<AssetFilterKind | null>(null);
  let assets = $state<Asset[]>([]);
  let isLoading = $state(false);
  let loadError = $state<string | null>(null);
  let requestSeq = 0;

  $effect(() => {
    const query = searchQuery;
    const kind = selectedKind;
    const generation = vaultStore.vaultGeneration;
    const seq = ++requestSeq;
    isLoading = true;
    loadError = null;

    void vaultStore
      .queryAssetPicker({
        filter: { kind: 'all' },
        searchQuery: query,
        kind,
        includeGroups: false,
      })
      .then((result) => {
        if (seq !== requestSeq || generation !== vaultStore.vaultGeneration) {
          return;
        }
        assets = result.items
          .filter((entry): entry is { itemKind: 'asset'; asset: Asset } => entry.itemKind === 'asset')
          .map((entry) => entry.asset)
          .filter((asset) => asset.kind !== 'text');
        isLoading = false;
      })
      .catch((err) => {
        if (seq === requestSeq && generation === vaultStore.vaultGeneration) {
          loadError = err instanceof Error ? err.message : String(err);
          isLoading = false;
        }
      });

    return () => {
      requestSeq += 1;
    };
  });

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) {
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4 backdrop-blur-[1px]"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      onClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="replace-existing-asset-picker-title"
    data-testid="replace-existing-asset-picker-modal"
    class="lv-modal-enter flex max-h-[82vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <div class="flex items-start justify-between gap-3 border-b border-slate-200 px-5 py-4">
      <div class="flex min-w-0 items-start gap-3">
        <span
          class="mt-0.5 flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600"
        >
          <RefreshCw class="h-4.5 w-4.5" />
        </span>
        <div class="min-w-0">
          <h2
            id="replace-existing-asset-picker-title"
            class="text-sm font-semibold text-slate-900"
          >
            Update existing Asset
          </h2>
          <p class="mt-0.5 truncate text-xs text-slate-500" title={inboxItem.filename}>
            Choose which Asset to update with <span class="font-mono text-slate-700">{inboxItem.filename}</span>
          </p>
        </div>
      </div>

      <button
        type="button"
        aria-label="Close Asset picker"
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <!-- Search & kind filters -->
    <div class="space-y-2.5 border-b border-slate-100 px-5 py-3">
      <div class="relative">
        <Search
          class="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400"
          aria-hidden="true"
        />
        <input
          type="search"
          data-autofocus
          data-testid="replace-asset-picker-search"
          aria-label="Search file-backed Assets"
          placeholder="Search Assets by title, filename, or notes…"
          bind:value={searchQuery}
          class="w-full rounded-xl border border-slate-200 bg-slate-50/70 py-2 pl-9 pr-3 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-400 focus:bg-white focus:outline-none"
        />
      </div>

      <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Filter by file type">
        {#each FILE_KIND_OPTIONS as opt (opt.value ?? 'all')}
          {@const active = selectedKind === opt.value}
          <button
            type="button"
            onclick={() => (selectedKind = opt.value)}
            class="rounded-full px-2.5 py-0.5 text-[11px] font-medium transition {active
              ? 'bg-slate-900 text-white'
              : 'bg-slate-100 text-slate-600 hover:bg-slate-200/80 hover:text-slate-900'}"
          >
            {opt.label}
          </button>
        {/each}
      </div>
    </div>

    <!-- Asset list -->
    <div class="min-h-[220px] flex-1 overflow-y-auto px-3 py-2">
      {#if loadError}
        <div class="m-2 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-700">
          {loadError}
        </div>
      {:else if isLoading && assets.length === 0}
        <p class="py-10 text-center text-xs text-slate-500">Loading Assets…</p>
      {:else if assets.length === 0}
        <div class="py-10 text-center">
          <p class="text-xs font-medium text-slate-700">No matching file-backed Assets</p>
          <p class="mt-1 text-[11px] text-slate-500">
            Text-only Assets cannot hold a backing file. Try a different search or filter.
          </p>
        </div>
      {:else}
        <ul class="space-y-1" data-testid="replace-asset-picker-list">
          {#each assets as asset (asset.id)}
            <li>
              <button
                type="button"
                data-testid="replace-asset-picker-item"
                onclick={() => onSelectAsset(asset)}
                class="flex w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left transition hover:bg-slate-100/90 focus:bg-slate-100 focus:outline-none"
              >
                <div class="h-10 w-10 shrink-0 overflow-hidden rounded-lg bg-slate-100">
                  <AssetThumbnail
                    {asset}
                    resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
                    variant="tile"
                    maxWidth={96}
                  />
                </div>

                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-1.5">
                    <span class="truncate text-xs font-semibold text-slate-900">
                      {asset.title || asset.filename || 'Untitled Asset'}
                    </span>
                    {#if asset.alreadyMade}
                      <span
                        class="inline-flex shrink-0 items-center gap-0.5 rounded-full bg-emerald-50 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-700"
                      >
                        <CheckCircle2 class="h-2.5 w-2.5" />
                        Already Made
                      </span>
                    {/if}
                  </div>
                  <p class="mt-0.5 truncate font-mono text-[11px] text-slate-500">
                    {asset.filename ?? 'Missing file'} · {formatBytes(asset.sizeBytes)} · {formatAssetBadgeLabel(asset)}
                  </p>
                </div>

                <span
                  class="shrink-0 rounded-md bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-600"
                >
                  {formatAssetKindLabel(asset.kind)}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>

    <!-- Footer -->
    <div class="flex items-center justify-between border-t border-slate-200 bg-slate-50 px-5 py-3">
      <p class="text-[11px] text-slate-500">
        Select an Asset to preview changes before replacing.
      </p>
      <button
        type="button"
        onclick={onClose}
        class="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
      >
        Cancel
      </button>
    </div>
  </div>
</div>
