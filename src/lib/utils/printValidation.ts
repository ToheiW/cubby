export interface PageRangeValidationResult {
  valid: boolean;
  normalized: string | null;
  pages: number;
  error: string | null;
}

export interface IntegerRangeValidationResult {
  valid: boolean;
  value: number;
  error: string | null;
}

export interface CopiesValidationResult {
  valid: boolean;
  copies: number;
  error: string | null;
}

function formatNumberWithCommas(n: number): string {
  return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

/**
 * Validate a comma-separated list of 1-based page numbers and inclusive ranges
 * (e.g. `"1-3, 5"`). When `maxPages` is `null` or `<= 0`, syntax, `>= 1`, and
 * `start <= end` are still validated without enforcing an upper page bound.
 */
export function validatePageRange(
  raw: string | null | undefined,
  maxPages: number | null,
  fallbackPages = 1
): PageRangeValidationResult {
  const defaultPages = Math.max(1, maxPages != null && maxPages > 0 ? maxPages : fallbackPages);
  const trimmed = (raw ?? '').trim();
  if (!trimmed) {
    return { valid: true, normalized: null, pages: defaultPages, error: null };
  }

  const enforceUpper = maxPages != null && maxPages > 0;
  const intervals: Array<[number, number]> = [];

  for (const part of trimmed.split(',')) {
    const token = part.trim();
    if (!token) {
      return {
        valid: false,
        normalized: null,
        pages: defaultPages,
        error: 'Use page numbers or ranges like 1-3, 5.',
      };
    }

    if (token.includes('-')) {
      const match = /^(\d+)\s*-\s*(\d+)$/.exec(token);
      if (!match) {
        return {
          valid: false,
          normalized: null,
          pages: defaultPages,
          error: 'Use page numbers or ranges like 1-3, 5.',
        };
      }
      const start = Number(match[1]);
      const end = Number(match[2]);
      if (start < 1 || end < 1) {
        return {
          valid: false,
          normalized: null,
          pages: defaultPages,
          error: 'Page numbers must start at 1.',
        };
      }
      if (end < start) {
        return {
          valid: false,
          normalized: null,
          pages: defaultPages,
          error: `Range ${start}-${end} is reversed.`,
        };
      }
      if (enforceUpper && (start > maxPages || end > maxPages)) {
        return {
          valid: false,
          normalized: null,
          pages: defaultPages,
          error: `Exceeds ${maxPages} ${maxPages === 1 ? 'page' : 'pages'}.`,
        };
      }
      intervals.push([start, end]);
    } else {
      if (!/^\d+$/.test(token)) {
        return {
          valid: false,
          normalized: null,
          pages: defaultPages,
          error: 'Use page numbers or ranges like 1-3, 5.',
        };
      }
      const page = Number(token);
      if (page < 1) {
        return {
          valid: false,
          normalized: null,
          pages: defaultPages,
          error: 'Page numbers must start at 1.',
        };
      }
      if (enforceUpper && page > maxPages) {
        return {
          valid: false,
          normalized: null,
          pages: defaultPages,
          error: `Exceeds ${maxPages} ${maxPages === 1 ? 'page' : 'pages'}.`,
        };
      }
      intervals.push([page, page]);
    }
  }

  if (intervals.length === 0) {
    return {
      valid: false,
      normalized: null,
      pages: defaultPages,
      error: 'Use page numbers or ranges like 1-3, 5.',
    };
  }

  intervals.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  let total = 0;
  let [curStart, curEnd] = intervals[0];
  for (let i = 1; i < intervals.length; i++) {
    const [start, end] = intervals[i];
    if (start <= curEnd + 1) {
      curEnd = Math.max(curEnd, end);
    } else {
      total += curEnd - curStart + 1;
      curStart = start;
      curEnd = end;
    }
  }
  total += curEnd - curStart + 1;

  return { valid: true, normalized: trimmed, pages: Math.max(1, total), error: null };
}

/**
 * Validate a whole-number text input within `[min, max]`.
 */
export function validateIntegerRange(
  raw: string,
  min: number,
  max: number,
  fallback = min
): IntegerRangeValidationResult {
  const trimmed = raw.trim();
  const parsed = /^\d+$/.test(trimmed) ? Number(trimmed) : NaN;
  if (!Number.isInteger(parsed) || parsed < min || parsed > max) {
    const clampedFallback = Math.max(min, Math.min(max, Math.trunc(parsed) || fallback));
    return {
      valid: false,
      value: clampedFallback,
      error: `Enter a whole number between ${formatNumberWithCommas(min)} and ${formatNumberWithCommas(max)}.`,
    };
  }
  return { valid: true, value: parsed, error: null };
}

/**
 * Validate a copies text input within `1..=999` (or a custom upper bound).
 */
export function validateCopies(raw: string, max = 999): CopiesValidationResult {
  const result = validateIntegerRange(raw, 1, max, 1);
  return {
    valid: result.valid,
    copies: result.value,
    error: result.error,
  };
}
