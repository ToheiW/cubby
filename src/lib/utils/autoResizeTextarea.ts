export interface AutoResizeTextareaParams {
  value: string;
  resetKey?: string;
}

function findScrollableAncestor(node: HTMLElement): HTMLElement | null {
  let parent = node.parentElement;
  while (parent) {
    const style = window.getComputedStyle(parent);
    const overflowY = style.overflowY;
    if (
      (overflowY === 'auto' || overflowY === 'scroll') &&
      parent.scrollHeight > parent.clientHeight
    ) {
      return parent;
    }
    parent = parent.parentElement;
  }
  return null;
}

function measureContentHeight(node: HTMLTextAreaElement): number | null {
  const scrollParent = findScrollableAncestor(node);
  const savedScrollTop = scrollParent?.scrollTop ?? 0;
  const savedHeight = node.style.height;

  node.style.height = 'auto';
  const scrollHeight = node.scrollHeight;
  if (scrollHeight <= 0) {
    node.style.height = savedHeight;
    if (scrollParent) {
      scrollParent.scrollTop = savedScrollTop;
    }
    return null;
  }

  const style = window.getComputedStyle(node);
  const borderTop = parseFloat(style.borderTopWidth) || 0;
  const borderBottom = parseFloat(style.borderBottomWidth) || 0;
  const extra = style.boxSizing === 'border-box' ? borderTop + borderBottom : 0;
  const contentHeight = Math.ceil(scrollHeight + extra);

  node.style.height = savedHeight;
  if (scrollParent) {
    scrollParent.scrollTop = savedScrollTop;
  }
  return contentHeight;
}

/**
 * Svelte action that automatically expands a `<textarea>` to fit its content
 * (compatible with WKWebView/Safari where CSS `field-sizing: content` is unsupported)
 * while still honoring optional vertical manual resizing via `resize: vertical`.
 */
export function autoResizeTextarea(
  node: HTMLTextAreaElement,
  initialParams: AutoResizeTextareaParams
) {
  let currentResetKey = initialParams.resetKey;
  let lastAppliedHeight: number | null = null;
  let lastWidth: number | null = null;
  let minManualHeight: number | null = null;
  let lockedManualHeight: number | null = null;

  const syncHeight = () => {
    if (lockedManualHeight !== null) {
      return;
    }
    const contentHeight = measureContentHeight(node);
    if (contentHeight === null) {
      return;
    }
    const targetHeight =
      minManualHeight !== null ? Math.max(contentHeight, minManualHeight) : contentHeight;
    node.style.height = `${targetHeight}px`;
    const renderedHeight = node.offsetHeight;
    lastAppliedHeight = renderedHeight > 0 ? renderedHeight : targetHeight;
    if (node.offsetWidth > 0) {
      lastWidth = node.offsetWidth;
    }
  };

  const resetManualSizing = () => {
    minManualHeight = null;
    lockedManualHeight = null;
    lastAppliedHeight = null;
    node.style.height = '';
  };

  const handleInput = () => {
    syncHeight();
  };

  node.addEventListener('input', handleInput);

  let resizeObserver: ResizeObserver | null = null;
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(() => {
      const currentWidth = node.offsetWidth;
      const currentHeight = node.offsetHeight;
      if (currentWidth === 0 && currentHeight === 0) {
        return;
      }

      if (lastWidth !== null && Math.abs(currentWidth - lastWidth) > 1) {
        lastWidth = currentWidth;
        syncHeight();
        return;
      }

      if (lastAppliedHeight !== null && Math.abs(currentHeight - lastAppliedHeight) > 2) {
        // Height changed without a width change or our own sync -> user dragged resize handle.
        const contentHeight = measureContentHeight(node);
        node.style.height = `${currentHeight}px`;
        if (contentHeight !== null && currentHeight < contentHeight - 2) {
          lockedManualHeight = currentHeight;
          minManualHeight = null;
        } else {
          lockedManualHeight = null;
          minManualHeight = currentHeight;
        }
        lastAppliedHeight = currentHeight;
      }

      lastWidth = currentWidth;
    });
    resizeObserver.observe(node);
  }

  syncHeight();
  const rafId =
    typeof requestAnimationFrame === 'function' ? requestAnimationFrame(() => syncHeight()) : null;

  return {
    update(nextParams: AutoResizeTextareaParams) {
      if (nextParams.resetKey !== currentResetKey) {
        currentResetKey = nextParams.resetKey;
        resetManualSizing();
      }
      syncHeight();
    },
    destroy() {
      if (rafId !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(rafId);
      }
      node.removeEventListener('input', handleInput);
      resizeObserver?.disconnect();
    },
  };
}
