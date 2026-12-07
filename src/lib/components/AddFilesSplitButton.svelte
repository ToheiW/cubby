<script lang="ts">
  import { ChevronDown, Copy, FolderPlus, StickyNote, Trash2, Upload } from 'lucide-svelte';
  import { popoverDismiss, type PopoverDismissReason } from '$lib/utils/popoverDismiss';

  export interface AddFilesMenuItem {
    label: string;
    description?: string;
    icon?: 'text' | 'group';
    onSelect: () => void | Promise<void>;
  }

  interface Props {
    disabled?: boolean;
    variant?: 'primary' | 'secondary';
    extraItems?: AddFilesMenuItem[];
    onPickFiles: (moveOriginals: boolean) => unknown | Promise<unknown>;
  }

  let {
    disabled = false,
    variant = 'secondary',
    extraItems = [],
    onPickFiles,
  }: Props = $props();

  const uid = $props.id();
  const triggerKey = `add-files-menu-${uid}`;
  let menuOpen = $state(false);
  let isCommandHeld = $state(false);
  let chevronEl: HTMLButtonElement | null = $state(null);

  $effect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Meta' || event.metaKey) {
        isCommandHeld = true;
      }
    };

    const handleKeyUp = (event: KeyboardEvent) => {
      if (event.key === 'Meta' || !event.metaKey) {
        isCommandHeld = false;
      }
    };

    const handleBlur = () => {
      isCommandHeld = false;
    };

    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('keyup', handleKeyUp);
    window.addEventListener('blur', handleBlur);

    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('keyup', handleKeyUp);
      window.removeEventListener('blur', handleBlur);
    };
  });

  function handleDismiss(reason: PopoverDismissReason) {
    menuOpen = false;
    if (reason === 'escape') {
      chevronEl?.focus();
    }
  }

  function handlePrimaryClick(event: MouseEvent) {
    const moveOriginals = isCommandHeld || event.metaKey;
    menuOpen = false;
    void onPickFiles(moveOriginals);
  }

  function handleSelectOption(moveOriginals: boolean) {
    menuOpen = false;
    void onPickFiles(moveOriginals);
  }

  function handleSelectExtraItem(item: AddFilesMenuItem) {
    menuOpen = false;
    void item.onSelect();
  }

  const primaryClasses = $derived.by(() => {
    if (isCommandHeld) {
      return 'bg-amber-500 text-white hover:bg-amber-600 border-amber-500';
    }
    if (variant === 'primary') {
      return 'bg-slate-900 text-white hover:bg-slate-800 border-slate-900';
    }
    return 'bg-white text-slate-700 hover:bg-slate-50 hover:text-slate-900 border-slate-200';
  });

  const dividerClasses = $derived.by(() => {
    if (isCommandHeld) {
      return 'border-l border-amber-400/70';
    }
    if (variant === 'primary') {
      return 'border-l border-white/20';
    }
    return 'border-l border-slate-200';
  });
</script>

<div class="relative inline-flex shrink-0" data-testid="add-files-split-button">
  <div
    class="inline-flex overflow-hidden rounded-lg border shadow-xs transition {isCommandHeld
      ? 'border-amber-500'
      : variant === 'primary'
        ? 'border-slate-900'
        : 'border-slate-200'}"
  >
    <button
      type="button"
      {disabled}
      onclick={handlePrimaryClick}
      data-mode={isCommandHeld ? 'move' : 'copy'}
      class="lv-press inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold disabled:opacity-60 {primaryClasses}"
    >
      <Upload class="h-3.5 w-3.5 shrink-0" />
      <span>{isCommandHeld ? '⌘ Move Files' : 'Add Files'}</span>
    </button>

    <button
      bind:this={chevronEl}
      type="button"
      {disabled}
      data-popover-trigger={triggerKey}
      aria-label="More file import options"
      aria-haspopup="menu"
      aria-expanded={menuOpen}
      onclick={() => (menuOpen = !menuOpen)}
      class="inline-flex items-center justify-center px-1.5 py-1.5 text-xs transition disabled:opacity-60 {primaryClasses} {dividerClasses}"
    >
      <ChevronDown class="h-3.5 w-3.5" />
    </button>
  </div>

  {#if menuOpen}
    <div
      use:popoverDismiss={{
        onClose: handleDismiss,
        triggerKey,
        stopEscapePropagation: true,
      }}
      role="menu"
      aria-label="File import mode"
      class="lv-popover-enter origin-top-right absolute right-0 top-full z-30 mt-1.5 w-72 rounded-xl border border-slate-200 bg-white p-1.5 shadow-lg"
    >
      <button
        type="button"
        role="menuitem"
        onclick={() => handleSelectOption(false)}
        class="flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition hover:bg-slate-100"
      >
        <Copy class="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-600" />
        <div class="min-w-0">
          <div class="text-xs font-semibold text-slate-900">Copy Files into Vault…</div>
          <div class="text-[11px] text-slate-500">Leaves original files untouched.</div>
        </div>
      </button>

      <button
        type="button"
        role="menuitem"
        onclick={() => handleSelectOption(true)}
        class="mt-0.5 flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition hover:bg-amber-50"
      >
        <Trash2 class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600" />
        <div class="min-w-0">
          <div class="text-xs font-semibold text-amber-900">
            Move Files into Vault… (originals → Trash)
          </div>
          <div class="text-[11px] text-amber-700/80">
            Copies and verifies inside Vault first, then moves originals to macOS Trash.
          </div>
        </div>
      </button>

      {#if extraItems.length > 0}
        <div role="separator" class="my-1.5 border-t border-slate-100"></div>
        {#each extraItems as item (item.label)}
          <button
            type="button"
            role="menuitem"
            onclick={() => handleSelectExtraItem(item)}
            class="mt-0.5 flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition first:mt-0 hover:bg-slate-100"
          >
            {#if item.icon === 'text'}
              <StickyNote class="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-600" />
            {:else if item.icon === 'group'}
              <FolderPlus class="mt-0.5 h-3.5 w-3.5 shrink-0 text-indigo-600" />
            {/if}
            <div class="min-w-0">
              <div class="text-xs font-semibold text-slate-900">{item.label}</div>
              {#if item.description}
                <div class="text-[11px] text-slate-500">{item.description}</div>
              {/if}
            </div>
          </button>
        {/each}
      {/if}
    </div>
  {/if}
</div>
