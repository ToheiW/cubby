<script lang="ts">
  import { BookPlus, Layers, Plus, Tags, X } from 'lucide-svelte';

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

  const selectionNoun = $derived.by(() => {
    if (selectedGroupCount === 0) {
      return selectedCount === 1 ? 'Asset' : 'Assets';
    }
    if (selectedGroupCount === selectedCount) {
      return selectedCount === 1 ? 'Group' : 'Groups';
    }
    return 'items';
  });
</script>

{#if selectedCount > 0}
  <div
    data-testid="asset-selection-bar"
    role="region"
    aria-label="Selected Assets actions"
    class="pointer-events-none sticky bottom-4 z-20 mt-6 flex justify-center"
  >
    <div
      class="pointer-events-auto flex flex-wrap items-center gap-2 rounded-2xl border border-slate-800/15 bg-[#1e232a] px-4 py-2.5 text-white shadow-xl ring-1 ring-white/10"
    >
      <span class="mr-1 text-xs font-semibold text-emerald-300">
        {selectedCount} {selectionNoun} selected
      </span>

      <span class="h-4 w-px bg-white/15" aria-hidden="true"></span>

      {#if canGroup && onCreateGroup}
        <button
          type="button"
          disabled={isBusy}
          onclick={() => void onCreateGroup()}
          class="inline-flex items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-indigo-400 disabled:opacity-60"
        >
          <Layers class="h-3.5 w-3.5" />
          <span>Group</span>
        </button>
      {/if}

      {#if canAddToGroup && onOpenAddToGroup}
        <button
          type="button"
          disabled={isBusy}
          onclick={onOpenAddToGroup}
          class="inline-flex items-center gap-1.5 rounded-lg bg-white/10 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-white/20 disabled:opacity-60"
        >
          <Layers class="h-3.5 w-3.5 text-indigo-300" />
          <span>Add to Group…</span>
        </button>
      {/if}

      <button
        type="button"
        disabled={isBusy}
        onclick={() => void onCreateLesson()}
        class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-3 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-emerald-400 disabled:opacity-60"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>Create Lesson</span>
      </button>

      <button
        type="button"
        disabled={isBusy}
        onclick={onOpenAddToLesson}
        class="inline-flex items-center gap-1.5 rounded-lg bg-white/10 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-white/20 disabled:opacity-60"
      >
        <BookPlus class="h-3.5 w-3.5 text-slate-300" />
        <span>Add to Existing Lesson…</span>
      </button>

      <button
        type="button"
        disabled={isBusy}
        onclick={onOpenBulkMeta}
        class="inline-flex items-center gap-1.5 rounded-lg bg-white/10 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-white/20 disabled:opacity-60"
      >
        <Tags class="h-3.5 w-3.5 text-slate-300" />
        <span>Add Tags / Themes</span>
      </button>

      <button
        type="button"
        disabled={isBusy}
        onclick={onClearSelection}
        class="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-300 transition hover:bg-white/10 hover:text-white disabled:opacity-60"
      >
        <X class="h-3.5 w-3.5" />
        <span>Clear</span>
      </button>
    </div>
  </div>
{/if}
