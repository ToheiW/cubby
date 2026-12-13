import { formatTimeRange, isValidHhmm, parseHhmmToMinutes } from './timetableDate';

export const LONG_MONTHS = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
] as const;

export const SHORT_MONTHS = [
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

const LONG_WEEKDAYS = [
  'Monday',
  'Tuesday',
  'Wednesday',
  'Thursday',
  'Friday',
  'Saturday',
  'Sunday',
] as const;

const SHORT_WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as const;

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

function formatUtcIsoDate(utc: Date): string {
  return `${utc.getUTCFullYear()}-${pad2(utc.getUTCMonth() + 1)}-${pad2(utc.getUTCDate())}`;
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

export function parseIsoDateToUtc(isoDate: string): Date {
  const [y, m, d] = isoDate.split('-').map((part) => Number.parseInt(part, 10));
  return new Date(Date.UTC(y, (m || 1) - 1, d || 1));
}

export function addDaysIso(isoDate: string, deltaDays: number): string {
  const utc = parseIsoDateToUtc(isoDate);
  utc.setUTCDate(utc.getUTCDate() + deltaDays);
  return formatUtcIsoDate(utc);
}

export function diffDaysIso(startIso: string, endIso: string): number {
  const start = parseIsoDateToUtc(startIso).getTime();
  const end = parseIsoDateToUtc(endIso).getTime();
  return Math.round((end - start) / 86_400_000);
}

export function getIsoWeekday(isoDate: string): number {
  // 1 = Mon .. 7 = Sun
  const day = parseIsoDateToUtc(isoDate).getUTCDay();
  return day === 0 ? 7 : day;
}

export function formatLongDayDate(isoDate: string): string {
  const utc = parseIsoDateToUtc(isoDate);
  const weekday = getIsoWeekday(isoDate);
  return `${LONG_WEEKDAYS[weekday - 1]}, ${SHORT_MONTHS[utc.getUTCMonth()]} ${utc.getUTCDate()}`;
}

export function formatShortWeekdayDate(isoDate: string): string {
  const utc = parseIsoDateToUtc(isoDate);
  const weekday = getIsoWeekday(isoDate);
  return `${SHORT_WEEKDAYS[weekday - 1]}, ${SHORT_MONTHS[utc.getUTCMonth()]} ${utc.getUTCDate()}`;
}

export interface CalendarGridDay {
  isoDate: string;
  dayOfMonth: number;
  inDisplayedMonth: boolean;
  isWeekend: boolean;
  weekday: number;
}

export interface CalendarGridWeek {
  weekStart: string;
  weekEnd: string;
  days: CalendarGridDay[];
}

/**
 * Builds complete Monday-start 7-column weeks covering the displayed month (`YYYY-MM`).
 */
export function getMonthCalendarGridWeeks(monthKey: string): CalendarGridWeek[] {
  const { year, month } = parseMonthKey(monthKey);
  const firstOfMonth = new Date(Date.UTC(year, month - 1, 1));
  const lastOfMonth = new Date(Date.UTC(year, month, 0));

  const firstOffsetFromMonday = (firstOfMonth.getUTCDay() + 6) % 7;
  const gridStart = new Date(firstOfMonth.getTime());
  gridStart.setUTCDate(gridStart.getUTCDate() - firstOffsetFromMonday);

  const lastOffsetFromMonday = (lastOfMonth.getUTCDay() + 6) % 7;
  const gridEnd = new Date(lastOfMonth.getTime());
  gridEnd.setUTCDate(gridEnd.getUTCDate() + (6 - lastOffsetFromMonday));

  const weeks: CalendarGridWeek[] = [];
  const cursor = new Date(gridStart.getTime());

  while (cursor.getTime() <= gridEnd.getTime()) {
    const days: CalendarGridDay[] = [];
    for (let col = 0; col < 7; col += 1) {
      const isoDate = formatUtcIsoDate(cursor);
      const weekday = col + 1;
      days.push({
        isoDate,
        dayOfMonth: cursor.getUTCDate(),
        inDisplayedMonth: cursor.getUTCFullYear() === year && cursor.getUTCMonth() === month - 1,
        isWeekend: weekday === 6 || weekday === 7,
        weekday,
      });
      cursor.setUTCDate(cursor.getUTCDate() + 1);
    }
    weeks.push({
      weekStart: days[0].isoDate,
      weekEnd: days[6].isoDate,
      days,
    });
  }

  return weeks;
}

export function getMonthKeyFromYearMonth(year: number, monthIndex1Based: number): string {
  return `${year}-${pad2(monthIndex1Based)}`;
}

export function getCurrentMonthKey(now: Date = new Date()): string {
  return `${now.getFullYear()}-${pad2(now.getMonth() + 1)}`;
}

export function isValidMonthKey(monthKey: string): boolean {
  const match = /^(\d{4})-(\d{2})$/.exec(monthKey.trim());
  if (!match) {
    return false;
  }
  const month = Number.parseInt(match[2], 10);
  return month >= 1 && month <= 12;
}

export function monthKeyFromIsoDate(isoDate: string): string | null {
  const trimmed = isoDate.trim();
  if (!/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) {
    return null;
  }
  const candidate = trimmed.slice(0, 7);
  return isValidMonthKey(candidate) ? candidate : null;
}

export function parseMonthKey(monthKey: string): { year: number; month: number } {
  const [y, m] = monthKey.split('-').map((part) => Number.parseInt(part, 10));
  return {
    year: Number.isFinite(y) ? y : new Date().getFullYear(),
    month: Number.isFinite(m) && m >= 1 && m <= 12 ? m : new Date().getMonth() + 1,
  };
}

export function shiftMonthKey(monthKey: string, deltaMonths: number): string {
  const { year, month } = parseMonthKey(monthKey);
  const utc = new Date(Date.UTC(year, month - 1 + deltaMonths, 1));
  return `${utc.getUTCFullYear()}-${pad2(utc.getUTCMonth() + 1)}`;
}

export function getMonthDateRange(monthKey: string): { startDate: string; endDate: string } {
  const { year, month } = parseMonthKey(monthKey);
  const lastDay = new Date(Date.UTC(year, month, 0)).getUTCDate();
  return {
    startDate: `${year}-${pad2(month)}-01`,
    endDate: `${year}-${pad2(month)}-${pad2(lastDay)}`,
  };
}

export function formatMonthYearLabel(monthKey: string): string {
  const { year, month } = parseMonthKey(monthKey);
  return `${LONG_MONTHS[month - 1]} ${year}`;
}

export function formatShortIsoDate(isoDate: string): string {
  const [y, m, d] = isoDate.split('-').map((part) => Number.parseInt(part, 10));
  if (!Number.isFinite(y) || !Number.isFinite(m) || !Number.isFinite(d)) {
    return isoDate;
  }
  return `${SHORT_MONTHS[(m - 1) % 12]} ${d}`;
}

export function formatEventDateSpan(startDate: string, endDate: string): string {
  if (startDate === endDate) {
    return formatShortIsoDate(startDate);
  }
  const [sy, sm, sd] = startDate.split('-').map((part) => Number.parseInt(part, 10));
  const [ey, em, ed] = endDate.split('-').map((part) => Number.parseInt(part, 10));
  if (sy === ey && sm === em) {
    return `${SHORT_MONTHS[(sm - 1) % 12]} ${sd}–${ed}`;
  }
  return `${formatShortIsoDate(startDate)} – ${formatShortIsoDate(endDate)}`;
}

export function eventOverlapsRange(
  event: { startDate: string; endDate: string },
  rangeStart: string,
  rangeEnd: string
): boolean {
  return event.startDate <= rangeEnd && event.endDate >= rangeStart;
}

export function validateCalendarEventDateTime(input: {
  startDate: string;
  endDate: string;
  startTime?: string | null;
  endTime?: string | null;
  validateTime?: boolean;
}): string | null {
  if (!isValidIsoDate(input.startDate)) {
    return 'Enter a valid start date.';
  }
  if (!isValidIsoDate(input.endDate)) {
    return 'Enter a valid end date.';
  }
  if (input.endDate < input.startDate) {
    return 'End date must be on or after start date.';
  }
  if (input.validateTime !== false) {
    const s = (input.startTime ?? '').trim();
    const e = (input.endTime ?? '').trim();
    if (e.length > 0 && s.length === 0) {
      return 'Start time is required when end time is set.';
    }
    if (s.length > 0 && !isValidHhmm(s)) {
      return 'Start time must use HH:MM (24-hour) format.';
    }
    if (e.length > 0 && !isValidHhmm(e)) {
      return 'End time must use HH:MM (24-hour) format.';
    }
    if (s.length > 0 && e.length > 0) {
      const sMin = parseHhmmToMinutes(s);
      const eMin = parseHhmmToMinutes(e);
      if (sMin !== null && eMin !== null && eMin < sMin) {
        return 'End time must be on or after start time.';
      }
    }
  }
  return null;
}

export function formatCalendarEventTooltip(event: {
  title: string;
  startDate: string;
  endDate: string;
  startTime?: string | null;
  endTime?: string | null;
  notes?: string | null;
}): string {
  const parts: string[] = [event.title, formatEventDateSpan(event.startDate, event.endDate)];
  if (event.startTime) {
    parts.push(formatTimeRange(event.startTime, event.endTime ?? null));
  }
  if (event.notes) {
    parts.push(event.notes);
  }
  return parts.join(' · ');
}

export function formatCalendarEventAriaLabel(event: { startTime?: string | null; title: string }, prefix?: string): string {
  const parts: string[] = [];
  if (prefix) {
    parts.push(prefix);
  }
  if (event.startTime) {
    parts.push(event.startTime);
  }
  parts.push(event.title);
  return `${parts.join(' ')} — Open in Calendar`;
}
