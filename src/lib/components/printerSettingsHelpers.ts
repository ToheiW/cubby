import type { DriverDialect } from '$lib/types';

export const CUSTOM_QUEUE_SENTINEL = '__custom_queue__';
export const CUSTOM_AUTH_SENTINEL = '__custom_auth__';
export const C458_QUEUE = 'KONICA_MINOLTA_bizhub_C458';

export type FormMode = 'create' | 'edit' | null;

export interface PrinterDraft {
  name: string;
  cupsQueue: string;
  ippUri: string;
  macosPresetName: string;
  driverDialect: DriverDialect;
  isDefault: boolean;
  maxCopiesText: string;
  maxSheetsText: string;
}

export const EMPTY_DRAFT: PrinterDraft = {
  name: '',
  cupsQueue: '',
  ippUri: '',
  macosPresetName: '',
  driverDialect: 'genericCups',
  isDefault: false,
  maxCopiesText: '100',
  maxSheetsText: '500',
};

export function formatFriendlyQueueName(queue: string): string {
  return queue.replace(/_/g, ' ').replace(/\s+/g, ' ').trim();
}

export function isValidIppUri(value: string): boolean {
  const trimmed = value.trim();
  if (!trimmed || !/^(https?|ipps?):\/\/\S+$/i.test(trimmed)) {
    return false;
  }
  try {
    const parsed = new URL(trimmed);
    return (
      (parsed.protocol === 'http:' ||
        parsed.protocol === 'https:' ||
        parsed.protocol === 'ipp:' ||
        parsed.protocol === 'ipps:') &&
      Boolean(parsed.hostname)
    );
  } catch {
    return false;
  }
}

export function slugifyId(rawName: string, existingIds: Iterable<string>): string {
  const base = rawName
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 32);
  const prefix = base || 'printer';
  const existing = new Set(existingIds);
  if (!existing.has(prefix)) {
    return prefix;
  }
  let suffix = 2;
  while (existing.has(`${prefix}-${suffix}`)) {
    suffix += 1;
  }
  return `${prefix}-${suffix}`;
}
