import type {
  BatchItemInput,
  PrepPrintState,
  PrintBatchSlotContext,
  PrintProfile,
  PrintSettings,
  PrintSettingsPatch,
  ResolvedPrintBatchItem,
  ScalingMode,
} from '$lib/types';
import {
  validateCopies,
  validatePageRange,
  type CopiesValidationResult,
  type PageRangeValidationResult,
} from '$lib/utils/printValidation';

export interface EditableBatchRow {
  assetId: string;
  title: string;
  filename: string | null;
  kind: ResolvedPrintBatchItem['kind'];
  filePath: string;
  estimatedPages: number;
  slotContexts: PrintBatchSlotContext[];
  prepPrintState: PrepPrintState;
  inAlreadyPreppedGroup: boolean;
  checked: boolean;
  printProfileId: string | null;
  settings: PrintSettings;
  copiesText: string;
  savedProfileId: string | null;
  savedSettings: PrintSettings;
  isSavingDefault: boolean;
  savedDefaultFeedback: boolean;
}

export interface SkippedDisplayItem {
  assetId: string;
  title: string;
  reason: string;
  fileExists: boolean;
  slotContexts: PrintBatchSlotContext[];
}

export type PrintExecutionPhase = 'idle' | 'preparing' | 'submitting' | 'done';

export const FOCUS_RING =
  'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/40 focus-visible:ring-offset-1';

export const LARGE_BATCH_SHEET_THRESHOLD = 50;

export const WEEKDAY_SHORT_LABELS: Record<number, string> = {
  1: 'Mon',
  2: 'Tue',
  3: 'Wed',
  4: 'Thu',
  5: 'Fri',
  6: 'Sat',
  7: 'Sun',
};

export function isAlreadyPreppedState(state: PrepPrintState): boolean {
  return (
    state === 'alreadyPrinted' || state === 'alreadyMade' || state === 'noPrintNeeded'
  );
}

export function getKnownMaxPages(row: EditableBatchRow): number | null {
  if (row.kind === 'office') {
    return null;
  }
  if (row.kind === 'pdf' && row.estimatedPages <= 1) {
    return null;
  }
  return Math.max(1, row.estimatedPages);
}

export function hasUnknownPageCount(row: EditableBatchRow): boolean {
  return row.kind === 'office';
}

export function getRowValidation(row: EditableBatchRow): {
  page: PageRangeValidationResult;
  copies: CopiesValidationResult;
  hasError: boolean;
} {
  const page = validatePageRange(
    row.settings.pageRange,
    getKnownMaxPages(row),
    Math.max(1, row.estimatedPages)
  );
  const copies = validateCopies(row.copiesText);
  return {
    page,
    copies,
    hasError: !page.valid || !copies.valid,
  };
}

export function estimateRowSheets(row: EditableBatchRow): number {
  const pageCheck = validatePageRange(
    row.settings.pageRange,
    getKnownMaxPages(row),
    Math.max(1, row.estimatedPages)
  );
  const pages = pageCheck.pages;
  const sheetsPerCopy =
    row.settings.duplexMode === 'oneSided' ? pages : Math.ceil(pages / 2);
  const copiesCheck = validateCopies(row.copiesText);
  const copies = copiesCheck.valid
    ? copiesCheck.copies
    : Math.max(1, Math.trunc(Number(row.settings.copies) || 1));
  return sheetsPerCopy * copies;
}

export function settingsEqual(a: PrintSettings, b: PrintSettings): boolean {
  return (
    a.paperSize === b.paperSize &&
    a.paperSource === b.paperSource &&
    a.copies === b.copies &&
    a.colorMode === b.colorMode &&
    a.duplexMode === b.duplexMode &&
    (a.pageRange ?? '').trim() === (b.pageRange ?? '').trim() &&
    a.scalingMode === b.scalingMode &&
    a.collate === b.collate
  );
}

export function isRowDirty(row: EditableBatchRow): boolean {
  return (
    row.printProfileId !== row.savedProfileId ||
    row.copiesText.trim() !== String(row.savedSettings.copies) ||
    !settingsEqual(row.settings, row.savedSettings)
  );
}

export function isProfileEdited(
  row: EditableBatchRow,
  printProfiles: PrintProfile[]
): boolean {
  if (!row.printProfileId) {
    return false;
  }
  const profile = printProfiles.find((p) => p.id === row.printProfileId);
  if (!profile) {
    return false;
  }
  return (
    row.settings.paperSize !== profile.paperSize ||
    row.settings.paperSource !== profile.paperSource ||
    row.settings.copies !== profile.copies ||
    row.copiesText.trim() !== String(profile.copies) ||
    row.settings.colorMode !== profile.colorMode ||
    row.settings.duplexMode !== profile.duplexMode ||
    row.settings.scalingMode !== profile.scalingMode ||
    (row.settings.pageRange ?? '').trim().length > 0
  );
}

export function defaultScalingForKind(kind: EditableBatchRow['kind']): ScalingMode {
  return kind === 'image' ? 'fitToPage' : 'actualSize';
}

export function computeOverridesPatch(
  row: EditableBatchRow,
  profile: PrintProfile | undefined
): PrintSettingsPatch | null {
  const base: PrintSettings = profile
    ? {
        paperSize: profile.paperSize,
        paperSource: profile.paperSource,
        copies: profile.copies,
        colorMode: profile.colorMode,
        duplexMode: profile.duplexMode,
        pageRange: null,
        scalingMode: profile.scalingMode,
        collate: true,
      }
    : {
        paperSize: 'a4',
        paperSource: 'auto',
        copies: 1,
        colorMode: 'color',
        duplexMode: 'oneSided',
        pageRange: null,
        scalingMode: defaultScalingForKind(row.kind),
        collate: true,
      };

  const patch: PrintSettingsPatch = {};
  if (row.settings.paperSize !== base.paperSize) {
    patch.paperSize = row.settings.paperSize;
  }
  if (row.settings.paperSource !== base.paperSource) {
    patch.paperSource = row.settings.paperSource;
  }
  if (row.settings.copies !== base.copies) {
    patch.copies = row.settings.copies;
  }
  if (row.settings.colorMode !== base.colorMode) {
    patch.colorMode = row.settings.colorMode;
  }
  if (row.settings.duplexMode !== base.duplexMode) {
    patch.duplexMode = row.settings.duplexMode;
  }
  const trimmedRange = (row.settings.pageRange ?? '').trim();
  if (trimmedRange) {
    patch.pageRange = trimmedRange;
  }
  if (row.settings.scalingMode !== base.scalingMode) {
    patch.scalingMode = row.settings.scalingMode;
  }
  if (row.settings.collate !== base.collate) {
    patch.collate = row.settings.collate;
  }
  return Object.keys(patch).length > 0 ? patch : null;
}

export function buildBatchItemInputs(targetRows: EditableBatchRow[]): BatchItemInput[] {
  return targetRows.map((row) => {
    const parsedCopies = validateCopies(row.copiesText);
    const copies = parsedCopies.valid
      ? parsedCopies.copies
      : Math.max(1, Math.min(999, Math.trunc(Number(row.settings.copies) || 1)));
    return {
      id: row.assetId,
      label: row.title,
      filePath: row.filePath,
      settings: {
        ...row.settings,
        copies,
        pageRange: row.settings.pageRange?.trim() ? row.settings.pageRange.trim() : null,
      },
    };
  });
}

export function isSafetyCapError(message: string): boolean {
  return /safety cap|safety limit|max(?:imum)?\s+(?:copies|sheets)|exceeds.*(?:limit|cap|maximum)/i.test(
    message
  );
}

export function getPrepPrintStateBadge(
  state: PrepPrintState
): { label: string; classes: string; icon: 'printed' | 'alreadyMade' | null; title: string } | null {
  switch (state) {
    case 'alreadyPrinted':
      return {
        label: 'Already printed',
        classes: 'bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200/80',
        icon: 'printed',
        title: 'Printed for this Timetable Week',
      };
    case 'alreadyMade':
      return {
        label: 'Already Made',
        classes: 'bg-sky-50 text-sky-800 ring-1 ring-sky-200/80',
        icon: 'alreadyMade',
        title: 'Physical copy kept ready in the classroom (Vault-wide)',
      };
    case 'noPrintNeeded':
      return {
        label: 'No print needed',
        classes: 'bg-slate-100 text-slate-600 ring-1 ring-slate-200/80',
        icon: null,
        title: 'Marked as no print needed',
      };
    case 'needsPrint':
    default:
      return null;
  }
}
