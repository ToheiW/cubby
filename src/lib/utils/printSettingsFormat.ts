import type {
  ColorMode,
  DuplexMode,
  PaperSize,
  PaperSource,
  PrintProfile,
  PrintSettings,
  PrintSettingsPatch,
  ScalingMode,
} from '$lib/types';

export const PAPER_SIZE_OPTIONS: Array<{ value: PaperSize; label: string }> = [
  { value: 'a4', label: 'A4' },
  { value: 'a3', label: 'A3' },
];

export const PAPER_SOURCE_OPTIONS: Array<{ value: PaperSource; label: string }> = [
  { value: 'auto', label: 'Auto' },
  { value: 'bypassTray', label: 'Bypass Tray' },
];

export const COLOR_MODE_OPTIONS: Array<{ value: ColorMode; label: string }> = [
  { value: 'grayscale', label: 'Grayscale' },
  { value: 'color', label: 'Color' },
];

export const DUPLEX_MODE_OPTIONS: Array<{ value: DuplexMode; label: string }> = [
  { value: 'oneSided', label: 'One-sided' },
  { value: 'twoSidedLongEdge', label: 'Two-sided (long edge)' },
  { value: 'twoSidedShortEdge', label: 'Two-sided (short edge)' },
];

export const SCALING_MODE_OPTIONS: Array<{ value: ScalingMode; label: string }> = [
  { value: 'actualSize', label: 'Actual size' },
  { value: 'fitToPage', label: 'Fit to page' },
];

export function formatPaperSize(value: PaperSize): string {
  return value === 'a3' ? 'A3' : 'A4';
}

export function formatPaperSource(value: PaperSource): string {
  return value === 'bypassTray' ? 'Bypass Tray' : 'Auto';
}

export function formatColorMode(value: ColorMode): string {
  return value === 'color' ? 'Color' : 'Grayscale';
}

export function formatDuplexMode(value: DuplexMode): string {
  switch (value) {
    case 'twoSidedLongEdge':
      return '2-sided (long)';
    case 'twoSidedShortEdge':
      return '2-sided (short)';
    default:
      return '1-sided';
  }
}

export function formatScalingMode(value: ScalingMode): string {
  return value === 'fitToPage' ? 'Fit to page' : 'Actual size';
}

export function formatPrintProfileSummary(profile: PrintProfile): string {
  const parts = [
    formatPaperSize(profile.paperSize),
    profile.paperSource === 'bypassTray' ? 'Bypass Tray' : 'Auto tray',
    `${profile.copies} ${profile.copies === 1 ? 'copy' : 'copies'}`,
    formatColorMode(profile.colorMode),
    formatDuplexMode(profile.duplexMode),
    formatScalingMode(profile.scalingMode),
  ];
  return parts.join(' · ');
}

export function hasAnyPrintOverride(overrides: PrintSettingsPatch | null | undefined): boolean {
  if (!overrides) {
    return false;
  }
  return (
    overrides.paperSize != null ||
    overrides.paperSource != null ||
    overrides.copies != null ||
    overrides.colorMode != null ||
    overrides.duplexMode != null ||
    overrides.scalingMode != null ||
    (overrides.pageRange != null && overrides.pageRange.trim().length > 0) ||
    overrides.collate != null
  );
}

export function resolveEffectiveValue<K extends keyof PrintSettings>(
  settings: PrintSettings,
  key: K,
  fallback: NonNullable<PrintSettings[K]>
): NonNullable<PrintSettings[K]> {
  const value = settings[key];
  return (value ?? fallback) as NonNullable<PrintSettings[K]>;
}
