import type { Asset, AssetFilterKind, AssetKind, Theme } from '$lib/types';

export const ASSET_KIND_FILTER_OPTIONS: ReadonlyArray<{ value: AssetKind | null; label: string }> =
  [
    { value: null, label: 'All' },
    { value: 'pdf', label: 'PDF' },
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
  { value: 'image', label: 'Image' },
  { value: 'audio', label: 'Audio' },
  { value: 'text', label: 'Text' },
  { value: 'other', label: 'Other' },
];

export interface FormatAssetKindLabelOptions {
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
  const { textLabel = 'Text', otherLabel = 'File' } = options;
  switch (kind) {
    case 'image':
      return 'Image';
    case 'pdf':
      return 'PDF';
    case 'audio':
      return 'Audio';
    case 'text':
      return textLabel;
    case 'other':
      return otherLabel;
  }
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
