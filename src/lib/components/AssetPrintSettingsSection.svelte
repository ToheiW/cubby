<script lang="ts">
  import { onDestroy, type Snippet } from 'svelte';
  import {
    AlertCircle,
    AlertTriangle,
    BookmarkPlus,
    Check,
    ChevronDown,
    ChevronUp,
    Printer,
    RotateCcw,
    SlidersHorizontal,
    Undo2,
    X,
  } from 'lucide-svelte';
  import { useAssetInspector, useVaultStore } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import type {
    Asset,
    ColorMode,
    DuplexMode,
    PaperSize,
    PaperSource,
    PrintProfile,
    PrintSettingsPatch,
    ScalingMode,
  } from '$lib/types';
  import {
    COLOR_MODE_OPTIONS,
    DUPLEX_MODE_OPTIONS,
    formatColorMode,
    formatDuplexMode,
    formatPaperSize,
    formatPaperSource,
    formatPrintProfileSummary,
    formatScalingMode,
    hasAnyPrintOverride,
    isPrintableAssetKind,
    PAPER_SIZE_OPTIONS,
    PAPER_SOURCE_OPTIONS,
    SCALING_MODE_OPTIONS,
  } from '$lib/utils/printSettingsFormat';
  import { validateCopies, validatePageRange } from '$lib/utils/printValidation';

  interface Props {
    asset: Asset;
    pdfPageCount?: number | null;
  }

  interface UnlinkUndoState {
    prevProfileId: string | null;
    prevProfileName: string;
    prevOverrides: PrintSettingsPatch | null;
    prevEffective: {
      paperSize: PaperSize;
      paperSource: PaperSource;
      copies: number;
      colorMode: ColorMode;
      duplexMode: DuplexMode;
      scalingMode: ScalingMode;
    };
  }

  interface ProfileSwitchNotice {
    profileName: string;
    overrideCount: number;
  }

  let { asset, pdfPageCount = null }: Props = $props();

  const vaultStore = useVaultStore();
  const inspector = useAssetInspector();
  const shellModals = tryUseShellModals();

  const CONTROL_CLASS =
    'w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-400 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40';
  const CONTROL_ERROR_CLASS =
    'w-full rounded-lg border border-rose-400 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-rose-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500/30';
  const SMALL_BTN_CLASS =
    'inline-flex min-h-6 items-center gap-1 rounded px-1.5 text-[11px] font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40';

  const isPrintableKind = $derived(isPrintableAssetKind(asset.kind));

  interface InFlightPrintState {
    seq: number;
    profileId: string | null;
    overrides: PrintSettingsPatch | null;
  }

  // Serialized write state keyed per Asset so rapid edits coalesce cleanly without cross-Asset leakage
  let activeWritesByAssetId = $state<Record<string, number>>({});
  let writeChain: Promise<void> = Promise.resolve();
  let writeSeq = 0;
  const inFlightStateByAssetId: Record<string, InFlightPrintState> = {};

  const isSavingCurrentAsset = $derived((activeWritesByAssetId[asset.id] ?? 0) > 0);

  let localSaveStatus = $state<'saved' | null>(null);
  let localSaveError = $state<string | null>(null);
  let savedStatusTimer: ReturnType<typeof setTimeout> | null = null;

  let isExpanded = $state(false);
  let switchNotice = $state<ProfileSwitchNotice | null>(null);
  let unlinkUndo = $state<UnlinkUndoState | null>(null);

  let copiesDraft = $state('1');
  let copiesError = $state<string | null>(null);
  let pageRangeDraft = $state('');
  let pageRangeError = $state<string | null>(null);

  let lastSyncedAssetId: string | null = null;
  let lastSyncedCopies: number | null = null;
  let lastSyncedPageRange: string | null = null;
  let prevAnyOverride = false;

  const linkedProfile = $derived<PrintProfile | null>(
    asset.printProfileId
      ? (vaultStore.printProfiles.find((p) => p.id === asset.printProfileId) ?? null)
      : null
  );
  const hasOrphanedProfile = $derived(asset.printProfileId !== null && linkedProfile === null);

  const overrides = $derived<PrintSettingsPatch>(asset.printOverrides ?? {});
  const anyOverride = $derived(hasAnyPrintOverride(asset.printOverrides));
  const overrideCount = $derived(countOverrides(asset.printOverrides));

  const standaloneDefaultScaling = $derived<ScalingMode>(
    asset.kind === 'image' ? 'fitToPage' : 'actualSize'
  );

  const basePaperSize = $derived<PaperSize>(linkedProfile?.paperSize ?? 'a4');
  const basePaperSource = $derived<PaperSource>(linkedProfile?.paperSource ?? 'auto');
  const baseCopies = $derived<number>(linkedProfile?.copies ?? 1);
  const baseColorMode = $derived<ColorMode>(linkedProfile?.colorMode ?? 'color');
  const baseDuplexMode = $derived<DuplexMode>(linkedProfile?.duplexMode ?? 'oneSided');
  const baseScalingMode = $derived<ScalingMode>(
    linkedProfile?.scalingMode ?? standaloneDefaultScaling
  );

  const effectivePaperSize = $derived<PaperSize>(
    asset.effectivePrintSettings.paperSize ?? basePaperSize
  );
  const effectivePaperSource = $derived<PaperSource>(
    asset.effectivePrintSettings.paperSource ?? basePaperSource
  );
  const effectiveCopies = $derived<number>(asset.effectivePrintSettings.copies ?? baseCopies);
  const effectiveColorMode = $derived<ColorMode>(
    asset.effectivePrintSettings.colorMode ?? baseColorMode
  );
  const effectiveDuplexMode = $derived<DuplexMode>(
    asset.effectivePrintSettings.duplexMode ?? baseDuplexMode
  );
  const effectiveScalingMode = $derived<ScalingMode>(
    asset.effectivePrintSettings.scalingMode ?? baseScalingMode
  );
  const effectivePageRange = $derived<string>(asset.effectivePrintSettings.pageRange ?? '');
  const effectiveCollate = $derived<boolean>(asset.effectivePrintSettings.collate ?? true);

  const showPageRangeField = $derived(
    asset.kind === 'pdf' ||
      asset.kind === 'office' ||
      (overrides.pageRange != null && overrides.pageRange.trim().length > 0)
  );
  const showCollateField = $derived(effectiveCopies > 1 || overrides.collate != null);

  const effectiveSummary = $derived.by(() => {
    const base = formatPrintProfileSummary({
      paperSize: effectivePaperSize,
      paperSource: effectivePaperSource,
      copies: effectiveCopies,
      colorMode: effectiveColorMode,
      duplexMode: effectiveDuplexMode,
      scalingMode: effectiveScalingMode,
    });
    const extras: string[] = [];
    if (effectivePageRange.trim().length > 0) {
      extras.push(`Pages ${effectivePageRange.trim()}`);
    }
    if (effectiveCopies > 1 && !effectiveCollate) {
      extras.push('Uncollated');
    }
    return extras.length > 0 ? `${base} · ${extras.join(' · ')}` : base;
  });

  // Keep draft inputs & disclosure synced when switching Assets or receiving live updates
  $effect(() => {
    const id = asset.id;
    const copies = effectiveCopies;
    const pageRange = effectivePageRange;
    const hasOverrides = anyOverride;

    if (id !== lastSyncedAssetId) {
      lastSyncedAssetId = id;
      lastSyncedCopies = copies;
      lastSyncedPageRange = pageRange;
      prevAnyOverride = hasOverrides;
      copiesDraft = String(copies);
      copiesError = null;
      pageRangeDraft = pageRange;
      pageRangeError = null;
      localSaveError = null;
      localSaveStatus = null;
      switchNotice = null;
      unlinkUndo = null;
      isExpanded = hasOverrides;
      return;
    }

    if (copies !== lastSyncedCopies) {
      lastSyncedCopies = copies;
      copiesDraft = String(copies);
      copiesError = null;
    }

    if (pageRange !== lastSyncedPageRange) {
      lastSyncedPageRange = pageRange;
      pageRangeDraft = pageRange;
      pageRangeError = null;
    }

    if (hasOverrides && !prevAnyOverride) {
      isExpanded = true;
    }
    prevAnyOverride = hasOverrides;
  });

  onDestroy(() => {
    if (savedStatusTimer) {
      clearTimeout(savedStatusTimer);
    }
  });

  function cloneOverrides(patch: PrintSettingsPatch | null | undefined): PrintSettingsPatch {
    if (!patch) {
      return {};
    }
    return {
      ...(patch.paperSize != null ? { paperSize: patch.paperSize } : {}),
      ...(patch.paperSource != null ? { paperSource: patch.paperSource } : {}),
      ...(patch.copies != null ? { copies: patch.copies } : {}),
      ...(patch.colorMode != null ? { colorMode: patch.colorMode } : {}),
      ...(patch.duplexMode != null ? { duplexMode: patch.duplexMode } : {}),
      ...(patch.scalingMode != null ? { scalingMode: patch.scalingMode } : {}),
      ...(patch.pageRange != null && patch.pageRange.trim().length > 0
        ? { pageRange: patch.pageRange.trim() }
        : {}),
      ...(patch.collate != null ? { collate: patch.collate } : {}),
    };
  }

  function countOverrides(patch: PrintSettingsPatch | null | undefined): number {
    if (!patch) {
      return 0;
    }
    let count = 0;
    if (patch.paperSize != null) count += 1;
    if (patch.paperSource != null) count += 1;
    if (patch.copies != null) count += 1;
    if (patch.colorMode != null) count += 1;
    if (patch.duplexMode != null) count += 1;
    if (patch.scalingMode != null) count += 1;
    if (patch.pageRange != null && patch.pageRange.trim().length > 0) count += 1;
    if (patch.collate != null) count += 1;
    return count;
  }

  function resolveCurrentProfileId(): string | null {
    const inFlight = inFlightStateByAssetId[asset.id];
    return inFlight !== undefined ? inFlight.profileId : asset.printProfileId;
  }

  function resolveCurrentOverrides(): PrintSettingsPatch {
    const inFlight = inFlightStateByAssetId[asset.id];
    return cloneOverrides(inFlight !== undefined ? inFlight.overrides : asset.printOverrides);
  }

  function pruneOverridesAgainstProfile(
    patch: PrintSettingsPatch,
    profileId: string | null
  ): PrintSettingsPatch {
    const pruned = cloneOverrides(patch);
    const comparableFields: Array<keyof PrintSettingsPatch> = [
      'paperSize',
      'paperSource',
      'copies',
      'colorMode',
      'duplexMode',
      'scalingMode',
      'collate',
    ];
    for (const field of comparableFields) {
      if (pruned[field] != null && pruned[field] === resolveBaseValue(field, profileId)) {
        delete pruned[field];
      }
    }
    return pruned;
  }

  function resolveBaseValue<K extends keyof PrintSettingsPatch>(
    field: K,
    profileId: string | null
  ): PrintSettingsPatch[K] {
    const profile = profileId
      ? (vaultStore.printProfiles.find((p) => p.id === profileId) ?? null)
      : null;
    switch (field) {
      case 'paperSize':
        return (profile?.paperSize ?? 'a4') as PrintSettingsPatch[K];
      case 'paperSource':
        return (profile?.paperSource ?? 'auto') as PrintSettingsPatch[K];
      case 'copies':
        return (profile?.copies ?? 1) as PrintSettingsPatch[K];
      case 'colorMode':
        return (profile?.colorMode ?? 'color') as PrintSettingsPatch[K];
      case 'duplexMode':
        return (profile?.duplexMode ?? 'oneSided') as PrintSettingsPatch[K];
      case 'scalingMode':
        return (profile?.scalingMode ?? standaloneDefaultScaling) as PrintSettingsPatch[K];
      case 'pageRange':
        return null as PrintSettingsPatch[K];
      case 'collate':
        return true as PrintSettingsPatch[K];
      default:
        return null as PrintSettingsPatch[K];
    }
  }

  function showSavedStatus() {
    localSaveStatus = 'saved';
    if (savedStatusTimer) {
      clearTimeout(savedStatusTimer);
    }
    savedStatusTimer = setTimeout(() => {
      localSaveStatus = null;
      savedStatusTimer = null;
    }, 2200);
  }

  function queueSave(
    nextProfileId: string | null,
    nextOverrides: PrintSettingsPatch | null
  ): Promise<boolean> {
    const targetAssetId = asset.id;
    const seq = ++writeSeq;
    const normalizedOverrides = hasAnyPrintOverride(nextOverrides)
      ? cloneOverrides(nextOverrides)
      : null;

    inFlightStateByAssetId[targetAssetId] = {
      seq,
      profileId: nextProfileId,
      overrides: normalizedOverrides,
    };
    localSaveError = null;
    activeWritesByAssetId = {
      ...activeWritesByAssetId,
      [targetAssetId]: (activeWritesByAssetId[targetAssetId] ?? 0) + 1,
    };

    const task = writeChain.then(async () => {
      try {
        const updated = await inspector.updatePrintSettings({
          assetId: targetAssetId,
          printProfileId: nextProfileId,
          printOverrides: normalizedOverrides,
        });
        if (!updated && inFlightStateByAssetId[targetAssetId]?.seq === seq) {
          delete inFlightStateByAssetId[targetAssetId];
        }
        if (asset.id === targetAssetId) {
          if (updated) {
            localSaveError = null;
            showSavedStatus();
            return true;
          }
          localSaveError =
            inspector.saveError ?? 'Could not save print settings. Try again.';
          return false;
        }
        return Boolean(updated);
      } catch (err) {
        if (inFlightStateByAssetId[targetAssetId]?.seq === seq) {
          delete inFlightStateByAssetId[targetAssetId];
        }
        if (asset.id === targetAssetId) {
          localSaveError =
            err instanceof Error
              ? err.message
              : (inspector.saveError ?? 'Could not save print settings. Try again.');
        }
        return false;
      } finally {
        const remaining = Math.max(0, (activeWritesByAssetId[targetAssetId] ?? 1) - 1);
        const nextMap = { ...activeWritesByAssetId };
        if (remaining === 0) {
          delete nextMap[targetAssetId];
        } else {
          nextMap[targetAssetId] = remaining;
        }
        activeWritesByAssetId = nextMap;
        if (remaining === 0 && inFlightStateByAssetId[targetAssetId]?.seq === seq) {
          delete inFlightStateByAssetId[targetAssetId];
        }
      }
    });

    writeChain = task.then(
      () => undefined,
      () => undefined
    );
    return task;
  }

  function setOverrideField<K extends keyof PrintSettingsPatch>(
    field: K,
    value: PrintSettingsPatch[K]
  ): Promise<boolean> {
    const profileId = resolveCurrentProfileId();
    const draft = resolveCurrentOverrides();
    const baseValue = resolveBaseValue(field, profileId);

    if (field === 'pageRange') {
      const normalized = typeof value === 'string' ? value.trim() : '';
      if (!normalized) {
        delete draft.pageRange;
      } else {
        draft.pageRange = normalized;
      }
    } else if (value == null || value === baseValue) {
      delete draft[field];
    } else {
      draft[field] = value;
    }

    return queueSave(profileId, hasAnyPrintOverride(draft) ? draft : null);
  }

  function clearOverrideField(field: keyof PrintSettingsPatch): Promise<boolean> {
    const profileId = resolveCurrentProfileId();
    const draft = resolveCurrentOverrides();
    delete draft[field];
    if (field === 'copies') {
      copiesError = null;
    } else if (field === 'pageRange') {
      pageRangeError = null;
    }
    return queueSave(profileId, hasAnyPrintOverride(draft) ? draft : null);
  }

  function clearAllOverrides(): Promise<boolean> {
    copiesError = null;
    pageRangeError = null;
    switchNotice = null;
    return queueSave(resolveCurrentProfileId(), null);
  }

  function currentExpectedCopies(): number {
    const currentOverrides = resolveCurrentOverrides();
    if (currentOverrides.copies != null) {
      return currentOverrides.copies;
    }
    return resolveBaseValue('copies', resolveCurrentProfileId()) ?? 1;
  }

  function currentExpectedPageRange(): string {
    const currentOverrides = resolveCurrentOverrides();
    return (currentOverrides.pageRange ?? '').trim();
  }

  async function commitCopiesDraft(options: { rollbackIfInvalid?: boolean } = {}): Promise<boolean> {
    const targetAssetId = asset.id;
    const raw = copiesDraft.trim();
    const expected = currentExpectedCopies();

    if (raw === String(expected) && !copiesError) {
      return true;
    }

    const validation = validateCopies(raw);
    if (!validation.valid) {
      if (options.rollbackIfInvalid) {
        copiesDraft = String(effectiveCopies);
        copiesError = null;
      } else {
        copiesError = validation.error;
      }
      return false;
    }

    copiesError = null;
    copiesDraft = String(validation.copies);
    if (validation.copies === expected) {
      return true;
    }

    const ok = await setOverrideField('copies', validation.copies);
    if (!ok && asset.id === targetAssetId) {
      copiesDraft = String(effectiveCopies);
    }
    return ok;
  }

  async function commitPageRangeDraft(
    options: { rollbackIfInvalid?: boolean } = {}
  ): Promise<boolean> {
    const targetAssetId = asset.id;
    const trimmed = pageRangeDraft.trim();
    const expected = currentExpectedPageRange();

    if (trimmed === expected && !pageRangeError) {
      return true;
    }

    const validation = validatePageRange(trimmed, pdfPageCount);
    if (!validation.valid) {
      if (options.rollbackIfInvalid) {
        pageRangeDraft = effectivePageRange;
        pageRangeError = null;
      } else {
        pageRangeError = validation.error;
      }
      return false;
    }

    pageRangeError = null;
    pageRangeDraft = validation.normalized ?? '';
    if ((validation.normalized ?? '') === expected) {
      return true;
    }

    const ok = await setOverrideField('pageRange', validation.normalized);
    if (!ok && asset.id === targetAssetId) {
      pageRangeDraft = effectivePageRange;
    }
    return ok;
  }

  async function handleProfileChange(event: Event) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    const nextProfileId = value === '' ? null : value;
    const prevProfileId = resolveCurrentProfileId();

    if (nextProfileId === prevProfileId) {
      return;
    }

    if (nextProfileId === null) {
      await handleUnlinkProfile();
      return;
    }

    const targetAssetId = asset.id;
    const currentOverrides = resolveCurrentOverrides();
    const prunedOverrides = pruneOverridesAgainstProfile(currentOverrides, nextProfileId);
    const prunedOverrideCount = countOverrides(prunedOverrides);

    unlinkUndo = null;
    const nextProfile = vaultStore.printProfiles.find((p) => p.id === nextProfileId) ?? null;

    const ok = await queueSave(
      nextProfileId,
      hasAnyPrintOverride(prunedOverrides) ? prunedOverrides : null
    );
    if (asset.id !== targetAssetId) {
      return;
    }
    if (ok && nextProfile && prunedOverrideCount > 0) {
      switchNotice = {
        profileName: nextProfile.name,
        overrideCount: prunedOverrideCount,
      };
    } else {
      switchNotice = null;
    }
  }

  async function handleUnlinkProfile() {
    const targetAssetId = asset.id;
    const prevProfile = linkedProfile;
    const prevProfileId = resolveCurrentProfileId();
    const currentOverrides = resolveCurrentOverrides();
    const snapshotUndo: UnlinkUndoState | null = prevProfile
      ? {
          prevProfileId,
          prevProfileName: prevProfile.name,
          prevOverrides: hasAnyPrintOverride(currentOverrides) ? currentOverrides : null,
          prevEffective: {
            paperSize: effectivePaperSize,
            paperSource: effectivePaperSource,
            copies: effectiveCopies,
            colorMode: effectiveColorMode,
            duplexMode: effectiveDuplexMode,
            scalingMode: effectiveScalingMode,
          },
        }
      : null;

    const prunedOverrides = pruneOverridesAgainstProfile(currentOverrides, null);
    switchNotice = null;
    const ok = await queueSave(
      null,
      hasAnyPrintOverride(prunedOverrides) ? prunedOverrides : null
    );
    if (asset.id !== targetAssetId) {
      return;
    }
    if (ok && snapshotUndo) {
      unlinkUndo = snapshotUndo;
    }
  }

  async function handleKeepPreviousValues() {
    const undo = unlinkUndo;
    if (!undo) {
      return;
    }
    const targetAssetId = asset.id;
    const nextPatch: PrintSettingsPatch = {};
    if (undo.prevEffective.paperSize !== 'a4') {
      nextPatch.paperSize = undo.prevEffective.paperSize;
    }
    if (undo.prevEffective.paperSource !== 'auto') {
      nextPatch.paperSource = undo.prevEffective.paperSource;
    }
    if (undo.prevEffective.copies !== 1) {
      nextPatch.copies = undo.prevEffective.copies;
    }
    if (undo.prevEffective.colorMode !== 'color') {
      nextPatch.colorMode = undo.prevEffective.colorMode;
    }
    if (undo.prevEffective.duplexMode !== 'oneSided') {
      nextPatch.duplexMode = undo.prevEffective.duplexMode;
    }
    if (undo.prevEffective.scalingMode !== standaloneDefaultScaling) {
      nextPatch.scalingMode = undo.prevEffective.scalingMode;
    }
    if (undo.prevOverrides?.pageRange) {
      nextPatch.pageRange = undo.prevOverrides.pageRange;
    }
    if (undo.prevOverrides?.collate != null && undo.prevOverrides.collate !== true) {
      nextPatch.collate = undo.prevOverrides.collate;
    }

    unlinkUndo = null;
    const ok = await queueSave(null, hasAnyPrintOverride(nextPatch) ? nextPatch : null);
    if (asset.id !== targetAssetId) {
      return;
    }
    if (!ok) {
      unlinkUndo = undo;
    }
  }

  async function handleUndoUnlink() {
    const undo = unlinkUndo;
    if (!undo) {
      return;
    }
    const targetAssetId = asset.id;
    unlinkUndo = null;
    const ok = await queueSave(undo.prevProfileId, undo.prevOverrides);
    if (asset.id !== targetAssetId) {
      return;
    }
    if (!ok) {
      unlinkUndo = undo;
    }
  }

  async function handleSaveAsPrintProfile() {
    if (!shellModals) {
      return;
    }
    if (hasPendingChanges()) {
      await flush();
    }
    shellModals.openSettings('printProfiles', {
      initialProfileDraft: {
        name: asset.title || '',
        paperSize: effectivePaperSize,
        paperSource: effectivePaperSource,
        copies: effectiveCopies,
        colorMode: effectiveColorMode,
        duplexMode: effectiveDuplexMode,
        scalingMode: effectiveScalingMode,
      },
    });
  }

  function fieldBadgeLabel(isOverridden: boolean): string {
    if (linkedProfile) {
      return isOverridden ? 'Overridden' : 'Inherited';
    }
    return isOverridden ? 'Custom' : 'Default';
  }

  function badgeClasses(isOverridden: boolean): string {
    return isOverridden
      ? 'rounded px-1.5 py-0.5 text-[11px] font-medium bg-amber-50 text-amber-800 ring-1 ring-amber-200/80'
      : 'rounded px-1.5 py-0.5 text-[11px] font-medium bg-slate-100 text-slate-600';
  }

  function baselinePrefix(): string {
    return linkedProfile ? 'Profile' : 'Default';
  }

  export function hasPendingChanges(): boolean {
    if (!isPrintableKind || asset.isMissing) {
      return false;
    }
    return (
      isSavingCurrentAsset ||
      copiesDraft.trim() !== String(currentExpectedCopies()) ||
      pageRangeDraft.trim() !== currentExpectedPageRange()
    );
  }

  export async function flush(): Promise<void> {
    if (!isPrintableKind || asset.isMissing) {
      return;
    }
    await commitCopiesDraft({ rollbackIfInvalid: true });
    await commitPageRangeDraft({ rollbackIfInvalid: true });
    await writeChain;
  }

  export function cancelPending(): void {
    copiesDraft = String(effectiveCopies);
    copiesError = null;
    pageRangeDraft = effectivePageRange;
    pageRangeError = null;
  }
</script>

{#snippet overrideField(params: {
  field: keyof PrintSettingsPatch;
  inputId: string;
  label: string;
  isOverridden: boolean;
  clearAriaLabel: string;
  resetTitle: string;
  baselineText: string;
  errorText?: string | null;
  errorId?: string;
  baselineTabular?: boolean;
  colSpanClass?: string;
  control: Snippet;
})}
  <div data-testid="print-field-{params.field}" class="space-y-1 {params.colSpanClass ?? ''}">
    <div class="flex items-center justify-between gap-1">
      <label for={params.inputId} class="text-[11px] font-medium text-slate-700">
        {params.label}
      </label>
      <div class="flex items-center gap-1">
        <span data-testid="print-field-badge-{params.field}" class={badgeClasses(params.isOverridden)}>
          {fieldBadgeLabel(params.isOverridden)}
        </span>
        {#if params.isOverridden}
          <button
            type="button"
            aria-label={params.clearAriaLabel}
            title={params.resetTitle}
            onclick={() => void clearOverrideField(params.field)}
            class={SMALL_BTN_CLASS}
          >
            Reset
          </button>
        {/if}
      </div>
    </div>
    {@render params.control()}
    {#if params.errorText}
      <p id={params.errorId} role="alert" class="text-[11px] text-rose-700">
        {params.errorText}
      </p>
    {:else if params.isOverridden}
      <p class="text-[11px] text-slate-600 {params.baselineTabular ? 'tabular-nums' : ''}">
        {params.baselineText}
      </p>
    {/if}
  </div>
{/snippet}

{#if isPrintableKind}
  <section
    aria-labelledby="inspector-print-settings-heading"
    data-testid="asset-print-settings-section"
    class="space-y-3 border-t border-slate-100 pt-4"
  >
    <div class="flex items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <Printer class="h-4 w-4 text-slate-400" aria-hidden="true" />
        <h3
          id="inspector-print-settings-heading"
          class="text-xs font-semibold uppercase tracking-wider text-slate-500"
        >
          Print Settings
        </h3>
        {#if !asset.isMissing}
          <span
            role="status"
            aria-live="polite"
            data-testid="print-settings-save-status"
            class="inline-flex items-center gap-1 text-[11px]"
          >
            {#if isSavingCurrentAsset}
              <span class="text-slate-600">Saving…</span>
            {:else if localSaveStatus === 'saved'}
              <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
              <span class="font-medium text-emerald-700">Saved</span>
            {/if}
          </span>
        {/if}
      </div>

      {#if !asset.isMissing && anyOverride}
        <button
          type="button"
          onclick={() => void clearAllOverrides()}
          class={SMALL_BTN_CLASS}
        >
          <RotateCcw class="h-3 w-3" aria-hidden="true" />
          <span>{linkedProfile ? 'Reset overrides' : 'Reset to defaults'}</span>
        </button>
      {/if}
    </div>

    {#if asset.isMissing}
      <p
        data-testid="print-settings-missing-note"
        class="rounded-xl border border-slate-100 bg-slate-50/70 px-3.5 py-2.5 text-xs text-slate-600"
      >
        Print settings are unavailable until the missing file is restored.
      </p>
    {:else}
      {#if localSaveError}
        <div
          role="alert"
          data-testid="print-settings-save-error"
          class="flex items-center justify-between gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
        >
          <div class="flex items-center gap-1.5">
            <AlertCircle class="h-3.5 w-3.5 shrink-0 text-rose-600" aria-hidden="true" />
            <span>{localSaveError}</span>
          </div>
          <button
            type="button"
            onclick={() => (localSaveError = null)}
            class="rounded px-1.5 py-0.5 text-[11px] font-medium text-rose-700 hover:bg-rose-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500/40"
          >
            Dismiss
          </button>
        </div>
      {/if}

      <!-- Print Profile selector -->
      <div class="space-y-1.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <label for="asset-print-profile-select" class="text-xs font-medium text-slate-700">
            Print Profile
          </label>
          <div class="flex items-center gap-1">
            {#if shellModals}
              <button
                type="button"
                onclick={() => shellModals.openSettings('printProfiles')}
                class={SMALL_BTN_CLASS}
              >
                <SlidersHorizontal class="h-3 w-3" aria-hidden="true" />
                <span>
                  {vaultStore.printProfiles.length === 0
                    ? 'Create Print Profile'
                    : 'Manage Print Profiles'}
                </span>
              </button>
            {/if}
            {#if linkedProfile || hasOrphanedProfile}
              <button
                type="button"
                onclick={() => void handleUnlinkProfile()}
                class={SMALL_BTN_CLASS}
              >
                Unlink Print Profile
              </button>
            {/if}
          </div>
        </div>

        <select
          id="asset-print-profile-select"
          data-testid="asset-print-profile-select"
          value={asset.printProfileId ?? ''}
          onchange={(e) => void handleProfileChange(e)}
          class={CONTROL_CLASS}
        >
          <option value="">No Print Profile (default settings)</option>
          {#if hasOrphanedProfile && asset.printProfileId}
            <option value={asset.printProfileId} disabled>Missing Print Profile</option>
          {/if}
          {#each vaultStore.printProfiles as profile (profile.id)}
            <option value={profile.id}>{profile.name}</option>
          {/each}
        </select>

        {#if linkedProfile}
          <div class="space-y-0.5 pt-0.5">
            <p
              data-testid="linked-print-profile-summary"
              class="text-[11px] font-medium text-slate-700"
            >
              {formatPrintProfileSummary(linkedProfile)}
            </p>
            <p class="text-[11px] text-slate-600">
              Inherits live from {linkedProfile.name}. Changes below apply only to this Asset.
            </p>
          </div>
        {:else if hasOrphanedProfile}
          <div
            data-testid="orphaned-print-profile-warning"
            class="flex items-start gap-1.5 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-2 text-[11px] text-amber-800"
          >
            <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-700" aria-hidden="true" />
            <span>
              The linked Print Profile could not be found. Unlink it or choose another Print Profile.
            </span>
          </div>
        {/if}
      </div>

      <!-- Profile switch notice (when overrides were kept on top of a new profile) -->
      {#if switchNotice}
        <div
          role="status"
          data-testid="print-profile-switch-notice"
          class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-[11px] text-amber-900"
        >
          <span>
            Kept {switchNotice.overrideCount} Asset
            {switchNotice.overrideCount === 1 ? 'override' : 'overrides'} on top of
            {switchNotice.profileName}.
          </span>
          <div class="flex items-center gap-1">
            <button
              type="button"
              onclick={() => void clearAllOverrides()}
              class="min-h-6 rounded border border-amber-300 bg-white px-2 text-[11px] font-semibold text-amber-900 transition hover:bg-amber-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
            >
              Reset overrides
            </button>
            <button
              type="button"
              aria-label="Dismiss profile switch notice"
              onclick={() => (switchNotice = null)}
              class="inline-flex h-6 w-6 items-center justify-center rounded text-amber-800 hover:bg-amber-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
            >
              <X class="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          </div>
        </div>
      {/if}

      <!-- Unlink recovery / Undo bar -->
      {#if unlinkUndo}
        <div
          role="status"
          data-testid="print-profile-unlink-notice"
          class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-[11px] text-slate-700"
        >
          <span>Unlinked {unlinkUndo.prevProfileName}.</span>
          <div class="flex items-center gap-1.5">
            <button
              type="button"
              onclick={() => void handleKeepPreviousValues()}
              class="min-h-6 rounded border border-slate-200 bg-white px-2 text-[11px] font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
            >
              Keep previous values
            </button>
            <button
              type="button"
              onclick={() => void handleUndoUnlink()}
              class="inline-flex min-h-6 items-center gap-1 rounded bg-slate-900 px-2 text-[11px] font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
            >
              <Undo2 class="h-3 w-3" aria-hidden="true" />
              <span>Undo</span>
            </button>
            <button
              type="button"
              aria-label="Dismiss unlink notice"
              onclick={() => (unlinkUndo = null)}
              class="inline-flex h-6 w-6 items-center justify-center rounded text-slate-600 hover:bg-slate-200/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
            >
              <X class="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          </div>
        </div>
      {/if}

      <!-- Summary-first effective settings strip & progressive disclosure toggle -->
      <div
        class="rounded-xl border border-slate-200/80 bg-slate-50/70 px-3 py-2.5"
        data-testid="asset-print-summary-card"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="min-w-0 flex-1">
            <p
              data-testid="asset-print-summary"
              class="text-xs leading-relaxed text-slate-700 tabular-nums"
            >
              {effectiveSummary}
            </p>
          </div>

          <button
            type="button"
            data-testid="toggle-print-overrides"
            aria-expanded={isExpanded}
            aria-controls="asset-print-overrides-panel"
            onclick={() => (isExpanded = !isExpanded)}
            class="inline-flex min-h-7 shrink-0 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
          >
            {#if anyOverride}
              <span
                class="rounded bg-amber-50 px-1.5 py-0.5 text-[11px] font-medium tabular-nums text-amber-800 ring-1 ring-amber-200/80"
              >
                {overrideCount} {linkedProfile ? 'overridden' : 'custom'}
              </span>
            {/if}
            <span>{isExpanded ? 'Hide customization' : 'Customize for this Asset'}</span>
            {#if isExpanded}
              <ChevronUp class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
            {:else}
              <ChevronDown class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
            {/if}
          </button>
        </div>
      </div>

      <!-- Expanded per-field override controls -->
      {#if isExpanded}
        <div id="asset-print-overrides-panel" class="space-y-3 pt-0.5">
          <div class="grid grid-cols-2 gap-3">
            <!-- Paper Size -->
            {#snippet paperSizeControl()}
              <select
                id="asset-print-paper-size"
                value={effectivePaperSize}
                onchange={(e) =>
                  void setOverrideField(
                    'paperSize',
                    (e.currentTarget as HTMLSelectElement).value as PaperSize
                  )}
                class={CONTROL_CLASS}
              >
                {#each PAPER_SIZE_OPTIONS as opt (opt.value)}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
              </select>
            {/snippet}
            {@render overrideField({
              field: 'paperSize',
              inputId: 'asset-print-paper-size',
              label: 'Paper Size',
              isOverridden: overrides.paperSize != null,
              clearAriaLabel: 'Clear Paper Size override',
              resetTitle: `Reset to ${formatPaperSize(basePaperSize)}`,
              baselineText: `${baselinePrefix()}: ${formatPaperSize(basePaperSize)}`,
              control: paperSizeControl,
            })}

            <!-- Paper Source / Tray -->
            {#snippet paperSourceControl()}
              <select
                id="asset-print-paper-source"
                value={effectivePaperSource}
                onchange={(e) =>
                  void setOverrideField(
                    'paperSource',
                    (e.currentTarget as HTMLSelectElement).value as PaperSource
                  )}
                class={CONTROL_CLASS}
              >
                {#each PAPER_SOURCE_OPTIONS as opt (opt.value)}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
              </select>
            {/snippet}
            {@render overrideField({
              field: 'paperSource',
              inputId: 'asset-print-paper-source',
              label: 'Tray',
              isOverridden: overrides.paperSource != null,
              clearAriaLabel: 'Clear Tray override',
              resetTitle: `Reset to ${formatPaperSource(basePaperSource)}`,
              baselineText: `${baselinePrefix()}: ${formatPaperSource(basePaperSource)}`,
              control: paperSourceControl,
            })}

            <!-- Copies -->
            {#snippet copiesControl()}
              <input
                id="asset-print-copies"
                type="number"
                min="1"
                max="999"
                step="1"
                value={copiesDraft}
                aria-invalid={copiesError ? 'true' : undefined}
                aria-describedby={copiesError ? 'asset-print-copies-error' : undefined}
                oninput={(e) => {
                  copiesDraft = e.currentTarget.value;
                  if (copiesError) {
                    copiesError = null;
                  }
                }}
                onchange={(e) => {
                  copiesDraft = e.currentTarget.value;
                  void commitCopiesDraft();
                }}
                onblur={() => void commitCopiesDraft()}
                onkeydown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    void commitCopiesDraft();
                  }
                }}
                class="{copiesError ? CONTROL_ERROR_CLASS : CONTROL_CLASS} tabular-nums"
              />
            {/snippet}
            {@render overrideField({
              field: 'copies',
              inputId: 'asset-print-copies',
              label: 'Copies',
              isOverridden: overrides.copies != null,
              clearAriaLabel: 'Clear Copies override',
              resetTitle: `Reset to ${baseCopies}`,
              baselineText: `${baselinePrefix()}: ${baseCopies}`,
              errorText: copiesError,
              errorId: 'asset-print-copies-error',
              baselineTabular: true,
              control: copiesControl,
            })}

            <!-- Color -->
            {#snippet colorModeControl()}
              <select
                id="asset-print-color-mode"
                value={effectiveColorMode}
                onchange={(e) =>
                  void setOverrideField(
                    'colorMode',
                    (e.currentTarget as HTMLSelectElement).value as ColorMode
                  )}
                class={CONTROL_CLASS}
              >
                {#each COLOR_MODE_OPTIONS as opt (opt.value)}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
              </select>
            {/snippet}
            {@render overrideField({
              field: 'colorMode',
              inputId: 'asset-print-color-mode',
              label: 'Color',
              isOverridden: overrides.colorMode != null,
              clearAriaLabel: 'Clear Color override',
              resetTitle: `Reset to ${formatColorMode(baseColorMode)}`,
              baselineText: `${baselinePrefix()}: ${formatColorMode(baseColorMode)}`,
              control: colorModeControl,
            })}

            <!-- Sides (Duplex) -->
            {#snippet duplexModeControl()}
              <select
                id="asset-print-duplex-mode"
                value={effectiveDuplexMode}
                onchange={(e) =>
                  void setOverrideField(
                    'duplexMode',
                    (e.currentTarget as HTMLSelectElement).value as DuplexMode
                  )}
                class={CONTROL_CLASS}
              >
                {#each DUPLEX_MODE_OPTIONS as opt (opt.value)}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
              </select>
            {/snippet}
            {@render overrideField({
              field: 'duplexMode',
              inputId: 'asset-print-duplex-mode',
              label: 'Sides',
              isOverridden: overrides.duplexMode != null,
              clearAriaLabel: 'Clear Sides override',
              resetTitle: `Reset to ${formatDuplexMode(baseDuplexMode)}`,
              baselineText: `${baselinePrefix()}: ${formatDuplexMode(baseDuplexMode)}`,
              control: duplexModeControl,
            })}

            <!-- Scaling -->
            {#snippet scalingModeControl()}
              <select
                id="asset-print-scaling-mode"
                value={effectiveScalingMode}
                onchange={(e) =>
                  void setOverrideField(
                    'scalingMode',
                    (e.currentTarget as HTMLSelectElement).value as ScalingMode
                  )}
                class={CONTROL_CLASS}
              >
                {#each SCALING_MODE_OPTIONS as opt (opt.value)}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
              </select>
            {/snippet}
            {@render overrideField({
              field: 'scalingMode',
              inputId: 'asset-print-scaling-mode',
              label: 'Scaling',
              isOverridden: overrides.scalingMode != null,
              clearAriaLabel: 'Clear Scaling override',
              resetTitle: `Reset to ${formatScalingMode(baseScalingMode)}`,
              baselineText: `${baselinePrefix()}: ${formatScalingMode(baseScalingMode)}`,
              control: scalingModeControl,
            })}

            <!-- Pages (PDF / Office, or when a persisted pageRange override exists) -->
            {#if showPageRangeField}
              {@const hasPageRangeOverride =
                overrides.pageRange != null && overrides.pageRange.trim().length > 0}
              {#snippet pageRangeControl()}
                <input
                  id="asset-print-page-range"
                  type="text"
                  value={pageRangeDraft}
                  placeholder="All pages (e.g. 1-3, 5)"
                  aria-invalid={pageRangeError ? 'true' : undefined}
                  aria-describedby={pageRangeError ? 'asset-print-page-range-error' : undefined}
                  oninput={(e) => {
                    pageRangeDraft = e.currentTarget.value;
                    if (pageRangeError) {
                      pageRangeError = null;
                    }
                  }}
                  onchange={(e) => {
                    pageRangeDraft = e.currentTarget.value;
                    void commitPageRangeDraft();
                  }}
                  onblur={() => void commitPageRangeDraft()}
                  onkeydown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      void commitPageRangeDraft();
                    }
                  }}
                  class={pageRangeError ? CONTROL_ERROR_CLASS : CONTROL_CLASS}
                />
              {/snippet}
              {@render overrideField({
                field: 'pageRange',
                inputId: 'asset-print-page-range',
                label: 'Pages',
                isOverridden: hasPageRangeOverride,
                clearAriaLabel: 'Clear Pages override',
                resetTitle: 'Reset to All pages',
                baselineText: 'Default: All pages',
                errorText: pageRangeError,
                errorId: 'asset-print-page-range-error',
                colSpanClass: showCollateField ? '' : 'col-span-2',
                control: pageRangeControl,
              })}
            {/if}

            <!-- Collate (multi-copy jobs, or whenever a persisted collate override exists) -->
            {#if showCollateField}
              {#snippet collateControl()}
                <select
                  id="asset-print-collate"
                  value={effectiveCollate ? 'true' : 'false'}
                  onchange={(e) =>
                    void setOverrideField(
                      'collate',
                      (e.currentTarget as HTMLSelectElement).value === 'true'
                    )}
                  class={CONTROL_CLASS}
                >
                  <option value="true">Collated (1-2-3, 1-2-3)</option>
                  <option value="false">Uncollated (1-1-1, 2-2-2)</option>
                </select>
              {/snippet}
              {@render overrideField({
                field: 'collate',
                inputId: 'asset-print-collate',
                label: 'Collate',
                isOverridden: overrides.collate != null,
                clearAriaLabel: 'Clear Collate override',
                resetTitle: 'Reset to Collated',
                baselineText: 'Default: Collated',
                colSpanClass: showPageRangeField ? '' : 'col-span-2',
                control: collateControl,
              })}
            {/if}
          </div>

          {#if anyOverride && shellModals}
            <div class="flex items-center justify-end border-t border-slate-100 pt-2">
              <button
                type="button"
                data-testid="save-as-print-profile-btn"
                onclick={() => void handleSaveAsPrintProfile()}
                class="inline-flex min-h-7 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
              >
                <BookmarkPlus class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <span>Save as Print Profile…</span>
              </button>
            </div>
          {/if}
        </div>
      {/if}
    {/if}
  </section>
{/if}
