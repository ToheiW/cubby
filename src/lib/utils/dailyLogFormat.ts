import type { CoverageRadarWindow, Observation, UnsortedNoteSource } from '$lib/types';

export interface ObservationDateGroup {
  isoDate: string;
  label: string;
  observations: Observation[];
}

export function getLocalTodayIsoDate(now: Date = new Date()): string {
  const year = now.getFullYear();
  const month = String(now.getMonth() + 1).padStart(2, '0');
  const day = String(now.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

export function getLocalTimeHHMM(now: Date = new Date()): string {
  const hours = String(now.getHours()).padStart(2, '0');
  const minutes = String(now.getMinutes()).padStart(2, '0');
  return `${hours}:${minutes}`;
}

function formatLocalTzOffset(date: Date): string {
  const offsetMinutes = -date.getTimezoneOffset();
  const sign = offsetMinutes >= 0 ? '+' : '-';
  const abs = Math.abs(offsetMinutes);
  const hh = String(Math.floor(abs / 60)).padStart(2, '0');
  const mm = String(abs % 60).padStart(2, '0');
  return `${sign}${hh}:${mm}`;
}

function isUtcTimestamp(value: string): boolean {
  return /T\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|\+00:00)$/i.test(value.trim());
}

/**
 * Combines a `YYYY-MM-DD` date and optional `HH:MM` time into a canonical RFC 3339
 * timestamp (preserving the local calendar date in `substr(observed_at, 1, 10)`)
 * or a canonical `YYYY-MM-DD` date string when time is empty.
 * When `timeStr` is provided without `dateStr`, defaults the date to local today.
 */
export function buildObservedAtValue(dateStr: string, timeStr: string): string | null {
  const trimmedTime = timeStr.trim();
  const trimmedDate = dateStr.trim() || (trimmedTime ? getLocalTodayIsoDate() : '');
  if (!trimmedDate) {
    return null;
  }
  if (!trimmedTime) {
    return trimmedDate;
  }
  const normalizedTime = /^\d{2}:\d{2}$/.test(trimmedTime) ? `${trimmedTime}:00` : trimmedTime;
  const tzOffset = formatLocalTzOffset(new Date());
  return `${trimmedDate}T${normalizedTime}${tzOffset}`;
}

export function extractIsoDate(observedAt: string): string {
  const trimmed = observedAt.trim();
  if (isUtcTimestamp(trimmed)) {
    const parsed = new Date(trimmed);
    if (!Number.isNaN(parsed.getTime())) {
      return getLocalTodayIsoDate(parsed);
    }
  }
  return trimmed.slice(0, 10);
}

export function splitObservedAtForEditor(observedAt: string): { date: string; time: string } {
  const trimmed = observedAt.trim();
  if (isUtcTimestamp(trimmed)) {
    const parsed = new Date(trimmed);
    if (!Number.isNaN(parsed.getTime())) {
      return {
        date: getLocalTodayIsoDate(parsed),
        time: getLocalTimeHHMM(parsed),
      };
    }
  }
  const date = trimmed.slice(0, 10);
  const timeMatch = trimmed.match(/T(\d{2}:\d{2})/);
  return {
    date,
    time: timeMatch ? timeMatch[1] : '',
  };
}

export function formatObservationTime(observedAt: string): string {
  const trimmed = observedAt.trim();
  let hours: number;
  let minutes: string;
  if (isUtcTimestamp(trimmed)) {
    const parsed = new Date(trimmed);
    if (Number.isNaN(parsed.getTime())) {
      return '';
    }
    hours = parsed.getHours();
    minutes = String(parsed.getMinutes()).padStart(2, '0');
  } else {
    const timeMatch = trimmed.match(/T(\d{2}):(\d{2})/);
    if (!timeMatch) {
      return '';
    }
    hours = Number(timeMatch[1]);
    minutes = timeMatch[2];
    if (Number.isNaN(hours)) {
      return '';
    }
  }
  const suffix = hours >= 12 ? 'PM' : 'AM';
  const hour12 = hours % 12 === 0 ? 12 : hours % 12;
  return `${hour12}:${minutes} ${suffix}`;
}

export function formatDateGroupHeading(isoDate: string, todayIso: string = getLocalTodayIsoDate()): string {
  const [y, m, d] = isoDate.split('-').map(Number);
  if (!y || !m || !d) {
    return isoDate;
  }
  const date = new Date(y, m - 1, d);
  const [ty, tm, td] = todayIso.split('-').map(Number);
  const todayDate = new Date(ty, tm - 1, td);
  const diffDays = Math.round((todayDate.getTime() - date.getTime()) / (24 * 60 * 60 * 1000));

  const shortFormatted = date.toLocaleDateString('en-US', {
    weekday: 'short',
    month: 'short',
    day: 'numeric',
    year: y === ty ? undefined : 'numeric',
  });

  if (diffDays === 0) {
    return `Today · ${shortFormatted}`;
  }
  if (diffDays === 1) {
    return `Yesterday · ${shortFormatted}`;
  }
  return shortFormatted;
}

export function groupObservationsByDate(
  observations: readonly Observation[],
  todayIso: string = getLocalTodayIsoDate()
): ObservationDateGroup[] {
  const groups: ObservationDateGroup[] = [];
  const byDate = new Map<string, ObservationDateGroup>();

  for (const obs of observations) {
    const isoDate = extractIsoDate(obs.observedAt);
    let group = byDate.get(isoDate);
    if (!group) {
      group = {
        isoDate,
        label: formatDateGroupHeading(isoDate, todayIso),
        observations: [],
      };
      byDate.set(isoDate, group);
      groups.push(group);
    }
    group.observations.push(obs);
  }

  return groups;
}

export function formatRadarWindowLabel(window: CoverageRadarWindow): string {
  switch (window) {
    case 'since_last_report':
      return 'Since last report';
    case 'last_30_days':
      return 'Last 30 days';
    case 'last_14_days':
      return 'Last 14 days';
  }
}

export function formatShortWindowRange(startIso: string, endIso: string): string {
  const fmt = (iso: string) => {
    const [y, m, d] = iso.split('-').map(Number);
    if (!y || !m || !d) return iso;
    return new Date(y, m - 1, d).toLocaleDateString('en-US', {
      month: 'short',
      day: 'numeric',
    });
  };
  return `${fmt(startIso)} – ${fmt(endIso)}`;
}

export function formatUnsortedSourceLabel(source: UnsortedNoteSource): string {
  switch (source) {
    case 'quick_capture':
      return 'Quick Capture';
    case 'manual_paste':
      return 'Pasted Note';
    case 'mcp':
      return 'MCP / Assistant';
  }
}

export function formatUnsortedTimestamp(
  capturedAt: string,
  todayIso: string = getLocalTodayIsoDate()
): string {
  const isoDate = extractIsoDate(capturedAt);
  const timeLabel = formatObservationTime(capturedAt);
  const [y, m, d] = isoDate.split('-').map(Number);
  if (!y || !m || !d) {
    return capturedAt;
  }
  const [ty] = todayIso.split('-').map(Number);
  const dateLabel =
    isoDate === todayIso
      ? 'Today'
      : new Date(y, m - 1, d).toLocaleDateString('en-US', {
          month: 'short',
          day: 'numeric',
          year: y === ty ? undefined : 'numeric',
        });
  return timeLabel ? `${dateLabel} · ${timeLabel}` : dateLabel;
}

export function suggestSplitLines(rawText: string): string[] {
  const lines = rawText
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  if (lines.length >= 2) {
    return lines;
  }
  return [rawText.trim(), ''];
}
