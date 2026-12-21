import type {
  LessonDetail,
  PrepChecklistAssetItem,
  Theme,
  TimetableItemTarget,
  TimetableWeekDay,
  TimetableWeekRow,
} from '$lib/types';
import { getThemeColorOption } from '$lib/types/themeCatalog';
import { formatTimeRange } from '$lib/utils/timetableDate';
import { isStepDone } from '$lib/utils/timetablePrep.svelte';

export interface DayPrepRow {
  item: PrepChecklistAssetItem;
  slotTime: string;
  parentTitle: string | null;
}

export interface DayPrepStats {
  totalAssets: number;
  totalSteps: number;
  doneSteps: number;
  remainingSteps: number;
  remainingPrint: number;
  isReady: boolean;
}

export interface DayPropEntry {
  label: string;
  occurrences: Array<{ time: string; lessonTitle: string }>;
}

export function getTargetTitle(target: TimetableItemTarget): string {
  switch (target.itemKind) {
    case 'lesson':
      return target.lesson.title;
    case 'asset':
      return target.asset.title || target.asset.filename || 'Asset';
    case 'assetGroup':
      return target.group.title;
  }
}

export function getTargetPrimaryTheme(
  themeIds: readonly string[],
  themesById: ReadonlyMap<string, Theme>
): Theme | null {
  for (const id of themeIds) {
    const found = themesById.get(id);
    if (found) return found;
  }
  return null;
}

export function getTargetThemeSwatch(
  themeIds: readonly string[],
  themesById: ReadonlyMap<string, Theme>
): string {
  const theme = getTargetPrimaryTheme(themeIds, themesById);
  return theme ? getThemeColorOption(theme.color).swatchClass : 'bg-slate-300';
}

export function getTargetThemeIds(target: TimetableItemTarget): string[] {
  switch (target.itemKind) {
    case 'lesson':
      return target.lesson.themeIds;
    case 'asset':
      return target.asset.themeIds;
    case 'assetGroup':
      return target.group.themeIds;
  }
}

export function getDayPrepRows(
  selectedDay: TimetableWeekDay | null,
  visibleRows: readonly TimetableWeekRow[],
  prepAssetsById: ReadonlyMap<string, PrepChecklistAssetItem>,
  lessonDetailsById: ReadonlyMap<string, LessonDetail>
): DayPrepRow[] {
  if (!selectedDay || selectedDay.isDayOff) {
    return [];
  }
  const seen = new Set<string>();
  const rows: DayPrepRow[] = [];

  const addAsset = (assetId: string, slotTime: string, parentTitle: string | null) => {
    if (seen.has(assetId)) return;
    const item = prepAssetsById.get(assetId);
    if (!item || item.prepNoPrepNeeded) return;
    if (!item.alreadyMade && item.steps.length === 0) return;
    seen.add(assetId);
    rows.push({ item, slotTime, parentTitle });
  };

  for (const row of visibleRows) {
    const slot = row.slots.find((s) => s.weekday === selectedDay.weekday);
    if (!slot) continue;
    const slotTime = slot.timeOverride || formatTimeRange(row.startTime, row.endTime);
    for (const placement of slot.items) {
      const target = placement.target;
      if (target.itemKind === 'asset') {
        addAsset(target.asset.id, slotTime, null);
      } else if (target.itemKind === 'assetGroup') {
        for (const asset of target.group.assets) {
          addAsset(asset.id, slotTime, target.group.title);
        }
      } else if (target.itemKind === 'lesson') {
        const detail = lessonDetailsById.get(target.lesson.id);
        if (detail) {
          for (const asset of detail.assets) {
            addAsset(asset.id, slotTime, target.lesson.title);
          }
          for (const group of detail.assetGroups) {
            for (const asset of group.assets) {
              addAsset(asset.id, slotTime, `${target.lesson.title} · ${group.title}`);
            }
          }
        }
      }
    }
  }
  return rows;
}

export function computeDayPrepStats(dayPrepRows: readonly DayPrepRow[]): DayPrepStats {
  let totalSteps = 0;
  let remainingSteps = 0;
  let remainingPrint = 0;
  for (const { item } of dayPrepRows) {
    if (item.alreadyMade) continue;
    for (const step of item.steps) {
      totalSteps += 1;
      if (!isStepDone(item, step)) {
        remainingSteps += 1;
        if (step.step.toLowerCase() === 'print') {
          remainingPrint += 1;
        }
      }
    }
  }
  return {
    totalAssets: dayPrepRows.length,
    totalSteps,
    doneSteps: totalSteps - remainingSteps,
    remainingSteps,
    remainingPrint,
    isReady: dayPrepRows.length > 0 && remainingSteps === 0,
  };
}

export function getDayProps(
  selectedDay: TimetableWeekDay | null,
  visibleRows: readonly TimetableWeekRow[],
  lessonDetailsById: ReadonlyMap<string, LessonDetail>
): DayPropEntry[] {
  if (!selectedDay || selectedDay.isDayOff) {
    return [];
  }
  const map = new Map<string, DayPropEntry>();
  for (const row of visibleRows) {
    const slot = row.slots.find((s) => s.weekday === selectedDay.weekday);
    if (!slot) continue;
    const slotTime = slot.timeOverride || row.startTime;
    for (const placement of slot.items) {
      if (placement.target.itemKind !== 'lesson') continue;
      const lesson = placement.target.lesson;
      const detail = lessonDetailsById.get(lesson.id);
      if (!detail) continue;
      for (const propItem of detail.props) {
        let entry = map.get(propItem.label);
        if (!entry) {
          entry = { label: propItem.label, occurrences: [] };
          map.set(propItem.label, entry);
        }
        if (
          !entry.occurrences.some(
            (occ) => occ.lessonTitle === lesson.title && occ.time === slotTime
          )
        ) {
          entry.occurrences.push({ time: slotTime, lessonTitle: lesson.title });
        }
      }
    }
  }
  return Array.from(map.values());
}
