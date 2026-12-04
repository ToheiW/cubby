export interface PopoverDismissOptions {
  onClose: () => void;
  /**
   * Optional identifier matched against `[data-popover-trigger]` on the clicked
   * element or its ancestor so clicking the popover's own trigger button toggles
   * it closed via `click` rather than closing on `mousedown` and re-opening on `click`.
   */
  triggerKey?: string;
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
    options.onClose();
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      options.onClose();
    }
  }

  document.addEventListener('mousedown', handlePointerDown);
  document.addEventListener('keydown', handleKeydown);

  return {
    update(nextOptions: PopoverDismissOptions) {
      options = nextOptions;
    },
    destroy() {
      document.removeEventListener('mousedown', handlePointerDown);
      document.removeEventListener('keydown', handleKeydown);
    },
  };
}
