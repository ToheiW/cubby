import type {
  AssetKind,
  ColorMode,
  DuplexMode,
  PaperSize,
  PaperSource,
  PrintProfile,
  PrintSettingsPatch,
  ScalingMode,
} from '$lib/types';

export function isPrintableAssetKind(kind: AssetKind): boolean {
  return kind === 'pdf' || kind === 'image' || kind === 'office';
}

export const PAPER_SIZE_OPTIONS: Array<{ value: PaperSize; label: string }> = [
  { value: 'a4', label: 'A4' },
  { value: 'a3', label: 'A3' },
];

export const PAPER_SOURCE_OPTIONS: Array<{ value: PaperSource; label: string }> = [
  { value: 'auto', label: 'Auto tray' },
  { value: 'bypassTray', label: 'Bypass Tray (manual feed)' },
];

export const COLOR_MODE_OPTIONS: Array<{ value: ColorMode; label: string }> = [
  { value: 'color', label: 'Color' },
  { value: 'grayscale', label: 'Grayscale' },
];

export const DUPLEX_MODE_OPTIONS: Array<{ value: DuplexMode; label: string }> = [
  { value: 'oneSided', label: 'One-sided' },
  { value: 'twoSidedLongEdge', label: 'Two-sided (long edge · book)' },
  { value: 'twoSidedShortEdge', label: 'Two-sided (short edge · notepad)' },
];

export const SCALING_MODE_OPTIONS: Array<{ value: ScalingMode; label: string }> = [
  { value: 'actualSize', label: 'Actual size (100%)' },
  { value: 'fitToPage', label: 'Fit to page' },
];

export type PrintProfileSummaryInput = Pick<
  PrintProfile,
  'paperSize' | 'paperSource' | 'copies' | 'colorMode' | 'duplexMode' | 'scalingMode'
>;

export function formatPaperSize(value: PaperSize): string {
  return value === 'a3' ? 'A3' : 'A4';
}

export function formatPaperSource(value: PaperSource): string {
  return value === 'bypassTray' ? 'Bypass Tray' : 'Auto tray';
}

export function formatColorMode(value: ColorMode): string {
  return value === 'color' ? 'Color' : 'Grayscale';
}

export function formatDuplexMode(value: DuplexMode): string {
  switch (value) {
    case 'twoSidedLongEdge':
      return 'Two-sided (long edge)';
    case 'twoSidedShortEdge':
      return 'Two-sided (short edge)';
    default:
      return 'One-sided';
  }
}

export function formatScalingMode(value: ScalingMode): string {
  return value === 'fitToPage' ? 'Fit to page' : 'Actual size';
}

export function formatCopies(copies: number): string {
  return `${copies} ${copies === 1 ? 'copy' : 'copies'}`;
}

export function formatPrintProfileSummary(profile: PrintProfileSummaryInput): string {
  const parts = [
    formatPaperSize(profile.paperSize),
    formatCopies(profile.copies),
    formatColorMode(profile.colorMode),
    formatDuplexMode(profile.duplexMode),
    formatPaperSource(profile.paperSource),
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
