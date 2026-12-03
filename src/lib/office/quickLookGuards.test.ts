import { describe, expect, it } from 'vitest';
import {
  hasOpenPickerDropdown,
  isInteractiveKeyTarget,
  shouldTriggerInboxQuickLookSpace,
  shouldTriggerInspectorQuickLookSpace,
} from './quickLookGuards';

function makeSpaceEvent(init: KeyboardEventInit = {}): KeyboardEvent {
  return new KeyboardEvent('keydown', { key: ' ', cancelable: true, ...init });
}

describe('quickLookGuards', () => {
  it('allows Space only on non-missing file-backed Assets outside interactive controls and open pickers', () => {
    const drawer = document.createElement('div');
    const body = document.createElement('div');
    drawer.appendChild(body);

    const event = makeSpaceEvent();
    Object.defineProperty(event, 'target', { value: body });

    expect(
      shouldTriggerInspectorQuickLookSpace(event, {
        asset: { kind: 'office', isMissing: false },
        deleteDialogOpen: false,
        drawerEl: drawer,
        activeElement: body,
      })
    ).toBe(true);

    // Null drawerEl should NOT falsely look like an open picker dropdown
    expect(hasOpenPickerDropdown(null)).toBe(false);
    expect(
      shouldTriggerInspectorQuickLookSpace(event, {
        asset: { kind: 'pdf', isMissing: false },
        deleteDialogOpen: false,
        drawerEl: null,
        activeElement: body,
      })
    ).toBe(true);
  });

  it('blocks Space for modifier keys, repeat, defaultPrevented, delete dialog, text/missing Assets, interactive elements, and open pickers', () => {
    const drawer = document.createElement('div');
    const button = document.createElement('button');
    const nestedSpan = document.createElement('span');
    button.appendChild(nestedSpan);
    drawer.appendChild(button);

    expect(isInteractiveKeyTarget(nestedSpan)).toBe(true);

    const baseCtx = {
      asset: { kind: 'office' as const, isMissing: false },
      deleteDialogOpen: false,
      drawerEl: drawer,
      activeElement: document.body,
    };

    expect(shouldTriggerInspectorQuickLookSpace(makeSpaceEvent({ metaKey: true }), baseCtx)).toBe(
      false
    );
    expect(shouldTriggerInspectorQuickLookSpace(makeSpaceEvent({ ctrlKey: true }), baseCtx)).toBe(
      false
    );
    expect(shouldTriggerInspectorQuickLookSpace(makeSpaceEvent({ altKey: true }), baseCtx)).toBe(
      false
    );
    expect(shouldTriggerInspectorQuickLookSpace(makeSpaceEvent({ repeat: true }), baseCtx)).toBe(
      false
    );

    const prevented = makeSpaceEvent();
    prevented.preventDefault();
    expect(shouldTriggerInspectorQuickLookSpace(prevented, baseCtx)).toBe(false);

    expect(
      shouldTriggerInspectorQuickLookSpace(makeSpaceEvent(), {
        ...baseCtx,
        deleteDialogOpen: true,
      })
    ).toBe(false);

    expect(
      shouldTriggerInspectorQuickLookSpace(makeSpaceEvent(), {
        ...baseCtx,
        asset: { kind: 'text', isMissing: false },
      })
    ).toBe(false);

    expect(
      shouldTriggerInspectorQuickLookSpace(makeSpaceEvent(), {
        ...baseCtx,
        asset: { kind: 'office', isMissing: true },
      })
    ).toBe(false);

    expect(
      shouldTriggerInspectorQuickLookSpace(makeSpaceEvent(), {
        ...baseCtx,
        activeElement: nestedSpan,
      })
    ).toBe(false);

    const menu = document.createElement('div');
    menu.setAttribute('role', 'menu');
    drawer.appendChild(menu);
    expect(hasOpenPickerDropdown(drawer)).toBe(true);
    expect(shouldTriggerInspectorQuickLookSpace(makeSpaceEvent(), baseCtx)).toBe(false);
  });

  it('guards Inbox Space shortcut against interactive inputs, buttons, open pickers, dialogs, and missing single preview', () => {
    const container = document.createElement('div');
    const stage = document.createElement('div');
    const searchInput = document.createElement('input');
    const textarea = document.createElement('textarea');
    const button = document.createElement('button');
    container.append(stage, searchInput, textarea, button);
    document.body.appendChild(container);

    try {
      const makeEventOn = (target: EventTarget, init: KeyboardEventInit = {}) => {
        const ev = makeSpaceEvent(init);
        Object.defineProperty(ev, 'target', { value: target });
        return ev;
      };

      // Allowed when single preview is active and focus is on non-interactive container
      expect(
        shouldTriggerInboxQuickLookSpace(makeEventOn(stage), {
          hasActivePreview: true,
          containerEl: container,
          activeElement: stage,
        })
      ).toBe(true);

      // Blocked when no single preview is active (empty Inbox or batch mode)
      expect(
        shouldTriggerInboxQuickLookSpace(makeEventOn(stage), {
          hasActivePreview: false,
          containerEl: container,
          activeElement: stage,
        })
      ).toBe(false);

      // Blocked inside inputs, textareas, buttons
      for (const el of [searchInput, textarea, button]) {
        expect(
          shouldTriggerInboxQuickLookSpace(makeEventOn(el), {
            hasActivePreview: true,
            containerEl: container,
            activeElement: el,
          })
        ).toBe(false);
      }

      // Blocked when a modal dialog is open anywhere in the document
      const dialog = document.createElement('div');
      dialog.setAttribute('role', 'dialog');
      dialog.setAttribute('aria-modal', 'true');
      document.body.appendChild(dialog);
      try {
        expect(
          shouldTriggerInboxQuickLookSpace(makeEventOn(stage), {
            hasActivePreview: true,
            containerEl: container,
            activeElement: stage,
          })
        ).toBe(false);
      } finally {
        dialog.remove();
      }
    } finally {
      container.remove();
    }
  });
});
