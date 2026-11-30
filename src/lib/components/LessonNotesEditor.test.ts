import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import LessonNotesEditor from './LessonNotesEditor.svelte';

describe('LessonNotesEditor', () => {
  it('loads Markdown faithfully into formatted headings, bold, italic, bulleted lists, and numbered lists', async () => {
    const onSave = vi.fn();
    const initialMarkdown = [
      '## Learning Aims',
      '',
      'Practice **steady beat** and *soft singing*.',
      '',
      '- Clap on beats 1 and 3',
      '- Tap knees on beats 2 and 4',
      '',
      '1. Gather in a circle',
      '2. Pass the tambourine',
    ].join('\n');

    const { container } = render(LessonNotesEditor, {
      lessonId: 'l-1',
      markdown: initialMarkdown,
      debounceMs: 50,
      onSave,
    });

    const editorEl = await screen.findByRole('textbox', { name: /learning aims & notes/i });
    expect(editorEl).toBeInTheDocument();

    expect(container.querySelector('h2')).toHaveTextContent('Learning Aims');
    expect(container.querySelector('strong')).toHaveTextContent('steady beat');
    expect(container.querySelector('em')).toHaveTextContent('soft singing');
    expect(Array.from(container.querySelectorAll('ul li')).map((li) => li.textContent)).toEqual([
      'Clap on beats 1 and 3',
      'Tap knees on beats 2 and 4',
    ]);
    expect(Array.from(container.querySelectorAll('ol li')).map((li) => li.textContent)).toEqual([
      'Gather in a circle',
      'Pass the tambourine',
    ]);
    expect(onSave).not.toHaveBeenCalled();
  });

  it('supports formatting toolbar actions (heading, bold, italic, bulleted list, numbered list) and serializes to clean Markdown', async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();

    render(LessonNotesEditor, {
      lessonId: 'l-1',
      markdown: 'Warm up song',
      debounceMs: 40,
      onSave,
    });

    await screen.findByRole('textbox', { name: /learning aims & notes/i });

    // Toolbar controls exist for headings, bold, italic, bulleted list, numbered list
    const headingBtn = screen.getByRole('button', { name: /heading 2/i });
    expect(screen.getByRole('button', { name: /heading 3/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /bold/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /italic/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /bulleted list/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /numbered list/i })).toBeInTheDocument();

    // Toggle Heading 2 on the initial paragraph
    await user.click(headingBtn);

    await waitFor(
      () => {
        expect(onSave).toHaveBeenCalled();
      },
      { timeout: 1500 }
    );

    const [savedLessonId, savedMarkdown] = onSave.mock.calls.at(-1) as [string, string];
    expect(savedLessonId).toBe('l-1');
    expect(savedMarkdown.trim()).toBe('## Warm up song');
  });

  it('debounces rapid edits into a single auto-save call without a Save button', async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();

    render(LessonNotesEditor, {
      lessonId: 'l-1',
      markdown: 'Intro activity',
      debounceMs: 120,
      onSave,
    });

    await screen.findByRole('textbox', { name: /learning aims & notes/i });
    expect(screen.queryByRole('button', { name: /^save$/i })).not.toBeInTheDocument();

    // Rapidly toggle Heading 2 then Bulleted list within the debounce window
    await user.click(screen.getByRole('button', { name: /heading 2/i }));
    await user.click(screen.getByRole('button', { name: /bulleted list/i }));

    // Should not have saved synchronously before debounce completes
    expect(onSave).not.toHaveBeenCalled();

    await waitFor(
      () => {
        expect(onSave).toHaveBeenCalledTimes(1);
      },
      { timeout: 1500 }
    );

    const [savedLessonId, savedMarkdown] = onSave.mock.calls[0] as [string, string];
    expect(savedLessonId).toBe('l-1');
    expect(savedMarkdown.trim()).toBe('- Intro activity');
  });

  it('flushes pending debounced edits immediately when unmounted (navigating away)', async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();

    const { unmount } = render(LessonNotesEditor, {
      lessonId: 'l-1',
      markdown: 'Circle song',
      debounceMs: 5000,
      onSave,
    });

    await screen.findByRole('textbox', { name: /learning aims & notes/i });
    await user.click(screen.getByRole('button', { name: /numbered list/i }));

    // Debounce is 5s, so nothing saved yet
    expect(onSave).not.toHaveBeenCalled();

    // Unmounting must flush immediately
    unmount();

    expect(onSave).toHaveBeenCalledTimes(1);
    const [savedLessonId, savedMarkdown] = onSave.mock.calls[0] as [string, string];
    expect(savedLessonId).toBe('l-1');
    expect(savedMarkdown.trim()).toBe('1. Circle song');
  });

  it('flushes pending edits to the previous Lesson and loads the new Lesson without leaking notes on switch', async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();

    const { rerender, container } = render(LessonNotesEditor, {
      lessonId: 'l-1',
      markdown: 'Lesson One notes',
      debounceMs: 5000,
      onSave,
    });

    await screen.findByRole('textbox', { name: /learning aims & notes/i });
    expect(container).toHaveTextContent('Lesson One notes');

    // Edit Lesson 1 (pending debounce = 5s)
    await user.click(screen.getByRole('button', { name: /heading 2/i }));
    expect(onSave).not.toHaveBeenCalled();

    // Switch to Lesson 2
    await rerender({
      lessonId: 'l-2',
      markdown: '### Lesson Two\n\n- Bring rainsticks',
      debounceMs: 5000,
      onSave,
    });

    // Pending edit was flushed to l-1, NOT l-2
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave.mock.calls[0][0]).toBe('l-1');
    expect((onSave.mock.calls[0][1] as string).trim()).toBe('## Lesson One notes');

    // Editor now shows Lesson 2 cleanly with no leaked Lesson 1 text
    expect(container.querySelector('h3')).toHaveTextContent('Lesson Two');
    expect(container.querySelector('ul li')).toHaveTextContent('Bring rainsticks');
    expect(container).not.toHaveTextContent('Lesson One notes');

    // Switching to an empty Lesson 3 clears the editor cleanly without triggering a save
    await rerender({
      lessonId: 'l-3',
      markdown: '',
      debounceMs: 5000,
      onSave,
    });

    expect(container).not.toHaveTextContent('Lesson Two');
    expect(container).not.toHaveTextContent('Bring rainsticks');
    expect(onSave).toHaveBeenCalledTimes(1);
  });
});
