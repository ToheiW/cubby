import type { DuplicateAssetMatch, IncomingDuplicateCheckItem } from '$lib/types';

export type DuplicateAction = 'reuse' | 'move_to_group' | 'import_copy' | 'skip';

export interface DuplicateLocationSummary {
  groupLabel: string | null;
  themeLabels: string[];
  tagLabels: string[];
  lessonLabels: string[];
  alreadyMade: boolean;
}

export interface DuplicateActionOption {
  value: DuplicateAction;
  label: string;
}

export interface DuplicateActionContext {
  lessonId?: string | null;
  groupId?: string | null;
  hasStandaloneMetadata?: boolean;
}

export function hasStandaloneMetadataToMerge(defaults?: {
  themeIds?: readonly string[];
  tagNames?: readonly string[];
}): boolean {
  return (defaults?.themeIds?.length ?? 0) > 0 || (defaults?.tagNames?.length ?? 0) > 0;
}

export function getPrimaryDuplicateMatch(
  matches: DuplicateAssetMatch[] | undefined
): DuplicateAssetMatch | null {
  if (!matches || matches.length === 0) {
    return null;
  }
  return matches[0] ?? null;
}

export function isGroupConflictForTarget(
  match: DuplicateAssetMatch,
  targetGroupId: string | null | undefined
): boolean {
  if (!targetGroupId || !match.groupId) {
    return false;
  }
  return match.groupId !== targetGroupId;
}

export function defaultDuplicateAction(
  match: DuplicateAssetMatch,
  options: DuplicateActionContext
): DuplicateAction {
  if (isGroupConflictForTarget(match, options.groupId)) {
    return 'skip';
  }
  if (!options.lessonId && !options.groupId && !options.hasStandaloneMetadata) {
    return 'skip';
  }
  return 'reuse';
}

export function getDuplicateActionOptions(
  match: DuplicateAssetMatch,
  options: DuplicateActionContext
): DuplicateActionOption[] {
  if (isGroupConflictForTarget(match, options.groupId)) {
    return [
      { value: 'skip', label: 'Keep in current group (Skip)' },
      { value: 'move_to_group', label: 'Move to this group' },
      { value: 'import_copy', label: 'Import copy anyway' },
    ];
  }
  if (!options.lessonId && !options.groupId && !options.hasStandaloneMetadata) {
    return [
      { value: 'skip', label: 'Skip (already in Vault)' },
      { value: 'import_copy', label: 'Import copy anyway' },
    ];
  }
  return [
    { value: 'reuse', label: 'Reuse existing' },
    { value: 'import_copy', label: 'Import copy anyway' },
    { value: 'skip', label: 'Skip' },
  ];
}

export function buildDuplicateLocationSummary(
  match: DuplicateAssetMatch,
  themesById: Map<string, string>
): DuplicateLocationSummary {
  const themeLabels = match.themeIds
    .map((id) => themesById.get(id) ?? id)
    .filter((name) => name.trim().length > 0);
  return {
    groupLabel: match.groupTitle ?? null,
    themeLabels,
    tagLabels: match.tagNames,
    lessonLabels: match.lessonTitles,
    alreadyMade: match.alreadyMade,
  };
}

export function buildInitialDuplicateDecisions(
  duplicateItems: IncomingDuplicateCheckItem[],
  options: DuplicateActionContext
): Record<string, DuplicateAction> {
  const decisions: Record<string, DuplicateAction> = {};
  for (const item of duplicateItems) {
    const primary = getPrimaryDuplicateMatch(item.matches);
    if (!primary) {
      continue;
    }
    decisions[item.sourcePath] = defaultDuplicateAction(primary, options);
  }
  return decisions;
}

export function summarizeDuplicateReviewPlan(
  nonDuplicateCount: number,
  duplicateItems: IncomingDuplicateCheckItem[],
  decisions: Record<string, DuplicateAction>
): {
  importCount: number;
  reuseCount: number;
  skipCount: number;
  redundantPaths: string[];
} {
  let importCount = nonDuplicateCount;
  let reuseCount = 0;
  let skipCount = 0;
  const redundantPaths: string[] = [];

  for (const item of duplicateItems) {
    const action = decisions[item.sourcePath] ?? 'skip';
    if (action === 'import_copy') {
      importCount += 1;
    } else if (action === 'reuse' || action === 'move_to_group') {
      reuseCount += 1;
      redundantPaths.push(item.sourcePath);
    } else {
      skipCount += 1;
      redundantPaths.push(item.sourcePath);
    }
  }

  return { importCount, reuseCount, skipCount, redundantPaths };
}
