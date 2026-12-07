<script lang="ts" generics="T extends string | null">
  import { Check, ChevronDown } from 'lucide-svelte';
  import { popoverDismiss, type PopoverDismissReason } from '$lib/utils/popoverDismiss';

  interface Props {
    options: ReadonlyArray<{ value: T; label: string }>;
    selectedValue: T;
    allValue: T;
    menuLabel?: string;
    onSelect: (value: T) => void | Promise<void>;
  }

  let {
    options,
    selectedValue,
    allValue,
    menuLabel = 'Asset kind',
    onSelect,
  }: Props = $props();

  const uid = $props.id();
  const triggerKey = `kind-filter-${uid}`;
  let isOpen = $state(false);
  let triggerEl: HTMLButtonElement | null = $state(null);

  const isFiltered = $derived(selectedValue !== allValue);
  const displayLabel = $derived.by(() => {
    if (!isFiltered) {
      return 'Type';
    }
    return options.find((option) => option.value === selectedValue)?.label ?? 'Type';
  });

  function handleDismiss(reason: PopoverDismissReason) {
    isOpen = false;
    if (reason === 'escape') {
      triggerEl?.focus();
    }
  }

  function handleSelect(value: T) {
    isOpen = false;
    void onSelect(value);
    triggerEl?.focus();
  }
</script>

<div class="relative inline-flex shrink-0">
  <button
    bind:this={triggerEl}
    type="button"
    data-popover-trigger={triggerKey}
    aria-haspopup="menu"
    aria-expanded={isOpen}
    aria-label="{menuLabel}: {displayLabel}"
    onclick={() => (isOpen = !isOpen)}
    class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-xs font-medium transition {isFiltered
      ? 'border-slate-900 bg-slate-900 text-white shadow-2xs hover:bg-slate-800'
      : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
  >
    <span>{displayLabel}</span>
    <ChevronDown class="h-3.5 w-3.5 {isFiltered ? 'text-white/80' : 'text-slate-400'}" />
  </button>

  {#if isOpen}
    <div
      use:popoverDismiss={{
        onClose: handleDismiss,
        triggerKey,
        stopEscapePropagation: true,
      }}
      role="menu"
      aria-label={menuLabel}
      class="lv-popover-enter origin-top-left absolute left-0 top-full z-30 mt-1.5 w-44 rounded-xl border border-slate-200 bg-white p-1 shadow-lg ring-1 ring-slate-900/5"
    >
      {#each options as option (option.label)}
        {@const isSelected = selectedValue === option.value}
        <button
          type="button"
          role="menuitemradio"
          aria-checked={isSelected}
          onclick={() => handleSelect(option.value)}
          class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition {isSelected
            ? 'bg-slate-100 font-semibold text-slate-900'
            : 'font-medium text-slate-600 hover:bg-slate-50 hover:text-slate-900'}"
        >
          <span>{option.label}</span>
          {#if isSelected}
            <Check class="h-3.5 w-3.5 shrink-0 text-slate-900" aria-hidden="true" />
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>
