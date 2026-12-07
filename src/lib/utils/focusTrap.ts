export interface FocusTrapOptions {
  /**
   * When true, cycles Tab / Shift+Tab focus within the container (use for modals).
   * When false, moves initial focus in and restores focus on destroy without trapping Tab (use for popovers/menus).
   */
  trap?: boolean;
  /**
   * Whether to move focus into the container on mount. Defaults to true.
   */
  initialFocus?: boolean;
}

const activeTraps: HTMLElement[] = [];

function registerTrap(node: HTMLElement) {
  const existingIndex = activeTraps.indexOf(node);
  if (existingIndex !== -1) {
    activeTraps.splice(existingIndex, 1);
  }
  activeTraps.push(node);
}

function unregisterTrap(node: HTMLElement) {
  const index = activeTraps.indexOf(node);
  if (index !== -1) {
    activeTraps.splice(index, 1);
  }
}

function isTopmostTrap(node: HTMLElement): boolean {
  return activeTraps.length > 0 && activeTraps[activeTraps.length - 1] === node;
}

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'area[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

function getFocusableElements(container: HTMLElement): HTMLElement[] {
  const candidates = Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
  return candidates.filter((el) => {
    if (el.hasAttribute('disabled')) {
      return false;
    }
    if (el.getAttribute('aria-hidden') === 'true') {
      return false;
    }
    if (el.closest('[hidden], [aria-hidden="true"]')) {
      return false;
    }
    return true;
  });
}

/**
 * Svelte action for accessible modal and popover focus management.
 * - Remembers `document.activeElement` before mount.
 * - Moves focus into `node` on mount (preferring `[data-autofocus]`, then first focusable element, else `node` with `tabindex="-1"`).
 * - Optionally traps Tab / Shift+Tab cycling within `node`.
 * - Restores focus to the previous element on destroy if still connected.
 */
export function focusTrap(node: HTMLElement, initialOptions: FocusTrapOptions = {}) {
  let options = initialOptions;
  const previouslyFocused =
    document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const ownTriggerKey =
    previouslyFocused?.closest('[data-popover-trigger]')?.getAttribute('data-popover-trigger') ??
    null;
  let addedTabindex = false;
  let switchingToOtherPopoverTrigger = false;

  if (options.trap) {
    registerTrap(node);
  }

  if (options.initialFocus !== false) {
    const autoFocusEl = node.querySelector<HTMLElement>('[data-autofocus]');
    if (autoFocusEl && !autoFocusEl.hasAttribute('disabled')) {
      autoFocusEl.focus();
    } else if (!node.contains(document.activeElement)) {
      const focusables = getFocusableElements(node);
      if (focusables.length > 0) {
        focusables[0].focus();
      } else {
        if (!node.hasAttribute('tabindex')) {
          node.setAttribute('tabindex', '-1');
          addedTabindex = true;
        }
        node.focus();
      }
    }
  }

  function handlePointerDown(event: MouseEvent) {
    const target = event.target;
    if (!(target instanceof Node) || node.contains(target)) {
      switchingToOtherPopoverTrigger = false;
      return;
    }
    const element = target instanceof Element ? target : target.parentElement;
    const triggerEl = element?.closest('[data-popover-trigger]');
    const targetTriggerKey = triggerEl?.getAttribute('data-popover-trigger') ?? null;
    switchingToOtherPopoverTrigger =
      triggerEl !== null &&
      triggerEl !== undefined &&
      triggerEl !== previouslyFocused &&
      !(previouslyFocused && triggerEl.contains(previouslyFocused)) &&
      (ownTriggerKey === null || targetTriggerKey !== ownTriggerKey);
  }

  function handleKeydown(event: KeyboardEvent) {
    switchingToOtherPopoverTrigger = false;
    if (!options.trap || !isTopmostTrap(node) || event.key !== 'Tab') {
      return;
    }
    const focusables = getFocusableElements(node);
    if (focusables.length === 0) {
      event.preventDefault();
      if (!node.hasAttribute('tabindex')) {
        node.setAttribute('tabindex', '-1');
        addedTabindex = true;
      }
      node.focus();
      return;
    }

    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const active = document.activeElement;

    if (event.shiftKey) {
      if (active === first || !node.contains(active)) {
        event.preventDefault();
        last.focus();
      }
    } else {
      if (active === last || !node.contains(active)) {
        event.preventDefault();
        first.focus();
      }
    }
  }

  document.addEventListener('mousedown', handlePointerDown, true);
  document.addEventListener('keydown', handleKeydown);

  return {
    update(nextOptions: FocusTrapOptions = {}) {
      const wasTrapping = Boolean(options.trap);
      options = nextOptions;
      const isTrapping = Boolean(options.trap);
      if (!wasTrapping && isTrapping) {
        registerTrap(node);
      } else if (wasTrapping && !isTrapping) {
        unregisterTrap(node);
      }
    },
    destroy() {
      unregisterTrap(node);
      document.removeEventListener('mousedown', handlePointerDown, true);
      document.removeEventListener('keydown', handleKeydown);
      if (addedTabindex) {
        node.removeAttribute('tabindex');
      }
      if (
        !switchingToOtherPopoverTrigger &&
        previouslyFocused &&
        previouslyFocused.isConnected &&
        (document.activeElement === document.body ||
          document.activeElement === null ||
          node.contains(document.activeElement))
      ) {
        previouslyFocused.focus();
      }
    },
  };
}
