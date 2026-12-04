export type ViewportVisibilityCallback = (isVisible: boolean) => void;

interface SharedObserverEntry {
  ctor: typeof IntersectionObserver;
  observer: IntersectionObserver;
  callbacks: Map<Element, ViewportVisibilityCallback>;
}

const sharedObservers = new Map<string, SharedObserverEntry>();

function getSharedObserver(rootMargin: string): SharedObserverEntry | null {
  if (typeof IntersectionObserver === 'undefined') {
    return null;
  }

  const existing = sharedObservers.get(rootMargin);
  if (existing && existing.ctor === IntersectionObserver) {
    return existing;
  }

  // If the global IntersectionObserver constructor changed (e.g., mocked in tests),
  // discard any stale observer instance.
  if (existing) {
    try {
      existing.observer.disconnect();
    } catch {
      // Ignore disconnect errors from torn-down environments
    }
    sharedObservers.delete(rootMargin);
  }

  const callbacks = new Map<Element, ViewportVisibilityCallback>();
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        const cb = callbacks.get(entry.target);
        if (cb) {
          cb(entry.isIntersecting);
        }
      }
    },
    { rootMargin }
  );

  const created: SharedObserverEntry = {
    ctor: IntersectionObserver,
    observer,
    callbacks,
  };
  sharedObservers.set(rootMargin, created);
  return created;
}

/**
 * Observes whether an element is within (or near, via `rootMargin`) the viewport
 * using a single shared `IntersectionObserver` per margin configuration.
 *
 * Falls back to immediate visibility when `IntersectionObserver` is unavailable
 * (such as jsdom unit tests without a mocked observer).
 */
export function observeViewport(
  element: Element,
  onChange: ViewportVisibilityCallback,
  rootMargin = '300px 0px'
): () => void {
  const shared = getSharedObserver(rootMargin);
  if (!shared) {
    onChange(true);
    return () => {};
  }

  shared.callbacks.set(element, onChange);
  shared.observer.observe(element);

  return () => {
    shared.callbacks.delete(element);
    try {
      shared.observer.unobserve(element);
    } catch {
      // Ignore unobserve errors if element/observer already detached
    }
  };
}
