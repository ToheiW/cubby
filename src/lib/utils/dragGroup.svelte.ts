const ASSET_DRAG_MIME = 'application/x-lesson-vault-asset-id';

export type AssetDropTarget =
  | { kind: 'asset'; id: string }
  | { kind: 'group'; id: string };

export interface AssetDragGroupingOptions {
  onDropAssetOntoGroup?: (assetId: string, groupId: string) => void | Promise<unknown>;
  onDropAssetOntoAsset?: (sourceAssetId: string, targetAssetId: string) => void | Promise<unknown>;
}

export interface StandaloneAssetDragHandlers {
  ondragstart: (event: DragEvent) => void;
  ondragover: (event: DragEvent) => void;
  ondragleave: (event: DragEvent) => void;
  ondrop: (event: DragEvent) => void;
  ondragend: () => void;
}

export interface AssetGroupDropHandlers {
  ondragover: (event: DragEvent) => void;
  ondragleave: (event: DragEvent) => void;
  ondrop: (event: DragEvent) => void;
}

export interface AssetDragGroupingController {
  readonly draggedAssetId: string | null;
  readonly dropTarget: AssetDropTarget | null;
  isDraggingAsset: (assetId: string) => boolean;
  isAssetDropTarget: (assetId: string) => boolean;
  isGroupDropTarget: (groupId: string) => boolean;
  reset: () => void;
  assetHandlers: (assetId: string) => StandaloneAssetDragHandlers;
  groupHandlers: (groupId: string) => AssetGroupDropHandlers;
}

function isFromNoDragControl(event: DragEvent): boolean {
  const target = event.target;
  if (!(target instanceof Element)) {
    return false;
  }
  return Boolean(target.closest('[data-no-drag="true"], input[type="checkbox"]'));
}

function isLeavingCurrentTarget(event: DragEvent): boolean {
  const currentTarget = event.currentTarget;
  const relatedTarget = event.relatedTarget;
  if (
    currentTarget instanceof Node &&
    relatedTarget instanceof Node &&
    currentTarget.contains(relatedTarget)
  ) {
    return false;
  }
  return true;
}

export function createAssetDragGrouping(
  options: AssetDragGroupingOptions
): AssetDragGroupingController {
  let draggedAssetId = $state<string | null>(null);
  let dropTarget = $state<AssetDropTarget | null>(null);

  function reset() {
    draggedAssetId = null;
    dropTarget = null;
  }

  function getDraggedAssetId(event: DragEvent): string | null {
    if (draggedAssetId) {
      return draggedAssetId;
    }
    const fromTransfer = event.dataTransfer?.getData(ASSET_DRAG_MIME)?.trim();
    return fromTransfer ? fromTransfer : null;
  }

  function handleAssetDragStart(event: DragEvent, assetId: string) {
    if (isFromNoDragControl(event)) {
      event.preventDefault();
      reset();
      return;
    }
    draggedAssetId = assetId;
    dropTarget = null;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData(ASSET_DRAG_MIME, assetId);
    }
  }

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

  function handleTargetDragOver(
    event: DragEvent,
    kind: AssetDropTarget['kind'],
    targetId: string
  ) {
    const sourceId = getDraggedAssetId(event);
    if (!canDropOnTarget(sourceId, kind, targetId)) {
      if (dropTarget?.kind === kind && dropTarget.id === targetId) {
        dropTarget = null;
      }
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    if (dropTarget?.kind !== kind || dropTarget.id !== targetId) {
      dropTarget = { kind, id: targetId };
    }
  }

  function handleTargetDragLeave(
    event: DragEvent,
    kind: AssetDropTarget['kind'],
    targetId: string
  ) {
    if (!isLeavingCurrentTarget(event)) {
      return;
    }
    if (dropTarget?.kind === kind && dropTarget.id === targetId) {
      dropTarget = null;
    }
  }

  function handleTargetDrop(
    event: DragEvent,
    kind: AssetDropTarget['kind'],
    targetId: string
  ) {
    const sourceId = getDraggedAssetId(event);
    reset();

    if (!sourceId || !canDropOnTarget(sourceId, kind, targetId)) {
      return;
    }
    event.preventDefault();
    if (kind === 'asset') {
      void options.onDropAssetOntoAsset?.(sourceId, targetId);
    } else {
      void options.onDropAssetOntoGroup?.(sourceId, targetId);
    }
  }

  return {
    get draggedAssetId() {
      return draggedAssetId;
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
    assetHandlers(assetId: string): StandaloneAssetDragHandlers {
      return {
        ondragstart: (event) => handleAssetDragStart(event, assetId),
        ondragover: (event) => handleTargetDragOver(event, 'asset', assetId),
        ondragleave: (event) => handleTargetDragLeave(event, 'asset', assetId),
        ondrop: (event) => handleTargetDrop(event, 'asset', assetId),
        ondragend: reset,
      };
    },
    groupHandlers(groupId: string): AssetGroupDropHandlers {
      return {
        ondragover: (event) => handleTargetDragOver(event, 'group', groupId),
        ondragleave: (event) => handleTargetDragLeave(event, 'group', groupId),
        ondrop: (event) => handleTargetDrop(event, 'group', groupId),
      };
    },
  };
}
