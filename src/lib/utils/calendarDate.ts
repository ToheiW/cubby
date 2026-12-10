const LONG_MONTHS = [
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

function pad2(n: number): string {
  return String(n).padStart(2, '0');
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
