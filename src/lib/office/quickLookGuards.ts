import type { Asset } from '$lib/types';

const INTERACTIVE_SPACE_SELECTOR = [
  'input',
  'textarea',
  'select',
  'button',
  'a[href]',
  'audio',
  'video',
  'summary',
  '[contenteditable="true"]',
  '[contenteditable=""]',
  '[role="button"]',
  '[role="link"]',
  '[role="textbox"]',
  '[role="combobox"]',
  '[role="listbox"]',
  '[role="menu"]',
  '[role="menuitem"]',
  '[role="menuitemcheckbox"]',
  '[role="option"]',
].join(', ');

export function isInteractiveKeyTarget(node: EventTarget | null): boolean {
  if (!(node instanceof HTMLElement)) {
    return false;
  }
  if (node.isContentEditable) {
    return true;
  }
  return node.closest(INTERACTIVE_SPACE_SELECTOR) !== null;
}

export function hasOpenPickerDropdown(container: HTMLElement | null): boolean {
  return (
    container !== null &&
    container.querySelector('[aria-expanded="true"], [role="menu"], [role="listbox"]') !== null
  );
}

export interface InspectorQuickLookSpaceGuardContext {
  asset: Pick<Asset, 'kind' | 'isMissing'>;
  deleteDialogOpen: boolean;
  drawerEl: HTMLElement | null;
  activeElement?: EventTarget | null;
}

export function shouldTriggerInspectorQuickLookSpace(
  event: KeyboardEvent,
  context: InspectorQuickLookSpaceGuardContext
): boolean {
  if (
    context.deleteDialogOpen ||
    event.key !== ' ' ||
    event.metaKey ||
    event.ctrlKey ||
    event.altKey ||
    event.repeat ||
    event.defaultPrevented ||
    context.asset.kind === 'text' ||
    context.asset.isMissing
  ) {
    return false;
  }

  const activeElement =
    context.activeElement !== undefined
      ? context.activeElement
      : typeof document !== 'undefined'
        ? document.activeElement
        : null;

  return (
    !isInteractiveKeyTarget(event.target) &&
    !isInteractiveKeyTarget(activeElement) &&
    !hasOpenPickerDropdown(context.drawerEl)
  );
}

export interface InboxQuickLookSpaceGuardContext {
  hasActivePreview: boolean;
  containerEl: HTMLElement | null;
  activeElement?: EventTarget | null;
}

function hasOpenModalDialog(): boolean {
  return (
    typeof document !== 'undefined' &&
    document.querySelector('[role="dialog"][aria-modal="true"]') !== null
  );
}

export function shouldTriggerInboxQuickLookSpace(
  event: KeyboardEvent,
  context: InboxQuickLookSpaceGuardContext
): boolean {
  if (
    !context.hasActivePreview ||
    event.key !== ' ' ||
    event.metaKey ||
    event.ctrlKey ||
    event.altKey ||
    event.repeat ||
    event.defaultPrevented ||
    hasOpenModalDialog()
  ) {
    return false;
  }

  const activeElement =
    context.activeElement !== undefined
      ? context.activeElement
      : typeof document !== 'undefined'
        ? document.activeElement
        : null;

  return (
    !isInteractiveKeyTarget(event.target) &&
    !isInteractiveKeyTarget(activeElement) &&
    !hasOpenPickerDropdown(context.containerEl)
  );
}
