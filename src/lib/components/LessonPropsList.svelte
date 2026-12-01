<script lang="ts">
  import { GripVertical, Plus, X } from 'lucide-svelte';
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

  const propDrag = createDragReorder({
    getIds: () => propsList.map((p) => p.id),
    onReorder: (nextIds) => onReorderProps(lessonId, nextIds),
  });

  $effect(() => {
    if (lessonId !== lastLessonId) {
      lastLessonId = lessonId;
      newLabel = '';
      editingPropId = null;
      editingLabel = '';
      propDrag.reset();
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
</script>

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
              class="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2 py-0.5 text-sm text-slate-900 focus:border-slate-500 focus:outline-none focus:ring-0"
            />
          {:else}
            <button
              type="button"
              onclick={() => startEditing(prop)}
              class="min-w-0 flex-1 truncate text-left text-sm text-slate-800 transition hover:text-slate-950"
            >
              {prop.label}
            </button>
          {/if}

          <button
            type="button"
            aria-label="Delete Prop {prop.label}"
            title="Delete Prop"
            onclick={() => void onDeleteProp(prop.id)}
            class="shrink-0 rounded-md p-1 text-slate-400 opacity-0 transition hover:bg-rose-50 hover:text-rose-600 focus:opacity-100 group-focus-within:opacity-100 group-hover:opacity-100"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  <form
    onsubmit={(e) => void handleAddSubmit(e)}
    class="flex items-center gap-2 rounded-lg px-2.5 py-1.5 {propsList.length > 0 ? 'mt-1.5' : ''}"
  >
    <Plus class="h-4 w-4 shrink-0 text-slate-400" />
    <input
      type="text"
      aria-label="Add Prop"
      bind:value={newLabel}
      disabled={isAdding}
      placeholder="Add a Prop (e.g. Tambourine, Blindfolds) and press Enter…"
      class="min-w-0 flex-1 border-0 bg-transparent p-0 text-sm text-slate-800 placeholder:text-slate-400 focus:outline-none focus:ring-0"
    />
  </form>
</div>
