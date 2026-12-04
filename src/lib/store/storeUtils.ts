export function formatError(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  if (typeof err === 'string') {
    return err;
  }
  return 'An unexpected error occurred.';
}

export function reorderByIds<T extends { id: string }>(
  items: readonly T[],
  orderedIds: readonly string[]
): T[] {
  const byId = new Map(items.map((item) => [item.id, item]));
  const next: T[] = [];
  for (const id of orderedIds) {
    const found = byId.get(id);
    if (found && !next.includes(found)) {
      next.push(found);
    }
  }
  for (const item of items) {
    if (!next.includes(item)) {
      next.push(item);
    }
  }
  return next;
}

export function structuralEqual(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) {
    return true;
  }
  if (typeof a !== typeof b || a === null || b === null || typeof a !== 'object') {
    return false;
  }
  if (Array.isArray(a)) {
    if (!Array.isArray(b) || a.length !== b.length) {
      return false;
    }
    for (let i = 0; i < a.length; i += 1) {
      if (!structuralEqual(a[i], b[i])) {
        return false;
      }
    }
    return true;
  }
  if (Array.isArray(b)) {
    return false;
  }
  const objA = a as Record<string, unknown>;
  const objB = b as Record<string, unknown>;
  const keysA = Object.keys(objA);
  const keysB = Object.keys(objB);
  if (keysA.length !== keysB.length) {
    return false;
  }
  for (let i = 0; i < keysA.length; i += 1) {
    const key = keysA[i];
    if (!Object.prototype.hasOwnProperty.call(objB, key)) {
      return false;
    }
    if (!structuralEqual(objA[key], objB[key])) {
      return false;
    }
  }
  return true;
}

/**
 * Reconciles a freshly deserialized list against the previous reactive list,
 * preserving existing object references for structurally unchanged items and
 * returning `prev` itself when the entire list is identical.
 *
 * This prevents full-grid Svelte re-renders and DOM listener churn when
 * `getVaultSnapshot` refreshes unchanged collections (e.g. on card click or window focus).
 */
export function reconcileListByKey<T>(
  prev: T[],
  next: T[],
  getKey: (item: T) => string
): T[] {
  if (prev.length === 0 && next.length === 0) {
    return prev;
  }

  const prevByKey = new Map<string, T>();
  for (let i = 0; i < prev.length; i += 1) {
    prevByKey.set(getKey(prev[i]), prev[i]);
  }

  let allIdenticalInOrder = prev.length === next.length;
  const reconciled = new Array<T>(next.length);

  for (let i = 0; i < next.length; i += 1) {
    const nextItem = next[i];
    const key = getKey(nextItem);
    const prevItem = prevByKey.get(key);
    if (prevItem !== undefined && structuralEqual(prevItem, nextItem)) {
      reconciled[i] = prevItem;
      if (allIdenticalInOrder && prev[i] !== prevItem) {
        allIdenticalInOrder = false;
      }
    } else {
      reconciled[i] = nextItem;
      allIdenticalInOrder = false;
    }
  }

  return allIdenticalInOrder ? prev : reconciled;
}
