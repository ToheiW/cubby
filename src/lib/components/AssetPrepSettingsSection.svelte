<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    AlertCircle,
    Check,
    ClipboardCheck,
    PackageCheck,
    Plus,
    RotateCcw,
    X,
  } from 'lucide-svelte';
  import { useAssetInspector } from '$lib/context/appContext';
  import type { Asset } from '$lib/types';
  import { isPrintableAssetKind } from '$lib/utils/printSettingsFormat';

  interface Props {
    asset: Asset;
  }

  let { asset }: Props = $props();

  const inspector = useAssetInspector();

  const BUILTIN_STEPS: ReadonlyArray<{ key: string; label: string }> = [
    { key: 'print', label: 'Print' },
    { key: 'laminate', label: 'Laminate' },
    { key: 'cut', label: 'Cut' },
  ];
  const BUILTIN_KEYS = new Set(BUILTIN_STEPS.map((s) => s.key));

  const isPrintableKind = $derived(isPrintableAssetKind(asset.kind));
  const activeStepKeys = $derived(new Set(asset.prepSteps.map((s) => s.toLocaleLowerCase())));
  const customSteps = $derived(
    asset.prepSteps.filter((step) => !BUILTIN_KEYS.has(step.toLocaleLowerCase()))
  );
  const isDefaultPrepSteps = $derived(
    asset.prepSteps.length === 1 && asset.prepSteps[0].toLocaleLowerCase() === 'print'
  );
  const hasBothStatusFlags = $derived(asset.alreadyMade && asset.prepNoPrepNeeded);

  let customStepDraft = $state('');
  let customStepError = $state<string | null>(null);
  let isUpdating = $state(false);
  let localSaveStatus = $state<'saved' | null>(null);
  let localSaveError = $state<string | null>(null);
  let lastFailedMutation = $state<(() => Promise<Asset | null>) | null>(null);
  let savedStatusTimer: ReturnType<typeof setTimeout> | null = null;
  let lastAssetId = $state<string | null>(null);

  function clearSavedStatusTimer() {
    if (savedStatusTimer) {
      clearTimeout(savedStatusTimer);
      savedStatusTimer = null;
    }
  }

  $effect(() => {
    if (asset.id !== lastAssetId) {
      lastAssetId = asset.id;
      clearSavedStatusTimer();
      customStepDraft = '';
      customStepError = null;
      localSaveError = null;
      localSaveStatus = null;
      lastFailedMutation = null;
    }
  });

  onDestroy(() => {
    clearSavedStatusTimer();
  });

  function showSavedStatus() {
    clearSavedStatusTimer();
    localSaveStatus = 'saved';
    savedStatusTimer = setTimeout(() => {
      localSaveStatus = null;
      savedStatusTimer = null;
    }, 2200);
  }

  function orderPrepSteps(steps: string[]): string[] {
    const builtins: string[] = [];
    const custom: string[] = [];
    const seen = new Set<string>();
    for (const builtin of BUILTIN_STEPS) {
      if (steps.some((s) => s.toLocaleLowerCase() === builtin.key)) {
        builtins.push(builtin.key);
        seen.add(builtin.key);
      }
    }
    for (const step of steps) {
      const lower = step.toLocaleLowerCase();
      if (!seen.has(lower)) {
        seen.add(lower);
        custom.push(step);
      }
    }
    return [...builtins, ...custom];
  }

  async function runPrepMutation(mutate: () => Promise<Asset | null>): Promise<Asset | null> {
    const targetAssetId = asset.id;
    clearSavedStatusTimer();
    localSaveStatus = null;
    isUpdating = true;
    customStepError = null;
    localSaveError = null;
    lastFailedMutation = null;
    try {
      const updated = await mutate();
      if (asset.id === targetAssetId) {
        if (updated) {
          localSaveError = null;
          lastFailedMutation = null;
          showSavedStatus();
        } else {
          localSaveStatus = null;
          lastFailedMutation = mutate;
          localSaveError = inspector.saveError ?? 'Could not save Prep Steps. Try again.';
        }
      }
      return updated;
    } catch (err) {
      if (asset.id === targetAssetId) {
        localSaveStatus = null;
        lastFailedMutation = mutate;
        localSaveError =
          err instanceof Error
            ? err.message
            : (inspector.saveError ?? 'Could not save Prep Steps. Try again.');
      }
      return null;
    } finally {
      isUpdating = false;
    }
  }

  async function handleRetrySave() {
    if (!lastFailedMutation || isUpdating) {
      return;
    }
    const retryAction = lastFailedMutation;
    await runPrepMutation(retryAction);
  }

  async function savePrepSteps(nextSteps: string[]) {
    await runPrepMutation(() =>
      inspector.updatePrepConfig({
        assetId: asset.id,
        prepSteps: orderPrepSteps(nextSteps),
      })
    );
  }

  async function handleToggleBuiltin(key: string) {
    if (asset.prepNoPrepNeeded || isUpdating) {
      return;
    }
    const lower = key.toLocaleLowerCase();
    const currentlyActive = activeStepKeys.has(lower);
    const nextSteps = currentlyActive
      ? asset.prepSteps.filter((s) => s.toLocaleLowerCase() !== lower)
      : [...asset.prepSteps, key];
    await savePrepSteps(nextSteps);
  }

  async function handleAddCustomStep(event?: Event) {
    event?.preventDefault();
    if (asset.prepNoPrepNeeded || isUpdating) {
      return;
    }
    const trimmed = customStepDraft.trim().replace(/\s+/g, ' ');
    if (!trimmed) {
      customStepError = 'Enter a Prep Step label.';
      return;
    }
    if (trimmed.length > 80) {
      customStepError = 'Prep Step label must be 80 characters or fewer.';
      return;
    }
    if (activeStepKeys.has(trimmed.toLocaleLowerCase())) {
      customStepError = `"${trimmed}" is already in this Asset's Prep Steps.`;
      return;
    }
    const targetAssetId = asset.id;
    const nextSteps = orderPrepSteps([...asset.prepSteps, trimmed]);
    await runPrepMutation(async () => {
      const updated = await inspector.updatePrepConfig({
        assetId: targetAssetId,
        prepSteps: nextSteps,
      });
      if (updated && asset.id === targetAssetId) {
        customStepDraft = '';
      }
      return updated;
    });
  }

  async function handleRemoveCustomStep(stepLabel: string) {
    if (asset.prepNoPrepNeeded || isUpdating) {
      return;
    }
    const lower = stepLabel.toLocaleLowerCase();
    const nextSteps = asset.prepSteps.filter((s) => s.toLocaleLowerCase() !== lower);
    await savePrepSteps(nextSteps);
  }

  async function handleResetToDefault() {
    if (asset.prepNoPrepNeeded || isUpdating) {
      return;
    }
    await runPrepMutation(() => inspector.resetPrepStepsToDefault(asset.id));
  }

  async function handleToggleNoPrepNeeded() {
    if (isUpdating) {
      return;
    }
    const nextNoPrep = !asset.prepNoPrepNeeded;
    await runPrepMutation(() =>
      inspector.updatePrepConfig({
        assetId: asset.id,
        prepNoPrepNeeded: nextNoPrep,
        ...(nextNoPrep && asset.alreadyMade ? { alreadyMade: false } : {}),
      })
    );
  }

  async function handleToggleAlreadyMade() {
    if (isUpdating) {
      return;
    }
    const nextAlreadyMade = !asset.alreadyMade;
    await runPrepMutation(() =>
      inspector.updatePrepConfig({
        assetId: asset.id,
        alreadyMade: nextAlreadyMade,
        ...(nextAlreadyMade && asset.prepNoPrepNeeded ? { prepNoPrepNeeded: false } : {}),
      })
    );
  }
</script>

{#if isPrintableKind}
  <section
    aria-labelledby="inspector-prep-steps-heading"
    data-testid="asset-prep-settings-section"
    data-section="prep"
    class="space-y-3 border-t border-slate-100 pt-4"
  >
    <div class="flex items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <ClipboardCheck class="h-4 w-4 text-slate-500" aria-hidden="true" />
        <h3
          id="inspector-prep-steps-heading"
          class="text-xs font-semibold uppercase tracking-wider text-slate-500"
        >
          Prep Steps
        </h3>
        <span
          role="status"
          aria-live="polite"
          data-testid="prep-settings-save-status"
          class="inline-flex items-center gap-1 text-[11px]"
        >
          {#if isUpdating}
            <span class="text-slate-600">Saving…</span>
          {:else if localSaveStatus === 'saved'}
            <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
            <span class="font-medium text-emerald-700">Saved</span>
          {/if}
        </span>
      </div>

      {#if hasBothStatusFlags}
        <span
          data-testid="prep-status-pill"
          class="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[11px] font-medium text-amber-800 ring-1 ring-amber-200/90"
        >
          Already Made · No prep needed
        </span>
      {:else if asset.alreadyMade}
        <span
          data-testid="prep-status-pill"
          class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 ring-1 ring-emerald-200/80"
        >
          <PackageCheck class="h-3 w-3" aria-hidden="true" />
          <span>Already Made</span>
        </span>
      {:else if asset.prepNoPrepNeeded}
        <span
          data-testid="prep-status-pill"
          class="inline-flex items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600"
        >
          No prep needed
        </span>
      {/if}
    </div>

    {#if localSaveError}
      <div
        role="alert"
        data-testid="prep-settings-save-error"
        class="flex items-center justify-between gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
      >
        <div class="flex min-w-0 items-center gap-1.5">
          <AlertCircle class="h-3.5 w-3.5 shrink-0 text-rose-600" aria-hidden="true" />
          <span class="break-words">{localSaveError}</span>
        </div>
        <div class="flex shrink-0 items-center gap-1">
          {#if lastFailedMutation}
            <button
              type="button"
              data-testid="prep-settings-save-retry-btn"
              disabled={isUpdating}
              onclick={() => void handleRetrySave()}
              class="inline-flex min-h-6 items-center rounded px-1.5 py-0.5 text-[11px] font-semibold text-rose-800 hover:bg-rose-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500/40 disabled:opacity-50"
            >
              Retry
            </button>
          {/if}
          <button
            type="button"
            onclick={() => {
              localSaveError = null;
              lastFailedMutation = null;
            }}
            class="inline-flex min-h-6 items-center rounded px-1.5 py-0.5 text-[11px] font-medium text-rose-700 hover:bg-rose-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500/40"
          >
            Dismiss
          </button>
        </div>
      </div>
    {/if}

    {#if hasBothStatusFlags}
      <p
        data-testid="prep-conflicting-flags-note"
        class="rounded-lg border border-amber-200/90 bg-amber-50/80 px-3 py-2 text-[11px] leading-relaxed text-amber-900"
      >
        Both <strong>Already Made</strong> and <strong>No prep needed</strong> are active. Uncheck
        one below to keep a single status.
      </p>
    {/if}

    {#if (asset.alreadyMade && !asset.prepNoPrepNeeded) || (!isDefaultPrepSteps && !asset.prepNoPrepNeeded)}
      <div class="flex flex-wrap items-center justify-between gap-2">
        {#if asset.alreadyMade && !asset.prepNoPrepNeeded}
          <p
            data-testid="prep-already-made-defaults-note"
            class="text-[11px] font-medium text-emerald-800"
          >
            Saved defaults — currently satisfied by Already Made
          </p>
        {:else}
          <span></span>
        {/if}

        {#if !isDefaultPrepSteps && !asset.prepNoPrepNeeded}
          <button
            type="button"
            data-testid="prep-reset-default-btn"
            disabled={isUpdating}
            onclick={() => void handleResetToDefault()}
            class="inline-flex min-h-6 items-center gap-1 rounded px-1.5 text-[11px] font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40 disabled:cursor-not-allowed disabled:opacity-50"
          >
            <RotateCcw class="h-3 w-3" aria-hidden="true" />
            <span>Reset to default (Print)</span>
          </button>
        {/if}
      </div>
    {/if}

    <!-- Reusable default Prep Steps -->
    <div
      class="space-y-2.5 rounded-xl border border-slate-200/80 bg-slate-50/50 p-3 transition {asset.prepNoPrepNeeded
        ? 'opacity-60'
        : ''}"
    >
      <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Built-in Prep Steps">
        {#each BUILTIN_STEPS as step (step.key)}
          {@const active = activeStepKeys.has(step.key)}
          <button
            type="button"
            data-testid="prep-step-toggle-{step.key}"
            aria-pressed={active}
            disabled={asset.prepNoPrepNeeded || isUpdating}
            onclick={() => void handleToggleBuiltin(step.key)}
            class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40 disabled:cursor-not-allowed {active
              ? 'bg-emerald-50 text-emerald-800 ring-1 ring-emerald-300/90 hover:bg-emerald-100/80'
              : 'border border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:text-slate-900'}"
          >
            <span
              class="flex h-3.5 w-3.5 items-center justify-center rounded border {active
                ? 'border-emerald-600 bg-emerald-600 text-white'
                : 'border-slate-300 bg-white'}"
            >
              {#if active}
                <Check class="h-2.5 w-2.5" aria-hidden="true" />
              {/if}
            </span>
            <span>{step.label}</span>
          </button>
        {/each}
      </div>

      {#if customSteps.length > 0}
        <div class="flex flex-wrap items-center gap-1.5" data-testid="prep-custom-steps-list">
          {#each customSteps as step (step)}
            <span
              class="inline-flex items-center gap-1 rounded-lg bg-white px-2.5 py-1 text-xs font-medium text-slate-700 ring-1 ring-slate-200"
            >
              <span>{step}</span>
              <button
                type="button"
                aria-label="Remove {step} Prep Step"
                disabled={asset.prepNoPrepNeeded || isUpdating}
                onclick={() => void handleRemoveCustomStep(step)}
                class="flex h-6 w-6 items-center justify-center rounded text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40 disabled:cursor-not-allowed"
              >
                <X class="h-3 w-3" aria-hidden="true" />
              </button>
            </span>
          {/each}
        </div>
      {/if}

      <form onsubmit={handleAddCustomStep} class="flex items-center gap-1.5">
        <input
          type="text"
          bind:value={customStepDraft}
          disabled={asset.prepNoPrepNeeded || isUpdating}
          maxlength={80}
          aria-label="Add custom Prep Step"
          data-testid="prep-custom-step-input"
          placeholder="Add custom Prep Step (e.g. Hole punch)"
          oninput={() => {
            if (customStepError) {
              customStepError = null;
            }
          }}
          class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-500 transition focus-visible:border-slate-400 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40 disabled:cursor-not-allowed disabled:bg-slate-100"
        />
        <button
          type="submit"
          data-testid="prep-custom-step-add-btn"
          disabled={asset.prepNoPrepNeeded || isUpdating || customStepDraft.trim().length === 0}
          class="inline-flex shrink-0 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <Plus class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Add</span>
        </button>
      </form>

      {#if customStepError}
        <p role="alert" class="text-[11px] font-medium text-rose-600">
          {customStepError}
        </p>
      {/if}
    </div>

    <!-- No prep needed opt-out -->
    <label
      class="flex cursor-pointer items-start gap-2.5 rounded-xl border border-slate-200/80 bg-white px-3 py-2.5 transition hover:border-slate-300"
    >
      <input
        type="checkbox"
        data-testid="prep-no-prep-needed-toggle"
        checked={asset.prepNoPrepNeeded}
        disabled={isUpdating}
        onchange={() => void handleToggleNoPrepNeeded()}
        class="mt-0.5 h-4 w-4 rounded border-slate-300 text-slate-800 focus:ring-emerald-600/40"
      />
      <span class="min-w-0 flex-1">
        <span class="block text-xs font-semibold text-slate-800">No prep needed</span>
        <span class="mt-0.5 block text-[11px] leading-relaxed text-slate-500">
          For slides, reference photos, or screen-only Assets — skips this Asset from Still to do on
          the Prep Checklist and starts it unchecked in Print Batch.
        </span>
      </span>
    </label>

    <!-- Already Made durable physical copy flag -->
    <label
      class="flex cursor-pointer items-start gap-2.5 rounded-xl border px-3 py-2.5 transition {asset.alreadyMade
        ? 'border-emerald-200 bg-emerald-50/60'
        : 'border-slate-200/80 bg-white hover:border-slate-300'}"
    >
      <input
        type="checkbox"
        data-testid="prep-already-made-toggle"
        checked={asset.alreadyMade}
        disabled={isUpdating}
        onchange={() => void handleToggleAlreadyMade()}
        class="mt-0.5 h-4 w-4 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600/40"
      />
      <span class="min-w-0 flex-1">
        <span class="block text-xs font-semibold {asset.alreadyMade ? 'text-emerald-900' : 'text-slate-800'}">
          Already Made
        </span>
        <span
          class="mt-0.5 block text-[11px] leading-relaxed {asset.alreadyMade
            ? 'text-emerald-800/90'
            : 'text-slate-500'}"
        >
          Physical copy kept in the classroom — satisfies all Prep Steps across future Timetable
          Weeks until cleared.
        </span>
      </span>
    </label>
  </section>
{/if}
