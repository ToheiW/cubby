<script lang="ts">
  import { untrack } from 'svelte';
  import { Check, Plus, X } from 'lucide-svelte';
  import type { Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    themes: Theme[];
    selectedThemeIds: string[];
    onChange: (nextThemeIds: string[]) => void | Promise<void>;
    resetKey?: string | number | null;
    label?: string | null;
    labelLayout?: 'inline' | 'stacked';
    menuLabel?: string;
    emptyMessage?: string;
  }

  let {
    themes,
    selectedThemeIds,
    onChange,
    resetKey = null,
    label = 'Themes:',
    labelLayout = 'inline',
    menuLabel = 'Assign Themes',
    emptyMessage = 'No Themes yet. Create one in the sidebar.',
  }: Props = $props();

  let isOpen = $state(false);
  let containerEl: HTMLDivElement | null = $state(null);
  let triggerEl: HTMLButtonElement | null = $state(null);
  let lastResetKey: string | number | null = untrack(() => resetKey);

  const assignedThemes = $derived.by(() => {
    const byId = new Map(themes.map((t) => [t.id, t]));
    return selectedThemeIds
      .map((id) => byId.get(id))
      .filter((t): t is Theme => t !== undefined);
  });

  // Auto-close the dropdown when switching entities (resetKey changes)
  $effect(() => {
    const nextResetKey = resetKey;
    if (nextResetKey !== lastResetKey) {
      lastResetKey = nextResetKey;
      isOpen = false;
    }
  });

  // Dismiss dropdown on outside click or Escape (scoped so enclosing drawers/modals stay open)
  $effect(() => {
    if (!isOpen) {
      return;
    }

    function handleOutsideInteraction(event: Event) {
      const target = event.target as Node | null;
      if (containerEl && target && !containerEl.contains(target)) {
        isOpen = false;
      }
    }

    function handleWindowKeydown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        isOpen = false;
        triggerEl?.focus();
      }
    }

    window.addEventListener('pointerdown', handleOutsideInteraction, true);
    window.addEventListener('click', handleOutsideInteraction, true);
    window.addEventListener('keydown', handleWindowKeydown, true);

    return () => {
      window.removeEventListener('pointerdown', handleOutsideInteraction, true);
      window.removeEventListener('click', handleOutsideInteraction, true);
      window.removeEventListener('keydown', handleWindowKeydown, true);
    };
  });

  function toggleTheme(themeId: string) {
    const exists = selectedThemeIds.includes(themeId);
    const nextIds = exists
      ? selectedThemeIds.filter((id) => id !== themeId)
      : [...selectedThemeIds, themeId];
    void onChange(nextIds);
  }

  function removeTheme(themeId: string) {
    const nextIds = selectedThemeIds.filter((id) => id !== themeId);
    void onChange(nextIds);
  }
</script>

<div>
  {#if label && labelLayout === 'stacked'}
    <span class="block text-xs font-semibold text-slate-700">{label}</span>
  {/if}

  <div
    class="flex flex-wrap items-center {labelLayout === 'stacked' ? 'mt-1.5 gap-1.5' : 'gap-2'}"
  >
    {#if label && labelLayout === 'inline'}
      <span class="text-xs font-medium text-slate-600">{label}</span>
    {/if}

    {#each assignedThemes as theme (theme.id)}
      {@const colorOption = getThemeColorOption(theme.color)}
      <span
        class="inline-flex items-center gap-1.5 rounded-full py-1 pl-2.5 pr-1.5 text-xs font-medium {colorOption.badgeBgClass} {colorOption.badgeTextClass}"
      >
        <ThemeIcon icon={theme.icon} class="h-3.5 w-3.5 shrink-0" />
        <span>{theme.name}</span>
        <button
          type="button"
          aria-label="Remove Theme {theme.name}"
          onclick={() => removeTheme(theme.id)}
          class="rounded-full p-0.5 transition hover:bg-black/10"
        >
          <X class="h-3 w-3" />
        </button>
      </span>
    {/each}

    <div bind:this={containerEl} class="relative">
      <button
        bind:this={triggerEl}
        type="button"
        aria-haspopup="menu"
        aria-expanded={isOpen}
        onclick={() => (isOpen = !isOpen)}
        class="inline-flex items-center gap-1 rounded-full border border-dashed border-slate-300 px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-900"
      >
        <Plus class="h-3 w-3" />
        <span>Add Theme</span>
      </button>

      {#if isOpen}
        <div
          role="menu"
          aria-label={menuLabel}
          class="absolute left-0 top-full z-20 mt-1.5 w-56 rounded-xl border border-slate-200 bg-white p-1.5 shadow-lg"
        >
          {#if themes.length === 0}
            <p class="px-2.5 py-2 text-xs text-slate-600">{emptyMessage}</p>
          {:else}
            {#each themes as theme (theme.id)}
              {@const isSelected = selectedThemeIds.includes(theme.id)}
              {@const colorOption = getThemeColorOption(theme.color)}
              <button
                type="button"
                role="menuitemcheckbox"
                aria-checked={isSelected}
                onclick={() => toggleTheme(theme.id)}
                class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium transition hover:bg-slate-100"
              >
                <span class="flex min-w-0 items-center gap-2">
                  <ThemeIcon
                    icon={theme.icon}
                    class="h-3.5 w-3.5 shrink-0 {colorOption.iconClass}"
                  />
                  <span class="truncate text-slate-800">{theme.name}</span>
                </span>
                {#if isSelected}
                  <Check class="h-3.5 w-3.5 shrink-0 text-emerald-600" />
                {/if}
              </button>
            {/each}
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>
