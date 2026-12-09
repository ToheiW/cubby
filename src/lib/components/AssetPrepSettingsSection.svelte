<script lang="ts">
  import { Check, ClipboardCheck, Plus, Sparkles, X } from 'lucide-svelte';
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

  let customStepDraft = $state('');
  let customStepError = $state<string | null>(null);
  let isUpdating = $state(false);
  let lastAssetId = $state<string | null>(null);

  $effect(() => {
    if (asset.id !== lastAssetId) {
      lastAssetId = asset.id;
      customStepDraft = '';
      customStepError = null;
    }
  });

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

  async function savePrepSteps(nextSteps: string[]) {
    isUpdating = true;
    customStepError = null;
    try {
      await inspector.updatePrepConfig({
        assetId: asset.id,
        prepSteps: orderPrepSteps(nextSteps),
      });
    } finally {
      isUpdating = false;
    }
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
    customStepError = null;
    const nextSteps = orderPrepSteps([...asset.prepSteps, trimmed]);
    isUpdating = true;
    try {
      const updated = await inspector.updatePrepConfig({
        assetId: asset.id,
        prepSteps: nextSteps,
      });
      if (updated) {
        customStepDraft = '';
      }
    } finally {
      isUpdating = false;
    }
  }

  async function handleRemoveCustomStep(stepLabel: string) {
    if (asset.prepNoPrepNeeded || isUpdating) {
      return;
    }
    const lower = stepLabel.toLocaleLowerCase();
    const nextSteps = asset.prepSteps.filter((s) => s.toLocaleLowerCase() !== lower);
    await savePrepSteps(nextSteps);
  }

  async function handleToggleNoPrepNeeded() {
    if (isUpdating) {
      return;
    }
    isUpdating = true;
    customStepError = null;
    try {
      await inspector.updatePrepConfig({
        assetId: asset.id,
        prepNoPrepNeeded: !asset.prepNoPrepNeeded,
      });
    } finally {
      isUpdating = false;
    }
  }

  async function handleToggleAlreadyMade() {
    if (isUpdating) {
      return;
    }
    isUpdating = true;
    customStepError = null;
    try {
      await inspector.updatePrepConfig({
        assetId: asset.id,
        alreadyMade: !asset.alreadyMade,
      });
    } finally {
      isUpdating = false;
    }
  }
</script>

{#if isPrintableKind}
  <section
    aria-labelledby="inspector-prep-steps-heading"
    data-testid="asset-prep-settings-section"
    class="space-y-3 border-t border-slate-100 pt-4"
  >
    <div class="flex items-center justify-between gap-2">
      <div class="flex items-center gap-2">
        <ClipboardCheck class="h-4 w-4 text-slate-400" aria-hidden="true" />
        <h3
          id="inspector-prep-steps-heading"
          class="text-xs font-semibold uppercase tracking-wider text-slate-500"
        >
          Prep Steps
        </h3>
      </div>

      {#if asset.alreadyMade}
        <span
          data-testid="prep-status-pill"
          class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700 ring-1 ring-emerald-200/80"
        >
          <Sparkles class="h-3 w-3" aria-hidden="true" />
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
                class="rounded p-0.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40 disabled:cursor-not-allowed"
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
          class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 transition focus-visible:border-slate-400 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40 disabled:cursor-not-allowed disabled:bg-slate-100"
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
