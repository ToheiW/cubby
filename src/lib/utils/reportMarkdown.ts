export interface ReportMarkdownSectionDef {
  id: string;
  name: string;
}

export interface ParsedReportDraft {
  sectionBodies: Record<string, string>;
  unsectionedText: string;
}

const ATX_HEADING_RE = /^\s*(#{1,6})\s+(.+?)\s*#*\s*$/;
const STANDALONE_BOLD_HEADING_RE = /^\s*(?:\*\*([^*]+?)\*\*|__([^_]+?)__)\s*:?\s*$/;

function stripOuterEmphasis(text: string): string {
  let result = text.trim();
  while (result.length >= 2) {
    if (
      (result.startsWith('**') && result.endsWith('**') && result.length > 4) ||
      (result.startsWith('__') && result.endsWith('__') && result.length > 4)
    ) {
      result = result.slice(2, -2).trim();
      continue;
    }
    if (
      (result.startsWith('*') && result.endsWith('*') && result.length > 2) ||
      (result.startsWith('_') && result.endsWith('_') && result.length > 2)
    ) {
      result = result.slice(1, -1).trim();
      continue;
    }
    break;
  }
  return result;
}

function normalizeHeadingKey(name: string): string {
  return stripOuterEmphasis(name)
    .replace(/&amp;/gi, '&')
    .replace(/:+\s*$/, '')
    .trim()
    .replace(/\s+/g, ' ')
    .toLowerCase();
}

function normalizeLenientHeadingKey(name: string): string {
  return normalizeHeadingKey(name)
    .replace(/\s*&\s*/g, ' and ')
    .replace(/[–—]/g, '-')
    .replace(/\s+/g, ' ')
    .trim();
}

function trimEdgeBlankLines(lines: string[]): string {
  let start = 0;
  let end = lines.length;
  while (start < end && lines[start].trim() === '') {
    start += 1;
  }
  while (end > start && lines[end - 1].trim() === '') {
    end -= 1;
  }
  return lines.slice(start, end).join('\n');
}

function appendChunk(existing: string, next: string): string {
  const cleanNext = next.trim();
  if (!cleanNext) {
    return existing;
  }
  if (!existing.trim()) {
    return cleanNext;
  }
  return `${existing.trim()}\n\n${cleanNext}`;
}

/**
 * Splits `monthly_reports.draft_text` on section headings (any Markdown `#`–`######` heading
 * or standalone bold heading matching a configured Report Section) into per-section editor
 * blocks keyed by `section.id`, preserving any prose outside known headings (preamble text,
 * headingless essays, or deleted/renamed top-level sections) in `unsectionedText` so no
 * teacher prose is ever lost.
 */
export function parseReportDraftMarkdown(
  draftText: string,
  sections: readonly ReportMarkdownSectionDef[]
): ParsedReportDraft {
  const sectionBodies: Record<string, string> = {};
  const sectionIdByKey = new Map<string, string>();
  const sectionIdByLenientKey = new Map<string, string>();
  for (const section of sections) {
    sectionBodies[section.id] = '';
    const key = normalizeHeadingKey(section.name);
    if (key && !sectionIdByKey.has(key)) {
      sectionIdByKey.set(key, section.id);
    }
    const lenientKey = normalizeLenientHeadingKey(section.name);
    if (lenientKey && !sectionIdByLenientKey.has(lenientKey)) {
      sectionIdByLenientKey.set(lenientKey, section.id);
    }
  }

  const lookupSectionId = (rawHeading: string): string | undefined =>
    sectionIdByKey.get(normalizeHeadingKey(rawHeading)) ??
    sectionIdByLenientKey.get(normalizeLenientHeadingKey(rawHeading));

  const normalized = draftText.replace(/\r\n?/g, '\n');
  if (!normalized.trim()) {
    return { sectionBodies, unsectionedText: '' };
  }

  const lines = normalized.split('\n');
  let activeSectionId: string | null = null;
  let buffer: string[] = [];
  let unsectionedText = '';
  let inCodeFence = false;

  const flush = () => {
    const chunk = trimEdgeBlankLines(buffer);
    buffer = [];
    if (!chunk) {
      return;
    }
    if (activeSectionId !== null) {
      sectionBodies[activeSectionId] = appendChunk(sectionBodies[activeSectionId] ?? '', chunk);
    } else {
      unsectionedText = appendChunk(unsectionedText, chunk);
    }
  };

  for (const line of lines) {
    if (/^\s*```/.test(line)) {
      inCodeFence = !inCodeFence;
      buffer.push(line);
      continue;
    }
    if (inCodeFence) {
      buffer.push(line);
      continue;
    }

    const atxMatch = line.match(ATX_HEADING_RE);
    if (atxMatch) {
      const headingLevel = atxMatch[1].length;
      const matchedSectionId = lookupSectionId(atxMatch[2]);
      if (matchedSectionId) {
        flush();
        activeSectionId = matchedSectionId;
        continue;
      }
      // Unknown top-level (`#`, `##`, `###`) heading: flush any known section, keep the
      // heading line itself inside unsectionedText so renamed/deleted sections are never lost.
      // Deeper unknown subheadings (`####`–`######`) remain inside the active section.
      if (headingLevel <= 3 && activeSectionId !== null) {
        flush();
        activeSectionId = null;
      }
      buffer.push(line);
      continue;
    }

    const boldMatch = line.match(STANDALONE_BOLD_HEADING_RE);
    if (boldMatch) {
      const matchedSectionId = lookupSectionId(boldMatch[1] ?? boldMatch[2] ?? '');
      if (matchedSectionId) {
        flush();
        activeSectionId = matchedSectionId;
        continue;
      }
    }

    buffer.push(line);
  }
  flush();

  return { sectionBodies, unsectionedText };
}

/**
 * Serializes per-section narrative blocks + any preserved unsectioned prose back into
 * canonical `monthly_reports.draft_text` Markdown.
 *
 * Unsectioned prose is emitted before known `### <Section Name>` blocks so that even
 * headingless preamble text round-trips losslessly without being absorbed into the last
 * known section.
 */
export function serializeReportDraftMarkdown(
  parsed: ParsedReportDraft,
  sections: readonly ReportMarkdownSectionDef[]
): string {
  const blocks: string[] = [];

  const cleanUnsectioned = parsed.unsectionedText.replace(/\r\n?/g, '\n').trim();
  if (cleanUnsectioned) {
    blocks.push(cleanUnsectioned);
  }

  for (const section of sections) {
    const body = (parsed.sectionBodies[section.id] ?? '').replace(/\r\n?/g, '\n').trim();
    if (!body) {
      continue;
    }
    blocks.push(`### ${section.name.trim()}\n\n${body}`);
  }

  return blocks.join('\n\n');
}

/**
 * Strips Markdown formatting syntax to produce clean Plain Text ready for pasting into
 * school reporting portals.
 */
export function markdownToPlainText(markdown: string): string {
  const normalized = markdown.replace(/\r\n?/g, '\n');
  if (!normalized.trim()) {
    return '';
  }

  const lines = normalized.split('\n');
  const outLines: string[] = [];
  let inCodeFence = false;

  for (const rawLine of lines) {
    if (/^\s*```/.test(rawLine)) {
      inCodeFence = !inCodeFence;
      continue;
    }
    if (inCodeFence) {
      outLines.push(rawLine);
      continue;
    }

    // Horizontal rules
    if (/^\s*(?:[-*_]\s*){3,}$/.test(rawLine)) {
      continue;
    }

    let line = rawLine;

    // Strip blockquote markers
    line = line.replace(/^\s*(?:>\s?)+/, '');

    // Headings -> plain section title line
    const headingMatch = line.match(/^\s*#{1,6}\s+(.*?)\s*#*\s*$/);
    if (headingMatch) {
      line = headingMatch[1];
    } else {
      // Unordered list markers -> clean hyphen bullet
      line = line.replace(/^(\s*)[*+]\s+/, '$1- ');
    }

    // Inline images & links
    line = line.replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1');
    line = line.replace(/\[([^\]]+)\]\([^)]*\)/g, '$1');

    // Inline code
    line = line.replace(/`([^`]+)`/g, '$1');

    // Bold, italic, strikethrough
    line = line.replace(/\*\*([^*]+)\*\*/g, '$1');
    line = line.replace(/__([^_]+)__/g, '$1');
    line = line.replace(/~~([^~]+)~~/g, '$1');
    line = line.replace(/\*([^*\n]+)\*/g, '$1');
    line = line.replace(/(^|[\s([{"'])_([^_\n]+)_(?=$|[\s)\]}"'.,!?;:])/g, '$1$2');

    // Unescape common markdown backslash escapes
    line = line.replace(/\\([\\`*_{}[\]()#+\-.!>~])/g, '$1');

    outLines.push(line.trimEnd());
  }

  return outLines
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

const segmenter = new Intl.Segmenter(undefined, { granularity: 'word' });

export function reportWordCount(text: string): string {
  if (!text.trim()) return 'Empty';
  let count = 0;
  for (const segment of segmenter.segment(text)) {
    if (segment.isWordLike) count++;
  }
  return count === 1 ? '1 word' : `${count} words`;
}
