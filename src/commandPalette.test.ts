import fs from 'node:fs';
import path from 'node:path';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { createTestVault, openLibraryAll } from './test/testVaultHarness';

afterEach(() => {
  vi.useRealTimers();
});

async function mountSeededApp(vaultName: string) {
  const ctx = await createTestVault({
    vaultName,
    seed: {
      themes: [
        { key: 'senses', name: 'The Senses', color: 'emerald', icon: 'sparkles' },
        { key: 'weather', name: '天气 Weather', color: 'sky', icon: 'sun' },
      ],
      lessons: [
        {
          key: 'l-senses',
          title: 'Listening Walk',
          aimsMarkdown: 'Explore outdoor sounds together',
          themeKeys: ['senses'],
          tags: ['Music'],
          props: ['tambourine', 'blindfolds'],
        },
        {
          key: 'l-weather',
          title: '天气歌 Weather Song',
          aimsMarkdown: 'Sing sunny and rainy verses',
          themeKeys: ['weather'],
          tags: ['Songs'],
        },
      ],
      fileAssets: [
        {
          key: 'a-flashcards',
          filename: 'senses_flashcards.pdf',
          title: 'Senses Flashcards',
          content: '%PDF-1.4\n%fake senses flashcards\n',
          themeKeys: ['senses'],
          tagNames: ['Flashcards'],
          lessonKey: 'l-senses',
        },
        {
          key: 'a-rain',
          filename: 'raindrop_template.pdf',
          title: 'Raindrop Craft Template',
          content: '%PDF-1.4\n%fake raindrop\n',
          themeKeys: ['weather'],
          tagNames: ['Craft'],
        },
        {
          key: 'a-hat',
          filename: 'hat.pdf',
          title: 'Paper Hat Cutout',
          content: '%PDF-1.4\n%fake hat\n',
          themeKeys: ['weather'],
        },
      ],
      textAssets: [
        {
          key: 'a-text',
          title: 'Circle Time Warmup Chant',
          notesMarkdown: 'Clap twice and say hello',
          themeKeys: ['senses'],
        },
      ],
    },
  });

  // Create an Asset Group containing a-rain and a-hat
  const rainId = ctx.assets['a-rain'].id;
  const hatId = ctx.assets['a-hat'].id;
  const group = await ctx.bridge.mutate({
    op: 'createAssetGroup',
    input: {
      title: 'Rainy Day Craft Set',
      assetIds: [rainId, hatId],
    },
  });

  // Seed Calendar Event & Todos (1 open, 1 completed)
  const calEvent = await ctx.bridge.mutate({
    op: 'createCalendarEvent',
    input: {
      title: 'Autumn Assembly',
      startDate: '2026-10-15',
      color: 'amber',
      notes: 'Bring tambourine for opening song',
    },
  });

  const openTodo = await ctx.bridge.mutate({
    op: 'createCalendarTodo',
    input: {
      title: 'Order autumn stickers',
      dueDate: '2026-10-12',
      eventId: calEvent.id,
    },
  });

  const doneTodo = await ctx.bridge.mutate({
    op: 'createCalendarTodo',
    input: {
      title: 'Order autumn ribbons',
      dueDate: '2026-10-10',
    },
  });
  await ctx.bridge.mutate({
    op: 'setCalendarTodoCompleted',
    input: {
      id: doneTodo.id,
      completed: true,
    },
  });

  // Drop 2 real files into Inbox on disk
  const vaultPath = ctx.vaultInfo!.path;
  const inboxDir = path.join(vaultPath, 'inbox');
  fs.mkdirSync(path.join(inboxDir, 'FridayPrep'), { recursive: true });
  fs.writeFileSync(path.join(inboxDir, 'alpha_worksheet.pdf'), '%PDF-1.4\nalpha');
  fs.writeFileSync(path.join(inboxDir, 'FridayPrep', 'beta_song.pdf'), '%PDF-1.4\nbeta');

  const view = render(App, {
    props: {
      vault: ctx.vault,
      shell: ctx.shell,
      pdf: ctx.pdf,
    },
  });

  // Wait for Vault shell to finish initial hydration
  await screen.findByTestId('sidebar-command-palette-trigger');

  return { ctx, view, group, calEvent, openTodo, doneTodo };
}

describe('Global Command Palette & Tier 2 Vim Shortcuts', () => {
  it('opens Search Mode via ⌘K, /, and sidebar button; runs Rust fuzzy + CJK search with highlights and match hints', async () => {
    const user = userEvent.setup();
    await mountSeededApp('CommandPaletteSearchVault');

    // 1. Click subtle sidebar ⌘K trigger
    await user.click(screen.getByTestId('sidebar-command-palette-trigger'));
    let modal = await screen.findByTestId('command-palette-modal');
    expect(modal).toHaveAttribute('data-palette-mode', 'search');

    // Empty state falls back to Recently Updated Lessons & Assets
    await waitFor(() => {
      expect(within(modal).getByText('Recently Updated Lessons')).toBeInTheDocument();
      expect(within(modal).getByText('Senses Flashcards')).toBeInTheDocument();
    });

    // Fuzzy subsequence match ("snfl" -> "Senses Flashcards") with inline highlight marks
    const input = within(modal).getByTestId('command-palette-input');
    await user.type(input, 'snfl');

    await waitFor(() => {
      const options = within(modal).getAllByTestId('command-palette-option');
      expect(options.some((el) => /Senses Flashcards/.test(el.textContent ?? ''))).toBe(true);
      expect(within(modal).getAllByTestId('palette-highlight').length).toBeGreaterThan(0);
    });

    // Search by Prop surfaces Lesson with "Prop: tambourine" match hint
    await user.clear(input);
    await user.type(input, 'tambourine');
    await waitFor(() => {
      expect(within(modal).getByText(/Prop: tambourine/i)).toBeInTheDocument();
    });

    // Search by CJK finds bilingual Weather lesson & theme
    await user.clear(input);
    await user.type(input, '天气');
    await waitFor(() => {
      const options = within(modal).getAllByTestId('command-palette-option');
      expect(options.some((el) => /天气歌 Weather Song/.test(el.textContent ?? ''))).toBe(true);
      expect(options.some((el) => /天气 Weather/.test(el.textContent ?? ''))).toBe(true);
    });

    // Search Mode strictly excludes commands (e.g. searching "Settings" never shows "Open Settings: Print Profiles")
    await user.clear(input);
    await user.type(input, 'Settings');
    await waitFor(() => {
      expect(within(modal).queryByText(/Open Settings: Print Profiles/i)).not.toBeInTheDocument();
    });

    // Escape closes palette
    await fireEvent.keyDown(input, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('command-palette-modal')).not.toBeInTheDocument();
    });

    // `/` opens Search Mode outside inputs
    await fireEvent.keyDown(window, { key: '/' });
    modal = await screen.findByTestId('command-palette-modal');
    expect(modal).toHaveAttribute('data-palette-mode', 'search');
  });

  it('opens Assets and Asset Groups in-place over Timetable without navigating away, supports ⌘Enter Quick Look, and records session recents', async () => {
    const user = userEvent.setup();
    const { ctx } = await mountSeededApp('CommandPaletteInPlaceVault');

    // Navigate to Timetable via ⌘2
    await fireEvent.keyDown(window, { key: '2', metaKey: true });
    const timetableNav = screen.getByRole('button', { name: /^timetable$/i });
    await waitFor(() => {
      expect(timetableNav).toHaveAttribute('aria-current', 'page');
    });

    // Open Search Mode via ⌘K and open Asset in-place
    await fireEvent.keyDown(window, { key: 'k', metaKey: true });
    const modal = await screen.findByTestId('command-palette-modal');
    const input = within(modal).getByTestId('command-palette-input');
    await user.type(input, 'Senses Flashcards');

    await waitFor(() => {
      const opts = within(modal).getAllByTestId('command-palette-option');
      expect(opts[0]).toHaveAttribute('data-row-type', 'asset');
    });

    await fireEvent.keyDown(input, { key: 'Enter' });

    // Palette closes, AssetInspectorDrawer opens IN-PLACE, and we are STILL on Timetable!
    await waitFor(() => {
      expect(screen.queryByTestId('command-palette-modal')).not.toBeInTheDocument();
      expect(screen.getByTestId('asset-inspector-drawer')).toBeInTheDocument();
    });
    expect(timetableNav).toHaveAttribute('aria-current', 'page');

    // Opening ⌘K while AssetInspectorDrawer is open works and shows Recently Opened
    await fireEvent.keyDown(window, { key: 'k', metaKey: true });
    const modal2 = await screen.findByTestId('command-palette-modal');
    await waitFor(() => {
      expect(within(modal2).getByText('Recently Opened')).toBeInTheDocument();
      expect(within(modal2).getByText('Senses Flashcards')).toBeInTheDocument();
    });

    // Pressing ⌘Enter on highlighted file Asset triggers native Quick Look!
    const input2 = within(modal2).getByTestId('command-palette-input');
    await fireEvent.keyDown(input2, { key: 'Enter', metaKey: true });
    await waitFor(() => {
      const calls = ctx.shell.getQuickLookCalls();
      expect(calls.length).toBeGreaterThan(0);
      expect(calls[0]?.assetId).toBe(ctx.assets['a-flashcards'].id);
    });

    // Open Asset Group in-place without leaving Timetable
    await fireEvent.keyDown(window, { key: 'k', metaKey: true });
    const modal3 = await screen.findByTestId('command-palette-modal');
    const input3 = within(modal3).getByTestId('command-palette-input');
    await user.type(input3, 'Rainy Day Craft');
    await waitFor(() => {
      const opts = within(modal3).getAllByTestId('command-palette-option');
      expect(opts.some((el) => el.getAttribute('data-row-type') === 'assetGroup')).toBe(true);
    });
    await fireEvent.keyDown(input3, { key: 'Enter' });

    await waitFor(() => {
      expect(screen.getByTestId('asset-group-inspector-drawer')).toBeInTheDocument();
    });
    expect(timetableNav).toHaveAttribute('aria-current', 'page');
  });

  it('switches smoothly between Search Mode and > Command Mode, shows keycaps, supports ⌃J/⌃K, IME guard, and runs commands', async () => {
    const user = userEvent.setup();
    await mountSeededApp('CommandPaletteCommandsVault');

    // Open directly in Command Mode with ⌘⇧P
    await fireEvent.keyDown(window, { key: 'P', metaKey: true, shiftKey: true });
    const modal = await screen.findByTestId('command-palette-modal');
    expect(modal).toHaveAttribute('data-palette-mode', 'command');

    const input = within(modal).getByTestId('command-palette-input') as HTMLInputElement;
    expect(input.value).toBe('>');

    // Shows right-aligned macOS + Vim keycap badges
    expect(within(modal).getAllByTestId('palette-keycap').length).toBeGreaterThan(0);

    // Backspacing `>` switches cleanly to Search Mode
    await user.clear(input);
    await waitFor(() => {
      expect(modal).toHaveAttribute('data-palette-mode', 'search');
    });

    // Typing `>` returns cleanly to Command Mode
    await user.type(input, '>');
    await waitFor(() => {
      expect(modal).toHaveAttribute('data-palette-mode', 'command');
    });

    // ⌃J moves active selection down; ⌃K moves it back up; Home/End jump to ends from input
    const options = within(modal).getAllByTestId('command-palette-option');
    expect(options[0]).toHaveAttribute('aria-selected', 'true');
    expect(options[0]).toHaveAttribute('tabindex', '-1');

    await fireEvent.keyDown(input, { key: 'j', ctrlKey: true });
    expect(options[1]).toHaveAttribute('aria-selected', 'true');
    expect(input).toHaveAttribute('aria-activedescendant', options[1].id);

    await fireEvent.keyDown(input, { key: 'End' });
    expect(options[options.length - 1]).toHaveAttribute('aria-selected', 'true');

    await fireEvent.keyDown(input, { key: 'Home' });
    expect(options[0]).toHaveAttribute('aria-selected', 'true');

    await fireEvent.keyDown(input, { key: 'k', ctrlKey: true });
    expect(options[options.length - 1]).toHaveAttribute('aria-selected', 'true');

    await fireEvent.keyDown(input, { key: 'j', ctrlKey: true });
    expect(options[0]).toHaveAttribute('aria-selected', 'true');

    // IME composing Enter does NOT execute or close
    const composingEnter = new KeyboardEvent('keydown', {
      key: 'Enter',
      isComposing: true,
      bubbles: true,
      cancelable: true,
    });
    input.dispatchEvent(composingEnter);
    expect(screen.getByTestId('command-palette-modal')).toBeInTheDocument();

    // Alias filtering (`> printers` -> Open Settings: Printers)
    await user.type(input, 'printers');
    await waitFor(() => {
      const filtered = within(modal).getAllByTestId('command-palette-option');
      expect(filtered[0]).toHaveTextContent(/Open Settings: Printers/i);
    });

    await fireEvent.keyDown(input, { key: 'Enter' });

    // Settings modal opens and suppresses ⌘K while open (blocking modal focus guard)
    await waitFor(() => {
      expect(screen.queryByTestId('command-palette-modal')).not.toBeInTheDocument();
      expect(screen.getByRole('dialog', { name: /settings/i })).toBeInTheDocument();
    });

    await fireEvent.keyDown(window, { key: 'k', metaKey: true });
    expect(screen.queryByTestId('command-palette-modal')).not.toBeInTheDocument();
  });

  it('navigates to Todo via Search Mode and supports Vim g-chords plus workspace h/l and j/k keys', async () => {
    const user = userEvent.setup();
    await mountSeededApp('CommandPaletteNavVimVault');

    // 1. Vim `g c` chord shows indicator then navigates to Calendar
    await fireEvent.keyDown(window, { key: 'g' });
    expect(await screen.findByTestId('vim-chord-indicator')).toBeInTheDocument();
    await fireEvent.keyDown(window, { key: 'c' });

    await screen.findByTestId('calendar-workspace');
    expect(screen.queryByTestId('vim-chord-indicator')).not.toBeInTheDocument();

    // Calendar Tier 2 Vim `l` / `h` steps next/prev month
    const monthLabel = screen.getByTestId('calendar-month-label');
    const initialMonthText = monthLabel.textContent;
    await fireEvent.keyDown(window, { key: 'l' });
    await waitFor(() => {
      expect(monthLabel.textContent).not.toBe(initialMonthText);
    });
    await fireEvent.keyDown(window, { key: 'h' });
    await waitFor(() => {
      expect(monthLabel.textContent).toBe(initialMonthText);
    });

    // 2. Vim `g i` navigates to Inbox and `j` / `k` steps Inbox queue
    await fireEvent.keyDown(window, { key: 'g' });
    await fireEvent.keyDown(window, { key: 'i' });
    const inboxQueue = await screen.findByTestId('inbox-queue');
    expect(inboxQueue).toBeInTheDocument();

    const getSelectedInboxText = () =>
      inboxQueue.querySelector('[aria-current="true"]')?.textContent ??
      screen.getByRole('heading', { level: 2 }).textContent;
    const firstInbox = getSelectedInboxText();
    await fireEvent.keyDown(window, { key: 'j' });
    await waitFor(() => {
      expect(getSelectedInboxText()).not.toBe(firstInbox);
    });
    await fireEvent.keyDown(window, { key: 'k' });
    await waitFor(() => {
      expect(getSelectedInboxText()).toBe(firstInbox);
    });

    // 3. Search Mode opens a Todo directly in Calendar inspector drawer
    await fireEvent.keyDown(window, { key: 'k', metaKey: true });
    const modal = await screen.findByTestId('command-palette-modal');
    const input = within(modal).getByTestId('command-palette-input');
    await user.type(input, 'autumn stickers');

    await waitFor(() => {
      const opts = within(modal).getAllByTestId('command-palette-option');
      expect(opts[0]).toHaveAttribute('data-row-type', 'calendarTodo');
    });
    await fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByTestId('calendar-workspace');
    await waitFor(() => {
      expect(screen.getByTestId('calendar-todo-inspector-drawer')).toBeInTheDocument();
    });
  });

  it('does not render or activate stale search results during debounce and restores focus on Escape', async () => {
    await mountSeededApp('CommandPaletteDebounceFocusVault');
    await openLibraryAll();

    // Focus the top-bar search input, open palette via ⌘K, and verify Escape restores focus to it
    const searchInputs = screen.getAllByRole('searchbox');
    const priorInput = searchInputs[0] as HTMLInputElement;
    priorInput.focus();
    expect(document.activeElement).toBe(priorInput);

    await fireEvent.keyDown(priorInput, { key: 'k', metaKey: true });
    const modal = await screen.findByTestId('command-palette-modal');
    const paletteInput = within(modal).getByTestId('command-palette-input');

    // Wait for initial empty-state fallback results to populate
    await waitFor(() => {
      expect(within(modal).getByText('Senses Flashcards')).toBeInTheDocument();
    });

    // Immediately change input to a query that has not yet settled (65ms debounce)
    await fireEvent.input(paletteInput, { target: { value: 'zzzz_no_match' } });

    // Stale fallback results must not remain visible or activatable during debounce
    expect(within(modal).queryByText('Senses Flashcards')).not.toBeInTheDocument();
    await fireEvent.keyDown(paletteInput, { key: 'Enter' });
    expect(screen.getByTestId('command-palette-modal')).toBeInTheDocument();
    expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();

    // Escape closes palette and restores focus to priorInput
    await fireEvent.keyDown(paletteInput, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('command-palette-modal')).not.toBeInTheDocument();
    });
    expect(document.activeElement).toBe(priorInput);
  });
});
