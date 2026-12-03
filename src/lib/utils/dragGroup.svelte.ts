export type AssetDropTarget =
  | { kind: 'asset'; id: string }
  | { kind: 'group'; id: string };

export interface AssetDragPosition {
  x: number;
  y: number;
}

export interface AssetDragGroupingOptions {
  onDropAssetOntoGroup?: (assetId: string, groupId: string) => void | Promise<unknown>;
  onDropAssetOntoAsset?: (sourceAssetId: string, targetAssetId: string) => void | Promise<unknown>;
  dragThresholdPx?: number;
}

export interface StandaloneAssetDragHandlers {
  'data-asset-drop-kind': 'asset';
  'data-asset-drop-id': string;
  onpointerdown: (event: PointerEvent) => void;
  ondragstart: (event: DragEvent) => void;
}

export interface AssetGroupDropHandlers {
  'data-asset-drop-kind': 'group';
  'data-asset-drop-id': string;
}

export interface AssetDragGroupingController {
  readonly draggedAssetId: string | null;
  readonly draggedLabel: string | null;
  readonly dragPosition: AssetDragPosition | null;
  readonly dropTarget: AssetDropTarget | null;
  isDraggingAsset: (assetId: string) => boolean;
  isAssetDropTarget: (assetId: string) => boolean;
  isGroupDropTarget: (groupId: string) => boolean;
  reset: () => void;
  assetHandlers: (assetId: string, label?: string) => StandaloneAssetDragHandlers;
  groupHandlers: (groupId: string) => AssetGroupDropHandlers;
}

interface PendingDrag {
  assetId: string;
  label: string;
  pointerId: number;
  startX: number;
  startY: number;
}

const DEFAULT_DRAG_THRESHOLD_PX = 6;

function isFromNoDragControl(event: PointerEvent): boolean {
  const target = event.target;
  if (!(target instanceof Element)) {
    return false;
  }
  return Boolean(
    target.closest('[data-no-drag="true"], input[type="checkbox"], input, textarea, select, a')
  );
}

function extractDropTarget(el: Element | null): AssetDropTarget | null {
  const targetEl = el?.closest<HTMLElement>('[data-asset-drop-kind][data-asset-drop-id]');
  if (!targetEl) {
    return null;
  }
  const kind = targetEl.dataset.assetDropKind;
  const id = targetEl.dataset.assetDropId;
  if ((kind === 'asset' || kind === 'group') && id) {
    return { kind, id };
  }
  return null;
}

function resolveDropTarget(event: PointerEvent): AssetDropTarget | null {
  if (typeof document !== 'undefined') {
    if (typeof document.elementsFromPoint === 'function') {
      const elements = document.elementsFromPoint(event.clientX, event.clientY);
      for (const el of elements) {
        const found = extractDropTarget(el);
        if (found) {
          return found;
        }
      }
    } else if (typeof document.elementFromPoint === 'function') {
      const found = extractDropTarget(document.elementFromPoint(event.clientX, event.clientY));
      if (found) {
        return found;
      }
    }
  }
  if (event.target instanceof Element) {
    return extractDropTarget(event.target);
  }
  return null;
}

export function createAssetDragGrouping(
  options: AssetDragGroupingOptions
): AssetDragGroupingController {
  const dragThresholdPx = options.dragThresholdPx ?? DEFAULT_DRAG_THRESHOLD_PX;

  let draggedAssetId = $state<string | null>(null);
  let draggedLabel = $state<string | null>(null);
  let dragPosition = $state<AssetDragPosition | null>(null);
  let dropTarget = $state<AssetDropTarget | null>(null);

  let pending: PendingDrag | null = null;
  let previousUserSelect: string | null = null;

  function canDropOnTarget(
    sourceId: string | null,
    kind: AssetDropTarget['kind'],
    targetId: string
  ): boolean {
    if (!sourceId) {
      return false;
    }
    if (kind === 'asset') {
      return sourceId !== targetId && Boolean(options.onDropAssetOntoAsset);
    }
    return Boolean(options.onDropAssetOntoGroup);
  }

  function restoreUserSelect() {
    if (previousUserSelect !== null && typeof document !== 'undefined') {
      document.body.style.userSelect = previousUserSelect;
      previousUserSelect = null;
    }
  }

  function detachWindowListeners() {
    if (typeof window === 'undefined') {
      return;
    }
    window.removeEventListener('pointermove', handleWindowPointerMove);
    window.removeEventListener('pointerup', handleWindowPointerUp);
    window.removeEventListener('pointercancel', handleWindowPointerCancel);
    window.removeEventListener('keydown', handleWindowKeyDown);
    window.removeEventListener('blur', handleWindowBlur);
  }

  function suppressUpcomingClick() {
    if (typeof window === 'undefined') {
      return;
    }
    const onClick = (clickEvent: MouseEvent) => {
      clickEvent.preventDefault();
      clickEvent.stopPropagation();
    };
    window.addEventListener('click', onClick, { capture: true, once: true });
    setTimeout(() => {
      window.removeEventListener('click', onClick, { capture: true });
    }, 0);
  }

  function reset() {
    pending = null;
    draggedAssetId = null;
    draggedLabel = null;
    dragPosition = null;
    dropTarget = null;
    detachWindowListeners();
    restoreUserSelect();
  }

  function updateDropTargetFromEvent(event: PointerEvent, sourceId: string) {
    const resolved = resolveDropTarget(event);
    if (resolved && canDropOnTarget(sourceId, resolved.kind, resolved.id)) {
      if (dropTarget?.kind !== resolved.kind || dropTarget.id !== resolved.id) {
        dropTarget = resolved;
      }
    } else if (dropTarget !== null) {
      dropTarget = null;
    }
  }

  function handleWindowPointerMove(event: PointerEvent) {
    if (!pending || (event.pointerId ?? 0) !== pending.pointerId) {
      return;
    }

    if (!draggedAssetId) {
      const distance = Math.hypot(
        event.clientX - pending.startX,
        event.clientY - pending.startY
      );
      if (distance < dragThresholdPx) {
        return;
      }
      draggedAssetId = pending.assetId;
      draggedLabel = pending.label;
      if (typeof document !== 'undefined') {
        previousUserSelect = document.body.style.userSelect;
        document.body.style.userSelect = 'none';
      }
      if (typeof window !== 'undefined') {
        window.getSelection()?.removeAllRanges();
      }
    }

    dragPosition = { x: event.clientX, y: event.clientY };
    updateDropTargetFromEvent(event, draggedAssetId);
  }

  function handleWindowPointerUp(event: PointerEvent) {
    if (!pending || (event.pointerId ?? 0) !== pending.pointerId) {
      return;
    }

    const sourceId = draggedAssetId;
    if (!sourceId) {
      reset();
      return;
    }

    const resolved = resolveDropTarget(event);
    const finalTarget =
      resolved && canDropOnTarget(sourceId, resolved.kind, resolved.id) ? resolved : null;

    reset();
    suppressUpcomingClick();

    if (!finalTarget) {
      return;
    }
    if (finalTarget.kind === 'asset') {
      void options.onDropAssetOntoAsset?.(sourceId, finalTarget.id);
    } else {
      void options.onDropAssetOntoGroup?.(sourceId, finalTarget.id);
    }
  }

  function handleWindowPointerCancel(event: PointerEvent) {
    if (!pending || (event.pointerId ?? 0) !== pending.pointerId) {
      return;
    }
    if (draggedAssetId) {
      suppressUpcomingClick();
    }
    reset();
  }

  function handleWindowKeyDown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      reset();
    }
  }

  function handleWindowBlur() {
    reset();
  }

  function handleAssetPointerDown(event: PointerEvent, assetId: string, label: string) {
    if ((event.button ?? 0) !== 0 || event.isPrimary === false) {
      return;
    }
    if (isFromNoDragControl(event)) {
      return;
    }

    reset();
    pending = {
      assetId,
      label,
      pointerId: event.pointerId ?? 0,
      startX: event.clientX ?? 0,
      startY: event.clientY ?? 0,
    };

    if (typeof window !== 'undefined') {
      window.addEventListener('pointermove', handleWindowPointerMove);
      window.addEventListener('pointerup', handleWindowPointerUp);
      window.addEventListener('pointercancel', handleWindowPointerCancel);
      window.addEventListener('keydown', handleWindowKeyDown);
      window.addEventListener('blur', handleWindowBlur);
    }
  }

  $effect(() => {
    return () => {
      reset();
    };
  });

  return {
    get draggedAssetId() {
      return draggedAssetId;
    },
    get draggedLabel() {
      return draggedLabel;
    },
    get dragPosition() {
      return dragPosition;
    },
    get dropTarget() {
      return dropTarget;
    },
    isDraggingAsset(assetId: string) {
      return draggedAssetId === assetId;
    },
    isAssetDropTarget(assetId: string) {
      return (
        dropTarget?.kind === 'asset' &&
        dropTarget.id === assetId &&
        draggedAssetId !== null &&
        draggedAssetId !== assetId
      );
    },
    isGroupDropTarget(groupId: string) {
      return (
        dropTarget?.kind === 'group' &&
        dropTarget.id === groupId &&
        draggedAssetId !== null
      );
    },
    reset,
    assetHandlers(assetId: string, label = 'Asset'): StandaloneAssetDragHandlers {
      return {
        'data-asset-drop-kind': 'asset',
        'data-asset-drop-id': assetId,
        onpointerdown: (event) => handleAssetPointerDown(event, assetId, label),
        ondragstart: (event) => event.preventDefault(),
      };
    },
    groupHandlers(groupId: string): AssetGroupDropHandlers {
      return {
        'data-asset-drop-kind': 'group',
        'data-asset-drop-id': groupId,
      };
    },
  };
}
