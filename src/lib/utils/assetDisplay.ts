import type { Asset, AssetFilterKind, AssetKind, Theme } from '$lib/types';

export const ASSET_KIND_FILTER_OPTIONS: ReadonlyArray<{ value: AssetKind | null; label: string }> =
  [
    { value: null, label: 'All' },
    { value: 'pdf', label: 'PDF' },
    { value: 'office', label: 'Office' },
    { value: 'image', label: 'Image' },
    { value: 'audio', label: 'Audio' },
    { value: 'text', label: 'Text' },
    { value: 'other', label: 'Other' },
  ];

export const ASSET_LIBRARY_KIND_FILTER_OPTIONS: ReadonlyArray<{
  value: AssetFilterKind | null;
  label: string;
}> = [
  { value: null, label: 'All' },
  { value: 'group', label: 'Groups' },
  { value: 'pdf', label: 'PDF' },
  { value: 'office', label: 'Office' },
  { value: 'image', label: 'Image' },
  { value: 'audio', label: 'Audio' },
  { value: 'text', label: 'Text' },
  { value: 'other', label: 'Other' },
];

export type OfficeFormat = 'word' | 'powerpoint' | 'excel';

export interface OfficeFormatMeta {
  format: OfficeFormat;
  badgeLabel: 'DOCX' | 'DOC' | 'PPTX' | 'PPT' | 'XLSX' | 'XLS';
  tileClasses: string;
  coverClasses: string;
  pillClasses: string;
}

const WORD_CLASSES = {
  tileClasses: 'bg-blue-50 text-blue-600 ring-blue-200/70',
  coverClasses: 'bg-blue-50 text-blue-600',
  pillClasses: 'bg-blue-50 text-blue-700 ring-1 ring-blue-200/80',
} as const;

const POWERPOINT_CLASSES = {
  tileClasses: 'bg-orange-50 text-orange-600 ring-orange-200/70',
  coverClasses: 'bg-orange-50 text-orange-600',
  pillClasses: 'bg-orange-50 text-orange-700 ring-1 ring-orange-200/80',
} as const;

const EXCEL_CLASSES = {
  tileClasses: 'bg-green-50 text-green-600 ring-green-200/70',
  coverClasses: 'bg-green-50 text-green-600',
  pillClasses: 'bg-green-50 text-green-700 ring-1 ring-green-200/80',
} as const;

const OFFICE_FORMAT_BY_EXT: Record<string, OfficeFormatMeta> = {
  docx: { format: 'word', badgeLabel: 'DOCX', ...WORD_CLASSES },
  doc: { format: 'word', badgeLabel: 'DOC', ...WORD_CLASSES },
  pptx: { format: 'powerpoint', badgeLabel: 'PPTX', ...POWERPOINT_CLASSES },
  ppt: { format: 'powerpoint', badgeLabel: 'PPT', ...POWERPOINT_CLASSES },
  xlsx: { format: 'excel', badgeLabel: 'XLSX', ...EXCEL_CLASSES },
  xls: { format: 'excel', badgeLabel: 'XLS', ...EXCEL_CLASSES },
};

const OFFICE_FORMAT_BY_MIME: Record<string, OfficeFormatMeta> = {
  'application/vnd.openxmlformats-officedocument.wordprocessingml.document': OFFICE_FORMAT_BY_EXT.docx,
  'application/msword': OFFICE_FORMAT_BY_EXT.doc,
  'application/vnd.openxmlformats-officedocument.presentationml.presentation': OFFICE_FORMAT_BY_EXT.pptx,
  'application/vnd.ms-powerpoint': OFFICE_FORMAT_BY_EXT.ppt,
  'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet': OFFICE_FORMAT_BY_EXT.xlsx,
  'application/vnd.ms-excel': OFFICE_FORMAT_BY_EXT.xls,
};

export function isVisualAssetKind(kind: AssetKind): boolean {
  return kind === 'image' || kind === 'pdf' || kind === 'office';
}

export interface AssetFormatInput {
  kind: AssetKind;
  filename?: string | null;
  mimeType?: string | null;
}

export function getOfficeFormatMeta(asset: AssetFormatInput): OfficeFormatMeta | null {
  if (asset.kind !== 'office') {
    return null;
  }
  const filename = asset.filename ?? '';
  const dotIdx = filename.lastIndexOf('.');
  if (dotIdx > 0 && dotIdx + 1 < filename.length) {
    const ext = filename.slice(dotIdx + 1).toLowerCase();
    const byExt = OFFICE_FORMAT_BY_EXT[ext];
    if (byExt) {
      return byExt;
    }
  }
  const mime = (asset.mimeType ?? '').toLowerCase();
  const byMime = OFFICE_FORMAT_BY_MIME[mime];
  if (byMime) {
    return byMime;
  }
  return OFFICE_FORMAT_BY_EXT.docx;
}

export interface FormatAssetKindLabelOptions {
  imageLabel?: string;
  textLabel?: string;
  otherLabel?: string;
}

export function notesExcerpt(markdown: string, maxLength = 120): string {
  const plain = markdown
    .replace(/[#*_`>[\]]+/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  if (plain.length <= maxLength) {
    return plain;
  }
  return `${plain.slice(0, Math.max(0, maxLength - 3))}…`;
}

export function getThemesForAsset(
  asset: Pick<Asset, 'themeIds'>,
  themeById: ReadonlyMap<string, Theme>
): Theme[] {
  return asset.themeIds
    .map((id) => themeById.get(id))
    .filter((theme): theme is Theme => theme !== undefined);
}

export function formatAssetKindLabel(
  kind: AssetKind,
  options: FormatAssetKindLabelOptions = {}
): string {
  const { imageLabel = 'Image', textLabel = 'Text', otherLabel = 'File' } = options;
  switch (kind) {
    case 'image':
      return imageLabel;
    case 'pdf':
      return 'PDF';
    case 'office':
      return 'Office';
    case 'audio':
      return 'Audio';
    case 'text':
      return textLabel;
    case 'other':
      return otherLabel;
  }
}

export function formatAssetBadgeLabel(
  asset: AssetFormatInput,
  options: FormatAssetKindLabelOptions = {}
): string {
  const officeMeta = getOfficeFormatMeta(asset);
  if (officeMeta) {
    return officeMeta.badgeLabel;
  }
  return formatAssetKindLabel(asset.kind, options);
}

export function formatAssetFilterKindLabel(
  kind: AssetFilterKind,
  options: FormatAssetKindLabelOptions = {}
): string {
  if (kind === 'group') {
    return 'Groups';
  }
  return formatAssetKindLabel(kind, options);
}
