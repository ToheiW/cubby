import type {
  PrepChecklistAssetItem,
  PrepChecklistDaySummary,
  PrepStepState,
  TimetableWeekPrepChecklist,
} from '$lib/types';
import { formatRemainingPrepCounts } from '$lib/utils/prepDisplay';
import { formatStepLabel, isStepDone } from '$lib/utils/timetablePrep.svelte';

const BUILTIN_STEP_ORDER: Record<string, number> = {
  print: 0,
  laminate: 1,
  cut: 2,
};

export interface VisibleDaySection {
  day: PrepChecklistDaySummary;
  items: PrepChecklistAssetItem[];
  onlyRepeatedFromEarlierDays: boolean;
  allDayAssetsRepeated: boolean;
}

export interface StepGroupSection {
  key: string;
  label: string;
  totalCount: number;
  remainingCount: number;
  items: Array<{ item: PrepChecklistAssetItem; step: PrepStepState }>;
}

export interface PrepStatusPill {
  label: string;
  isReady: boolean;
}

export function getEffectiveScope(
  scope: 'all' | 'unscheduled' | number,
  activeDays: PrepChecklistDaySummary[],
  unscheduledCount: number
): 'all' | 'unscheduled' | number {
  if (scope === 'unscheduled') {
    return unscheduledCount > 0 ? 'unscheduled' : 'all';
  }
  if (typeof scope === 'number') {
    return activeDays.some((day) => day.weekday === scope) ? scope : 'all';
  }
  return 'all';
}

export function getVisibleDays(
  effectiveScope: 'all' | 'unscheduled' | number,
  activeDays: PrepChecklistDaySummary[]
): PrepChecklistDaySummary[] {
  if (effectiveScope === 'unscheduled') {
    return [];
  }
  if (typeof effectiveScope === 'number') {
    return activeDays.filter((day) => day.weekday === effectiveScope);
  }
  return activeDays.filter((day) => day.assetIds.length > 0);
}

export function filterChecklistItems(
  assetIds: string[],
  assetsById: Map<string, PrepChecklistAssetItem>,
  statusFilter: 'remaining' | 'all',
  focusedAssetId: string | null,
  isItemInGraceState: (item: PrepChecklistAssetItem) => boolean
): PrepChecklistAssetItem[] {
  const result: PrepChecklistAssetItem[] = [];
  for (const id of assetIds) {
    const item = assetsById.get(id);
    if (!item) {
      continue;
    }
    if (
      statusFilter === 'all' ||
      !item.isReady ||
      focusedAssetId === item.assetId ||
      isItemInGraceState(item)
    ) {
      result.push(item);
    }
  }
  return result;
}

export function buildActiveDaysByAssetId(
  activeDays: PrepChecklistDaySummary[]
): Map<string, PrepChecklistDaySummary[]> {
  const map = new Map<string, PrepChecklistDaySummary[]>();
  for (const day of activeDays) {
    for (const id of day.assetIds) {
      let list = map.get(id);
      if (!list) {
        list = [];
        map.set(id, list);
      }
      list.push(day);
    }
  }
  return map;
}

export function getAlsoDayLabels(
  activeDaysByAssetId: Map<string, PrepChecklistDaySummary[]>,
  assetId: string,
  currentWeekday: number
): string[] {
  const days = activeDaysByAssetId.get(assetId);
  if (!days || days.length <= 1) {
    return [];
  }
  return days
    .filter((day) => day.weekday !== currentWeekday)
    .map((day) => day.dayName.slice(0, 3));
}

export function buildVisibleDaySections(params: {
  effectiveScope: 'all' | 'unscheduled' | number;
  visibleDays: PrepChecklistDaySummary[];
  assetsById: Map<string, PrepChecklistAssetItem>;
  statusFilter: 'remaining' | 'all';
  focusedAssetId: string | null;
  isItemInGraceState: (item: PrepChecklistAssetItem) => boolean;
}): VisibleDaySection[] {
  const {
    effectiveScope,
    visibleDays,
    assetsById,
    statusFilter,
    focusedAssetId,
    isItemInGraceState,
  } = params;

  if (typeof effectiveScope === 'number') {
    return visibleDays.map((day) => ({
      day,
      items: filterChecklistItems(
        day.assetIds,
        assetsById,
        statusFilter,
        focusedAssetId,
        isItemInGraceState
      ),
      onlyRepeatedFromEarlierDays: false,
      allDayAssetsRepeated: false,
    }));
  }

  const seenAssetIds = new Set<string>();
  const sections: VisibleDaySection[] = [];
  for (const day of visibleDays) {
    const filteredForDay = filterChecklistItems(
      day.assetIds,
      assetsById,
      statusFilter,
      focusedAssetId,
      isItemInGraceState
    );
    const dedupedItems: PrepChecklistAssetItem[] = [];
    let repeatedCount = 0;
    for (const item of filteredForDay) {
      if (seenAssetIds.has(item.assetId)) {
        repeatedCount += 1;
      } else {
        seenAssetIds.add(item.assetId);
        dedupedItems.push(item);
      }
    }
    const onlyRepeatedFromEarlierDays = dedupedItems.length === 0 && repeatedCount > 0;
    if (dedupedItems.length > 0 || onlyRepeatedFromEarlierDays) {
      sections.push({
        day,
        items: dedupedItems,
        onlyRepeatedFromEarlierDays,
        allDayAssetsRepeated: repeatedCount >= day.assetIds.length,
      });
    }
  }
  return sections;
}

export function buildScopedAssets(
  visibleDays: PrepChecklistDaySummary[],
  showUnscheduledSection: boolean,
  unscheduledAssetIds: string[],
  assetsById: Map<string, PrepChecklistAssetItem>
): PrepChecklistAssetItem[] {
  const seen = new Set<string>();
  const result: PrepChecklistAssetItem[] = [];
  const collect = (id: string) => {
    if (seen.has(id)) {
      return;
    }
    seen.add(id);
    const item = assetsById.get(id);
    if (item) {
      result.push(item);
    }
  };
  for (const day of visibleDays) {
    for (const id of day.assetIds) {
      collect(id);
    }
  }
  if (showUnscheduledSection) {
    for (const id of unscheduledAssetIds) {
      collect(id);
    }
  }
  return result;
}

export function buildVisibleStepGroups(params: {
  scopedAssets: PrepChecklistAssetItem[];
  statusFilter: 'remaining' | 'all';
  focusedAssetId: string | null;
  isStepInGraceState: (item: PrepChecklistAssetItem, step: PrepStepState) => boolean;
}): StepGroupSection[] {
  const { scopedAssets, statusFilter, focusedAssetId, isStepInGraceState } = params;
  const groupsByKey = new Map<string, StepGroupSection>();
  for (const item of scopedAssets) {
    for (const step of item.steps) {
      const key = step.step.toLocaleLowerCase();
      let group = groupsByKey.get(key);
      if (!group) {
        group = {
          key,
          label: formatStepLabel(step.step),
          totalCount: 0,
          remainingCount: 0,
          items: [],
        };
        groupsByKey.set(key, group);
      }
      group.totalCount += 1;
      const done = isStepDone(item, step);
      if (!done) {
        group.remainingCount += 1;
      }
      if (
        statusFilter === 'all' ||
        !done ||
        focusedAssetId === item.assetId ||
        isStepInGraceState(item, step)
      ) {
        group.items.push({ item, step });
      }
    }
  }
  return Array.from(groupsByKey.values())
    .filter((group) => group.items.length > 0)
    .sort((a, b) => {
      const rankA = BUILTIN_STEP_ORDER[a.key] ?? 3;
      const rankB = BUILTIN_STEP_ORDER[b.key] ?? 3;
      if (rankA !== rankB) {
        return rankA - rankB;
      }
      return a.label.localeCompare(b.label, undefined, { sensitivity: 'base' });
    });
}

export function buildVisibleStepLessItems(params: {
  scopedAssets: PrepChecklistAssetItem[];
  statusFilter: 'remaining' | 'all';
  focusedAssetId: string | null;
  isItemInGraceState: (item: PrepChecklistAssetItem) => boolean;
}): PrepChecklistAssetItem[] {
  const { scopedAssets, statusFilter, focusedAssetId, isItemInGraceState } = params;
  return scopedAssets.filter(
    (item) =>
      item.steps.length === 0 &&
      (statusFilter === 'all' || focusedAssetId === item.assetId || isItemInGraceState(item))
  );
}

export function countVisibleRecentlyDone(params: {
  statusFilter: 'remaining' | 'all';
  groupBy: 'day' | 'step';
  visibleStepGroups: StepGroupSection[];
  visibleStepLessItems: PrepChecklistAssetItem[];
  visibleDaySections: VisibleDaySection[];
  visibleUnscheduledItems: PrepChecklistAssetItem[];
  isItemInGraceState: (item: PrepChecklistAssetItem) => boolean;
  isStepInGraceState: (item: PrepChecklistAssetItem, step: PrepStepState) => boolean;
}): number {
  const {
    statusFilter,
    groupBy,
    visibleStepGroups,
    visibleStepLessItems,
    visibleDaySections,
    visibleUnscheduledItems,
    isItemInGraceState,
    isStepInGraceState,
  } = params;

  if (statusFilter !== 'remaining') {
    return 0;
  }
  const seen = new Set<string>();
  if (groupBy === 'step') {
    for (const group of visibleStepGroups) {
      for (const entry of group.items) {
        if (isStepInGraceState(entry.item, entry.step)) {
          seen.add(entry.item.assetId);
        }
      }
    }
    for (const item of visibleStepLessItems) {
      if (isItemInGraceState(item)) {
        seen.add(item.assetId);
      }
    }
    return seen.size;
  }
  for (const section of visibleDaySections) {
    for (const item of section.items) {
      if (isItemInGraceState(item)) {
        seen.add(item.assetId);
      }
    }
  }
  for (const item of visibleUnscheduledItems) {
    if (isItemInGraceState(item)) {
      seen.add(item.assetId);
    }
  }
  return seen.size;
}

export function formatWeekSummaryLabel(checklist: TimetableWeekPrepChecklist): string {
  if (checklist.totalAssets === 0) {
    return 'No printable Assets';
  }
  if (checklist.isWeekReady) {
    return 'Ready';
  }
  return (
    formatRemainingPrepCounts(
      checklist.remainingPrintCount,
      checklist.remainingOtherPrepCount
    ) || `${checklist.remainingTotalCount} to prep`
  );
}

export function formatUnscheduledPill(
  checklist: TimetableWeekPrepChecklist
): PrepStatusPill | null {
  if (checklist.totalUnscheduledAssets === 0) {
    return null;
  }
  if (checklist.remainingUnscheduledTotalCount === 0) {
    return { label: 'Ready', isReady: true };
  }
  const label =
    formatRemainingPrepCounts(
      checklist.remainingUnscheduledPrintCount,
      checklist.remainingUnscheduledOtherPrepCount
    ) || `${checklist.remainingUnscheduledTotalCount} to prep`;
  return { label, isReady: false };
}

export function formatDayScopeLabel(day: PrepChecklistDaySummary): string {
  if (day.totalAssets === 0) {
    return `${day.dayName} — No printable Assets`;
  }
  if (day.remainingTotalCount === 0) {
    return `${day.dayName} — Ready`;
  }
  const unit = day.remainingTotalCount === 1 ? 'Prep Step' : 'Prep Steps';
  return `${day.dayName} — ${day.remainingTotalCount} ${unit} remaining`;
}

export function formatUnscheduledScopeLabel(remainingUnscheduledTotalCount: number): string {
  if (remainingUnscheduledTotalCount === 0) {
    return 'Unscheduled Tray — Ready';
  }
  const unit = remainingUnscheduledTotalCount === 1 ? 'Prep Step' : 'Prep Steps';
  return `Unscheduled Tray — ${remainingUnscheduledTotalCount} ${unit} remaining`;
}

export function formatItemContextHint(
  item: PrepChecklistAssetItem,
  options?: { includeSingleDay?: boolean; suppressDays?: boolean }
): string | null {
  const sources = Array.from(
    new Set(
      item.placements
        .filter((ref) => ref.sourceKind !== 'asset')
        .map((ref) => ref.sourceTitle)
    )
  );
  const dayLabels = Array.from(
    new Set(
      item.placements
        .map((ref) => ref.dayName?.slice(0, 3) ?? null)
        .filter((label): label is string => Boolean(label))
    )
  );
  const hasUnscheduled = item.placements.some((ref) => ref.weekday == null);
  const parts: string[] = [];
  if (!options?.suppressDays) {
    if (options?.includeSingleDay) {
      if (dayLabels.length > 0) {
        const suffix = hasUnscheduled ? ', Unscheduled' : '';
        parts.push(`Used ${dayLabels.join(', ')}${suffix}`);
      } else if (hasUnscheduled) {
        parts.push('Unscheduled Tray');
      }
    } else if (dayLabels.length > 1) {
      parts.push(`Used ${dayLabels.join(', ')}`);
    }
  }
  if (sources.length > 0) {
    const shown = sources.slice(0, 2).join(', ');
    const extra = sources.length > 2 ? ` +${sources.length - 2}` : '';
    parts.push(`via ${shown}${extra}`);
  }
  return parts.length > 0 ? parts.join(' · ') : null;
}
