import { afterEach, describe, expect, it, vi } from 'vitest';
import { autoResizeTextarea } from './autoResizeTextarea';

class FakeResizeObserver {
  static instances: FakeResizeObserver[] = [];
  callback: ResizeObserverCallback;
  disconnected = false;

  constructor(callback: ResizeObserverCallback) {
    this.callback = callback;
    FakeResizeObserver.instances.push(this);
  }

  observe() {}
  unobserve() {}
  disconnect() {
    this.disconnected = true;
  }

  trigger() {
    this.callback([], this as unknown as ResizeObserver);
  }
}

function createMeasuredTextarea(initialScrollHeight: number, initialWidth = 400) {
  const textarea = document.createElement('textarea');
  let scrollHeight = initialScrollHeight;
  let offsetWidth = initialWidth;
  let manualOffsetHeight: number | null = null;

  Object.defineProperty(textarea, 'scrollHeight', {
    configurable: true,
    get: () => scrollHeight,
  });
  Object.defineProperty(textarea, 'offsetWidth', {
    configurable: true,
    get: () => offsetWidth,
  });
  Object.defineProperty(textarea, 'offsetHeight', {
    configurable: true,
    get: () => {
      if (manualOffsetHeight !== null) return manualOffsetHeight;
      const parsed = parseFloat(textarea.style.height);
      return Number.isFinite(parsed) ? parsed : scrollHeight;
    },
  });

  document.body.appendChild(textarea);

  return {
    textarea,
    setScrollHeight(next: number) {
      scrollHeight = next;
    },
    setWidth(next: number) {
      offsetWidth = next;
    },
    setManualHeight(next: number | null) {
      manualOffsetHeight = next;
      if (next !== null) {
        textarea.style.height = `${next}px`;
      }
    },
  };
}

describe('autoResizeTextarea', () => {
  const originalResizeObserver = globalThis.ResizeObserver;

  afterEach(() => {
    FakeResizeObserver.instances = [];
    globalThis.ResizeObserver = originalResizeObserver;
    document.body.innerHTML = '';
  });

  it('expands automatically on mount, update, and input', () => {
    globalThis.ResizeObserver = FakeResizeObserver as unknown as typeof ResizeObserver;
    const { textarea, setScrollHeight } = createMeasuredTextarea(240);

    const action = autoResizeTextarea(textarea, { value: 'Initial long draft', resetKey: 'r1' });
    expect(textarea.style.height).toBe('240px');

    setScrollHeight(360);
    action.update({ value: 'Even longer draft', resetKey: 'r1' });
    expect(textarea.style.height).toBe('360px');

    setScrollHeight(420);
    textarea.dispatchEvent(new Event('input'));
    expect(textarea.style.height).toBe('420px');

    action.destroy();
    expect(FakeResizeObserver.instances[0].disconnected).toBe(true);
  });

  it('respects manual resize taller and still expands when content exceeds it', () => {
    globalThis.ResizeObserver = FakeResizeObserver as unknown as typeof ResizeObserver;
    const { textarea, setScrollHeight, setManualHeight } = createMeasuredTextarea(180);

    const action = autoResizeTextarea(textarea, { value: 'Short draft', resetKey: 'r1' });
    expect(textarea.style.height).toBe('180px');

    // User manually drags handle taller to 320px
    setManualHeight(320);
    FakeResizeObserver.instances[0].trigger();
    setManualHeight(null);

    // Content grows slightly to 220px -> keeps 320px manual floor
    setScrollHeight(220);
    action.update({ value: 'Medium draft', resetKey: 'r1' });
    expect(textarea.style.height).toBe('320px');

    // Content grows past 320px to 410px -> auto-expands to fit
    setScrollHeight(410);
    action.update({ value: 'Very long draft', resetKey: 'r1' });
    expect(textarea.style.height).toBe('410px');

    action.destroy();
  });

  it('respects manual resize shorter until resetKey changes', () => {
    globalThis.ResizeObserver = FakeResizeObserver as unknown as typeof ResizeObserver;
    const { textarea, setScrollHeight, setManualHeight } = createMeasuredTextarea(400);

    const action = autoResizeTextarea(textarea, { value: 'Long draft', resetKey: 'r1' });
    expect(textarea.style.height).toBe('400px');

    // User manually drags handle shorter to 150px
    setManualHeight(150);
    FakeResizeObserver.instances[0].trigger();

    // Typing does not snap back to 400px
    setScrollHeight(430);
    action.update({ value: 'Long draft + more', resetKey: 'r1' });
    expect(textarea.style.height).toBe('150px');

    // Switching reports (resetKey changes) restores auto-fit
    setManualHeight(null);
    setScrollHeight(260);
    action.update({ value: 'Next student draft', resetKey: 'r2' });
    expect(textarea.style.height).toBe('260px');

    action.destroy();
  });

  it('re-measures when container width changes', () => {
    globalThis.ResizeObserver = FakeResizeObserver as unknown as typeof ResizeObserver;
    const { textarea, setScrollHeight, setWidth } = createMeasuredTextarea(200, 500);
    const rafSpy = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(() => 1);

    const action = autoResizeTextarea(textarea, { value: 'Wrapped text', resetKey: 'r1' });
    expect(textarea.style.height).toBe('200px');

    setWidth(320);
    setScrollHeight(310);
    FakeResizeObserver.instances[0].trigger();
    expect(textarea.style.height).toBe('310px');

    action.destroy();
    rafSpy.mockRestore();
  });
});
