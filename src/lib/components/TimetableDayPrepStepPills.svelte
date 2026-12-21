<script lang="ts">
  import { Archive, Check } from 'lucide-svelte';
  import type { PrepChecklistAssetItem } from '$lib/types';
  import { isStepDone, type TimetablePrep } from '$lib/utils/timetablePrep.svelte';

  interface Props {
    prepItem: PrepChecklistAssetItem;
    prep: TimetablePrep;
    testId?: string;
    compact?: boolean;
  }

  let {
    prepItem,
    prep,
    testId = 'day-asset-prep-step',
    compact = false,
  }: Props = $props();
</script>

{#if prepItem.alreadyMade}
  <span
    data-testid="day-asset-already-made"
    class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700"
  >
    <Archive class="h-3 w-3" aria-hidden="true" />
    <span>Already Made</span>
  </span>
{:else}
  {#each prepItem.steps as step (step.step)}
    {@const done = isStepDone(prepItem, step)}
    {@const saving = prep.isSavingStep(prepItem.assetId, step.step)}
    <button
      type="button"
      disabled={saving}
      data-testid={testId}
      data-asset-id={prepItem.assetId}
      data-step={step.step}
      data-done={done ? 'true' : 'false'}
      aria-pressed={done}
      title={done ? `Mark ${step.label} not done` : `Mark ${step.label} complete`}
      onclick={() => void prep.toggleStep(prepItem, step.step)}
      class="lv-press inline-flex items-center rounded-full border {compact
        ? 'gap-1 px-2 py-0.5'
        : 'gap-1.5 px-2.5 py-0.5'} text-[11px] font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-60 {done
        ? 'border-emerald-200 bg-emerald-50 text-emerald-700 line-through'
        : 'border-amber-200 bg-amber-50/80 text-amber-900 hover:border-emerald-400 hover:bg-emerald-50 hover:text-emerald-800'}"
    >
      {#if done}
        <Check class="h-3 w-3" aria-hidden="true" />
      {:else}
        <span class="h-2.5 w-2.5 rounded-full border border-amber-500/80 bg-white"></span>
      {/if}
      <span>{step.label}</span>
    </button>
  {/each}
{/if}
