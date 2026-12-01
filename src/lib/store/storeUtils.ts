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
