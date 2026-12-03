import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import NotesEditor from './NotesEditor.svelte';

describe('NotesEditor', () => {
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

    const { container } = render(NotesEditor, {
      documentId: 'doc-1',
      markdown: initialMarkdown,
      ariaLabel: 'Learning Aims & Notes',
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

    render(NotesEditor, {
      documentId: 'doc-1',
      markdown: 'Warm up song',
      ariaLabel: 'Notes',
      debounceMs: 40,
      onSave,
    });

    await screen.findByRole('textbox', { name: /^notes$/i });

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

    const [savedDocumentId, savedMarkdown] = onSave.mock.calls.at(-1) as [string, string];
    expect(savedDocumentId).toBe('doc-1');
    expect(savedMarkdown.trim()).toBe('## Warm up song');
  });

  it('debounces rapid edits into a single auto-save call without a Save button', async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();

    render(NotesEditor, {
      documentId: 'doc-1',
      markdown: 'Intro activity',
      debounceMs: 120,
      onSave,
    });

    await screen.findByRole('textbox', { name: /^notes$/i });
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

    const [savedDocumentId, savedMarkdown] = onSave.mock.calls[0] as [string, string];
    expect(savedDocumentId).toBe('doc-1');
    expect(savedMarkdown.trim()).toBe('- Intro activity');
  });

  it('flushes pending debounced edits immediately when unmounted (navigating away)', async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();

    const { unmount } = render(NotesEditor, {
      documentId: 'doc-1',
      markdown: 'Circle song',
      debounceMs: 5000,
      onSave,
    });

    await screen.findByRole('textbox', { name: /^notes$/i });
    await user.click(screen.getByRole('button', { name: /numbered list/i }));

    // Debounce is 5s, so nothing saved yet
    expect(onSave).not.toHaveBeenCalled();

    // Unmounting must flush immediately
    unmount();

    expect(onSave).toHaveBeenCalledTimes(1);
    const [savedDocumentId, savedMarkdown] = onSave.mock.calls[0] as [string, string];
    expect(savedDocumentId).toBe('doc-1');
    expect(savedMarkdown.trim()).toBe('1. Circle song');
  });

  it('flushes pending edits to the previous document and loads the new document without leaking notes on switch', async () => {
    const user = userEvent.setup();
    const onSave = vi.fn();

    const { rerender, container } = render(NotesEditor, {
      documentId: 'doc-1',
      markdown: 'Document One notes',
      debounceMs: 5000,
      onSave,
    });

    await screen.findByRole('textbox', { name: /^notes$/i });
    expect(container).toHaveTextContent('Document One notes');

    // Edit Document 1 (pending debounce = 5s)
    await user.click(screen.getByRole('button', { name: /heading 2/i }));
    expect(onSave).not.toHaveBeenCalled();

    // Switch to Document 2
    await rerender({
      documentId: 'doc-2',
      markdown: '### Document Two\n\n- Bring rainsticks',
      debounceMs: 5000,
      onSave,
    });

    // Pending edit was flushed to doc-1, NOT doc-2
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave.mock.calls[0][0]).toBe('doc-1');
    expect((onSave.mock.calls[0][1] as string).trim()).toBe('## Document One notes');

    // Editor now shows Document 2 cleanly with no leaked Document 1 text
    expect(container.querySelector('h3')).toHaveTextContent('Document Two');
    expect(container.querySelector('ul li')).toHaveTextContent('Bring rainsticks');
    expect(container).not.toHaveTextContent('Document One notes');

    // Switching to an empty Document 3 clears the editor cleanly without triggering a save
    await rerender({
      documentId: 'doc-3',
      markdown: '',
      debounceMs: 5000,
      onSave,
    });

    expect(container).not.toHaveTextContent('Document Two');
    expect(container).not.toHaveTextContent('Bring rainsticks');
    expect(onSave).toHaveBeenCalledTimes(1);
  });

  it('preserves editor DOM node and focus when markdown prop echoes back after autosave', async () => {
    const onSave = vi.fn();

    const { rerender } = render(NotesEditor, {
      documentId: 'doc-1',
      markdown: '',
      ariaLabel: 'Asset notes',
      debounceMs: 40,
      onSave,
    });

    const notesBox = await screen.findByRole('textbox', { name: /asset notes/i });
    notesBox.focus();
    expect(notesBox).toHaveFocus();

    notesBox.innerHTML = '<p>Cut along the gold border.</p>';
    fireEvent.input(notesBox);

    await waitFor(
      () => {
        expect(onSave).toHaveBeenCalledTimes(1);
      },
      { timeout: 1500 }
    );

    const [, savedMarkdown] = onSave.mock.calls[0] as [string, string];

    await rerender({
      documentId: 'doc-1',
      markdown: savedMarkdown,
      ariaLabel: 'Asset notes',
      debounceMs: 40,
      onSave,
    });

    expect(notesBox.isConnected).toBe(true);
    expect(screen.getByRole('textbox', { name: /asset notes/i })).toBe(notesBox);
    expect(notesBox).toHaveFocus();
  });
});
