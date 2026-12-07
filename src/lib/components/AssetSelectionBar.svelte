<script lang="ts">
  import { BookPlus, ChevronUp, FolderPlus, Layers, Plus, Tags, X } from 'lucide-svelte';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';

  interface Props {
    selectedCount: number;
    selectedGroupCount?: number;
    canGroup?: boolean;
    canAddToGroup?: boolean;
    isBusy?: boolean;
    onCreateGroup?: () => void | Promise<void>;
    onOpenAddToGroup?: () => void;
    onCreateLesson: () => void | Promise<void>;
    onOpenAddToLesson: () => void;
    onOpenBulkMeta: () => void;
    onClearSelection: () => void;
  }

  let {
    selectedCount,
    selectedGroupCount = 0,
    canGroup = false,
    canAddToGroup = false,
    isBusy = false,
    onCreateGroup,
    onOpenAddToGroup,
    onCreateLesson,
    onOpenAddToLesson,
    onOpenBulkMeta,
    onClearSelection,
  }: Props = $props();

  let addToMenuOpen = $state(false);
  let addToTriggerEl: HTMLButtonElement | null = $state(null);

  $effect(() => {
    if (selectedCount === 0 || isBusy) {
      addToMenuOpen = false;
    }
  });

  const selectionNoun = $derived.by(() => {
    if (selectedGroupCount === 0) {
      return selectedCount === 1 ? 'Asset' : 'Assets';
    }
    if (selectedGroupCount === selectedCount) {
      return selectedCount === 1 ? 'Group' : 'Groups';
    }
    return 'items';
  });

  function handleSelectAddToLesson() {
    addToMenuOpen = false;
    onOpenAddToLesson();
  }

  function handleSelectAddToGroup() {
    addToMenuOpen = false;
    onOpenAddToGroup?.();
  }
</script>

{#if selectedCount > 0}
  <div
    data-testid="asset-selection-bar"
    role="region"
    aria-label="Selected Assets actions"
    class="pointer-events-none sticky bottom-4 z-20 mt-6 flex justify-center"
  >
    <div
      class="lv-selection-bar-enter pointer-events-auto flex flex-wrap items-center gap-2 rounded-2xl border border-slate-800/15 bg-[#1e232a] px-4 py-2.5 text-white shadow-xl ring-1 ring-white/10"
    >
      <span class="mr-1 text-xs font-semibold tabular-nums text-emerald-300">
        {selectedCount} {selectionNoun} selected
      </span>

      <span class="h-4 w-px bg-white/15" aria-hidden="true"></span>

      <button
        type="button"
        disabled={isBusy}
        onclick={() => void onCreateLesson()}
        class="lv-press inline-flex items-center gap-1.5 rounded-lg bg-emerald-700 px-3 py-1.5 text-xs font-semibold text-white shadow-2xs hover:bg-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400 disabled:opacity-60"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>Create Lesson</span>
      </button>

      <div class="relative">
        <button
          bind:this={addToTriggerEl}
          type="button"
          data-popover-trigger="selection-add-to"
          aria-haspopup="menu"
          aria-expanded={addToMenuOpen}
          disabled={isBusy}
          onclick={() => (addToMenuOpen = !addToMenuOpen)}
          class="inline-flex items-center gap-1.5 rounded-lg bg-white/10 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-white/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400 disabled:opacity-60"
        >
          <FolderPlus class="h-3.5 w-3.5 text-slate-300" />
          <span>Add to…</span>
          <ChevronUp
            class="h-3.5 w-3.5 text-slate-300 transition-transform duration-150 ease-[var(--ease-out)] motion-reduce:transition-none {addToMenuOpen
              ? 'rotate-180'
              : ''}"
            aria-hidden="true"
          />
        </button>

        {#if addToMenuOpen}
          <div
            use:popoverDismiss={{
              triggerKey: 'selection-add-to',
              stopEscapePropagation: true,
              onClose: (reason) => {
                addToMenuOpen = false;
                if (reason === 'escape') {
                  addToTriggerEl?.focus();
                }
              },
            }}
            role="menu"
            aria-label="Add selected items to"
            class="lv-popover-up-enter origin-bottom-left absolute bottom-full left-0 z-30 mb-2 w-56 rounded-xl border border-white/10 bg-[#252b34] p-1.5 shadow-xl"
          >
            <button
              type="button"
              role="menuitem"
              onclick={handleSelectAddToLesson}
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium text-slate-100 transition hover:bg-white/10 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400"
            >
              <BookPlus class="h-3.5 w-3.5 shrink-0 text-slate-300" />
              <span>Add to Existing Lesson…</span>
            </button>
            {#if canAddToGroup && onOpenAddToGroup}
              <button
                type="button"
                role="menuitem"
                onclick={handleSelectAddToGroup}
                class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium text-slate-100 transition hover:bg-white/10 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400"
              >
                <Layers class="h-3.5 w-3.5 shrink-0 text-indigo-300" />
                <span>Add to Asset Group…</span>
              </button>
            {/if}
          </div>
        {/if}
      </div>

      {#if canGroup && onCreateGroup}
        <button
          type="button"
          disabled={isBusy}
          onclick={() => void onCreateGroup()}
          class="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-indigo-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-indigo-400 disabled:opacity-60"
        >
          <Layers class="h-3.5 w-3.5" />
          <span>Group</span>
        </button>
      {/if}

      <button
        type="button"
        disabled={isBusy}
        onclick={onOpenBulkMeta}
        class="inline-flex items-center gap-1.5 rounded-lg bg-white/10 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-white/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400 disabled:opacity-60"
      >
        <Tags class="h-3.5 w-3.5 text-slate-300" />
        <span>Tags &amp; Themes</span>
      </button>

      <button
        type="button"
        aria-label="Clear selection"
        title="Clear selection"
        disabled={isBusy}
        onclick={onClearSelection}
        class="inline-flex items-center justify-center rounded-lg p-1.5 text-slate-300 transition hover:bg-white/10 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400 disabled:opacity-60"
      >
        <X class="h-3.5 w-3.5" />
      </button>
    </div>
  </div>
{/if}
