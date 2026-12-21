import type { SaveScheduleTemplateInput } from '$lib/types';

export interface WeekdayMeta {
  readonly weekday: number;
  readonly shortLabel: string;
  readonly longLabel: string;
}

export const WEEKDAY_META: readonly WeekdayMeta[] = [
  { weekday: 1, shortLabel: 'Mon', longLabel: 'Monday' },
  { weekday: 2, shortLabel: 'Tue', longLabel: 'Tuesday' },
  { weekday: 3, shortLabel: 'Wed', longLabel: 'Wednesday' },
  { weekday: 4, shortLabel: 'Thu', longLabel: 'Thursday' },
  { weekday: 5, shortLabel: 'Fri', longLabel: 'Friday' },
  { weekday: 6, shortLabel: 'Sat', longLabel: 'Saturday' },
  { weekday: 7, shortLabel: 'Sun', longLabel: 'Sunday' },
];

const SHORT_MONTHS = [
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
] as const;

export function getWeekdayMeta(weekday: number): WeekdayMeta {
  return WEEKDAY_META[weekday - 1] ?? { weekday, shortLabel: `D${weekday}`, longLabel: `Day ${weekday}` };
}

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

function formatUtcDateParts(year: number, monthIndex: number, day: number): string {
  return `${year}-${pad2(monthIndex + 1)}-${pad2(day)}`;
}

function parseIsoDateUtc(isoDate: string): Date {
  const [y, m, d] = isoDate.split('-').map((part) => Number.parseInt(part, 10));
  return new Date(Date.UTC(y, (m || 1) - 1, d || 1));
}

export function getTodayIsoDate(now: Date = new Date()): string {
  return formatUtcDateParts(now.getFullYear(), now.getMonth(), now.getDate());
}

/**
 * Returns the canonical Monday ISO date (YYYY-MM-DD) for the given local Date.
 */
export function getCurrentWeekStartDate(now: Date = new Date()): string {
  const utc = new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()));
  // JS getUTCDay(): 0 = Sun, 1 = Mon, ..., 6 = Sat -> offset from Monday
  const daysFromMonday = (utc.getUTCDay() + 6) % 7;
  utc.setUTCDate(utc.getUTCDate() - daysFromMonday);
  return formatUtcDateParts(utc.getUTCFullYear(), utc.getUTCMonth(), utc.getUTCDate());
}

export function shiftWeekStartDate(weekStartIso: string, deltaWeeks: number): string {
  const utc = parseIsoDateUtc(weekStartIso);
  utc.setUTCDate(utc.getUTCDate() + deltaWeeks * 7);
  return formatUtcDateParts(utc.getUTCFullYear(), utc.getUTCMonth(), utc.getUTCDate());
}

/**
 * Normalizes any YYYY-MM-DD ISO date to its canonical Monday ISO date (YYYY-MM-DD).
 * Returns null if the input is not a valid calendar date.
 */
export function normalizeToWeekStartDate(isoDate: string): string | null {
  const trimmed = isoDate.trim();
  if (!/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) {
    return null;
  }
  const [y, m, d] = trimmed.split('-').map((part) => Number.parseInt(part, 10));
  const utc = new Date(Date.UTC(y, m - 1, d));
  if (
    Number.isNaN(utc.getTime()) ||
    utc.getUTCFullYear() !== y ||
    utc.getUTCMonth() !== m - 1 ||
    utc.getUTCDate() !== d
  ) {
    return null;
  }
  const daysFromMonday = (utc.getUTCDay() + 6) % 7;
  utc.setUTCDate(utc.getUTCDate() - daysFromMonday);
  return formatUtcDateParts(utc.getUTCFullYear(), utc.getUTCMonth(), utc.getUTCDate());
}

/**
 * Returns true if the given YYYY-MM-DD ISO date falls on Saturday or Sunday.
 */
export function isWeekendIsoDate(isoDate: string): boolean {
  const trimmed = isoDate.trim();
  if (!/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) {
    return false;
  }
  const day = parseIsoDateUtc(trimmed).getUTCDay();
  return day === 0 || day === 6;
}

export function formatWeekDateRange(weekStartIso: string, weekEndIso?: string): string {
  const start = parseIsoDateUtc(weekStartIso);
  const end = weekEndIso ? parseIsoDateUtc(weekEndIso) : new Date(start.getTime());
  if (!weekEndIso) {
    end.setUTCDate(end.getUTCDate() + 6);
  }

  const startMonth = SHORT_MONTHS[start.getUTCMonth()];
  const endMonth = SHORT_MONTHS[end.getUTCMonth()];
  const startDay = start.getUTCDate();
  const endDay = end.getUTCDate();
  const startYear = start.getUTCFullYear();
  const endYear = end.getUTCFullYear();

  if (startYear === endYear && start.getUTCMonth() === end.getUTCMonth() && startDay === endDay) {
    return `${startMonth} ${startDay}, ${startYear}`;
  }
  if (startYear !== endYear) {
    return `${startMonth} ${startDay}, ${startYear} – ${endMonth} ${endDay}, ${endYear}`;
  }
  if (start.getUTCMonth() === end.getUTCMonth()) {
    return `${startMonth} ${startDay} – ${endDay}, ${endYear}`;
  }
  return `${startMonth} ${startDay} – ${endMonth} ${endDay}, ${endYear}`;
}

export function isValidIsoDate(isoDate: string): boolean {
  const trimmed = isoDate.trim();
  if (!/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) {
    return false;
  }
  const [y, m, d] = trimmed.split('-').map((part) => Number.parseInt(part, 10));
  const utc = new Date(Date.UTC(y, m - 1, d));
  return (
    !Number.isNaN(utc.getTime()) &&
    utc.getUTCFullYear() === y &&
    utc.getUTCMonth() === m - 1 &&
    utc.getUTCDate() === d
  );
}

/**
 * Returns ISO weekday (1 = Mon .. 7 = Sun) for a valid YYYY-MM-DD date.
 */
export function getIsoWeekday(isoDate: string): number {
  const day = parseIsoDateUtc(isoDate).getUTCDay();
  return day === 0 ? 7 : day;
}

export function shiftIsoDate(isoDate: string, deltaDays: number): string {
  const utc = parseIsoDateUtc(isoDate);
  utc.setUTCDate(utc.getUTCDate() + deltaDays);
  return formatUtcDateParts(utc.getUTCFullYear(), utc.getUTCMonth(), utc.getUTCDate());
}

/**
 * Returns the Monday ISO date (YYYY-MM-DD) of the week immediately following `isoDate`.
 */
export function getNextMondayIsoDate(isoDate: string): string {
  const weekStart = normalizeToWeekStartDate(isoDate) ?? getCurrentWeekStartDate();
  return shiftWeekStartDate(weekStart, 1);
}

export function formatDayFullHeaderDate(isoDate: string): string {
  const date = parseIsoDateUtc(isoDate);
  const meta = getWeekdayMeta(getIsoWeekday(isoDate));
  return `${meta.longLabel}, ${SHORT_MONTHS[date.getUTCMonth()]} ${date.getUTCDate()}, ${date.getUTCFullYear()}`;
}

export function formatDayHeaderDate(isoDate: string): string {
  const date = parseIsoDateUtc(isoDate);
  return `${SHORT_MONTHS[date.getUTCMonth()]} ${date.getUTCDate()}`;
}

export function formatTimeRange(startTime: string, endTime: string | null): string {
  return endTime ? `${startTime}–${endTime}` : startTime;
}

export function isValidHhmm(value: string): boolean {
  const trimmed = value.trim();
  if (!/^\d{2}:\d{2}$/.test(trimmed)) {
    return false;
  }
  const [hh, mm] = trimmed.split(':').map((n) => Number.parseInt(n, 10));
  return hh >= 0 && hh <= 23 && mm >= 0 && mm <= 59;
}

const MAX_DAY_MINUTES = 23 * 60 + 59;

export function parseHhmmToMinutes(value: string): number | null {
  if (!isValidHhmm(value)) {
    return null;
  }
  const [hh, mm] = value.trim().split(':').map((n) => Number.parseInt(n, 10));
  return hh * 60 + mm;
}

export function formatMinutesToHhmm(totalMinutes: number): string {
  const clamped = Math.max(0, Math.min(MAX_DAY_MINUTES, Math.floor(totalMinutes)));
  return `${pad2(Math.floor(clamped / 60))}:${pad2(clamped % 60)}`;
}

export function isEndTimeAfterStartTime(startTime: string, endTime: string): boolean {
  const startMinutes = parseHhmmToMinutes(startTime);
  const endMinutes = parseHhmmToMinutes(endTime);
  return startMinutes !== null && endMinutes !== null && endMinutes > startMinutes;
}

export function getNextRowTimeRange(
  previousRow?: { startTime: string; endTime?: string | null } | null,
  durationMinutes = 45
): { startTime: string; endTime: string } {
  if (!previousRow) {
    return { startTime: '08:30', endTime: '09:15' };
  }

  const prevEndMinutes =
    previousRow.endTime && previousRow.endTime.trim().length > 0
      ? parseHhmmToMinutes(previousRow.endTime)
      : null;
  const prevStartMinutes = parseHhmmToMinutes(previousRow.startTime);

  let nextStartMinutes: number | null = null;
  if (prevEndMinutes !== null) {
    nextStartMinutes = Math.min(prevEndMinutes, MAX_DAY_MINUTES);
  } else if (prevStartMinutes !== null) {
    nextStartMinutes = Math.min(prevStartMinutes + durationMinutes, MAX_DAY_MINUTES);
  }

  if (nextStartMinutes === null) {
    return { startTime: '08:30', endTime: '09:15' };
  }

  const startTime = formatMinutesToHhmm(nextStartMinutes);
  if (nextStartMinutes >= MAX_DAY_MINUTES) {
    return { startTime, endTime: '' };
  }
  const endTime = formatMinutesToHhmm(Math.min(nextStartMinutes + durationMinutes, MAX_DAY_MINUTES));
  return { startTime, endTime };
}

export function isoDateForWeekday(mondayIso: string, weekday: number): string {
  const utc = parseIsoDateUtc(mondayIso);
  utc.setUTCDate(utc.getUTCDate() + (weekday - 1));
  return formatUtcDateParts(utc.getUTCFullYear(), utc.getUTCMonth(), utc.getUTCDate());
}

export function createKindergartenStarterSchedule(): SaveScheduleTemplateInput {
  return {
    activeWeekdays: [1, 2, 3, 4, 5],
    rows: [
      {
        startTime: '08:30',
        endTime: '09:00',
        defaultLabel: 'Circle Time',
        slots: [],
      },
      {
        startTime: '09:15',
        endTime: '10:00',
        defaultLabel: 'Morning Lesson',
        slots: [],
      },
      {
        startTime: '10:30',
        endTime: '11:15',
        defaultLabel: 'IB',
        slots: [
          { weekday: 1, labelOverride: 'IB', noPlanNeeded: false },
          { weekday: 2, labelOverride: 'P.E.', noPlanNeeded: true },
          { weekday: 3, labelOverride: 'Music', noPlanNeeded: false },
          { weekday: 4, labelOverride: 'Art', noPlanNeeded: false },
          { weekday: 5, labelOverride: 'P.E.', noPlanNeeded: true },
        ],
      },
      {
        startTime: '11:30',
        endTime: '12:30',
        defaultLabel: 'Lunch',
        slots: [
          { weekday: 1, noPlanNeeded: true },
          { weekday: 2, noPlanNeeded: true },
          { weekday: 3, noPlanNeeded: true },
          { weekday: 4, noPlanNeeded: true },
          { weekday: 5, noPlanNeeded: true },
        ],
      },
      {
        startTime: '12:30',
        endTime: '14:00',
        defaultLabel: 'Nap',
        slots: [
          { weekday: 1, noPlanNeeded: true },
          { weekday: 2, noPlanNeeded: true },
          { weekday: 3, noPlanNeeded: true },
          { weekday: 4, noPlanNeeded: true },
          { weekday: 5, noPlanNeeded: true },
        ],
      },
      {
        startTime: '14:30',
        endTime: '15:15',
        defaultLabel: 'Story & Play',
        slots: [],
      },
    ],
  };
}
