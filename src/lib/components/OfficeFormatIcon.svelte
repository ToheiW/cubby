<script lang="ts">
  import { FileSpreadsheet, FileText, Presentation } from 'lucide-svelte';
  import type { OfficeFormat } from '$lib/utils/assetDisplay';

  interface Props {
    format: OfficeFormat;
    class?: string;
  }

  let { format, class: className = 'h-5 w-5' }: Props = $props();
</script>

{#if format === 'powerpoint'}
  <Presentation class={className} />
{:else if format === 'excel'}
  <FileSpreadsheet class={className} />
{:else}
  <FileText class={className} />
{/if}
