import { describe, expect, it, vi } from 'vitest';
import { createDragReorder } from './dragReorder.svelte';

function makeDragEvent(initialData?: string): {
  event: DragEvent;
  preventDefault: ReturnType<typeof vi.fn>;
  dataTransfer: {
    effectAllowed: string;
    dropEffect: string;
    setData: ReturnType<typeof vi.fn>;
    getData: ReturnType<typeof vi.fn>;
  };
} {
  let stored = initialData ?? '';
  const preventDefault = vi.fn();
  const dataTransfer = {
    effectAllowed: '',
    dropEffect: '',
    setData: vi.fn((_type: string, value: string) => {
      stored = value;
    }),
    getData: vi.fn(() => stored),
  };
  return {
    event: { preventDefault, dataTransfer } as unknown as DragEvent,
    preventDefault,
    dataTransfer,
  };
}

describe('createDragReorder', () => {
  it('reorders items across indices, tracks dragging/drop-target predicates, and clears state on drop', () => {
    let ids = ['a', 'b', 'c'];
    const onReorder = vi.fn((nextIds: string[]) => {
      ids = nextIds;
    });

    const drag = createDragReorder({
      getIds: () => ids,
      onReorder,
    });

    const start = makeDragEvent();
    drag.handlers('c').ondragstart(start.event);
    expect(drag.draggedId).toBe('c');
    expect(drag.isDragging('c')).toBe(true);
    expect(drag.isDragging('a')).toBe(false);
    expect(start.dataTransfer.effectAllowed).toBe('move');
    expect(start.dataTransfer.setData).toHaveBeenCalledWith('text/plain', 'c');

    const over = makeDragEvent();
    drag.handlers('a').ondragover(over.event);
    expect(over.preventDefault).toHaveBeenCalled();
    expect(over.dataTransfer.dropEffect).toBe('move');
    expect(drag.dragOverId).toBe('a');
    expect(drag.isDropTarget('a')).toBe(true);
    expect(drag.isDropTarget('c')).toBe(false);

    // Dragging over the dragged item itself does not mark it as a drop target
    drag.handlers('c').ondragover(makeDragEvent().event);
    expect(drag.isDropTarget('c')).toBe(false);

    const drop = makeDragEvent();
    drag.handlers('a').ondrop(drop.event);
    expect(drop.preventDefault).toHaveBeenCalled();
    expect(onReorder).toHaveBeenCalledTimes(1);
    expect(onReorder).toHaveBeenCalledWith(['c', 'a', 'b']);
    expect(drag.draggedId).toBeNull();
    expect(drag.dragOverId).toBeNull();

    // Forward reorder (first item moved to last)
    drag.handlers('c').ondragstart(makeDragEvent().event);
    drag.handlers('b').ondrop(makeDragEvent().event);
    expect(onReorder).toHaveBeenLastCalledWith(['a', 'b', 'c']);
  });

  it('falls back to dataTransfer text/plain when internal draggedId is null', () => {
    const onReorder = vi.fn();
    const drag = createDragReorder({
      getIds: () => ['x', 'y', 'z'],
      onReorder,
    });

    const drop = makeDragEvent('x');
    drag.handlers('z').ondrop(drop.event);

    expect(drop.dataTransfer.getData).toHaveBeenCalledWith('text/plain');
    expect(onReorder).toHaveBeenCalledTimes(1);
    expect(onReorder).toHaveBeenCalledWith(['y', 'z', 'x']);
  });

  it('ignores self-drops, missing source IDs, and unknown source or target IDs', () => {
    const onReorder = vi.fn();
    const drag = createDragReorder({
      getIds: () => ['a', 'b'],
      onReorder,
    });

    // Self-drop
    drag.handlers('a').ondragstart(makeDragEvent().event);
    drag.handlers('a').ondrop(makeDragEvent().event);
    expect(onReorder).not.toHaveBeenCalled();
    expect(drag.draggedId).toBeNull();

    // Missing source ID
    drag.handlers('b').ondrop(makeDragEvent('').event);
    expect(onReorder).not.toHaveBeenCalled();

    // Unknown source ID
    drag.handlers('b').ondrop(makeDragEvent('unknown').event);
    expect(onReorder).not.toHaveBeenCalled();

    // Unknown target ID
    drag.handlers('a').ondragstart(makeDragEvent().event);
    drag.handlers('unknown').ondrop(makeDragEvent().event);
    expect(onReorder).not.toHaveBeenCalled();
    expect(drag.draggedId).toBeNull();
  });

  it('clears active drag state on ondragend and reset()', () => {
    const drag = createDragReorder({
      getIds: () => ['a', 'b'],
      onReorder: vi.fn(),
    });

    drag.handlers('a').ondragstart(makeDragEvent().event);
    drag.handlers('b').ondragover(makeDragEvent().event);
    expect(drag.isDragging('a')).toBe(true);
    expect(drag.isDropTarget('b')).toBe(true);

    drag.handlers('a').ondragend();
    expect(drag.draggedId).toBeNull();
    expect(drag.dragOverId).toBeNull();

    drag.handlers('a').ondragstart(makeDragEvent().event);
    drag.handlers('b').ondragover(makeDragEvent().event);
    drag.reset();
    expect(drag.draggedId).toBeNull();
    expect(drag.dragOverId).toBeNull();
  });
});
