export interface HighlightSegment {
  text: string;
  matched: boolean;
}

/**
 * Splits `text` into contiguous matched / unmatched segments using Unicode
 * character (code-point) indices so CJK, emoji, and surrogate pairs align
 * identically with Rust `char` indices.
 */
export function splitHighlightSegments(
  text: string,
  charIndices: readonly number[]
): HighlightSegment[] {
  if (text.length === 0) {
    return [];
  }
  if (charIndices.length === 0) {
    return [{ text, matched: false }];
  }

  const chars = Array.from(text);
  const indexSet = new Set<number>();
  for (const idx of charIndices) {
    if (Number.isInteger(idx) && idx >= 0 && idx < chars.length) {
      indexSet.add(idx);
    }
  }

  if (indexSet.size === 0) {
    return [{ text, matched: false }];
  }

  const segments: HighlightSegment[] = [];
  let currentMatched = indexSet.has(0);
  let buffer = chars[0];

  for (let i = 1; i < chars.length; i += 1) {
    const matched = indexSet.has(i);
    if (matched === currentMatched) {
      buffer += chars[i];
    } else {
      segments.push({ text: buffer, matched: currentMatched });
      currentMatched = matched;
      buffer = chars[i];
    }
  }

  segments.push({ text: buffer, matched: currentMatched });
  return segments;
}

/**
 * Converts UTF-16 code-unit indices (as returned by JS `fuzzysort`) into
 * Unicode character (code-point) indices suitable for `splitHighlightSegments`.
 */
export function utf16IndicesToCharIndices(
  text: string,
  utf16Indices: readonly number[]
): number[] {
  if (text.length === 0 || utf16Indices.length === 0) {
    return [];
  }

  const utf16ToChar = new Map<number, number>();
  let utf16Offset = 0;
  let charIndex = 0;
  for (const ch of text) {
    utf16ToChar.set(utf16Offset, charIndex);
    if (ch.length === 2) {
      utf16ToChar.set(utf16Offset + 1, charIndex);
    }
    utf16Offset += ch.length;
    charIndex += 1;
  }

  const seen = new Set<number>();
  const result: number[] = [];
  for (const raw of utf16Indices) {
    const mapped = utf16ToChar.get(raw);
    if (mapped !== undefined && !seen.has(mapped)) {
      seen.add(mapped);
      result.push(mapped);
    }
  }
  result.sort((a, b) => a - b);
  return result;
}
