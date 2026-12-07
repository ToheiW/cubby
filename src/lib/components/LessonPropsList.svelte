<script lang="ts">
  import { onDestroy } from 'svelte';
  import { GripVertical, Plus, RotateCcw, X } from 'lucide-svelte';
  import type { PropItem } from '$lib/types';
  import { createDragReorder } from '$lib/utils/dragReorder.svelte';

  interface Props {
    lessonId: string;
    propsList: PropItem[];
    onAddProp: (lessonId: string, label: string) => Promise<PropItem | null>;
    onUpdateProp: (id: string, label: string) => Promise<PropItem | null>;
    onReorderProps: (lessonId: string, orderedIds: string[]) => Promise<boolean>;
    onDeleteProp: (id: string) => Promise<boolean>;
  }

  let {
    lessonId,
    propsList,
    onAddProp,
    onUpdateProp,
    onReorderProps,
    onDeleteProp,
  }: Props = $props();

  let newLabel = $state('');
  let isAdding = $state(false);
  let editingPropId = $state<string | null>(null);
  let editingLabel = $state('');
  let lastLessonId = $state<string | null>(null);
  let undoDeletedProp = $state<{ lessonId: string; label: string } | null>(null);
  let isUndoingDelete = $state(false);
  let undoTimer: ReturnType<typeof setTimeout> | null = null;

  const propDrag = createDragReorder({
    getIds: () => propsList.map((p) => p.id),
    onReorder: (nextIds) => onReorderProps(lessonId, nextIds),
  });

  function clearUndoDelete() {
    if (undoTimer !== null) {
      clearTimeout(undoTimer);
      undoTimer = null;
    }
    undoDeletedProp = null;
  }

  function showUndoDelete(entry: { lessonId: string; label: string }) {
    clearUndoDelete();
    undoDeletedProp = entry;
    undoTimer = setTimeout(() => {
      undoDeletedProp = null;
      undoTimer = null;
    }, 6000);
  }

  onDestroy(() => {
    clearUndoDelete();
  });

  $effect(() => {
    if (lessonId !== lastLessonId) {
      lastLessonId = lessonId;
      newLabel = '';
      editingPropId = null;
      editingLabel = '';
      propDrag.reset();
      clearUndoDelete();
    }
  });

  function focusOnMount(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  async function handleAddSubmit(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = newLabel.trim();
    if (!trimmed || isAdding) {
      return;
    }
    isAdding = true;
    try {
      const created = await onAddProp(lessonId, trimmed);
      if (created) {
        newLabel = '';
      }
    } finally {
      isAdding = false;
    }
  }

  function startEditing(prop: PropItem) {
    editingPropId = prop.id;
    editingLabel = prop.label;
  }

  function cancelEditing() {
    editingPropId = null;
    editingLabel = '';
  }

  async function commitEditing(prop: PropItem) {
    if (editingPropId !== prop.id) {
      return;
    }
    const trimmed = editingLabel.trim();
    editingPropId = null;
    editingLabel = '';

    if (!trimmed || trimmed === prop.label) {
      return;
    }
    await onUpdateProp(prop.id, trimmed);
  }

  function handleEditKeydown(event: KeyboardEvent, prop: PropItem) {
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitEditing(prop);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      cancelEditing();
    }
  }

  async function handleDeleteProp(prop: PropItem) {
    const originLessonId = lessonId;
    const ok = await onDeleteProp(prop.id);
    if (ok && lessonId === originLessonId) {
      showUndoDelete({ lessonId: originLessonId, label: prop.label });
    }
  }

  async function handleUndoDeleteProp() {
    if (!undoDeletedProp || isUndoingDelete) {
      return;
    }
    const entry = undoDeletedProp;
    if (lessonId !== entry.lessonId) {
      clearUndoDelete();
      return;
    }
    isUndoingDelete = true;
    try {
      const recreated = await onAddProp(entry.lessonId, entry.label);
      if (recreated) {
        clearUndoDelete();
      }
    } finally {
      isUndoingDelete = false;
    }
  }
</script>

<p class="mb-2 text-xs text-slate-500">
  Props print as a checkable packing list in your Bundle.
</p>

{#if undoDeletedProp}
  <div
    data-testid="prop-undo-banner"
    role="status"
    aria-live="polite"
    class="mb-2 flex items-center justify-between gap-3 rounded-xl border border-slate-200 bg-slate-50 px-3.5 py-2 text-xs text-slate-700"
  >
    <span class="min-w-0 truncate">
      Removed Prop <span class="font-semibold text-slate-900">'{undoDeletedProp.label}'</span>
    </span>
    <div class="flex shrink-0 items-center gap-2">
      <button
        type="button"
        disabled={isUndoingDelete}
        onclick={() => void handleUndoDeleteProp()}
        class="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2 py-0.5 text-xs font-semibold text-slate-800 shadow-2xs transition hover:bg-slate-100 disabled:opacity-50"
      >
        <RotateCcw class="h-3 w-3" />
        <span>Undo</span>
      </button>
      <button
        type="button"
        aria-label="Dismiss Prop removal notice"
        onclick={clearUndoDelete}
        class="rounded p-0.5 text-slate-400 transition hover:bg-slate-200/70 hover:text-slate-700"
      >
        <X class="h-3.5 w-3.5" />
      </button>
    </div>
  </div>
{/if}

<div class="rounded-xl border border-slate-200/90 bg-slate-50/40 p-2">
  {#if propsList.length > 0}
    <ul class="space-y-1">
      {#each propsList as prop (prop.id)}
        {@const isEditing = editingPropId === prop.id}
        <li
          data-testid="lesson-prop-item"
          draggable={!isEditing}
          {...propDrag.handlers(prop.id)}
          class="group flex items-center gap-2 rounded-lg bg-white px-2.5 py-2 shadow-2xs ring-1 ring-slate-200/70 transition hover:ring-slate-300 {propDrag.isDropTarget(
            prop.id
          )
            ? 'ring-2 ring-emerald-400/80'
            : ''} {propDrag.isDragging(prop.id) ? 'opacity-50' : ''}"
        >
          <span
            aria-hidden="true"
            class="shrink-0 cursor-grab text-slate-300 transition group-hover:text-slate-500 active:cursor-grabbing"
          >
            <GripVertical class="h-3.5 w-3.5" />
          </span>

          <span
            aria-hidden="true"
            class="h-1.5 w-1.5 shrink-0 rounded-full bg-slate-300"
          ></span>

          {#if isEditing}
            <input
              use:focusOnMount
              type="text"
              aria-label="Edit Prop"
              bind:value={editingLabel}
              onkeydown={(e) => handleEditKeydown(e, prop)}
              onblur={() => void commitEditing(prop)}
              class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2 py-0.5 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/30"
            />
          {:else}
            <button
              type="button"
              onkeydown={(e) => propDrag.handleKeydown(e, prop.id)}
              onclick={() => startEditing(prop)}
              class="min-w-0 flex-1 truncate rounded-md text-left text-sm text-slate-800 transition hover:text-slate-950 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
            >
              {prop.label}
            </button>
          {/if}

          <button
            type="button"
            aria-label="Delete Prop {prop.label}"
            title="Delete Prop"
            onclick={() => void handleDeleteProp(prop)}
            class="shrink-0 rounded-md p-1 text-slate-500/70 transition hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500/40"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  <form
    onsubmit={(e) => void handleAddSubmit(e)}
    class="flex items-center gap-2 rounded-lg border border-transparent px-2.5 py-1.5 transition focus-within:border-emerald-600 focus-within:bg-white focus-within:ring-2 focus-within:ring-emerald-600/30 {propsList.length > 0 ? 'mt-1.5' : ''}"
  >
    <Plus class="h-4 w-4 shrink-0 text-slate-400" />
    <input
      type="text"
      aria-label="Add Prop"
      bind:value={newLabel}
      disabled={isAdding}
      placeholder="Add a Prop (e.g. Tambourine, Blindfolds) and press Enter…"
      class="min-w-0 flex-1 border-0 bg-transparent p-0 text-sm text-slate-800 placeholder:text-slate-500 focus:outline-none focus:ring-0"
    />
  </form>
</div>
