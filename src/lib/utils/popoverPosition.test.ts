import { afterEach, describe, expect, it } from 'vitest';
import {
  computePopoverPosition,
  portalPopover,
  type PopoverRect,
} from './popoverPosition';

function makeRect(left: number, top: number, width: number, height: number): PopoverRect {
  return {
    left,
    top,
    width,
    height,
    right: left + width,
    bottom: top + height,
  };
}

describe('computePopoverPosition', () => {
  const MIN_DESKTOP_VIEWPORT = { width: 960, height: 640 };

  it('opens downward below the anchor when space below is sufficient', () => {
    const anchor = makeRect(200, 120, 24, 24);
    const result = computePopoverPosition(
      anchor,
      { width: 288, height: 300 },
      MIN_DESKTOP_VIEWPORT
    );

    expect(result.placement).toBe('bottom');
    expect(result.top).toBe(150); // 144 + 6px gap
    expect(result.left).toBe(200);
    expect(result.top + result.maxHeight).toBeLessThanOrEqual(640 - 8);
  });

  it('flips upward on bottom-row triggers when space below is insufficient', () => {
    const bottomRowAnchor = makeRect(320, 560, 24, 24);
    const result = computePopoverPosition(
      bottomRowAnchor,
      { width: 288, height: 300 },
      MIN_DESKTOP_VIEWPORT
    );

    expect(result.placement).toBe('top');
    expect(result.top).toBe(560 - 6 - 300); // 254
    expect(result.top).toBeGreaterThanOrEqual(8);
    expect(result.top + 300).toBeLessThanOrEqual(bottomRowAnchor.top - 6);
  });

  it('flips downward when preferUpward is true but <= 1 row is visible near the top edge', () => {
    // Simulates + Add Row or Unscheduled Tray near top of viewport when <= 1 row is visible
    const nearTopAnchor = makeRect(40, 140, 96, 28);
    const result = computePopoverPosition(
      nearTopAnchor,
      { width: 256, height: 280 },
      MIN_DESKTOP_VIEWPORT,
      { preferUpward: true }
    );

    expect(result.placement).toBe('bottom');
    expect(result.top).toBe(140 + 28 + 6); // 174
    expect(result.top).toBeGreaterThanOrEqual(8);
    expect(result.top + result.maxHeight).toBeLessThanOrEqual(640 - 8);
  });

  it('clamps top to >= margin and prevents negative y when preferUpward stays upward on a tight viewport', () => {
    // Space above (216) > space below (150), but popover (340) exceeds space above
    const anchor = makeRect(120, 230, 80, 28);
    const result = computePopoverPosition(
      anchor,
      { width: 288, height: 340 },
      { width: 960, height: 420 },
      { preferUpward: true }
    );

    expect(result.placement).toBe('top');
    expect(result.top).toBe(8);
    expect(result.maxHeight).toBe(230 - 6 - 8); // 216
    expect(result.top + result.maxHeight).toBeLessThanOrEqual(anchor.top - 6);
  });

  it('clamps right-edge overflow on Thursday (second-to-last column) at 960x640', () => {
    // Thursday column on 5-day grid at 960px width: trigger near x = 790, alignRight = false
    const thursdayTrigger = makeRect(790, 180, 20, 20);
    const result = computePopoverPosition(
      thursdayTrigger,
      { width: 288, height: 320 },
      MIN_DESKTOP_VIEWPORT,
      { preferAlignRight: false }
    );

    expect(result.left).toBe(960 - 288 - 8); // 664
    expect(result.left + 288).toBeLessThanOrEqual(960 - 8);
  });

  it('keeps 2-day week last-column popovers inside both horizontal edges', () => {
    const lastColTrigger = makeRect(880, 160, 24, 24);
    const result = computePopoverPosition(
      lastColTrigger,
      { width: 288, height: 260 },
      MIN_DESKTOP_VIEWPORT,
      { preferAlignRight: true }
    );

    expect(result.left).toBe(880 + 24 - 288); // 616
    expect(result.left).toBeGreaterThanOrEqual(8);
    expect(result.left + 288).toBeLessThanOrEqual(960 - 8);
  });

  it('clamps left-edge overflow when preferAlignRight is true near the left viewport edge', () => {
    const leftEdgeTrigger = makeRect(20, 160, 24, 24);
    const result = computePopoverPosition(
      leftEdgeTrigger,
      { width: 288, height: 240 },
      MIN_DESKTOP_VIEWPORT,
      { preferAlignRight: true }
    );

    expect(result.left).toBe(8);
  });

  it('keeps tall popovers scrollable within 960x640 viewport bounds', () => {
    const midAnchor = makeRect(400, 310, 24, 24);
    const result = computePopoverPosition(
      midAnchor,
      { width: 288, height: 520 },
      MIN_DESKTOP_VIEWPORT
    );

    expect(result.top).toBeGreaterThanOrEqual(8);
    expect(result.maxHeight).toBeGreaterThanOrEqual(180);
    expect(result.top + result.maxHeight).toBeLessThanOrEqual(640 - 8);
  });
});

describe('portalPopover', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('portals the node to document.body, positions it relative to its trigger, and removes it on destroy', () => {
    const container = document.createElement('div');
    const trigger = document.createElement('button');
    trigger.setAttribute('data-popover-trigger', 'slot-picker:row-1:1');
    trigger.getBoundingClientRect = () =>
      ({
        left: 780,
        top: 560,
        right: 804,
        bottom: 584,
        width: 24,
        height: 24,
        x: 780,
        y: 560,
        toJSON: () => ({}),
      }) as DOMRect;
    container.appendChild(trigger);

    const popover = document.createElement('div');
    popover.getBoundingClientRect = () =>
      ({
        left: 0,
        top: 0,
        right: 288,
        bottom: 260,
        width: 288,
        height: 260,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      }) as DOMRect;
    container.appendChild(popover);
    document.body.appendChild(container);

    Object.defineProperty(window, 'innerWidth', { value: 960, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 640, configurable: true });

    const action = portalPopover(popover, { triggerKey: 'slot-picker:row-1:1' });

    expect(popover.parentNode).toBe(document.body);
    expect(popover.style.position).toBe('fixed');
    expect(popover.style.zIndex).toBe('50');
    expect(popover.dataset.popoverPlacement).toBe('top');
    expect(popover.style.top).toBe('294px'); // 560 - 6 - 260
    expect(popover.style.left).toBe('664px'); // 960 - 288 - 8

    action.destroy();
    expect(popover.parentNode).toBeNull();
  });
});
