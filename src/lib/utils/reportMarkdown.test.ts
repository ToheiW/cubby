import { describe, expect, it } from 'vitest';
import {
  markdownToPlainText,
  reportWordCount,
  parseReportDraftMarkdown,
  serializeReportDraftMarkdown,
  type ReportMarkdownSectionDef,
} from './reportMarkdown';

const SECTIONS: ReportMarkdownSectionDef[] = [
  { id: 'sec-overview', name: 'Overview' },
  { id: 'sec-social', name: 'Social & Self-Help' },
  { id: 'sec-motor', name: 'Motor Skills' },
  { id: 'sec-language', name: 'Language & Inquiry' },
];

describe('reportMarkdown section-sync utility', () => {
  it('splits draft_text on ### <Section Name> headings and serializes cleanly back to Markdown', () => {
    const markdown = [
      '### Overview',
      '',
      'Maya settled into October with joyful curiosity.',
      '',
      '### Social & Self-Help',
      '',
      'She zipped her jacket independently and invited friends to share.',
      '',
      '### Language & Inquiry',
      '',
      'She asked thoughtful questions about leaves and caterpillars.',
    ].join('\n');

    const parsed = parseReportDraftMarkdown(markdown, SECTIONS);
    expect(parsed.unsectionedText).toBe('');
    expect(parsed.sectionBodies['sec-overview']).toBe(
      'Maya settled into October with joyful curiosity.'
    );
    expect(parsed.sectionBodies['sec-social']).toBe(
      'She zipped her jacket independently and invited friends to share.'
    );
    expect(parsed.sectionBodies['sec-motor']).toBe('');
    expect(parsed.sectionBodies['sec-language']).toBe(
      'She asked thoughtful questions about leaves and caterpillars.'
    );

    const serialized = serializeReportDraftMarkdown(parsed, SECTIONS);
    expect(serialized).toBe(markdown);
    expect(parseReportDraftMarkdown(serialized, SECTIONS)).toEqual(parsed);
  });

  it('preserves preamble prose and unknown/renamed headings in unsectionedText without losing any content across round trips', () => {
    const markdown = [
      'Dear Chen Family,',
      '',
      '### Overview',
      'Maya had a wonderful month.',
      '',
      '### Music & Movement',
      'She loved tapping rhythms with the tambourine.',
      '',
      '### Motor Skills',
      'Cutting curves with scissors improved dramatically.',
    ].join('\n');

    const parsed = parseReportDraftMarkdown(markdown, SECTIONS);
    expect(parsed.sectionBodies['sec-overview']).toBe('Maya had a wonderful month.');
    expect(parsed.sectionBodies['sec-motor']).toBe(
      'Cutting curves with scissors improved dramatically.'
    );
    expect(parsed.unsectionedText).toContain('Dear Chen Family,');
    expect(parsed.unsectionedText).toContain('### Music & Movement');
    expect(parsed.unsectionedText).toContain(
      'She loved tapping rhythms with the tambourine.'
    );

    const serialized = serializeReportDraftMarkdown(parsed, SECTIONS);
    const reparsed = parseReportDraftMarkdown(serialized, SECTIONS);
    expect(reparsed).toEqual(parsed);
    expect(serialized).toContain('Dear Chen Family,');
    expect(serialized).toContain('### Music & Movement');
    expect(serialized).toContain('She loved tapping rhythms with the tambourine.');
    expect(serialized).toContain('### Overview');
    expect(serialized).toContain('### Motor Skills');
  });

  it('keeps headingless prose completely intact in unsectionedText', () => {
    const plain = 'Maya grew so much this month.\n\nShe is ready for November projects!';
    const parsed = parseReportDraftMarkdown(plain, SECTIONS);
    expect(parsed.unsectionedText).toBe(plain);
    expect(Object.values(parsed.sectionBodies).every((v) => v === '')).toBe(true);
    expect(serializeReportDraftMarkdown(parsed, SECTIONS)).toBe(plain);
  });

  it('matches section headings case-insensitively and merges duplicate headings without dropping text', () => {
    const markdown = [
      '### overview',
      'First paragraph.',
      '',
      '### OVERVIEW  ',
      'Second paragraph.',
    ].join('\n');

    const parsed = parseReportDraftMarkdown(markdown, SECTIONS);
    expect(parsed.sectionBodies['sec-overview']).toBe('First paragraph.\n\nSecond paragraph.');
    expect(parsed.unsectionedText).toBe('');
  });

  it('maps AI drafts using #, ##, ####, bold, colon, or "and" heading variants into matching sections', () => {
    const markdown = [
      '# Monthly Report — Abby (December 2026)',
      '',
      '## Overview:',
      'Abby brought joyful curiosity every day.',
      '',
      '## **Social and Self-Help**',
      'She helped tidy the art table independently.',
      '',
      '#### Motor Skills',
      'Her scissor grip grew noticeably steadier.',
      '',
      '**Language & Inquiry**',
      'Abby asked thoughtful questions in English and Chinese.',
    ].join('\n');

    const parsed = parseReportDraftMarkdown(markdown, SECTIONS);
    expect(parsed.unsectionedText).toBe('# Monthly Report — Abby (December 2026)');
    expect(parsed.sectionBodies['sec-overview']).toBe('Abby brought joyful curiosity every day.');
    expect(parsed.sectionBodies['sec-social']).toBe('She helped tidy the art table independently.');
    expect(parsed.sectionBodies['sec-motor']).toBe('Her scissor grip grew noticeably steadier.');
    expect(parsed.sectionBodies['sec-language']).toBe(
      'Abby asked thoughtful questions in English and Chinese.'
    );
  });

  it('keeps unknown #### subheadings and bold labels inside their active section while preserving unknown ## headings in unsectionedText', () => {
    const markdown = [
      '## Overview',
      'Strong month overall.',
      '',
      '#### Highlights',
      '**Favorite activity:** Sorting healthy foods.',
      '',
      '## Music & Movement',
      'Loved rhythm sticks.',
    ].join('\n');

    const parsed = parseReportDraftMarkdown(markdown, SECTIONS);
    expect(parsed.sectionBodies['sec-overview']).toBe(
      'Strong month overall.\n\n#### Highlights\n**Favorite activity:** Sorting healthy foods.'
    );
    expect(parsed.unsectionedText).toBe('## Music & Movement\nLoved rhythm sticks.');
  });

  it('exports clean Plain Text by stripping Markdown syntax for school portals', () => {
    const markdown = [
      '### Overview',
      '',
      'Maya showed **wonderful** _confidence_ and `steady` focus!',
      '',
      '### Social & Self-Help',
      '',
      '> "We can build a bridge together!"',
      '',
      '* Shared blocks with [Leo](https://example.com)',
      '* Helped clean up ~~messy~~ tables',
      '',
      '---',
      '',
      '1. Zipped jacket independently',
      '2. Carried tray safely',
    ].join('\n');

    const plain = markdownToPlainText(markdown);
    expect(plain).not.toContain('###');
    expect(plain).not.toContain('**');
    expect(plain).not.toContain('~~');
    expect(plain).not.toContain('`');
    expect(plain).not.toContain('https://example.com');
    expect(plain).not.toContain('---');
    expect(plain).toContain('Overview');
    expect(plain).toContain('Maya showed wonderful confidence and steady focus!');
    expect(plain).toContain('Social & Self-Help');
    expect(plain).toContain('"We can build a bridge together!"');
    expect(plain).toContain('- Shared blocks with Leo');
    expect(plain).toContain('- Helped clean up messy tables');
    expect(plain).toContain('1. Zipped jacket independently');
  });
});

it('counts words in bilingual narratives without relying on spaces', () => {
  expect(reportWordCount(' ')).toBe('Empty');
  expect(reportWordCount('Wonderful!')).toBe('1 word');
  expect(parseInt(reportWordCount('今天我们一起画画。'))).toBeGreaterThan(1);
});
