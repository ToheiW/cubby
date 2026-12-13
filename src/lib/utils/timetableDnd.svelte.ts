import type { TimetableItemKind, TimetableItemTarget, TimetablePlacementDestination } from '$lib/types';

export type TimetableDragPayload =
  | {
      source: 'library';
      itemKind: TimetableItemKind;
      itemId: string;
    }
  | {
      source: 'placed';
      placementId: string;
    };

export interface TimetableDndOptions {
  onDropLibrary: (
    itemKind: TimetableItemKind,
    itemId: string,
    destination: TimetablePlacementDestination,
    targetIndex?: number
  ) => void | Promise<unknown>;
  onMovePlaced: (
    placementId: string,
    destination: TimetablePlacementDestination,
    targetIndex?: number
  ) => void | Promise<unknown>;
}

const DRAG_MIME_TYPE = 'application/x-cubby-timetable-drag';

export function getTargetId(target: TimetableItemTarget): string {
  switch (target.itemKind) {
    case 'lesson':
      return target.lesson.id;
    case 'asset':
      return target.asset.id;
    case 'assetGroup':
      return target.group.id;
  }
}

export function slotZoneKey(weekRowId: string, weekday: number): string {
  return `slot:${weekRowId}:${weekday}`;
}

export const UNSCHEDULED_ZONE_KEY = 'unscheduled';

function serializePayload(payload: TimetableDragPayload): string {
  return JSON.stringify(payload);
}

function parsePayload(raw: string | undefined | null): TimetableDragPayload | null {
  if (!raw) {
    return null;
  }
  try {
    const parsed = JSON.parse(raw) as Partial<TimetableDragPayload>;
    if (
      parsed.source === 'library' &&
      typeof parsed.itemId === 'string' &&
      (parsed.itemKind === 'lesson' ||
        parsed.itemKind === 'asset' ||
        parsed.itemKind === 'assetGroup')
    ) {
      return {
        source: 'library',
        itemKind: parsed.itemKind,
        itemId: parsed.itemId,
      };
    }
    if (parsed.source === 'placed' && typeof parsed.placementId === 'string') {
      return {
        source: 'placed',
        placementId: parsed.placementId,
      };
    }
  } catch {
    return null;
  }
  return null;
}

export interface TimetableDndController {
  readonly activeDrag: TimetableDragPayload | null;
  readonly dragOverZone: string | null;
  readonly dragOverPlacementId: string | null;
  isDraggingPlacement: (placementId: string) => boolean;
  isZoneOver: (zoneKey: string) => boolean;
  isChipOver: (placementId: string) => boolean;
  startLibraryDrag: (event: DragEvent, itemKind: TimetableItemKind, itemId: string) => void;
  startPlacedDrag: (event: DragEvent, placementId: string) => void;
  handleZoneDragOver: (event: DragEvent, zoneKey: string) => void;
  handleZoneDragLeave: (event: DragEvent, zoneKey: string) => void;
  handleChipDragOver: (event: DragEvent, zoneKey: string, placementId: string) => void;
  handleDropOnZone: (event: DragEvent, destination: TimetablePlacementDestination) => void;
  handleDropOnChip: (
    event: DragEvent,
    destination: TimetablePlacementDestination,
    targetIndex: number,
    targetPlacementId: string
  ) => void;
  endDrag: () => void;
}

export function createTimetableDnd(options: TimetableDndOptions): TimetableDndController {
  let activeDrag = $state<TimetableDragPayload | null>(null);
  let dragOverZone = $state<string | null>(null);
  let dragOverPlacementId = $state<string | null>(null);

  function reset() {
    activeDrag = null;
    dragOverZone = null;
    dragOverPlacementId = null;
  }

  function writeDataTransfer(event: DragEvent, payload: TimetableDragPayload, effect: 'copy' | 'move') {
    if (!event.dataTransfer) {
      return;
    }
    event.dataTransfer.effectAllowed = effect;
    const encoded = serializePayload(payload);
    try {
      event.dataTransfer.setData(DRAG_MIME_TYPE, encoded);
      event.dataTransfer.setData('text/plain', encoded);
    } catch {
      // Ignore synthetic DragEvents with read-only dataTransfer
    }
  }

  function resolvePayload(event: DragEvent): TimetableDragPayload | null {
    if (activeDrag) {
      return activeDrag;
    }
    const raw =
      event.dataTransfer?.getData(DRAG_MIME_TYPE) || event.dataTransfer?.getData('text/plain');
    return parsePayload(raw);
  }

  function dispatchDrop(
    payload: TimetableDragPayload | null,
    destination: TimetablePlacementDestination,
    targetIndex?: number,
    targetPlacementId?: string
  ) {
    if (!payload) {
      return;
    }
    if (payload.source === 'library') {
      void options.onDropLibrary(payload.itemKind, payload.itemId, destination, targetIndex);
      return;
    }
    if (targetPlacementId && payload.placementId === targetPlacementId) {
      return;
    }
    void options.onMovePlaced(payload.placementId, destination, targetIndex);
  }

  return {
    get activeDrag() {
      return activeDrag;
    },
    get dragOverZone() {
      return dragOverZone;
    },
    get dragOverPlacementId() {
      return dragOverPlacementId;
    },
    isDraggingPlacement(placementId: string) {
      return activeDrag?.source === 'placed' && activeDrag.placementId === placementId;
    },
    isZoneOver(zoneKey: string) {
      return dragOverZone === zoneKey;
    },
    isChipOver(placementId: string) {
      return (
        dragOverPlacementId === placementId &&
        !(activeDrag?.source === 'placed' && activeDrag.placementId === placementId)
      );
    },
    startLibraryDrag(event: DragEvent, itemKind: TimetableItemKind, itemId: string) {
      const payload: TimetableDragPayload = { source: 'library', itemKind, itemId };
      activeDrag = payload;
      writeDataTransfer(event, payload, 'copy');
    },
    startPlacedDrag(event: DragEvent, placementId: string) {
      const payload: TimetableDragPayload = { source: 'placed', placementId };
      activeDrag = payload;
      writeDataTransfer(event, payload, 'move');
    },
    handleZoneDragOver(event: DragEvent, zoneKey: string) {
      event.preventDefault();
      if (event.dataTransfer) {
        event.dataTransfer.dropEffect = activeDrag?.source === 'library' ? 'copy' : 'move';
      }
      if (dragOverZone !== zoneKey) {
        dragOverZone = zoneKey;
      }
      if (dragOverPlacementId !== null) {
        dragOverPlacementId = null;
      }
    },
    handleZoneDragLeave(event: DragEvent, zoneKey: string) {
      const currentTarget = event.currentTarget as HTMLElement | null;
      const related = event.relatedTarget as Node | null;
      if (currentTarget && related && currentTarget.contains(related)) {
        return;
      }
      if (dragOverZone === zoneKey) {
        dragOverZone = null;
        dragOverPlacementId = null;
      }
    },
    handleChipDragOver(event: DragEvent, zoneKey: string, placementId: string) {
      event.preventDefault();
      event.stopPropagation();
      if (event.dataTransfer) {
        event.dataTransfer.dropEffect = activeDrag?.source === 'library' ? 'copy' : 'move';
      }
      if (dragOverZone !== zoneKey) {
        dragOverZone = zoneKey;
      }
      if (dragOverPlacementId !== placementId) {
        dragOverPlacementId = placementId;
      }
    },
    handleDropOnZone(event: DragEvent, destination: TimetablePlacementDestination) {
      event.preventDefault();
      const payload = resolvePayload(event);
      reset();
      dispatchDrop(payload, destination, undefined, undefined);
    },
    handleDropOnChip(
      event: DragEvent,
      destination: TimetablePlacementDestination,
      targetIndex: number,
      targetPlacementId: string
    ) {
      event.preventDefault();
      event.stopPropagation();
      const payload = resolvePayload(event);
      reset();
      dispatchDrop(payload, destination, targetIndex, targetPlacementId);
    },
    endDrag: reset,
  };
}
