import { describe, expect, it } from 'vitest';
import {
  hasOpenPickerDropdown,
  isInteractiveKeyTarget,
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
});
