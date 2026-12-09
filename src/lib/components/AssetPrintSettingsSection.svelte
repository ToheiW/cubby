<script lang="ts">
  import { Printer, RotateCcw } from 'lucide-svelte';
  import { useAssetInspector, useVaultStore } from '$lib/context/appContext';
  import type {
    Asset,
    ColorMode,
    DuplexMode,
    PaperSize,
    PaperSource,
    PrintSettingsPatch,
    ScalingMode,
  } from '$lib/types';
  import {
    COLOR_MODE_OPTIONS,
    DUPLEX_MODE_OPTIONS,
    hasAnyPrintOverride,
    PAPER_SIZE_OPTIONS,
    PAPER_SOURCE_OPTIONS,
    SCALING_MODE_OPTIONS,
  } from '$lib/utils/printSettingsFormat';

  interface Props {
    asset: Asset;
  }

  let { asset }: Props = $props();

  const vaultStore = useVaultStore();
  const inspector = useAssetInspector();

  const linkedProfile = $derived(
    asset.printProfileId
      ? (vaultStore.printProfiles.find((p) => p.id === asset.printProfileId) ?? null)
      : null
  );

  const overrides = $derived<PrintSettingsPatch>(asset.printOverrides ?? {});
  const anyOverride = $derived(hasAnyPrintOverride(asset.printOverrides));

  const effectivePaperSize = $derived<PaperSize>(
    asset.effectivePrintSettings.paperSize ?? 'a4'
  );
  const effectivePaperSource = $derived<PaperSource>(
    asset.effectivePrintSettings.paperSource ?? 'auto'
  );
  const effectiveCopies = $derived<number>(asset.effectivePrintSettings.copies ?? 1);
  const effectiveColorMode = $derived<ColorMode>(
    asset.effectivePrintSettings.colorMode ?? 'grayscale'
  );
  const effectiveDuplexMode = $derived<DuplexMode>(
    asset.effectivePrintSettings.duplexMode ?? 'oneSided'
  );
  const effectiveScalingMode = $derived<ScalingMode>(
    asset.effectivePrintSettings.scalingMode ??
      (asset.kind === 'image' ? 'fitToPage' : 'actualSize')
  );

  function buildNextOverrides(
    updater: (draft: PrintSettingsPatch) => void
  ): PrintSettingsPatch | null {
    const draft: PrintSettingsPatch = {
      ...(overrides.paperSize != null ? { paperSize: overrides.paperSize } : {}),
      ...(overrides.paperSource != null ? { paperSource: overrides.paperSource } : {}),
      ...(overrides.copies != null ? { copies: overrides.copies } : {}),
      ...(overrides.colorMode != null ? { colorMode: overrides.colorMode } : {}),
      ...(overrides.duplexMode != null ? { duplexMode: overrides.duplexMode } : {}),
      ...(overrides.scalingMode != null ? { scalingMode: overrides.scalingMode } : {}),
      ...(overrides.pageRange != null ? { pageRange: overrides.pageRange } : {}),
      ...(overrides.collate != null ? { collate: overrides.collate } : {}),
    };
    updater(draft);
    return hasAnyPrintOverride(draft) ? draft : null;
  }

  async function savePrintSettings(
    nextProfileId: string | null,
    nextOverrides: PrintSettingsPatch | null
  ) {
    await inspector.updatePrintSettings({
      assetId: asset.id,
      printProfileId: nextProfileId,
      printOverrides: nextOverrides,
    });
  }

  function handleProfileChange(event: Event) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    const nextProfileId = value === '' ? null : value;
    void savePrintSettings(nextProfileId, asset.printOverrides ?? null);
  }

  function handleUnlinkProfile() {
    void savePrintSettings(null, asset.printOverrides ?? null);
  }

  function setOverrideField<K extends keyof PrintSettingsPatch>(
    field: K,
    value: PrintSettingsPatch[K]
  ) {
    const next = buildNextOverrides((draft) => {
      draft[field] = value;
    });
    void savePrintSettings(asset.printProfileId, next);
  }

  function clearOverrideField(field: keyof PrintSettingsPatch) {
    const next = buildNextOverrides((draft) => {
      delete draft[field];
    });
    void savePrintSettings(asset.printProfileId, next);
  }

  function clearAllOverrides() {
    void savePrintSettings(asset.printProfileId, null);
  }

  function handleCopiesChange(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const raw = input.value.trim();
    const parsed = Math.trunc(Number(raw));
    if (!raw || !Number.isFinite(parsed)) {
      input.value = String(effectiveCopies);
      return;
    }
    const clamped = Math.max(1, Math.min(999, parsed));
    input.value = String(clamped);
    setOverrideField('copies', clamped);
  }

  function fieldBadgeLabel(isOverridden: boolean): string {
    if (linkedProfile) {
      return isOverridden ? 'Overridden' : 'Inherited';
    }
    return isOverridden ? 'Custom' : 'Default';
  }
</script>

<section
  aria-labelledby="inspector-print-settings-heading"
  data-testid="asset-print-settings-section"
  class="space-y-3 border-t border-slate-100 pt-4"
>
  <div class="flex items-center justify-between gap-2">
    <div class="flex items-center gap-2">
      <Printer class="h-4 w-4 text-slate-400" />
      <h3
        id="inspector-print-settings-heading"
        class="text-xs font-semibold uppercase tracking-wider text-slate-500"
      >
        Print Settings
      </h3>
    </div>

    {#if anyOverride}
      <button
        type="button"
        onclick={clearAllOverrides}
        disabled={inspector.isSaving}
        class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 disabled:opacity-50"
      >
        <RotateCcw class="h-3 w-3" />
        <span>Reset overrides</span>
      </button>
    {/if}
  </div>

  <!-- Print Profile selector -->
  <div class="space-y-1.5">
    <div class="flex items-center justify-between gap-2">
      <label for="asset-print-profile-select" class="text-xs font-medium text-slate-700">
        Print Profile
      </label>
      {#if linkedProfile}
        <button
          type="button"
          onclick={handleUnlinkProfile}
          disabled={inspector.isSaving}
          class="text-[11px] font-medium text-slate-500 hover:text-slate-900 disabled:opacity-50"
        >
          Unlink profile
        </button>
      {/if}
    </div>
    <select
      id="asset-print-profile-select"
      data-testid="asset-print-profile-select"
      value={asset.printProfileId ?? ''}
      disabled={inspector.isSaving}
      onchange={handleProfileChange}
      class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none disabled:opacity-60"
    >
      <option value="">None (Standalone / Defaults)</option>
      {#each vaultStore.printProfiles as profile (profile.id)}
        <option value={profile.id}>{profile.name}</option>
      {/each}
    </select>
  </div>

  <!-- Per-field controls with inherited vs overridden indicators -->
  <div class="grid grid-cols-2 gap-3">
    <!-- Paper Size -->
    <div data-testid="print-field-paperSize" class="space-y-1">
      <div class="flex items-center justify-between gap-1">
        <label for="asset-print-paper-size" class="text-[11px] font-medium text-slate-600">
          Paper Size
        </label>
        <div class="flex items-center gap-1">
          <span
            data-testid="print-field-badge-paperSize"
            class="rounded px-1.5 py-0.5 text-[10px] font-medium {overrides.paperSize != null
              ? 'bg-amber-50 text-amber-700 ring-1 ring-amber-200/80'
              : 'bg-slate-100 text-slate-500'}"
          >
            {fieldBadgeLabel(overrides.paperSize != null)}
          </span>
          {#if overrides.paperSize != null}
            <button
              type="button"
              aria-label="Clear Paper Size override"
              onclick={() => clearOverrideField('paperSize')}
              class="text-[10px] font-medium text-slate-500 hover:text-slate-900"
            >
              Clear
            </button>
          {/if}
        </div>
      </div>
      <select
        id="asset-print-paper-size"
        value={effectivePaperSize}
        disabled={inspector.isSaving}
        onchange={(e) =>
          setOverrideField('paperSize', (e.currentTarget as HTMLSelectElement).value as PaperSize)}
        class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none disabled:opacity-60"
      >
        {#each PAPER_SIZE_OPTIONS as opt (opt.value)}
          <option value={opt.value}>{opt.label}</option>
        {/each}
      </select>
    </div>

    <!-- Paper Source / Tray -->
    <div data-testid="print-field-paperSource" class="space-y-1">
      <div class="flex items-center justify-between gap-1">
        <label for="asset-print-paper-source" class="text-[11px] font-medium text-slate-600">
          Tray
        </label>
        <div class="flex items-center gap-1">
          <span
            data-testid="print-field-badge-paperSource"
            class="rounded px-1.5 py-0.5 text-[10px] font-medium {overrides.paperSource != null
              ? 'bg-amber-50 text-amber-700 ring-1 ring-amber-200/80'
              : 'bg-slate-100 text-slate-500'}"
          >
            {fieldBadgeLabel(overrides.paperSource != null)}
          </span>
          {#if overrides.paperSource != null}
            <button
              type="button"
              aria-label="Clear Tray override"
              onclick={() => clearOverrideField('paperSource')}
              class="text-[10px] font-medium text-slate-500 hover:text-slate-900"
            >
              Clear
            </button>
          {/if}
        </div>
      </div>
      <select
        id="asset-print-paper-source"
        value={effectivePaperSource}
        disabled={inspector.isSaving}
        onchange={(e) =>
          setOverrideField(
            'paperSource',
            (e.currentTarget as HTMLSelectElement).value as PaperSource
          )}
        class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none disabled:opacity-60"
      >
        {#each PAPER_SOURCE_OPTIONS as opt (opt.value)}
          <option value={opt.value}>{opt.label}</option>
        {/each}
      </select>
    </div>

    <!-- Copies -->
    <div data-testid="print-field-copies" class="space-y-1">
      <div class="flex items-center justify-between gap-1">
        <label for="asset-print-copies" class="text-[11px] font-medium text-slate-600">
          Copies
        </label>
        <div class="flex items-center gap-1">
          <span
            data-testid="print-field-badge-copies"
            class="rounded px-1.5 py-0.5 text-[10px] font-medium {overrides.copies != null
              ? 'bg-amber-50 text-amber-700 ring-1 ring-amber-200/80'
              : 'bg-slate-100 text-slate-500'}"
          >
            {fieldBadgeLabel(overrides.copies != null)}
          </span>
          {#if overrides.copies != null}
            <button
              type="button"
              aria-label="Clear Copies override"
              onclick={() => clearOverrideField('copies')}
              class="text-[10px] font-medium text-slate-500 hover:text-slate-900"
            >
              Clear
            </button>
          {/if}
        </div>
      </div>
      <input
        id="asset-print-copies"
        type="number"
        min="1"
        max="999"
        value={effectiveCopies}
        disabled={inspector.isSaving}
        onchange={handleCopiesChange}
        class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs tabular-nums text-slate-900 focus:border-slate-400 focus:outline-none disabled:opacity-60"
      />
    </div>

    <!-- Color -->
    <div data-testid="print-field-colorMode" class="space-y-1">
      <div class="flex items-center justify-between gap-1">
        <label for="asset-print-color-mode" class="text-[11px] font-medium text-slate-600">
          Color
        </label>
        <div class="flex items-center gap-1">
          <span
            data-testid="print-field-badge-colorMode"
            class="rounded px-1.5 py-0.5 text-[10px] font-medium {overrides.colorMode != null
              ? 'bg-amber-50 text-amber-700 ring-1 ring-amber-200/80'
              : 'bg-slate-100 text-slate-500'}"
          >
            {fieldBadgeLabel(overrides.colorMode != null)}
          </span>
          {#if overrides.colorMode != null}
            <button
              type="button"
              aria-label="Clear Color override"
              onclick={() => clearOverrideField('colorMode')}
              class="text-[10px] font-medium text-slate-500 hover:text-slate-900"
            >
              Clear
            </button>
          {/if}
        </div>
      </div>
      <select
        id="asset-print-color-mode"
        value={effectiveColorMode}
        disabled={inspector.isSaving}
        onchange={(e) =>
          setOverrideField('colorMode', (e.currentTarget as HTMLSelectElement).value as ColorMode)}
        class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none disabled:opacity-60"
      >
        {#each COLOR_MODE_OPTIONS as opt (opt.value)}
          <option value={opt.value}>{opt.label}</option>
        {/each}
      </select>
    </div>

    <!-- Duplex -->
    <div data-testid="print-field-duplexMode" class="space-y-1">
      <div class="flex items-center justify-between gap-1">
        <label for="asset-print-duplex-mode" class="text-[11px] font-medium text-slate-600">
          Duplex
        </label>
        <div class="flex items-center gap-1">
          <span
            data-testid="print-field-badge-duplexMode"
            class="rounded px-1.5 py-0.5 text-[10px] font-medium {overrides.duplexMode != null
              ? 'bg-amber-50 text-amber-700 ring-1 ring-amber-200/80'
              : 'bg-slate-100 text-slate-500'}"
          >
            {fieldBadgeLabel(overrides.duplexMode != null)}
          </span>
          {#if overrides.duplexMode != null}
            <button
              type="button"
              aria-label="Clear Duplex override"
              onclick={() => clearOverrideField('duplexMode')}
              class="text-[10px] font-medium text-slate-500 hover:text-slate-900"
            >
              Clear
            </button>
          {/if}
        </div>
      </div>
      <select
        id="asset-print-duplex-mode"
        value={effectiveDuplexMode}
        disabled={inspector.isSaving}
        onchange={(e) =>
          setOverrideField(
            'duplexMode',
            (e.currentTarget as HTMLSelectElement).value as DuplexMode
          )}
        class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none disabled:opacity-60"
      >
        {#each DUPLEX_MODE_OPTIONS as opt (opt.value)}
          <option value={opt.value}>{opt.label}</option>
        {/each}
      </select>
    </div>

    <!-- Scaling -->
    <div data-testid="print-field-scalingMode" class="space-y-1">
      <div class="flex items-center justify-between gap-1">
        <label for="asset-print-scaling-mode" class="text-[11px] font-medium text-slate-600">
          Scaling
        </label>
        <div class="flex items-center gap-1">
          <span
            data-testid="print-field-badge-scalingMode"
            class="rounded px-1.5 py-0.5 text-[10px] font-medium {overrides.scalingMode != null
              ? 'bg-amber-50 text-amber-700 ring-1 ring-amber-200/80'
              : 'bg-slate-100 text-slate-500'}"
          >
            {fieldBadgeLabel(overrides.scalingMode != null)}
          </span>
          {#if overrides.scalingMode != null}
            <button
              type="button"
              aria-label="Clear Scaling override"
              onclick={() => clearOverrideField('scalingMode')}
              class="text-[10px] font-medium text-slate-500 hover:text-slate-900"
            >
              Clear
            </button>
          {/if}
        </div>
      </div>
      <select
        id="asset-print-scaling-mode"
        value={effectiveScalingMode}
        disabled={inspector.isSaving}
        onchange={(e) =>
          setOverrideField(
            'scalingMode',
            (e.currentTarget as HTMLSelectElement).value as ScalingMode
          )}
        class="w-full rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none disabled:opacity-60"
      >
        {#each SCALING_MODE_OPTIONS as opt (opt.value)}
          <option value={opt.value}>{opt.label}</option>
        {/each}
      </select>
    </div>
  </div>
</section>
