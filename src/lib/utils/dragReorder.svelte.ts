import { tick } from 'svelte';

export interface DragReorderOptions {
  getIds: () => string[];
  onReorder: (nextIds: string[]) => void | Promise<unknown>;
}

export interface DragReorderHandlers {
  ondragstart: (event: DragEvent) => void;
  ondragover: (event: DragEvent) => void;
  ondrop: (event: DragEvent) => void;
  ondragend: () => void;
}

export interface DragReorderController {
  readonly draggedId: string | null;
  readonly dragOverId: string | null;
  isDragging: (id: string) => boolean;
  isDropTarget: (id: string) => boolean;
  reset: () => void;
  handlers: (id: string) => DragReorderHandlers;
  handleKeydown: (event: KeyboardEvent, id: string) => void;
}

export function createDragReorder(options: DragReorderOptions): DragReorderController {
  let draggedId = $state<string | null>(null);
  let dragOverId = $state<string | null>(null);

  function reset() {
    draggedId = null;
    dragOverId = null;
  }

  function handleDragStart(event: DragEvent, id: string) {
    draggedId = id;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', id);
    }
  }

  function handleDragOver(event: DragEvent, targetId: string) {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    if (dragOverId !== targetId) {
      dragOverId = targetId;
    }
  }

  function handleDrop(event: DragEvent, targetId: string) {
    event.preventDefault();
    const sourceId = draggedId ?? event.dataTransfer?.getData('text/plain') ?? null;
    reset();

    if (!sourceId || sourceId === targetId) {
      return;
    }

    const ids = options.getIds();
    const fromIndex = ids.indexOf(sourceId);
    const toIndex = ids.indexOf(targetId);
    if (fromIndex === -1 || toIndex === -1) {
      return;
    }

    const nextIds = [...ids];
    const [moved] = nextIds.splice(fromIndex, 1);
    nextIds.splice(toIndex, 0, moved);
    void options.onReorder(nextIds);
  }

  function handleKeydown(event: KeyboardEvent, id: string) {
    if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
      return;
    }
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') {
      return;
    }

    const ids = options.getIds();
    const fromIndex = ids.indexOf(id);
    if (fromIndex === -1) {
      return;
    }

    const delta = event.key === 'ArrowUp' ? -1 : 1;
    const toIndex = fromIndex + delta;
    event.preventDefault();
    if (toIndex < 0 || toIndex >= ids.length) {
      return;
    }

    const focusTarget = event.currentTarget as HTMLElement | null;
    const nextIds = [...ids];
    const [moved] = nextIds.splice(fromIndex, 1);
    nextIds.splice(toIndex, 0, moved);
    void Promise.resolve(options.onReorder(nextIds)).finally(() => {
      void tick().then(() => {
        focusTarget?.focus();
      });
    });
  }

  return {
    get draggedId() {
      return draggedId;
    },
    get dragOverId() {
      return dragOverId;
    },
    isDragging(id: string) {
      return draggedId === id;
    },
    isDropTarget(id: string) {
      return dragOverId === id && draggedId !== id;
    },
    reset,
    handlers(id: string): DragReorderHandlers {
      return {
        ondragstart: (event) => handleDragStart(event, id),
        ondragover: (event) => handleDragOver(event, id),
        ondrop: (event) => handleDrop(event, id),
        ondragend: reset,
      };
    },
    handleKeydown,
  };
}
