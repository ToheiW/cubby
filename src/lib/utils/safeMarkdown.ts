export type SafeInlineRun =
  | { kind: 'text'; text: string }
  | { kind: 'strong'; text: string }
  | { kind: 'em'; text: string }
  | { kind: 'code'; text: string };

export type SafeMarkdownBlock =
  | { kind: 'heading'; level: number; runs: SafeInlineRun[] }
  | { kind: 'paragraph'; runs: SafeInlineRun[] }
  | { kind: 'blockquote'; runs: SafeInlineRun[] }
  | { kind: 'ul'; items: SafeInlineRun[][] }
  | { kind: 'ol'; items: SafeInlineRun[][] };

const HEADING_RE = /^\s*(#{1,6})\s+(.+?)\s*#*\s*$/;
const UL_ITEM_RE = /^\s*[-*+]\s+(.+)$/;
const OL_ITEM_RE = /^\s*\d+[.)]\s+(.+)$/;
const BLOCKQUOTE_RE = /^\s*>\s?(.*)$/;
const INLINE_TOKEN_RE = /(`[^`]+`|\*\*[^*]+\*\*|__[^_]+__|\*[^*\n]+\*|_[^_\n]+_)/g;

export function parseInlineMarkdown(text: string): SafeInlineRun[] {
  const runs: SafeInlineRun[] = [];
  let cursor = 0;

  INLINE_TOKEN_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = INLINE_TOKEN_RE.exec(text)) !== null) {
    if (match.index > cursor) {
      runs.push({ kind: 'text', text: text.slice(cursor, match.index) });
    }
    const token = match[0];
    if (token.startsWith('`') && token.endsWith('`') && token.length >= 2) {
      runs.push({ kind: 'code', text: token.slice(1, -1) });
    } else if (
      (token.startsWith('**') && token.endsWith('**') && token.length > 4) ||
      (token.startsWith('__') && token.endsWith('__') && token.length > 4)
    ) {
      runs.push({ kind: 'strong', text: token.slice(2, -2) });
    } else if (
      (token.startsWith('*') && token.endsWith('*') && token.length > 2) ||
      (token.startsWith('_') && token.endsWith('_') && token.length > 2)
    ) {
      runs.push({ kind: 'em', text: token.slice(1, -1) });
    } else {
      runs.push({ kind: 'text', text: token });
    }
    cursor = match.index + token.length;
  }

  if (cursor < text.length) {
    runs.push({ kind: 'text', text: text.slice(cursor) });
  }
  return runs;
}

/**
 * Parses a lightweight subset of Markdown into structured blocks and inline runs
 * for safe Svelte template rendering without raw HTML injection.
 */
export function parseSafeMarkdownBlocks(markdown: string): SafeMarkdownBlock[] {
  const normalized = markdown.replace(/\r\n?/g, '\n');
  if (!normalized.trim()) {
    return [];
  }

  const lines = normalized.split('\n');
  const blocks: SafeMarkdownBlock[] = [];
  let paragraphLines: string[] = [];
  let quoteLines: string[] = [];
  let listKind: 'ul' | 'ol' | null = null;
  let listItems: SafeInlineRun[][] = [];

  const flushParagraph = () => {
    if (paragraphLines.length === 0) return;
    blocks.push({ kind: 'paragraph', runs: parseInlineMarkdown(paragraphLines.join(' ')) });
    paragraphLines = [];
  };

  const flushQuote = () => {
    if (quoteLines.length === 0) return;
    blocks.push({ kind: 'blockquote', runs: parseInlineMarkdown(quoteLines.join(' ')) });
    quoteLines = [];
  };

  const flushList = () => {
    if (!listKind || listItems.length === 0) return;
    blocks.push({ kind: listKind, items: listItems });
    listKind = null;
    listItems = [];
  };

  const flushAll = () => {
    flushParagraph();
    flushQuote();
    flushList();
  };

  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (trimmed.length === 0) {
      flushAll();
      continue;
    }

    const headingMatch = rawLine.match(HEADING_RE);
    if (headingMatch) {
      flushAll();
      blocks.push({
        kind: 'heading',
        level: headingMatch[1].length,
        runs: parseInlineMarkdown(headingMatch[2]),
      });
      continue;
    }

    const ulMatch = rawLine.match(UL_ITEM_RE);
    if (ulMatch) {
      flushParagraph();
      flushQuote();
      if (listKind !== 'ul') {
        flushList();
        listKind = 'ul';
      }
      listItems.push(parseInlineMarkdown(ulMatch[1].trim()));
      continue;
    }

    const olMatch = rawLine.match(OL_ITEM_RE);
    if (olMatch) {
      flushParagraph();
      flushQuote();
      if (listKind !== 'ol') {
        flushList();
        listKind = 'ol';
      }
      listItems.push(parseInlineMarkdown(olMatch[1].trim()));
      continue;
    }

    const quoteMatch = rawLine.match(BLOCKQUOTE_RE);
    if (quoteMatch) {
      flushParagraph();
      flushList();
      quoteLines.push(quoteMatch[1].trim());
      continue;
    }

    flushQuote();
    flushList();
    paragraphLines.push(trimmed);
  }

  flushAll();
  return blocks;
}
