<script lang="ts">
  import { Hash } from 'lucide-svelte';

  interface Props {
    name: string;
    active?: boolean;
    onclick?: () => void;
    class?: string;
  }

  let { name, active = false, onclick, class: className = '' }: Props = $props();
</script>

{#if onclick}
  <button
    type="button"
    aria-label="Filter by Tag {name}"
    aria-pressed={active}
    {onclick}
    class="inline-flex items-center gap-0.5 rounded-md border px-1.5 py-0.5 text-[11px] font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1 {active
      ? 'border-amber-400 bg-amber-100 text-amber-900 ring-1 ring-amber-400/50'
      : 'border-amber-200/90 bg-amber-50/80 text-amber-800 hover:border-amber-300 hover:bg-amber-100'} {className}"
  >
    <Hash class="h-2.5 w-2.5 shrink-0 text-amber-500" />
    <span class="max-w-[130px] truncate">{name}</span>
  </button>
{:else}
  <span
    class="inline-flex items-center gap-0.5 rounded-md border border-amber-200/90 bg-amber-50/80 px-1.5 py-0.5 text-[11px] font-medium text-amber-800 {className}"
  >
    <Hash class="h-2.5 w-2.5 shrink-0 text-amber-500" />
    <span class="max-w-[130px] truncate">{name}</span>
  </span>
{/if}
