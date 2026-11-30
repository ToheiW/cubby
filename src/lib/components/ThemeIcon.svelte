<script lang="ts">
  import {
    Apple,
    BookOpen,
    CloudRain,
    Ear,
    Folder,
    Globe,
    Heart,
    Leaf,
    Music,
    Palette,
    PawPrint,
    Puzzle,
    Rocket,
    Shapes,
    Sparkles,
    Sun,
  } from 'lucide-svelte';

  interface Props {
    icon: string;
    class?: string;
  }

  let { icon, class: className = 'h-4 w-4' }: Props = $props();
</script>

{#if icon === 'ear'}
  <Ear class={className} />
{:else if icon === 'sun'}
  <Sun class={className} />
{:else if icon === 'music'}
  <Music class={className} />
{:else if icon === 'palette'}
  <Palette class={className} />
{:else if icon === 'leaf'}
  <Leaf class={className} />
{:else if icon === 'paw-print'}
  <PawPrint class={className} />
{:else if icon === 'book-open'}
  <BookOpen class={className} />
{:else if icon === 'globe'}
  <Globe class={className} />
{:else if icon === 'sparkles'}
  <Sparkles class={className} />
{:else if icon === 'apple'}
  <Apple class={className} />
{:else if icon === 'heart'}
  <Heart class={className} />
{:else if icon === 'puzzle'}
  <Puzzle class={className} />
{:else if icon === 'rocket'}
  <Rocket class={className} />
{:else if icon === 'shapes'}
  <Shapes class={className} />
{:else if icon === 'cloud-rain'}
  <CloudRain class={className} />
{:else}
  <Folder class={className} />
{/if}
