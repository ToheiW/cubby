import type { DriverDialect, PrinterConfig } from '$lib/types';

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

export type PendingDiscardAction =
  | { type: 'close' }
  | { type: 'delete'; printerId: string }
  | { type: 'edit'; printer: PrinterConfig }
  | null;

export type PrinterFormFocusTarget =
  | 'first'
  | 'scrollAndFirst'
  | 'scrollAndDiscardCancel'
  | 'discardCancel'
  | 'queue'
  | 'name'
  | 'ippUri'
  | 'auth'
  | 'maxCopies'
  | 'maxSheets';

export interface PrinterSettingsFocusHooks {
  captureFormTrigger?: () => void;
  captureDeleteTrigger?: () => void;
  focusForm?: (target: PrinterFormFocusTarget) => void | Promise<void>;
  focusDeleteConfirm?: (printerId: string) => void | Promise<void>;
  restoreFormTrigger?: () => void | Promise<void>;
  restoreDeleteTrigger?: () => void | Promise<void>;
  focusAddButton?: () => void | Promise<void>;
}

export interface ValidatedPrinterForm {
  trimmedName: string;
  trimmedQueue: string;
  trimmedIppUri: string | null;
  trimmedAuth: string | null;
  parsedMaxCopies: number;
  parsedMaxSheets: number;
}

export const C458_STARTER_IPP_URI = 'http://192.168.48.255:631/ipp';
export const C458_STARTER_NAME = 'KONICA MINOLTA bizhub C458';
export const INVALID_IPP_URI_MESSAGE =
  'Enter an address starting with http://, https://, ipp://, or ipps://.';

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
