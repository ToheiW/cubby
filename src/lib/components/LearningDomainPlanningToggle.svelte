<script lang="ts">
  import type { LearningDomain } from '$lib/types';

  interface Props {
    domain: LearningDomain;
    disabled?: boolean;
    onToggle: (nextIncluded: boolean) => void | Promise<void>;
  }

  let { domain, disabled = false, onToggle }: Props = $props();
</script>

<label
  class="inline-flex cursor-pointer items-center gap-1.5 text-[11px] font-medium text-slate-600 select-none"
  title="Include Observations tagged with this Learning Domain in AI planning context"
>
  <input
    type="checkbox"
    role="switch"
    aria-label="Include {domain.name} in AI planning"
    checked={domain.includeInPlanning}
    {disabled}
    onchange={(event) => void onToggle(event.currentTarget.checked)}
    class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-700 accent-emerald-700 focus-visible:ring-2 focus-visible:ring-emerald-600/50"
  />
  <span>Include in AI planning</span>
</label>
