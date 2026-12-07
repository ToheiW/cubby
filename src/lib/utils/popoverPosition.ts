export interface PopoverRect {
  top: number;
  right: number;
  bottom: number;
  left: number;
  width: number;
  height: number;
}

export interface PopoverSize {
  width: number;
  height: number;
}

export interface PopoverViewport {
  width: number;
  height: number;
}

export interface ComputePopoverPositionOptions {
  preferUpward?: boolean;
  preferAlignRight?: boolean;
  gap?: number;
  margin?: number;
  minMaxHeight?: number;
}

export interface PopoverPositionResult {
  top: number;
  left: number;
  maxHeight: number;
  placement: 'bottom' | 'top';
}

const DEFAULT_GAP = 6;
const DEFAULT_MARGIN = 8;
const DEFAULT_MIN_MAX_HEIGHT = 180;

/**
 * Pure viewport-aware geometry calculation for fixed-positioned popovers anchored
 * to a trigger element. Automatically flips vertically when the preferred side
 * lacks room and the opposite side has more space, and clamps both axes inside
 * the viewport with a safe scrollable `maxHeight`.
 */
export function computePopoverPosition(
  anchorRect: PopoverRect,
  popoverSize: PopoverSize,
  viewport: PopoverViewport,
  options: ComputePopoverPositionOptions = {}
): PopoverPositionResult {
  const preferUpward = options.preferUpward ?? false;
  const preferAlignRight = options.preferAlignRight ?? false;
  const gap = options.gap ?? DEFAULT_GAP;
  const margin = options.margin ?? DEFAULT_MARGIN;
  const minMaxHeight = options.minMaxHeight ?? DEFAULT_MIN_MAX_HEIGHT;

  const popoverWidth = Math.max(0, popoverSize.width);
  const popoverHeight = Math.max(0, popoverSize.height);
  const viewportWidth = Math.max(0, viewport.width);
  const viewportHeight = Math.max(0, viewport.height);

  const spaceBelow = viewportHeight - anchorRect.bottom - gap - margin;
  const spaceAbove = anchorRect.top - gap - margin;

  let placement: 'bottom' | 'top';
  if (preferUpward) {
    if (spaceAbove >= popoverHeight || spaceAbove >= spaceBelow) {
      placement = 'top';
    } else {
      placement = 'bottom';
    }
  } else {
    if (spaceBelow >= popoverHeight || spaceBelow >= spaceAbove) {
      placement = 'bottom';
    } else {
      placement = 'top';
    }
  }

  const maxViewportHeight =
    viewportHeight > margin * 2 ? viewportHeight - margin * 2 : minMaxHeight;
  const effectiveMinMaxHeight = Math.min(minMaxHeight, maxViewportHeight);
  const maxTop = Math.max(margin, viewportHeight - margin - effectiveMinMaxHeight);

  let top: number;
  let maxHeight: number;

  if (placement === 'bottom') {
    const rawTop = anchorRect.bottom + gap;
    top = Math.max(margin, Math.min(rawTop, maxTop));
    const availableBelow = Math.max(0, viewportHeight - top - margin);
    maxHeight = Math.min(maxViewportHeight, Math.max(effectiveMinMaxHeight, availableBelow));
  } else {
    const availableAbove = Math.max(0, spaceAbove);
    maxHeight = Math.min(maxViewportHeight, Math.max(effectiveMinMaxHeight, availableAbove));
    const effectiveHeight = Math.min(popoverHeight, maxHeight);
    const rawTop = anchorRect.top - gap - effectiveHeight;
    top = Math.max(margin, Math.min(rawTop, maxTop));
  }

  const preferredLeft = preferAlignRight ? anchorRect.right - popoverWidth : anchorRect.left;
  const maxLeft = Math.max(margin, viewportWidth - popoverWidth - margin);
  const left = Math.max(margin, Math.min(preferredLeft, maxLeft));

  return {
    top,
    left,
    maxHeight,
    placement,
  };
}

export interface PortalPopoverOptions {
  /**
   * Matches `[data-popover-trigger="<triggerKey>"]` in the document when `anchor`
   * is not provided directly.
   */
  triggerKey?: string;
  /**
   * Optional direct anchor element reference.
   */
  anchor?: HTMLElement | null;
  preferUpward?: boolean;
  preferAlignRight?: boolean;
  gap?: number;
  margin?: number;
}

function escapeAttributeValue(value: string): string {
  if (typeof CSS !== 'undefined' && typeof CSS.escape === 'function') {
    return CSS.escape(value);
  }
  return value.replace(/["\\]/g, '\\$&');
}

function resolveAnchorElement(options: PortalPopoverOptions): HTMLElement | null {
  if (options.anchor && options.anchor.isConnected) {
    return options.anchor;
  }
  if (!options.triggerKey) {
    return null;
  }
  const active = document.activeElement;
  if (
    active instanceof HTMLElement &&
    active.getAttribute('data-popover-trigger') === options.triggerKey
  ) {
    return active;
  }
  const escaped = escapeAttributeValue(options.triggerKey);
  return document.querySelector<HTMLElement>(`[data-popover-trigger="${escaped}"]`);
}

/**
 * Svelte action that portals a popover element to `document.body` and keeps it
 * fixed-positioned relative to its trigger element with viewport collision
 * flipping and edge clamping.
 */
export function portalPopover(node: HTMLElement, initialOptions: PortalPopoverOptions = {}) {
  let options = initialOptions;
  let rafId: number | null = null;
  let resizeObserver: ResizeObserver | null = null;
  let observedAnchor: HTMLElement | null = null;

  if (node.parentNode !== document.body) {
    document.body.appendChild(node);
  }

  node.style.position = 'fixed';
  node.style.zIndex = '50';

  function updatePosition() {
    const anchorEl = resolveAnchorElement(options);
    if (!anchorEl) {
      return;
    }

    if (resizeObserver && observedAnchor !== anchorEl) {
      if (observedAnchor) {
        resizeObserver.unobserve(observedAnchor);
      }
      observedAnchor = anchorEl;
      resizeObserver.observe(anchorEl);
    }

    const anchorRect = anchorEl.getBoundingClientRect();
    const nodeRect = node.getBoundingClientRect();
    const width = nodeRect.width || node.offsetWidth;
    const height = Math.max(nodeRect.height || node.offsetHeight, node.scrollHeight);

    const pos = computePopoverPosition(
      anchorRect,
      { width, height },
      { width: window.innerWidth, height: window.innerHeight },
      {
        preferUpward: options.preferUpward,
        preferAlignRight: options.preferAlignRight,
        gap: options.gap,
        margin: options.margin,
      }
    );

    const nextTop = `${Math.round(pos.top)}px`;
    const nextLeft = `${Math.round(pos.left)}px`;
    const nextMaxHeight = `${Math.round(pos.maxHeight)}px`;

    if (node.style.top !== nextTop) {
      node.style.top = nextTop;
    }
    if (node.style.left !== nextLeft) {
      node.style.left = nextLeft;
    }
    if (node.style.maxHeight !== nextMaxHeight) {
      node.style.maxHeight = nextMaxHeight;
    }
    node.dataset.popoverPlacement = pos.placement;
  }

  function scheduleUpdate() {
    if (typeof requestAnimationFrame !== 'function') {
      updatePosition();
      return;
    }
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
    }
    rafId = requestAnimationFrame(() => {
      rafId = null;
      updatePosition();
    });
  }

  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(() => {
      scheduleUpdate();
    });
    resizeObserver.observe(node);
  }

  updatePosition();
  scheduleUpdate();

  window.addEventListener('resize', scheduleUpdate);
  window.addEventListener('scroll', scheduleUpdate, true);

  return {
    update(nextOptions: PortalPopoverOptions) {
      options = nextOptions;
      updatePosition();
    },
    destroy() {
      if (rafId !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      if (resizeObserver) {
        resizeObserver.disconnect();
        resizeObserver = null;
      }
      observedAnchor = null;
      window.removeEventListener('resize', scheduleUpdate);
      window.removeEventListener('scroll', scheduleUpdate, true);
      if (node.parentNode === document.body) {
        node.remove();
      }
    },
  };
}
