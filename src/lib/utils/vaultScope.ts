import type { AssetFilterKind, NavSelection, Tag, Theme, VaultTab } from '$lib/types';
import { formatAssetFilterKindLabel } from '$lib/utils/assetDisplay';

export function getSectionHeading(
  navSelection: NavSelection,
  activeTheme: Theme | null
): string {
  if (navSelection.kind === 'all') {
    return 'All';
  }
  if (navSelection.kind === 'inbox') {
    return 'Inbox';
  }
  if (navSelection.kind === 'timetable') {
    return 'Timetable';
  }
  if (navSelection.kind === 'calendar') {
    return 'Calendar';
  }
  if (navSelection.kind === 'classroom') {
    return 'Classroom';
  }
  if (navSelection.kind === 'unassigned') {
    return 'No Theme';
  }
  return activeTheme?.name ?? 'Theme';
}

export function isLessonScopedFilter(
  navSelection: NavSelection,
  activeTag: Tag | null
): boolean {
  return navSelection.kind !== 'all' || activeTag !== null;
}

export function isAssetScopedFilter(
  navSelection: NavSelection,
  hasActiveAssetFilters: boolean
): boolean {
  return navSelection.kind !== 'all' || hasActiveAssetFilters;
}

export interface ActiveScopeLabelInput {
  activeTab: VaultTab;
  navSelection: NavSelection;
  activeTheme: Theme | null;
  activeTag: Tag | null;
  assetFilterTagIds: string[];
  assetFilterKind: AssetFilterKind | null;
  assetUnusedOnly: boolean;
  scopedAssetTags: Tag[];
  tags: Tag[];
}

export function getActiveScopeLabel(
  input: ActiveScopeLabelInput,
  tab: VaultTab = input.activeTab
): string {
  const sectionHeading = getSectionHeading(input.navSelection, input.activeTheme);
  if (tab === 'assets') {
    const parts: string[] = [];
    if (input.navSelection.kind !== 'all') {
      parts.push(sectionHeading);
    }
    for (const tagId of input.assetFilterTagIds) {
      const tag =
        input.scopedAssetTags.find((t) => t.id === tagId) ??
        input.tags.find((t) => t.id === tagId);
      if (tag) {
        parts.push(`#${tag.name}`);
      }
    }
    if (input.assetFilterKind) {
      parts.push(formatAssetFilterKindLabel(input.assetFilterKind, { otherLabel: 'Other' }));
    }
    if (input.assetUnusedOnly) {
      parts.push('Unused');
    }
    return parts.length > 0 ? parts.join(' · ') : sectionHeading;
  }

  if (input.navSelection.kind !== 'all' && input.activeTag) {
    return `${sectionHeading} · #${input.activeTag.name}`;
  }
  if (input.activeTag) {
    return `#${input.activeTag.name}`;
  }
  return sectionHeading;
}
