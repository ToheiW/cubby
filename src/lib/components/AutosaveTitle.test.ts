import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import AutosaveTitle from './AutosaveTitle.svelte';

describe('AutosaveTitle', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('debounces rapid title edits and saves once after debounceMs', async () => {
    const onSave = vi.fn().mockResolvedValue('Updated Lesson');

    render(AutosaveTitle, {
      documentId: 'doc-1',
      title: 'Original Lesson',
      ariaLabel: 'Lesson title',
      placeholder: 'Untitled Lesson',
      debounceMs: 350,
      onSave,
    });

    const input = screen.getByLabelText('Lesson title') as HTMLInputElement;
    expect(input.value).toBe('Original Lesson');

    await fireEvent.input(input, { target: { value: 'Updated' } });
    vi.advanceTimersByTime(200);
    expect(onSave).not.toHaveBeenCalled();

    await fireEvent.input(input, { target: { value: 'Updated Lesson' } });
    vi.advanceTimersByTime(349);
    expect(onSave).not.toHaveBeenCalled();

    vi.advanceTimersByTime(1);
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith('doc-1', 'Updated Lesson');
  });

  it('flushes pending edits immediately on blur without double-saving when the timer elapses', async () => {
    const onSave = vi.fn().mockResolvedValue('Blurred Title');

    render(AutosaveTitle, {
      documentId: 'doc-1',
      title: 'Initial Title',
      ariaLabel: 'Asset title',
      debounceMs: 350,
      onSave,
    });

    const input = screen.getByLabelText('Asset title');
    await fireEvent.input(input, { target: { value: 'Blurred Title' } });
    expect(onSave).not.toHaveBeenCalled();

    await fireEvent.blur(input);
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith('doc-1', 'Blurred Title');

    vi.advanceTimersByTime(500);
    expect(onSave).toHaveBeenCalledTimes(1);
  });

  it('flushes pending edits immediately on unmount', async () => {
    const onSave = vi.fn().mockResolvedValue('Saved On Unmount');

    const { unmount } = render(AutosaveTitle, {
      documentId: 'doc-1',
      title: 'Initial Title',
      ariaLabel: 'Lesson title',
      debounceMs: 5000,
      onSave,
    });

    const input = screen.getByLabelText('Lesson title');
    await fireEvent.input(input, { target: { value: 'Saved On Unmount' } });
    expect(onSave).not.toHaveBeenCalled();

    unmount();
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith('doc-1', 'Saved On Unmount');
  });

  it('flushes pending edits to the previous documentId when switching documents', async () => {
    const onSave = vi.fn().mockResolvedValue('Doc 1 Edited');

    const { rerender } = render(AutosaveTitle, {
      documentId: 'doc-1',
      title: 'Doc 1',
      ariaLabel: 'Lesson title',
      debounceMs: 5000,
      onSave,
    });

    const input = screen.getByLabelText('Lesson title') as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'Doc 1 Edited' } });
    expect(onSave).not.toHaveBeenCalled();

    await rerender({
      documentId: 'doc-2',
      title: 'Doc 2',
      ariaLabel: 'Lesson title',
      debounceMs: 5000,
      onSave,
    });

    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith('doc-1', 'Doc 1 Edited');
    expect(input.value).toBe('Doc 2');
  });

  it('suppresses pending saves on debounce, flush, and unmount after cancelPending()', async () => {
    const onSave = vi.fn();

    const { component, unmount } = render(AutosaveTitle, {
      documentId: 'doc-1',
      title: 'About to Delete',
      ariaLabel: 'Lesson title',
      debounceMs: 350,
      onSave,
    });

    const input = screen.getByLabelText('Lesson title');
    await fireEvent.input(input, { target: { value: 'Unsaved Edit' } });

    component.cancelPending();
    component.flush();
    vi.advanceTimersByTime(1000);
    unmount();

    expect(onSave).not.toHaveBeenCalled();
  });

  it('skips redundant saves when a non-blank title matches the last persisted trimmed title', async () => {
    const onSave = vi.fn().mockResolvedValue('Rhythm Circle');

    render(AutosaveTitle, {
      documentId: 'doc-1',
      title: 'Rhythm Circle',
      ariaLabel: 'Lesson title',
      debounceMs: 350,
      onSave,
    });

    const input = screen.getByLabelText('Lesson title');
    await fireEvent.input(input, { target: { value: '  Rhythm Circle  ' } });
    await fireEvent.blur(input);

    expect(onSave).not.toHaveBeenCalled();

    // Save a new title, verify returned persisted title updates baseline for subsequent skips
    await fireEvent.input(input, { target: { value: '  Steady Beat  ' } });
    await fireEvent.blur(input);
    await Promise.resolve();
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith('doc-1', '  Steady Beat  ');

    // Editing to match returned persisted title ('Rhythm Circle') skips save
    await fireEvent.input(input, { target: { value: 'Rhythm Circle' } });
    await fireEvent.blur(input);
    expect(onSave).toHaveBeenCalledTimes(1);
  });

  it('passes blank and whitespace-only edits through to onSave for backend validation', async () => {
    const onSave = vi.fn().mockResolvedValue(null);

    render(AutosaveTitle, {
      documentId: 'doc-1',
      title: 'Valid Title',
      ariaLabel: 'Lesson title',
      debounceMs: 350,
      onSave,
    });

    const input = screen.getByLabelText('Lesson title');
    await fireEvent.input(input, { target: { value: '   ' } });
    await fireEvent.blur(input);

    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith('doc-1', '   ');
  });

  it('syncs external title updates when there is no local pending edit', async () => {
    const onSave = vi.fn();

    const { rerender } = render(AutosaveTitle, {
      documentId: 'doc-1',
      title: 'Initial Title',
      ariaLabel: 'Asset title',
      debounceMs: 350,
      onSave,
    });

    const input = screen.getByLabelText('Asset title') as HTMLInputElement;
    expect(input.value).toBe('Initial Title');

    await rerender({
      documentId: 'doc-1',
      title: 'Externally Renamed',
      ariaLabel: 'Asset title',
      debounceMs: 350,
      onSave,
    });

    expect(input.value).toBe('Externally Renamed');
    expect(onSave).not.toHaveBeenCalled();

    // Local pending edit is not overwritten by external prop update
    await fireEvent.input(input, { target: { value: 'Local Draft' } });
    await rerender({
      documentId: 'doc-1',
      title: 'Another External Update',
      ariaLabel: 'Asset title',
      debounceMs: 350,
      onSave,
    });

    expect(input.value).toBe('Local Draft');
  });
});
