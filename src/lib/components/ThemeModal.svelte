<script lang="ts">
  import { X } from 'lucide-svelte';
  import type { Theme } from '$lib/types';
  import {
    DEFAULT_THEME_COLOR,
    DEFAULT_THEME_ICON,
    THEME_COLORS,
    THEME_ICONS,
    getThemeColorOption,
  } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    mode: 'create' | 'edit';
    theme?: Theme | null;
    onSubmit: (values: { name: string; icon: string; color: string }) => Promise<void>;
    onClose: () => void;
  }

  let { mode, theme = null, onSubmit, onClose }: Props = $props();

  let name = $state('');
  let icon = $state(DEFAULT_THEME_ICON);
  let color = $state(DEFAULT_THEME_COLOR);
  let validationError = $state<string | null>(null);
  let isSaving = $state(false);

  $effect(() => {
    name = theme?.name ?? '';
    icon = theme?.icon ?? DEFAULT_THEME_ICON;
    color = theme?.color ?? DEFAULT_THEME_COLOR;
    validationError = null;
  });

  const title = $derived(mode === 'create' ? 'Create Theme' : 'Edit Theme');
  const submitLabel = $derived(mode === 'create' ? 'Create Theme' : 'Save Changes');
  const previewColor = $derived(getThemeColorOption(color));

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      validationError = 'Please enter a Theme name.';
      return;
    }

    validationError = null;
    isSaving = true;
    try {
      await onSubmit({ name: trimmed, icon, color });
    } finally {
      isSaving = false;
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !isSaving) {
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
>
  <div
    role="dialog"
    aria-modal="true"
    aria-labelledby="theme-modal-title"
    class="lv-modal-enter w-full max-w-md rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <div class="flex items-center justify-between border-b border-slate-100 px-5 py-4">
      <h2 id="theme-modal-title" class="text-base font-semibold text-slate-900">
        {title}
      </h2>
      <button
        type="button"
        aria-label="Close"
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <form onsubmit={handleSubmit} class="space-y-5 p-5">
      <!-- Live sidebar preview -->
      <div class="rounded-xl bg-[#1e232a] px-3.5 py-2.5">
        <div class="text-[10px] font-semibold uppercase tracking-wider text-slate-400">
          Sidebar Preview
        </div>
        <div class="mt-1.5 flex items-center gap-2.5 rounded-lg bg-white/10 px-2.5 py-2 text-sm font-medium text-white">
          <ThemeIcon {icon} class="h-4 w-4 shrink-0 {previewColor.iconClass}" />
          <span class="truncate">{name.trim() || 'Untitled Theme'}</span>
        </div>
      </div>

      <!-- Theme Name -->
      <div>
        <label for="theme-name-input" class="block text-xs font-semibold text-slate-700">
          Theme Name
        </label>
        <input
          id="theme-name-input"
          type="text"
          bind:value={name}
          placeholder="e.g. The Senses, Weather & Seasons"
          class="mt-1.5 w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-slate-400 focus:outline-none focus:ring-2 focus:ring-slate-900/10"
        />
        {#if validationError}
          <p class="mt-1.5 text-xs text-rose-600">{validationError}</p>
        {/if}
      </div>

      <!-- Curated Icon Picker -->
      <div>
        <div class="text-xs font-semibold text-slate-700">Icon</div>
        <div class="mt-2 grid grid-cols-8 gap-1.5">
          {#each THEME_ICONS as option (option.id)}
            <button
              type="button"
              aria-label="Icon: {option.label}"
              aria-pressed={icon === option.id}
              title={option.label}
              onclick={() => (icon = option.id)}
              class="flex h-9 w-9 items-center justify-center rounded-lg border transition {icon ===
              option.id
                ? 'border-slate-900 bg-slate-900 text-white shadow-sm'
                : 'border-slate-200 bg-slate-50 text-slate-600 hover:border-slate-300 hover:bg-slate-100'}"
            >
              <ThemeIcon icon={option.id} class="h-4 w-4" />
            </button>
          {/each}
        </div>
      </div>

      <!-- Color Accent Picker -->
      <div>
        <div class="text-xs font-semibold text-slate-700">Color Accent</div>
        <div class="mt-2 flex flex-wrap gap-2">
          {#each THEME_COLORS as option (option.id)}
            <button
              type="button"
              aria-label="Color: {option.label}"
              aria-pressed={color === option.id}
              title={option.label}
              onclick={() => (color = option.id)}
              class="flex h-7 w-7 items-center justify-center rounded-full transition-transform duration-150 ease-[var(--ease-out)] motion-reduce:transition-none {color ===
              option.id
                ? 'ring-2 ring-slate-900 ring-offset-2'
                : 'hover:scale-110 motion-reduce:hover:scale-100'}"
            >
              <span class="h-5 w-5 rounded-full {option.swatchClass}"></span>
            </button>
          {/each}
        </div>
      </div>

      <!-- Actions -->
      <div class="flex items-center justify-end gap-2 border-t border-slate-100 pt-4">
        <button
          type="button"
          onclick={onClose}
          disabled={isSaving}
          class="rounded-xl px-3.5 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-100"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isSaving}
          class="lv-press rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
        >
          {submitLabel}
        </button>
      </div>
    </form>
  </div>
</div>
