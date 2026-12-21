import type {
  Asset,
  AssetReplacementPreflight,
  AssetReplacementSourceInput,
  ReplaceAssetFileResult,
} from '$lib/types';
import { formatDayHeaderDate } from '$lib/utils/timetableDate';

export function buildAssetFileCacheKey(
  asset: Pick<Asset, 'id' | 'relativePath' | 'sizeBytes' | 'mimeType' | 'kind'>,
  fileRevision = 0
): string {
  return `${asset.id}|${asset.relativePath ?? ''}|${asset.sizeBytes}|${asset.kind}|${asset.mimeType}|r${fileRevision}`;
}

export function shouldShowMultiLessonWarning(
  preflight: AssetReplacementPreflight,
  contextLessonId: string | null
): boolean {
  if (preflight.affectedLessons.length > 1) {
    return true;
  }
  if (contextLessonId !== null) {
    return preflight.affectedLessons.some((lesson) => lesson.lessonId !== contextLessonId);
  }
  return false;
}

export function shouldShowPrepResetOption(preflight: AssetReplacementPreflight): boolean {
  if (preflight.isIdenticalToCurrent) {
    return false;
  }
  return preflight.alreadyMade || preflight.completedPrepWeekStarts.length > 0;
}

export function formatPrepResetLabel(preflight: AssetReplacementPreflight): string {
  const hasAlreadyMade = preflight.alreadyMade;
  const completedCount = preflight.completedPrepWeekStarts.length;
  if (hasAlreadyMade && completedCount > 0) {
    return 'Clear Already Made & reset current/upcoming weeks’ Prep Steps';
  }
  if (hasAlreadyMade) {
    return 'Clear Already Made status';
  }
  if (completedCount === 1) {
    return 'Reset current/upcoming week’s completed Prep Steps';
  }
  return 'Reset current/upcoming weeks’ completed Prep Steps';
}

export function formatTimetableWeeksSummary(weekStarts: string[]): string {
  if (weekStarts.length === 0) {
    return '';
  }
  const formatted = weekStarts.slice(0, 3).map((iso) => `Week of ${formatDayHeaderDate(iso)}`);
  if (weekStarts.length > 3) {
    formatted.push(`+${weekStarts.length - 3} more`);
  }
  return formatted.join(', ');
}

export function formatReplacementSuccessToast(
  result: ReplaceAssetFileResult,
  source: AssetReplacementSourceInput
): { title: string; detail: string } {
  const assetTitle = result.asset.title || result.asset.filename || 'Asset';
  if (result.unchanged) {
    return {
      title: `No changes needed for “${assetTitle}”`,
      detail: 'The selected file is identical to the current Asset file.',
    };
  }

  const parts: string[] = [];
  if (result.asset.filename) {
    parts.push(`Now ${result.asset.filename}`);
  }
  if (source.kind === 'inboxRelativePath') {
    parts.push('Moved from Inbox');
  }
  if (result.clearedAlreadyMade && result.resetPrepWeekStarts.length > 0) {
    parts.push('Already Made & Prep Steps reset');
  } else if (result.clearedAlreadyMade) {
    parts.push('Already Made cleared');
  } else if (result.resetPrepWeekStarts.length > 0) {
    parts.push('Prep Steps reset');
  }
  if (result.previousFilename) {
    parts.push('Previous file moved to Trash');
  }

  return {
    title: `Replaced file for “${assetTitle}”`,
    detail: parts.join(' · '),
  };
}
