export type PopoverDismissReason = 'outside' | 'escape';

export interface PopoverDismissOptions {
  onClose: (reason: PopoverDismissReason) => void;
  /**
   * Optional identifier matched against `[data-popover-trigger]` on the clicked
   * element or its ancestor so clicking the popover's own trigger button toggles
   * it closed via `click` rather than closing on `mousedown` and re-opening on `click`.
   */
  triggerKey?: string;
  /**
   * When true, stops Escape propagation so enclosing modals or drawers remain open
   * when dismissing this popover.
   */
  stopEscapePropagation?: boolean;
  /**
   * Optional predicate evaluated on `Escape` before closing. When it returns `true`,
   * the popover stays open.
   */
  shouldIgnoreEscape?: (event: KeyboardEvent) => boolean;
}

/**
 * Svelte action that dismisses a popover on outside `mousedown` or `Escape`.
 */
export function popoverDismiss(node: HTMLElement, initialOptions: PopoverDismissOptions) {
  let options = initialOptions;

  function handlePointerDown(event: MouseEvent) {
    const target = event.target;
    if (!(target instanceof Node)) {
      return;
    }
    if (node.contains(target)) {
      return;
    }
    if (options.triggerKey) {
      const element = target instanceof Element ? target : target.parentElement;
      const triggerEl = element?.closest('[data-popover-trigger]');
      if (triggerEl?.getAttribute('data-popover-trigger') === options.triggerKey) {
        return;
      }
    }
    options.onClose('outside');
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      if (options.shouldIgnoreEscape?.(event)) {
        return;
      }
      event.preventDefault();
      if (options.stopEscapePropagation) {
        event.stopPropagation();
      }
      options.onClose('escape');
    }
  }

  document.addEventListener('mousedown', handlePointerDown);
  window.addEventListener('keydown', handleKeydown, true);

  return {
    update(nextOptions: PopoverDismissOptions) {
      options = nextOptions;
    },
    destroy() {
      document.removeEventListener('mousedown', handlePointerDown);
      window.removeEventListener('keydown', handleKeydown, true);
    },
  };
}
