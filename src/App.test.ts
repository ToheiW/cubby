import fs from 'node:fs';
import path from 'node:path';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { createTestVault, openLibraryAll, renderApp, renderLibraryApp } from './test/testVaultHarness';
import { readZipEntryNames, readZipTextEntry } from './test/zipUtils';
import App from './App.svelte';

describe('App walking skeleton & Vault picker flows', () => {
  it('shows the Vault picker on first launch and opens a new empty Vault when created', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { createVault: false });
    ctx.shell.queueFolderResponse(path.join(ctx.paths.vaultsDir, 'MyTeachingVault'));

    const createBtn = await screen.findByRole('button', { name: /create new vault/i });
    expect(screen.getByRole('button', { name: /open existing vault/i })).toBeInTheDocument();

    await user.click(createBtn);

    const switcher = await screen.findByRole('button', { name: /switch vault/i });
    expect(switcher).toHaveTextContent('MyTeachingVault');
    expect(await screen.findByTestId('timetable-empty-setup')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^All$/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /no theme/i })).toBeInTheDocument();

    await openLibraryAll();
    expect(screen.getByRole('tab', { name: /^Assets$/i })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByText(/no assets in all yet/i)).toBeInTheDocument();
  });

  it('auto-opens the last active Vault on launch and lets the user switch sidebar views', async () => {
    const user = userEvent.setup();
    await renderApp(App, { vaultName: 'AutumnVault' });

    expect(await screen.findByRole('button', { name: /switch vault/i })).toHaveTextContent(
      'AutumnVault'
    );
    expect(screen.queryByRole('button', { name: /create new vault/i })).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /no theme/i }));
    expect(screen.getByRole('heading', { name: /no theme/i })).toBeInTheDocument();
  });

  it('falls back to the Vault picker with a clear message when the saved Vault folder is missing', async () => {
    const ctx = await createTestVault({ createVault: false });
    const missingPath = path.join(ctx.paths.vaultsDir, 'DeletedVault');
    await ctx.bridge.setLastVaultPath(missingPath);

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    expect(await screen.findByRole('button', { name: /create new vault/i })).toBeInTheDocument();
    expect(screen.getByText(/could not be found/i)).toBeInTheDocument();
    expect(screen.getByText(missingPath)).toBeInTheDocument();
  });

  it('displays the actual error message in VaultPicker when startup fails for a non-missing reason', async () => {
    const ctx = await createTestVault({ createVault: false });
    const brokenPath = await ctx.bridge.writeCorruptVault('BrokenVault', 'missingDb');
    await ctx.bridge.setLastVaultPath(brokenPath);

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    expect(await screen.findByRole('button', { name: /create new vault/i })).toBeInTheDocument();
    expect(screen.queryByText(/could not be found/i)).not.toBeInTheDocument();
    expect(
      screen.getByText(/Selected folder is not an existing Vault \(missing vault\.db\)/i)
    ).toBeInTheDocument();
    expect(screen.getByText((text) => text.includes(brokenPath))).toBeInTheDocument();
  });

  it('switches to another existing Vault from the Vault switcher in the shell without restarting', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ createVault: false });

    // Create VaultTwo first, then VaultOne so config.json points to VaultOne on launch
    const vaultTwo = await ctx.bridge.session({
      op: 'createVault',
      path: path.join(ctx.paths.vaultsDir, 'VaultTwo'),
    });
    await ctx.bridge.session({
      op: 'createVault',
      path: path.join(ctx.paths.vaultsDir, 'VaultOne'),
    });
    ctx.shell.queueFolderResponse(vaultTwo.path);

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    const switcher = await screen.findByRole('button', { name: /switch vault/i });
    expect(switcher).toHaveTextContent('VaultOne');
    const clearCountBeforeSwitch = ctx.pdf.clearCache.mock.calls.length;

    await user.click(switcher);
    await user.click(screen.getByRole('menuitem', { name: /open existing vault/i }));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: /switch vault/i })).toHaveTextContent('VaultTwo');
    });
    expect(ctx.pdf.clearCache.mock.calls.length).toBeGreaterThan(clearCountBeforeSwitch);

    // Verify VaultTwo was persisted as last_vault_path in real config.json
    const nextStartup = await ctx.vault.session({ op: 'startup' });
    expect(nextStartup).toMatchObject({
      status: 'opened',
      vault: { path: vaultTwo.path, name: 'VaultTwo' },
    });
  });

  it('resets open local shell modals cleanly when switching to another Vault', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ createVault: false });

    const vaultTwo = await ctx.bridge.session({
      op: 'createVault',
      path: path.join(ctx.paths.vaultsDir, 'VaultTwo'),
    });
    await ctx.bridge.session({
      op: 'createVault',
      path: path.join(ctx.paths.vaultsDir, 'VaultOne'),
    });

    let resolveFolderPicker!: (selected: string | null) => void;
    vi.spyOn(ctx.shell, 'pickFolder').mockImplementation(
      () =>
        new Promise<string | null>((resolve) => {
          resolveFolderPicker = resolve;
        })
    );

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    const switcher = await screen.findByRole('button', { name: /switch vault/i });
    expect(switcher).toHaveTextContent('VaultOne');

    // Start opening VaultTwo (native picker pending) and open a local shell modal in the meantime
    await user.click(switcher);
    await user.click(screen.getByRole('menuitem', { name: /open existing vault/i }));
    await user.click(screen.getByRole('button', { name: /new theme/i }));
    expect(screen.getByRole('dialog', { name: /create theme/i })).toBeInTheDocument();

    // Complete switching to VaultTwo — local shell modal state must reset cleanly
    resolveFolderPicker(vaultTwo.path);

    await waitFor(() => {
      expect(screen.getByRole('button', { name: /switch vault/i })).toHaveTextContent('VaultTwo');
    });
    expect(screen.queryByRole('dialog', { name: /create theme/i })).not.toBeInTheDocument();
  });
});

describe('Theme management & sidebar navigation', () => {
  function renderWithThemes() {
    return renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'weather', name: 'Weather & Seasons', icon: 'sun', color: 'sky' },
        ],
      },
    });
  }

  it('creates a new Theme with name, icon, and color accent, selects it, and updates the heading', async () => {
    const user = userEvent.setup();
    await renderWithThemes();

    await screen.findByRole('button', { name: 'The Senses' });

    await user.click(screen.getByRole('button', { name: /new theme/i }));

    const dialog = screen.getByRole('dialog', { name: /create theme/i });
    await user.type(within(dialog).getByLabelText(/theme name/i), 'Music & Rhythm');
    await user.click(within(dialog).getByRole('button', { name: /icon: music/i }));
    await user.click(within(dialog).getByRole('button', { name: /color: violet/i }));
    await user.click(within(dialog).getByRole('button', { name: /create theme/i }));

    const musicBtn = await screen.findByRole('button', { name: 'Music & Rhythm' });
    expect(musicBtn).toBeInTheDocument();

    await user.click(musicBtn);
    expect(musicBtn).toHaveAttribute('aria-current', 'page');
    expect(screen.getByRole('heading', { level: 1, name: 'Music & Rhythm' })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /^All$/i }));
    expect(screen.getByRole('button', { name: /^All$/i })).toHaveAttribute(
      'aria-current',
      'page'
    );
    expect(screen.getByRole('heading', { level: 1, name: 'All' })).toBeInTheDocument();
  });

  it('edits an existing Theme name, icon, and color accent', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithThemes();

    const sensesBtn = await screen.findByRole('button', { name: 'The Senses' });
    await user.click(sensesBtn);
    expect(screen.getByRole('heading', { level: 1, name: 'The Senses' })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /edit theme the senses/i }));

    const dialog = screen.getByRole('dialog', { name: /edit theme/i });
    const nameInput = within(dialog).getByLabelText(/theme name/i);
    await user.clear(nameInput);
    await user.type(nameInput, 'Five Senses');
    await user.click(within(dialog).getByRole('button', { name: /icon: celebration/i }));
    await user.click(within(dialog).getByRole('button', { name: /color: rose/i }));
    await user.click(within(dialog).getByRole('button', { name: /save changes/i }));

    expect(await screen.findByRole('button', { name: 'Five Senses' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 1, name: 'Five Senses' })).toBeInTheDocument();

    const { themes: persisted } = await ctx.vault.query({ op: 'getVaultSnapshot' });
    const updated = persisted.find((t) => t.id === ctx.themes.senses.id);
    expect(updated?.name).toBe('Five Senses');
    expect(updated?.icon).toBe('sparkles');
    expect(updated?.color).toBe('rose');
  });

  it('drags to reorder Themes in the sidebar and persists the updated order', async () => {
    const ctx = await renderWithThemes();

    await screen.findByRole('button', { name: 'The Senses' });

    const items = screen.getAllByTestId('sidebar-theme-item');
    expect(items.map((el) => el.textContent?.trim())).toEqual(['The Senses', 'Weather & Seasons']);

    const dataTransfer = {
      effectAllowed: 'move',
      dropEffect: 'move',
      setData: () => {},
      getData: () => ctx.themes.weather.id,
    };

    await fireEvent.dragStart(items[1], { dataTransfer });
    await fireEvent.dragOver(items[0], { dataTransfer });
    await fireEvent.drop(items[0], { dataTransfer });
    await fireEvent.dragEnd(items[1], { dataTransfer });

    await waitFor(async () => {
      const reorderedItems = screen.getAllByTestId('sidebar-theme-item');
      expect(reorderedItems.map((el) => el.textContent?.trim())).toEqual([
        'Weather & Seasons',
        'The Senses',
      ]);
      const { themes: persisted } = await ctx.vault.query({ op: 'getVaultSnapshot' });
      expect(persisted.map((t) => t.name)).toEqual(['Weather & Seasons', 'The Senses']);
    });
  });

  it('deletes a Theme safely after confirmation and falls back to All Lessons when active', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithThemes();

    const weatherBtn = await screen.findByRole('button', { name: 'Weather & Seasons' });
    await user.click(weatherBtn);
    expect(
      screen.getByRole('heading', { level: 1, name: 'Weather & Seasons' })
    ).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /delete theme weather & seasons/i }));

    const dialog = screen.getByRole('dialog', { name: /delete theme/i });
    expect(within(dialog).getByText(/lessons.*will not be deleted/i)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: /^delete theme$/i }));

    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Weather & Seasons' })).not.toBeInTheDocument();
    });
    expect(screen.getByRole('heading', { level: 1, name: 'All' })).toBeInTheDocument();
    expect(
      (await ctx.vault.query({ op: 'getVaultSnapshot' })).themes.map((t) => t.name)
    ).toEqual(['The Senses']);
  });
});

describe('Lesson CRUD, visual grid/list views & M:N Theme assignment', () => {
  async function renderWithThemesAndLessons() {
    const ctx = await renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          { key: 'loose', title: 'Loose Draft Idea' },
          { key: 'listening', title: 'Listening Walk', themeKeys: ['senses', 'music'] },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('creates a Lesson pre-linked to the active Theme (or unassigned in All Lessons) and opens its detail view', async () => {
    const user = userEvent.setup();
    await renderWithThemesAndLessons();

    // Select The Senses first, switch to Lessons tab, then click "+ New Lesson"
    await user.click(await screen.findByRole('button', { name: 'The Senses' }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await user.click(screen.getByRole('button', { name: /new lesson/i }));

    const titleInput = await screen.findByLabelText(/lesson title/i);
    expect(titleInput).toHaveValue('Untitled Lesson');
    // Should be pre-linked to The Senses
    expect(screen.getByRole('button', { name: /remove theme the senses/i })).toBeInTheDocument();

    // Go back to All, switch to Lessons tab, and create an unassigned Lesson
    await user.click(screen.getByRole('button', { name: /^All$/i }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await user.click(screen.getByRole('button', { name: /new lesson/i }));

    await screen.findByLabelText(/lesson title/i);
    expect(screen.queryByRole('button', { name: /remove theme/i })).not.toBeInTheDocument();
  });

  it('renders Lessons in visual grid and compact list views with Theme pills and filters by All, Unassigned, and Theme', async () => {
    const user = userEvent.setup();
    await renderWithThemesAndLessons();

    // Grid view by default in All Lessons
    const grid = await screen.findByTestId('lesson-grid');
    expect(within(grid).getByText('Listening Walk')).toBeInTheDocument();
    expect(within(grid).getByText('Loose Draft Idea')).toBeInTheDocument();
    expect(within(grid).getByText('The Senses')).toBeInTheDocument();
    expect(within(grid).getByText('Music')).toBeInTheDocument();
    // No bookmark buttons or user avatar images
    expect(within(grid).queryByRole('button', { name: /bookmark/i })).not.toBeInTheDocument();

    // Toggle to compact list view
    await user.click(screen.getByRole('button', { name: /list view/i }));
    const list = await screen.findByTestId('lesson-list');
    expect(within(list).getByText('Listening Walk')).toBeInTheDocument();
    expect(within(list).getByText('Loose Draft Idea')).toBeInTheDocument();

    // Toggle back to grid view
    await user.click(screen.getByRole('button', { name: /grid view/i }));
    expect(await screen.findByTestId('lesson-grid')).toBeInTheDocument();

    // Filter No Theme -> only Loose Draft Idea
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /no theme/i }));
    await waitFor(() => {
      const unassignedGrid = screen.getByTestId('lesson-grid');
      expect(within(unassignedGrid).getByText('Loose Draft Idea')).toBeInTheDocument();
      expect(within(unassignedGrid).queryByText('Listening Walk')).not.toBeInTheDocument();
    });

    // Filter specific Theme -> switch to Lessons tab -> only Listening Walk
    await user.click(within(nav).getByRole('button', { name: 'Music' }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await waitFor(() => {
      const musicGrid = screen.getByTestId('lesson-grid');
      expect(within(musicGrid).getByText('Listening Walk')).toBeInTheDocument();
      expect(within(musicGrid).queryByText('Loose Draft Idea')).not.toBeInTheDocument();
    });
  });

  it('retains rapid Theme selections while the first save is pending', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithThemesAndLessons();
    const looseId = ctx.lessons.loose.id;
    await user.click(await screen.findByText('Loose Draft Idea'));
    await user.click(await screen.findByRole('button', { name: /add theme/i }));

    const mutate = ctx.vault.mutate;
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    ctx.vault.mutate = async request => {
      if (request.op === 'setLessonThemes') {
        await pending;
      }
      return mutate(request);
    };
    try {
      await user.click(screen.getByRole('menuitemcheckbox', { name: /the senses/i }));
      await user.click(screen.getByRole('menuitemcheckbox', { name: /music/i }));
    } finally {
      release();
    }
    await waitFor(async () => {
      const { activeLesson } = await ctx.vault.query({
        op: 'getVaultSnapshot', input: { activeLessonId: looseId },
      });
      expect(activeLesson?.themeIds).toEqual([ctx.themes.senses.id, ctx.themes.music.id]);
    });
  });

  it('auto-saves inline title edits after a short debounce, shows save errors, and edits M:N Themes', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithThemesAndLessons();
    const looseId = ctx.lessons.loose.id;

    // Open Loose Draft Idea
    await user.click(await screen.findByText('Loose Draft Idea'));

    const titleInput = await screen.findByLabelText(/lesson title/i);
    expect(titleInput).toHaveValue('Loose Draft Idea');
    // No explicit Save button in the Lesson detail view
    expect(screen.queryByRole('button', { name: /^save$/i })).not.toBeInTheDocument();

    // Edit title inline and wait for debounced auto-save
    await user.clear(titleInput);
    await user.type(titleInput, 'Rainstick Craft');

    await waitFor(
      async () => {
        const { activeLesson: persisted } = await ctx.vault.query({
          op: 'getVaultSnapshot',
          input: { activeLessonId: looseId },
        });
        expect(persisted?.title).toBe('Rainstick Craft');
      },
      { timeout: 2000 }
    );

    // Add two Themes (M:N)
    await user.click(screen.getByRole('button', { name: /add theme/i }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: /the senses/i }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: /music/i }));

    await waitFor(async () => {
      const { activeLesson: persisted } = await ctx.vault.query({
        op: 'getVaultSnapshot',
        input: { activeLessonId: looseId },
      });
      expect(persisted?.themeIds).toEqual([ctx.themes.senses.id, ctx.themes.music.id]);
    });

    // Remove one Theme chip
    await user.click(await screen.findByRole('button', { name: /remove theme music/i }));
    await waitFor(async () => {
      const { activeLesson: persisted } = await ctx.vault.query({
        op: 'getVaultSnapshot',
        input: { activeLessonId: looseId },
      });
      expect(persisted?.themeIds).toEqual([ctx.themes.senses.id]);
    });

    // Trigger a save error via withVaultFaults and verify subtle feedback
    ctx.vault.setFault('updateLesson', 'Unable to save changes');
    await user.type(titleInput, ' v2');
    expect(
      await screen.findByText(/unable to save changes/i, {}, { timeout: 2000 })
    ).toBeInTheDocument();
  });

  it('flushes pending title edits on unmount when navigating away via sidebar and on Lesson switch within the debounce window', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithThemesAndLessons();
    const looseId = ctx.lessons.loose.id;

    // Open Loose Draft Idea
    await user.click(await screen.findByText('Loose Draft Idea'));
    const titleInput = await screen.findByLabelText(/lesson title/i);
    expect(titleInput).toHaveValue('Loose Draft Idea');

    // Edit title without firing blur, then immediately click a sidebar view within the 350ms debounce window
    fireEvent.input(titleInput, { target: { value: 'Flushed On Sidebar Nav' } });
    const sidebarNav = screen.getByRole('navigation', { name: /vault navigation/i });
    fireEvent.click(within(sidebarNav).getByRole('button', { name: /^all$/i }));

    await waitFor(async () => {
      const { activeLesson: persisted } = await ctx.vault.query({
        op: 'getVaultSnapshot',
        input: { activeLessonId: looseId },
      });
      expect(persisted?.title).toBe('Flushed On Sidebar Nav');
    });

    // Re-open the Lesson, edit title without blur, then immediately return via Back button within the debounce window
    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByText('Flushed On Sidebar Nav'));
    const reopenedTitleInput = await screen.findByLabelText(/lesson title/i);
    fireEvent.input(reopenedTitleInput, { target: { value: 'Flushed On Lesson Switch' } });
    fireEvent.click(screen.getByRole('button', { name: /back to all/i }));

    await waitFor(async () => {
      const { activeLesson: persisted } = await ctx.vault.query({
        op: 'getVaultSnapshot',
        input: { activeLessonId: looseId },
      });
      expect(persisted?.title).toBe('Flushed On Lesson Switch');
    });
  });

  it('keeps Lessons intact and visible under All Lessons and Unassigned after deleting their only Theme', async () => {
    const user = userEvent.setup();
    await renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        themes: [{ key: 'only', name: 'Autumn Leaves', icon: 'leaf', color: 'orange' }],
        lessons: [{ key: 'leaf', title: 'Leaf Rubbing Art', themeKeys: ['only'] }],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await screen.findByText('Leaf Rubbing Art');

    await user.click(screen.getByRole('button', { name: /delete theme autumn leaves/i }));
    const dialog = screen.getByRole('dialog', { name: /delete theme/i });
    await user.click(within(dialog).getByRole('button', { name: /^delete theme$/i }));

    // Still visible under All Lessons
    expect(await screen.findByText('Leaf Rubbing Art')).toBeInTheDocument();

    // Now visible under No Theme as well
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /no theme/i }));
    expect(await screen.findByText('Leaf Rubbing Art')).toBeInTheDocument();
  });

  it('prompts for confirmation before deleting a Lesson, keeps linked Assets intact, and records zero Trash paths (ADR-0003)', async () => {
    const user = userEvent.setup();
    const ctx = await renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          { key: 'loose', title: 'Loose Draft Idea' },
          { key: 'listening', title: 'Listening Walk', themeKeys: ['senses', 'music'] },
        ],
        fileAssets: [
          {
            key: 'walkPoster',
            filename: 'walk-poster.png',
            content: 'png-bytes',
            themeKeys: ['senses'],
            lessonKey: 'listening',
          },
        ],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByText('Listening Walk'));
    await screen.findByLabelText(/lesson title/i);

    await user.click(screen.getByRole('button', { name: /delete lesson/i }));
    const dialog = screen.getByRole('dialog', { name: /delete lesson/i });
    expect(within(dialog).queryByText(/trash/i)).not.toBeInTheDocument();
    expect(within(dialog).getByText(/linked assets/i)).toBeInTheDocument();
    expect(within(dialog).getByText(/remain intact/i)).toBeInTheDocument();

    // Confirm deletion
    await user.click(within(dialog).getByRole('button', { name: /^delete lesson$/i }));

    // Returned to browse view and Listening Walk is gone while Loose Draft Idea remains
    const grid = await screen.findByTestId('lesson-grid');
    await waitFor(() => {
      expect(within(grid).queryByText('Listening Walk')).not.toBeInTheDocument();
    });
    expect(within(grid).getByText('Loose Draft Idea')).toBeInTheDocument();

    // ADR-0003: Deleting a Lesson NEVER moves files to macOS Trash and leaves linked Assets intact
    expect(await ctx.trashedPaths()).toEqual([]);

    const { assets: persistedAssets } = await ctx.vault.query({ op: 'getVaultSnapshot' });
    const retainedAsset = persistedAssets.find((a) => a.id === ctx.assets.walkPoster.id);
    expect(retainedAsset).toBeDefined();
    expect(retainedAsset?.isMissing).toBe(false);
    expect(retainedAsset?.lessonIds).toEqual([]);

    // Linked Asset remains visible in the Assets tab
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));
    expect(await screen.findByText('walk-poster.png')).toBeInTheDocument();
  });
});

describe('Freeform Tags, inline autocomplete & pill filtering', () => {
  async function renderWithTaggedLessons() {
    const ctx = await renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          { key: 'hats', title: 'Unassigned Paper Hats', tags: ['Craft'] },
          { key: 'collage', title: 'Texture Collage', themeKeys: ['senses'], tags: ['Craft'] },
          {
            key: 'tambourine',
            title: 'Tambourine Circle',
            themeKeys: ['senses', 'music'],
            tags: ['Songs/Tambourins'],
          },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('suggests existing Tags case-insensitively, creates on Enter without case duplicates, and prunes orphaned Tags on detach', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithTaggedLessons();

    // Open Texture Collage (currently has only "Craft")
    await user.click(await screen.findByText('Texture Collage'));

    const tagInput = await screen.findByLabelText(/add tag/i);
    // Type lowercase substring of existing Tag "Songs/Tambourins" -> autocomplete suggests it
    await user.type(tagInput, 'tambour');

    const listbox = await screen.findByRole('listbox', { name: /tag suggestions/i });
    const suggestion = within(listbox).getByRole('option', { name: /songs\/tambourins/i });
    await user.click(suggestion);

    expect(
      await screen.findByRole('button', { name: /remove tag songs\/tambourins/i })
    ).toBeInTheDocument();

    // Press Enter with a brand-new Tag -> creates and attaches it
    await user.type(tagInput, 'Sensory Play{Enter}');
    expect(
      await screen.findByRole('button', { name: /remove tag sensory play/i })
    ).toBeInTheDocument();

    // Press Enter with case-variant of an existing Tag -> does not duplicate
    await user.type(tagInput, 'sensory play{Enter}');
    expect(screen.getAllByRole('button', { name: /remove tag sensory play/i })).toHaveLength(1);

    const { tags: allTagsBeforeDetach } = await ctx.vault.query({ op: 'getVaultSnapshot' });
    expect(allTagsBeforeDetach.map((t) => t.name)).toEqual([
      'Craft',
      'Sensory Play',
      'Songs/Tambourins',
    ]);

    // One-click detach "Sensory Play" (only attached to this Lesson) -> automatically pruned
    await user.click(screen.getByRole('button', { name: /remove tag sensory play/i }));
    await waitFor(async () => {
      expect(
        screen.queryByRole('button', { name: /remove tag sensory play/i })
      ).not.toBeInTheDocument();
      const { tags: remaining } = await ctx.vault.query({ op: 'getVaultSnapshot' });
      expect(remaining.map((t) => t.name)).toEqual(['Craft', 'Songs/Tambourins']);
    });

    // Verify pruned Tag no longer appears in autocomplete suggestions
    await user.type(tagInput, 'sensory');
    expect(screen.queryByRole('option', { name: /^sensory play$/i })).not.toBeInTheDocument();
  });

  it('displays Tag pills distinctly on grid cards and list rows and filters composed with Theme/All/Unassigned with a clearable top chip', async () => {
    const user = userEvent.setup();
    await renderWithTaggedLessons();

    // Grid view displays Tag pills as clickable filter buttons distinct from Theme badges
    const grid = await screen.findByTestId('lesson-grid');
    const craftPills = within(grid).getAllByRole('button', { name: /filter by tag craft/i });
    expect(craftPills).toHaveLength(2);
    expect(
      within(grid).getByRole('button', { name: /filter by tag songs\/tambourins/i })
    ).toBeInTheDocument();

    // Click Craft Tag pill in grid view -> filters to the 2 Craft Lessons and shows top active chip
    await user.click(craftPills[0]);

    const activeChip = await screen.findByTestId('active-tag-filter');
    expect(activeChip).toHaveTextContent('Craft');
    await waitFor(() => {
      const filteredGrid = screen.getByTestId('lesson-grid');
      expect(within(filteredGrid).getByText('Texture Collage')).toBeInTheDocument();
      expect(within(filteredGrid).getByText('Unassigned Paper Hats')).toBeInTheDocument();
      expect(within(filteredGrid).queryByText('Tambourine Circle')).not.toBeInTheDocument();
    });

    // Compose with Theme(The Senses) -> switch to Lessons tab -> only Texture Collage
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: 'The Senses' }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await waitFor(() => {
      const sensesGrid = screen.getByTestId('lesson-grid');
      expect(within(sensesGrid).getByText('Texture Collage')).toBeInTheDocument();
      expect(within(sensesGrid).queryByText('Unassigned Paper Hats')).not.toBeInTheDocument();
      expect(within(sensesGrid).queryByText('Tambourine Circle')).not.toBeInTheDocument();
    });

    // Compose with No Theme -> only Unassigned Paper Hats
    await user.click(within(nav).getByRole('button', { name: /no theme/i }));
    await waitFor(() => {
      const unassignedGrid = screen.getByTestId('lesson-grid');
      expect(within(unassignedGrid).getByText('Unassigned Paper Hats')).toBeInTheDocument();
      expect(within(unassignedGrid).queryByText('Texture Collage')).not.toBeInTheDocument();
    });

    // Clear active Tag filter chip -> returns to unfiltered All when we switch to All -> Lessons
    await user.click(within(nav).getByRole('button', { name: /^All$/i }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await user.click(screen.getByRole('button', { name: /clear tag filter/i }));
    expect(screen.queryByTestId('active-tag-filter')).not.toBeInTheDocument();

    await waitFor(() => {
      const restoredGrid = screen.getByTestId('lesson-grid');
      expect(within(restoredGrid).getByText('Tambourine Circle')).toBeInTheDocument();
      expect(within(restoredGrid).getByText('Texture Collage')).toBeInTheDocument();
      expect(within(restoredGrid).getByText('Unassigned Paper Hats')).toBeInTheDocument();
    });

    // Switch to List view -> Tag pills are visible and clickable to filter there too
    await user.click(screen.getByRole('button', { name: /list view/i }));
    const list = await screen.findByTestId('lesson-list');
    await user.click(
      within(list).getByRole('button', { name: /filter by tag songs\/tambourins/i })
    );

    expect(await screen.findByTestId('active-tag-filter')).toHaveTextContent('Songs/Tambourins');
    await waitFor(() => {
      const filteredList = screen.getByTestId('lesson-list');
      expect(within(filteredList).getByText('Tambourine Circle')).toBeInTheDocument();
      expect(within(filteredList).queryByText('Texture Collage')).not.toBeInTheDocument();
    });
  });

  it('filters Lessons via the searchable Row 2 Tags popover, shows active-tag-filter chip, and clears by re-clicking or chip ×', async () => {
    const user = userEvent.setup();
    await renderWithTaggedLessons();

    const toolbar = await screen.findByTestId('vault-toolbar');
    expect(within(toolbar).getByRole('searchbox', { name: /search lessons/i })).toBeInTheDocument();
    expect(within(toolbar).getByRole('group', { name: /view mode/i })).toBeInTheDocument();

    // Open searchable Tags popover on Lessons Row 2 and filter tag list
    const tagsTrigger = within(toolbar).getByRole('button', { name: /^tags/i });
    await user.click(tagsTrigger);
    const tagSearch = within(toolbar).getByRole('searchbox', { name: /filter tags/i });
    await user.type(tagSearch, 'song');

    const tagMenu = within(toolbar).getByRole('menu', { name: /lesson tags/i });
    expect(
      within(tagMenu).getByRole('menuitemcheckbox', { name: /songs\/tambourins/i })
    ).toBeInTheDocument();
    expect(
      within(tagMenu).queryByRole('menuitemcheckbox', { name: /craft/i })
    ).not.toBeInTheDocument();

    // Selecting a Tag filters Lessons, closes single-select popover, and shows active-tag-filter chip
    await user.click(within(tagMenu).getByRole('menuitemcheckbox', { name: /songs\/tambourins/i }));
    expect(within(toolbar).queryByRole('menu', { name: /lesson tags/i })).not.toBeInTheDocument();
    expect(await within(toolbar).findByTestId('active-tag-filter')).toHaveTextContent(
      'Songs/Tambourins'
    );
    await waitFor(() => {
      const grid = screen.getByTestId('lesson-grid');
      expect(within(grid).getByText('Tambourine Circle')).toBeInTheDocument();
      expect(within(grid).queryByText('Texture Collage')).not.toBeInTheDocument();
    });

    // Re-opening Tags popover and clicking the active Tag toggles the filter off
    await user.click(tagsTrigger);
    const reopenedMenu = within(toolbar).getByRole('menu', { name: /lesson tags/i });
    const activeOption = within(reopenedMenu).getByRole('menuitemcheckbox', {
      name: /songs\/tambourins/i,
    });
    expect(activeOption).toHaveAttribute('aria-checked', 'true');
    await user.click(activeOption);

    expect(screen.queryByTestId('active-tag-filter')).not.toBeInTheDocument();
    await waitFor(() => {
      const grid = screen.getByTestId('lesson-grid');
      expect(within(grid).getByText('Tambourine Circle')).toBeInTheDocument();
      expect(within(grid).getByText('Texture Collage')).toBeInTheDocument();
      expect(within(grid).getByText('Unassigned Paper Hats')).toBeInTheDocument();
    });

    // Selecting Craft again and dismissing via chip × restores all Lessons
    await user.click(tagsTrigger);
    await user.click(
      within(within(toolbar).getByRole('menu', { name: /lesson tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /craft/i }
      )
    );
    expect(await within(toolbar).findByTestId('active-tag-filter')).toHaveTextContent('Craft');
    await user.click(within(toolbar).getByRole('button', { name: /clear tag filter/i }));
    expect(screen.queryByTestId('active-tag-filter')).not.toBeInTheDocument();
  });
});

describe('TipTap WYSIWYG Markdown editor for Lesson aims & notes', () => {
  async function renderWithMarkdownLessons() {
    const ctx = await renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        themes: [{ key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' }],
        lessons: [
          {
            key: 'mysteryBox',
            title: 'Texture Mystery Box',
            aimsMarkdown: '### Steps\n\n1. Feel inside the box\n2. Describe the texture',
            themeKeys: ['senses'],
          },
          {
            key: 'soundSafari',
            title: 'Sound Safari',
            aimsMarkdown:
              '## Aims\n\nIdentify **loud** and *quiet* sounds.\n\n- Shake tambourine\n- Ring triangle',
            themeKeys: ['senses'],
          },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('loads persisted Markdown into the TipTap editor, auto-saves edits without a Save button, and flushes cleanly when navigating away', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithMarkdownLessons();
    const { container } = ctx.view;

    await user.click(await screen.findByText('Sound Safari'));
    await screen.findByRole('textbox', { name: /learning aims & notes/i });

    const aimsSlot = container.querySelector('[data-slot="lesson-aims"]') as HTMLElement;
    expect(aimsSlot).not.toBeNull();

    const editor = await within(aimsSlot).findByRole('textbox', { name: /learning aims & notes/i });
    expect(editor).toBeInTheDocument();
    expect(aimsSlot.querySelector('h2')).toHaveTextContent('Aims');
    expect(aimsSlot.querySelector('strong')).toHaveTextContent('loud');
    expect(aimsSlot.querySelector('em')).toHaveTextContent('quiet');
    expect(Array.from(aimsSlot.querySelectorAll('ul li')).map((li) => li.textContent)).toEqual([
      'Shake tambourine',
      'Ring triangle',
    ]);
    expect(screen.queryByRole('button', { name: /^save$/i })).not.toBeInTheDocument();

    // Edit via toolbar (convert first heading to Heading 3) and immediately click Back to verify flush
    await user.click(within(aimsSlot).getByRole('button', { name: /heading 3/i }));
    await user.click(screen.getByRole('button', { name: /back to all/i }));

    await waitFor(
      async () => {
        const { activeLesson: persisted } = await ctx.vault.query({
          op: 'getVaultSnapshot',
          input: { activeLessonId: ctx.lessons.soundSafari.id },
        });
        expect(persisted?.aimsMarkdown).toContain('### Aims');
      },
      { timeout: 1500 }
    );
  });

  it('switches between Lessons accurately without leaking notes and surfaces visible save errors', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithMarkdownLessons();
    const { container } = ctx.view;

    // Open Lesson 1
    await user.click(await screen.findByText('Sound Safari'));
    await screen.findByRole('textbox', { name: /learning aims & notes/i });
    const aimsSlot1 = container.querySelector('[data-slot="lesson-aims"]') as HTMLElement;
    expect(aimsSlot1).toHaveTextContent('Shake tambourine');

    // Return to library and create a brand new Lesson (Lesson-to-Lesson switch)
    await user.click(screen.getByRole('button', { name: /back to all/i }));
    await user.click(await screen.findByRole('button', { name: /new lesson/i }));
    await waitFor(() => {
      expect(screen.getByLabelText(/lesson title/i)).toHaveValue('Untitled Lesson');
    });
    const aimsSlotNew = container.querySelector('[data-slot="lesson-aims"]') as HTMLElement;
    const newEditor = within(aimsSlotNew).getByRole('textbox', { name: /learning aims & notes/i });
    expect(newEditor).not.toHaveTextContent('Shake tambourine');
    expect(newEditor).not.toHaveTextContent('Aims');

    // Go back and open Lesson 2
    await user.click(screen.getByRole('button', { name: /back to all/i }));
    await user.click(await screen.findByText('Texture Mystery Box'));
    await screen.findByRole('textbox', { name: /learning aims & notes/i });

    await screen.findByRole('textbox', { name: /learning aims & notes/i });
    const aimsSlot2 = container.querySelector('[data-slot="lesson-aims"]') as HTMLElement;
    expect(aimsSlot2.querySelector('h3')).toHaveTextContent('Steps');
    expect(Array.from(aimsSlot2.querySelectorAll('ol li')).map((li) => li.textContent)).toEqual([
      'Feel inside the box',
      'Describe the texture',
    ]);
    expect(aimsSlot2).not.toHaveTextContent('Shake tambourine');

    // Simulate persistence failure via withVaultFaults -> visible error alert shown
    ctx.vault.setFault('updateLesson', 'Disk is read-only');
    await user.click(within(aimsSlot2).getByRole('button', { name: /heading 2/i }));

    const alert = await screen.findByRole('alert', {}, { timeout: 2000 });
    expect(alert).toHaveTextContent(/disk is read-only/i);

    await user.click(within(alert).getByRole('button', { name: /dismiss/i }));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

describe('Stateless Props list on Lessons', () => {
  async function renderWithPropsLesson() {
    const ctx = await renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        lessons: [
          {
            key: 'rhythm',
            title: 'Rhythm Circle',
            props: ['Tambourine', 'Bongo Drums'],
          },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('displays stateless Props without checkboxes, quick-adds on Enter, edits inline, and deletes with one click', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithPropsLesson();
    const rhythmId = ctx.lessons.rhythm.id;

    await user.click(await screen.findByText('Rhythm Circle'));
    await screen.findByLabelText(/lesson title/i);

    const propsSection = screen.getByRole('region', { name: /physical props/i });
    expect(within(propsSection).queryByRole('checkbox')).not.toBeInTheDocument();

    const initialItems = within(propsSection).getAllByTestId('lesson-prop-item');
    expect(initialItems.map((el) => el.textContent?.trim())).toEqual(['Tambourine', 'Bongo Drums']);

    // Quick-add a new Prop on Enter
    const addInput = within(propsSection).getByLabelText(/add prop/i);
    await user.type(addInput, 'Blindfolds{Enter}');

    await waitFor(() => {
      const items = within(propsSection).getAllByTestId('lesson-prop-item');
      expect(items.map((el) => el.textContent?.trim())).toEqual([
        'Tambourine',
        'Bongo Drums',
        'Blindfolds',
      ]);
    });
    expect(addInput).toHaveValue('');
    expect(within(propsSection).queryByRole('checkbox')).not.toBeInTheDocument();

    // Edit an existing Prop inline
    await user.click(within(propsSection).getByRole('button', { name: 'Bongo Drums' }));
    const editInput = within(propsSection).getByLabelText(/edit prop/i);
    await user.clear(editInput);
    await user.type(editInput, 'Hand Bongo Drums{Enter}');

    await waitFor(async () => {
      const { activeLesson: persisted } = await ctx.vault.query({
        op: 'getVaultSnapshot',
        input: { activeLessonId: rhythmId },
      });
      expect(persisted?.props.map((p) => p.label)).toEqual([
        'Tambourine',
        'Hand Bongo Drums',
        'Blindfolds',
      ]);
    });

    // Delete a Prop with one click
    await user.click(
      within(propsSection).getByRole('button', { name: /delete prop tambourine/i })
    );

    await waitFor(async () => {
      const items = within(propsSection).getAllByTestId('lesson-prop-item');
      expect(items.map((el) => el.textContent?.trim())).toEqual([
        'Hand Bongo Drums',
        'Blindfolds',
      ]);
      const { activeLesson: persisted } = await ctx.vault.query({
        op: 'getVaultSnapshot',
        input: { activeLessonId: rhythmId },
      });
      expect(persisted?.props.map((p) => p.label)).toEqual(['Hand Bongo Drums', 'Blindfolds']);
    });
  });

  it('drags to reorder Props on a Lesson and persists the updated order across reloads', async () => {
    const user = userEvent.setup();
    const ctx = await renderWithPropsLesson();
    const rhythmId = ctx.lessons.rhythm.id;
    const secondPropId = ctx.lessons.rhythm.props[1].id;

    await user.click(await screen.findByText('Rhythm Circle'));
    await screen.findByLabelText(/lesson title/i);

    const propsSection = screen.getByRole('region', { name: /physical props/i });
    const items = within(propsSection).getAllByTestId('lesson-prop-item');
    expect(items.map((el) => el.textContent?.trim())).toEqual(['Tambourine', 'Bongo Drums']);

    const dataTransfer = {
      effectAllowed: 'move',
      dropEffect: 'move',
      setData: () => {},
      getData: () => secondPropId,
    };

    await fireEvent.dragStart(items[1], { dataTransfer });
    await fireEvent.dragOver(items[0], { dataTransfer });
    await fireEvent.drop(items[0], { dataTransfer });
    await fireEvent.dragEnd(items[1], { dataTransfer });

    await waitFor(async () => {
      const reorderedItems = within(propsSection).getAllByTestId('lesson-prop-item');
      expect(reorderedItems.map((el) => el.textContent?.trim())).toEqual([
        'Bongo Drums',
        'Tambourine',
      ]);
      const { activeLesson: persisted } = await ctx.vault.query({
        op: 'getVaultSnapshot',
        input: { activeLessonId: rhythmId },
      });
      expect(persisted?.props.map((p) => p.label)).toEqual(['Bongo Drums', 'Tambourine']);
    });

    // Unmount and remount App against the same real Rust VaultSession to verify SQLite persistence
    ctx.view.unmount();
    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByText('Rhythm Circle'));
    await screen.findByLabelText(/lesson title/i);

    const reloadedSection = screen.getByRole('region', { name: /physical props/i });
    const reloadedItems = within(reloadedSection).getAllByTestId('lesson-prop-item');
    expect(reloadedItems.map((el) => el.textContent?.trim())).toEqual([
      'Bongo Drums',
      'Tambourine',
    ]);
  });
});

describe('Copy-on-import Assets, asset-scoped storage & post-import Trash toast', () => {
  async function renderForAssets() {
    const ctx = await renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        lessons: [{ key: 'soundSafari', title: 'Sound Safari' }],
        fileAssets: [
          {
            key: 'existing',
            filename: 'poster.png',
            sizeBytes: 51200,
            lessonKey: 'soundSafari',
          },
          {
            key: 'missing',
            filename: 'moved-worksheet.pdf',
            sizeBytes: 10240,
            lessonKey: 'soundSafari',
            missingOnDisk: true,
          },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('imports files via native picker and drag-and-drop into asset-scoped storage preserving duplicate filenames, and trashes originals only when toast action is clicked', async () => {
    const user = userEvent.setup();
    const ctx = await renderForAssets();

    const flashcardsDesktop = await ctx.createFixtureFile('desktop/flashcards.pdf', {
      sizeBytes: 153600,
    });
    const songDesktop = await ctx.createFixtureFile('desktop/song.mp3', {
      sizeBytes: 2097152,
    });
    const flashcardsDownloads = await ctx.createFixtureFile('downloads/flashcards.pdf', {
      sizeBytes: 204800,
    });
    ctx.shell.queueFileResponse([flashcardsDesktop, songDesktop]);

    await user.click(await screen.findByText('Sound Safari'));
    await screen.findByLabelText(/lesson title/i);

    // Import via native file picker button
    await user.click(screen.getByRole('button', { name: /add files/i }));

    expect(await screen.findByText('flashcards.pdf')).toBeInTheDocument();
    expect(screen.getByText('150 KB')).toBeInTheDocument();
    expect(screen.getByText('song.mp3')).toBeInTheDocument();
    expect(screen.getByText('2.0 MB')).toBeInTheDocument();

    // Post-import toast appears, and originals have NOT been trashed yet
    const trashBtn = await screen.findByRole('button', { name: /move originals to trash/i });
    expect(await ctx.trashedPaths()).toEqual([]);

    // Click "Move originals to Trash?" -> trashes only verified originals and hides toast
    await user.click(trashBtn);
    await waitFor(async () => {
      expect(await ctx.trashedPaths()).toEqual([flashcardsDesktop, songDesktop]);
    });
    expect(
      screen.queryByRole('button', { name: /move originals to trash/i })
    ).not.toBeInTheDocument();

    // ADR-0003: Drop a duplicate filename via native Tauri file drop event -> stored in its own
    // asset-scoped folder `assets/<asset_id>/flashcards.pdf` preserving original filename (no `(2)` rename)
    ctx.shell.emitFileDrop({
      type: 'drop',
      paths: [flashcardsDownloads],
    });

    await waitFor(() => {
      expect(screen.getAllByText('flashcards.pdf')).toHaveLength(2);
    });
    expect(screen.queryByText('flashcards (2).pdf')).not.toBeInTheDocument();
    expect(screen.getByText('200 KB')).toBeInTheDocument();
    expect(
      await screen.findByRole('button', { name: /move originals to trash/i })
    ).toBeInTheDocument();

    // Verify real Rust persisted two distinct Assets with asset-scoped paths preserving the filename
    const { activeLesson: updatedLesson } = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { activeLessonId: ctx.lessons.soundSafari.id },
    });
    const flashcardAssets = updatedLesson!.assets.filter((a) => a.filename === 'flashcards.pdf');
    expect(flashcardAssets).toHaveLength(2);
    expect(flashcardAssets[0].id).not.toBe(flashcardAssets[1].id);
    expect(flashcardAssets[0].relativePath).toBe(`assets/${flashcardAssets[0].id}/flashcards.pdf`);
    expect(flashcardAssets[1].relativePath).toBe(`assets/${flashcardAssets[1].id}/flashcards.pdf`);

    // Dismissing toast leaves the dropped original untouched
    await user.click(screen.getByRole('button', { name: /dismiss trash toast/i }));
    expect(
      screen.queryByRole('button', { name: /move originals to trash/i })
    ).not.toBeInTheDocument();
    expect(await ctx.trashedPaths()).toEqual([flashcardsDesktop, songDesktop]);
  });

  it('supports Open in Default App, Reveal in Finder, Unlink without trashing, and shows Missing file badge while keeping other Assets usable', async () => {
    const user = userEvent.setup();
    const ctx = await renderForAssets();

    await user.click(await screen.findByText('Sound Safari'));
    await screen.findByText('poster.png');

    // Missing Asset shows a clear "Missing file" badge and disables Open/Reveal
    const missingTile = screen.getByTestId(`asset-tile-${ctx.assets.missing.id}`);
    expect(within(missingTile).getByText(/missing file/i)).toBeInTheDocument();
    expect(
      within(missingTile).getByRole('button', { name: /open moved-worksheet\.pdf in default app/i })
    ).toBeDisabled();
    expect(
      within(missingTile).getByRole('button', { name: /reveal moved-worksheet\.pdf in finder/i })
    ).toBeDisabled();

    // Healthy Asset remains fully usable
    const healthyTile = screen.getByTestId(`asset-tile-${ctx.assets.existing.id}`);
    await user.click(
      within(healthyTile).getByRole('button', { name: /open poster\.png in default app/i })
    );
    await user.click(
      within(healthyTile).getByRole('button', { name: /reveal poster\.png in finder/i })
    );
    expect(ctx.shell.getOpenedAssetIds()).toEqual([ctx.assets.existing.id]);
    expect(ctx.shell.getRevealedAssetIds()).toEqual([ctx.assets.existing.id]);

    // Unlink healthy Asset -> removes tile from Lesson without trashing the Vault file
    await user.click(
      within(healthyTile).getByRole('button', { name: /unlink poster\.png from lesson/i })
    );
    await waitFor(() => {
      expect(screen.queryByText('poster.png')).not.toBeInTheDocument();
    });
    expect(await ctx.trashedPaths()).toEqual([]);

    // Missing Asset can still be unlinked cleanly
    await user.click(
      within(missingTile).getByRole('button', {
        name: /unlink moved-worksheet\.pdf from lesson/i,
      })
    );
    await waitFor(() => {
      expect(screen.queryByText('moved-worksheet.pdf')).not.toBeInTheDocument();
    });
  });

  it('surfaces a visible error alert when file import fails via withVaultFaults', async () => {
    const user = userEvent.setup();
    const ctx = await renderForAssets();
    const fixturePath = await ctx.createFixtureFile('desktop/blocked.pdf', {
      content: '%PDF-1.4',
    });

    await user.click(await screen.findByText('Sound Safari'));
    await screen.findByLabelText(/lesson title/i);

    ctx.vault.setFault('importFileAssets', 'Insufficient disk space');
    ctx.shell.queueFileResponse([fixturePath]);
    await user.click(screen.getByRole('button', { name: /add files/i }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/insufficient disk space/i);
    expect(screen.queryByText('blocked.pdf')).not.toBeInTheDocument();
    expect(await ctx.trashedPaths()).toEqual([]);

    await user.click(within(alert).getByRole('button', { name: /dismiss/i }));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

describe('Multi-field instant search across the Vault', () => {
  async function renderForSearch() {
    const ctx = await renderLibraryApp(App, {
      vaultName: 'SearchVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          {
            key: 'warmup',
            title: 'Circle Warm-Up',
            aimsMarkdown: 'Quick rhythm greeting.',
            props: ['Silk Scarves'],
          },
          {
            key: 'cloud',
            title: 'Cloud Collage',
            aimsMarkdown: 'Glue fluffy cotton balls onto blue cardstock.',
            themeKeys: ['weather'],
            tags: ['Craft'],
            props: ['Safety Scissors'],
          },
          {
            key: 'listening',
            title: 'Listening Walk',
            aimsMarkdown: 'Practice auditory focus outdoors.',
            themeKeys: ['senses'],
            tags: ['Songs/Tambourins'],
            props: ['Wooden Tambourine'],
          },
        ],
        fileAssets: [
          {
            key: 'chimes',
            filename: 'forest_chimes.mp3',
            sizeBytes: 2048,
            lessonKey: 'listening',
          },
          {
            key: 'cumulus',
            filename: 'cumulus_worksheet.pdf',
            sizeBytes: 4096,
            lessonKey: 'cloud',
          },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('filters Lessons immediately across title, aims, Props, Tags, and Asset filenames and clears search', async () => {
    const user = userEvent.setup();
    await renderForSearch();

    await screen.findByText('Listening Walk');
    expect(screen.getByText('Cloud Collage')).toBeInTheDocument();
    expect(screen.getByText('Circle Warm-Up')).toBeInTheDocument();

    const searchInput = screen.getByRole('searchbox', { name: /search lessons/i });
    expect(screen.queryByRole('button', { name: /clear search/i })).not.toBeInTheDocument();

    // Match by Prop label
    await user.type(searchInput, 'Wooden Tambourine');
    await waitFor(() => {
      expect(screen.getByText('Listening Walk')).toBeInTheDocument();
      expect(screen.queryByText('Cloud Collage')).not.toBeInTheDocument();
      expect(screen.queryByText('Circle Warm-Up')).not.toBeInTheDocument();
    });

    // Clear button appears and resets search
    const clearBtn = screen.getByRole('button', { name: /clear search/i });
    await user.click(clearBtn);
    await waitFor(() => {
      expect(screen.getByText('Cloud Collage')).toBeInTheDocument();
      expect(screen.getByText('Circle Warm-Up')).toBeInTheDocument();
    });

    // Match by Asset filename
    await user.type(searchInput, 'cumulus_worksheet');
    await waitFor(() => {
      expect(screen.getByText('Cloud Collage')).toBeInTheDocument();
      expect(screen.queryByText('Listening Walk')).not.toBeInTheDocument();
    });

    // Match by aimsMarkdown
    await user.clear(searchInput);
    await user.type(searchInput, 'rhythm greeting');
    await waitFor(() => {
      expect(screen.getByText('Circle Warm-Up')).toBeInTheDocument();
      expect(screen.queryByText('Cloud Collage')).not.toBeInTheDocument();
    });
  });

  it('shows active filter scope with Search All Lessons and distinguishes scoped vs Vault-wide empty states', async () => {
    const user = userEvent.setup();
    await renderForSearch();

    await screen.findByText('Listening Walk');

    // Select Weather Theme and switch to Lessons tab
    const sidebarNav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(sidebarNav).getByRole('button', { name: 'Weather' }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await waitFor(() => {
      expect(screen.getByText('Cloud Collage')).toBeInTheDocument();
      expect(screen.queryByText('Listening Walk')).not.toBeInTheDocument();
    });

    const searchInput = screen.getByRole('searchbox', { name: /search lessons/i });

    // Search for something that DOES match in Weather -> scope banner offers broadening to All Lessons
    await user.type(searchInput, 'Cloud');
    const scopeBanner = await screen.findByTestId('search-scope-banner');
    expect(scopeBanner).toHaveTextContent(/Weather/i);
    expect(
      within(scopeBanner).getByRole('button', { name: /search all lessons/i })
    ).toBeInTheDocument();

    // Search for "Tambourine" while scoped to Weather -> scoped empty state with "Search All Lessons"
    await user.clear(searchInput);
    await user.type(searchInput, 'Tambourine');
    await waitFor(() => {
      expect(screen.getByText(/no matching lessons in weather/i)).toBeInTheDocument();
    });

    // Click "Search All Lessons" -> keeps query, switches to All Lessons, shows Listening Walk
    const searchAllButtons = screen.getAllByRole('button', { name: /search all lessons/i });
    await user.click(searchAllButtons[0]);

    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'All' })).toBeInTheDocument();
      expect(screen.getByText('Listening Walk')).toBeInTheDocument();
    });
    expect(searchInput).toHaveValue('Tambourine');

    // Search for something absent from the entire Vault -> Vault-wide empty state (no "Search All Lessons")
    await user.clear(searchInput);
    await user.type(searchInput, 'nonexistent-xylophone');
    await waitFor(() => {
      expect(screen.getByText(/no matching lessons in your vault/i)).toBeInTheDocument();
    });
    expect(screen.queryByRole('button', { name: /search all lessons/i })).not.toBeInTheDocument();
  });
});

describe('Thumbnails, Cover selection & Quick Preview modal', () => {
  async function renderForVisualPreview() {
    const ctx = await renderLibraryApp(App, {
      vaultName: 'SpringVault',
      seed: {
        themes: [{ key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' }],
        lessons: [{ key: 'preview', title: 'Visual Senses Pack', themeKeys: ['senses'] }],
        fileAssets: [
          { key: 'audio', filename: 'rain-song.mp3', sizeBytes: 120000, lessonKey: 'preview' },
          { key: 'pdf', filename: 'worksheet.pdf', sizeBytes: 240000, lessonKey: 'preview' },
          { key: 'img', filename: 'flashcard.png', sizeBytes: 64000, lessonKey: 'preview' },
          { key: 'other', filename: 'archive.zip', sizeBytes: 18000, lessonKey: 'preview' },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('auto-selects earliest visual Asset as Lesson grid cover, supports Set as Cover, and falls back on unlink', async () => {
    const user = userEvent.setup();
    const ctx = await renderForVisualPreview();

    // Grid card should auto-select the earliest visual Asset (worksheet.pdf) and render its PDF thumbnail
    const grid = await screen.findByTestId('lesson-grid');
    const coverImg = await within(grid).findByRole('img', { name: /worksheet\.pdf/i });
    expect(coverImg.getAttribute('src')).toContain('data:image/png;base64,pdf-thumb-');
    expect(ctx.pdf.renderThumbnail).toHaveBeenCalled();

    // Open Lesson detail -> PDF and image tiles render real thumbnails, audio/other show icons
    await user.click(screen.getByText('Visual Senses Pack'));

    const pdfTile = await screen.findByTestId(`asset-tile-${ctx.assets.pdf.id}`);
    expect(
      await within(pdfTile).findByRole('img', { name: /worksheet\.pdf/i })
    ).toBeInTheDocument();
    expect(within(pdfTile).getByText(/^cover$/i)).toBeInTheDocument();

    const expectedImgUrl = `asset://localhost/${encodeURIComponent(
      `${ctx.vaultInfo!.path}/${ctx.assets.img.relativePath!}`
    )}`;
    const imgTile = screen.getByTestId(`asset-tile-${ctx.assets.img.id}`);
    const imgThumb = within(imgTile).getByRole('img', { name: /flashcard\.png/i });
    expect(imgThumb).toHaveAttribute('src', expectedImgUrl);

    const audioTile = screen.getByTestId(`asset-tile-${ctx.assets.audio.id}`);
    expect(within(audioTile).queryByRole('img')).not.toBeInTheDocument();
    expect(
      within(audioTile).queryByRole('button', { name: /set .* as cover/i })
    ).not.toBeInTheDocument();

    // Click "Set as Cover" on flashcard.png -> updates cover immediately
    await user.click(within(imgTile).getByRole('button', { name: /set flashcard\.png as cover/i }));
    await waitFor(() => {
      expect(within(imgTile).getByText(/^cover$/i)).toBeInTheDocument();
    });

    // Return to grid -> Lesson card cover now displays flashcard.png resolved statelessly against vaultRoot
    await user.click(screen.getByRole('button', { name: /back to all/i }));
    const updatedGrid = await screen.findByTestId('lesson-grid');
    const newCoverImg = await within(updatedGrid).findByRole('img', { name: /flashcard\.png/i });
    expect(newCoverImg).toHaveAttribute('src', expectedImgUrl);

    // Reopen Lesson and unlink flashcard.png -> cover falls back to worksheet.pdf
    await user.click(screen.getByText('Visual Senses Pack'));
    const imgTileAgain = await screen.findByTestId(`asset-tile-${ctx.assets.img.id}`);
    await user.click(
      within(imgTileAgain).getByRole('button', { name: /unlink flashcard\.png from lesson/i })
    );
    await waitFor(() => {
      expect(screen.queryByTestId(`asset-tile-${ctx.assets.img.id}`)).not.toBeInTheDocument();
    });

    await user.click(screen.getByRole('button', { name: /back to all/i }));
    const fallbackGrid = await screen.findByTestId('lesson-grid');
    expect(
      await within(fallbackGrid).findByRole('img', { name: /worksheet\.pdf/i })
    ).toBeInTheDocument();
  });

  it('opens Quick Preview modal for image, page-navigable PDF, inline audio, and generic Assets with actions', async () => {
    const user = userEvent.setup();
    const ctx = await renderForVisualPreview();

    await user.click(await screen.findByText('Visual Senses Pack'));
    await screen.findByTestId(`asset-tile-${ctx.assets.img.id}`);

    // 1. Image Quick Preview lightbox + Set as Cover + Open/Reveal
    await user.click(
      within(screen.getByTestId(`asset-tile-${ctx.assets.img.id}`)).getByRole('button', {
        name: /preview flashcard\.png/i,
      })
    );
    const imgModal = await screen.findByRole('dialog', { name: /flashcard\.png/i });
    const lightboxImg = within(imgModal).getByRole('img', { name: /flashcard\.png/i });
    expect(lightboxImg.getAttribute('src')).toContain('asset://');

    await user.click(within(imgModal).getByRole('button', { name: /set as cover/i }));
    await waitFor(() => {
      expect(within(imgModal).getByText(/current cover/i)).toBeInTheDocument();
    });

    await user.click(within(imgModal).getByRole('button', { name: /open in default app/i }));
    await user.click(within(imgModal).getByRole('button', { name: /reveal in finder/i }));
    expect(ctx.shell.getOpenedAssetIds()).toEqual([ctx.assets.img.id]);
    expect(ctx.shell.getRevealedAssetIds()).toEqual([ctx.assets.img.id]);

    await user.click(within(imgModal).getByRole('button', { name: /close asset inspector/i }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    // 2. PDF Quick Preview with page navigation (Page 1 of 3 -> Next -> Page 2 of 3 -> Previous -> Page 1 of 3)
    await user.click(
      within(screen.getByTestId(`asset-tile-${ctx.assets.pdf.id}`)).getByRole('button', {
        name: /preview worksheet\.pdf/i,
      })
    );
    const pdfModal = await screen.findByRole('dialog', { name: /worksheet\.pdf/i });
    expect(await within(pdfModal).findByText(/page 1 of 3/i)).toBeInTheDocument();
    expect(ctx.pdf.getPageCount).toHaveBeenCalled();
    expect(ctx.pdf.renderPageToCanvas).toHaveBeenCalledWith(
      expect.stringContaining('worksheet.pdf'),
      1,
      expect.any(HTMLCanvasElement)
    );

    await user.click(within(pdfModal).getByRole('button', { name: /next page/i }));
    expect(await within(pdfModal).findByText(/page 2 of 3/i)).toBeInTheDocument();
    expect(ctx.pdf.renderPageToCanvas).toHaveBeenCalledWith(
      expect.stringContaining('worksheet.pdf'),
      2,
      expect.any(HTMLCanvasElement)
    );

    await user.click(within(pdfModal).getByRole('button', { name: /previous page/i }));
    expect(await within(pdfModal).findByText(/page 1 of 3/i)).toBeInTheDocument();
    expect(within(pdfModal).getByRole('button', { name: /set as cover/i })).toBeInTheDocument();

    await user.click(within(pdfModal).getByRole('button', { name: /close asset inspector/i }));

    // 3. Audio Quick Preview with inline HTML5 audio player (no Set as Cover)
    await user.click(
      within(screen.getByTestId(`asset-tile-${ctx.assets.audio.id}`)).getByRole('button', {
        name: /preview rain-song\.mp3/i,
      })
    );
    const audioModal = await screen.findByRole('dialog', { name: /rain-song\.mp3/i });
    const audioEl = audioModal.querySelector('audio');
    expect(audioEl).not.toBeNull();
    expect(audioEl?.hasAttribute('controls')).toBe(true);
    expect(audioEl?.getAttribute('src')).toContain('asset://');
    expect(
      within(audioModal).queryByRole('button', { name: /set as cover/i })
    ).not.toBeInTheDocument();
    expect(
      within(audioModal).getByRole('button', { name: /open in default app/i })
    ).toBeInTheDocument();
    expect(
      within(audioModal).getByRole('button', { name: /reveal in finder/i })
    ).toBeInTheDocument();

    await user.click(within(audioModal).getByRole('button', { name: /close asset inspector/i }));

    // 4. Generic file Quick Preview summary card (no Set as Cover)
    await user.click(
      within(screen.getByTestId(`asset-tile-${ctx.assets.other.id}`)).getByRole('button', {
        name: /preview archive\.zip/i,
      })
    );
    const otherModal = await screen.findByRole('dialog', { name: /archive\.zip/i });
    expect(within(otherModal).getByText(/preview not available/i)).toBeInTheDocument();
    expect(
      within(otherModal).queryByRole('button', { name: /set as cover/i })
    ).not.toBeInTheDocument();
    expect(
      within(otherModal).getByRole('button', { name: /open in default app/i })
    ).toBeInTheDocument();
    expect(
      within(otherModal).getByRole('button', { name: /reveal in finder/i })
    ).toBeInTheDocument();
  });
});

describe('Weekly Bundle drawer & WeChat ZIP export', () => {
  it('queues Lessons across Themes from Grid, List, and Detail views into the collapsible Bundle drawer, reorders, shows green/amber/red WeChat tiers, and exports a real ZIP with missing-file warnings', async () => {
    const user = userEvent.setup();
    const MB = 1024 * 1024;
    const ctx = await renderLibraryApp(App, {
      vaultName: 'BundleVault',
      exportDate: '2026-11-30',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          { key: 'senses', title: 'Sound Matching', themeKeys: ['senses'] },
          { key: 'rain', title: 'Rainstorm Pack', themeKeys: ['weather'] },
          { key: 'season', title: 'Seasons Giant Pack', themeKeys: ['weather'] },
        ],
        fileAssets: [
          { key: 'poster', filename: 'poster.png', sizeBytes: 30 * MB, lessonKey: 'senses' },
          { key: 'storm', filename: 'storm.mp3', sizeBytes: 90 * MB, lessonKey: 'rain' },
          { key: 'giant', filename: 'giant.zip', sizeBytes: 100 * MB, lessonKey: 'season' },
          {
            key: 'missing',
            filename: 'missing_cutouts.pdf',
            sizeBytes: 2 * MB,
            lessonKey: 'season',
            missingOnDisk: true,
          },
        ],
      },
    });

    // Top-bar Bundle toggle button hides the count badge when empty and drawer is closed
    const bundleToggle = await screen.findByRole('button', { name: /toggle bundle drawer/i });
    expect(within(bundleToggle).queryByTestId('bundle-count-badge')).not.toBeInTheDocument();
    expect(screen.queryByTestId('bundle-drawer')).not.toBeInTheDocument();

    // 1. Add Sound Matching from Grid view (under The Senses Theme -> Lessons tab) -> green tier (30 MB)
    await user.click(screen.getByRole('button', { name: 'The Senses' }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await screen.findByText('Sound Matching');
    await user.click(screen.getByRole('button', { name: /add sound matching to bundle/i }));
    expect(within(bundleToggle).getByTestId('bundle-count-badge')).toHaveTextContent('1');

    // Open Bundle drawer -> verify green WeChat size badge
    await user.click(bundleToggle);
    const drawer = await screen.findByTestId('bundle-drawer');
    await waitFor(() => {
      expect(within(drawer).getByTestId('bundle-size-indicator')).toHaveAttribute(
        'data-tier',
        'green'
      );
    });

    // 2. Switch to Weather Theme -> Lessons tab & List view, add Rainstorm Pack -> amber tier (120 MB)
    await user.click(screen.getByRole('button', { name: 'Weather' }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await user.click(screen.getByRole('button', { name: /list view/i }));
    await screen.findByTestId('lesson-list');
    await user.click(screen.getByRole('button', { name: /add rainstorm pack to bundle/i }));
    expect(within(bundleToggle).getByText('2')).toBeInTheDocument();

    await waitFor(() => {
      expect(within(drawer).getByTestId('bundle-size-indicator')).toHaveAttribute(
        'data-tier',
        'amber'
      );
    });

    // 3. Open Seasons Giant Pack detail view -> Bundle drawer remains accessible; add from detail header -> red tier (> 200 MB)
    await user.click(screen.getByText('Seasons Giant Pack'));
    await screen.findByLabelText(/lesson title/i);
    expect(screen.getByTestId('bundle-drawer')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /add seasons giant pack to bundle/i }));
    expect(within(bundleToggle).getByText('3')).toBeInTheDocument();

    await waitFor(() => {
      expect(within(drawer).getByTestId('bundle-size-indicator')).toHaveAttribute(
        'data-tier',
        'red'
      );
    });

    // Drag to reorder inside Bundle drawer: move Seasons Giant Pack (index 2) before Sound Matching (index 0)
    const itemsBefore = within(drawer).getAllByTestId('bundle-queue-item');
    expect(itemsBefore.map((el) => el.getAttribute('data-lesson-id'))).toEqual([
      ctx.lessons.senses.id,
      ctx.lessons.rain.id,
      ctx.lessons.season.id,
    ]);
    await fireEvent.dragStart(itemsBefore[2]);
    await fireEvent.dragOver(itemsBefore[0]);
    await fireEvent.drop(itemsBefore[0]);
    await fireEvent.dragEnd(itemsBefore[2]);

    const itemsAfter = within(drawer).getAllByTestId('bundle-queue-item');
    expect(itemsAfter.map((el) => el.getAttribute('data-lesson-id'))).toEqual([
      ctx.lessons.season.id,
      ctx.lessons.senses.id,
      ctx.lessons.rain.id,
    ]);

    // Export button is NOT disabled even in red > 200 MB state
    const exportBtn = within(drawer).getByRole('button', { name: /export \.zip for wechat/i });
    expect(exportBtn).not.toBeDisabled();
    await user.click(exportBtn);

    // Export success + missing-file warning are clearly surfaced in the drawer
    expect(
      await within(drawer).findByText(/Week_Prep_2026-11-30\.zip/, {}, { timeout: 10000 })
    ).toBeInTheDocument();
    expect(within(drawer).getByText(/missing_cutouts\.pdf/)).toBeInTheDocument();

    // Verify the real .zip archive written by Rust on disk reflects the reordered teaching sequence
    const exportedZipPath = path.join(ctx.paths.exportsDir, 'Week_Prep_2026-11-30.zip');
    expect(fs.existsSync(exportedZipPath)).toBe(true);
    expect(ctx.shell.getRevealedPaths()).toEqual([exportedZipPath]);
    const entryNames = readZipEntryNames(exportedZipPath);
    expect(entryNames).toEqual([
      'Lesson Prep Guide (2026-11-30).pdf',
      '01_Seasons_Giant_Pack/giant.zip',
      '02_Sound_Matching/poster.png',
      '03_Rainstorm_Pack/storm.mp3',
    ]);
    expect(entryNames.some((n) => n.endsWith('.txt'))).toBe(false);
    const pdfText = readZipTextEntry(exportedZipPath, 'Lesson Prep Guide (2026-11-30).pdf');
    expect(pdfText).toContain('Seasons Giant Pack');
    expect(pdfText).toContain('Sound Matching');
    expect(pdfText).toContain('Rainstorm Pack');

    // Remove individual item & Clear All
    await user.click(
      within(drawer).getByRole('button', { name: /remove rainstorm pack from bundle/i })
    );
    expect(within(bundleToggle).getByText('2')).toBeInTheDocument();

    await user.click(within(drawer).getByRole('button', { name: /clear all/i }));
    expect(within(bundleToggle).queryByTestId('bundle-count-badge')).not.toBeInTheDocument();
  });

  it('surfaces a dismissible Bundle export error alert via withVaultFaults without faking backend state', async () => {
    const user = userEvent.setup();
    const ctx = await renderLibraryApp(App, {
      vaultName: 'BundleVault',
      exportDate: '2026-11-30',
      seed: {
        lessons: [{ key: 'senses', title: 'Sound Matching' }],
        fileAssets: [
          { key: 'poster', filename: 'poster.png', content: 'png-bytes', lessonKey: 'senses' },
        ],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await screen.findByText('Sound Matching');
    await user.click(screen.getByRole('button', { name: /add sound matching to bundle/i }));
    await user.click(screen.getByRole('button', { name: /toggle bundle drawer/i }));
    const drawer = await screen.findByTestId('bundle-drawer');

    ctx.vault.setFault('exportBundleZip', 'Downloads folder is not writable');
    await user.click(within(drawer).getByRole('button', { name: /export \.zip for wechat/i }));

    const alert = await within(drawer).findByRole('alert');
    expect(alert).toHaveTextContent(/downloads folder is not writable/i);
    expect(within(drawer).queryByTestId('bundle-export-success')).not.toBeInTheDocument();

    await user.click(within(alert).getByRole('button', { name: /dismiss/i }));
    expect(within(drawer).queryByRole('alert')).not.toBeInTheDocument();
  });

  it('keeps Bundle export succeeded when Finder reveal fails and lets the user retry Reveal in Finder', async () => {
    const user = userEvent.setup();
    const ctx = await renderLibraryApp(App, {
      vaultName: 'BundleRevealUiVault',
      exportDate: '2026-11-30',
      seed: {
        lessons: [{ key: 'senses', title: 'Sound Matching' }],
        fileAssets: [
          { key: 'poster', filename: 'poster.png', content: 'png-bytes', lessonKey: 'senses' },
        ],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await screen.findByText('Sound Matching');
    await user.click(screen.getByRole('button', { name: /add sound matching to bundle/i }));
    await user.click(screen.getByRole('button', { name: /toggle bundle drawer/i }));
    const drawer = await screen.findByTestId('bundle-drawer');

    ctx.shell.setRevealPathError('Finder permission denied');
    await user.click(within(drawer).getByRole('button', { name: /export \.zip for wechat/i }));

    const successCard = await within(drawer).findByTestId('bundle-export-success');
    expect(successCard).toHaveTextContent(/Week_Prep_2026-11-30\.zip/);
    expect(successCard).toHaveTextContent(/saved to downloads\./i);
    expect(successCard).not.toHaveTextContent(/revealed in finder/i);

    const alert = await within(drawer).findByRole('alert');
    expect(alert).toHaveTextContent(/finder permission denied/i);

    const exportedZipPath = path.join(ctx.paths.exportsDir, 'Week_Prep_2026-11-30.zip');
    expect(fs.existsSync(exportedZipPath)).toBe(true);
    expect(ctx.shell.getRevealedPaths()).toEqual([]);

    // Retry Reveal in Finder from the success card
    ctx.shell.setRevealPathError(null);
    await user.click(within(successCard).getByRole('button', { name: /reveal in finder/i }));

    await waitFor(() => {
      expect(ctx.shell.getRevealedPaths()).toEqual([exportedZipPath]);
    });
    expect(successCard).toHaveTextContent(/saved to downloads & revealed in finder\./i);
    expect(within(drawer).queryByRole('alert')).not.toBeInTheDocument();
  });

  it('keeps queued Bundle drawer metadata and cover thumbnail live-synced when updating Lesson title, Theme, Tag, or deleting its cover Asset', async () => {
    const user = userEvent.setup();
    const MB = 1024 * 1024;
    const ctx = await renderLibraryApp(App, {
      vaultName: 'BundleSyncVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [{ key: 'senses', title: 'Sound Matching', themeKeys: ['senses'] }],
        fileAssets: [
          {
            key: 'poster',
            filename: 'poster.png',
            sizeBytes: 30 * MB,
            themeKeys: ['senses'],
            lessonKey: 'senses',
          },
        ],
        coverAssets: [{ lessonKey: 'senses', assetKey: 'poster' }],
      },
    });

    // Queue Sound Matching and open the Bundle drawer
    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await screen.findByText('Sound Matching');
    await user.click(screen.getByRole('button', { name: /add sound matching to bundle/i }));
    await user.click(screen.getByRole('button', { name: /toggle bundle drawer/i }));
    const drawer = await screen.findByTestId('bundle-drawer');

    const queuedItem = within(drawer).getByTestId('bundle-queue-item');
    expect(within(queuedItem).getByText('Sound Matching')).toBeInTheDocument();
    expect(within(queuedItem).getByRole('img', { name: /poster\.png/i })).toBeInTheDocument();

    // Open Sound Matching detail view while the Bundle drawer remains open
    await user.click(within(screen.getByTestId('lesson-grid')).getByText('Sound Matching'));
    const titleInput = await screen.findByLabelText(/lesson title/i);

    // Update Theme (add Music), attach Tag (#Warm-up), and rename Lesson title
    await user.click(screen.getByRole('button', { name: /add theme/i }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: /music/i }));
    expect(await screen.findByRole('button', { name: /remove theme music/i })).toBeInTheDocument();

    const tagInput = screen.getByLabelText(/add tag/i);
    await user.type(tagInput, 'Warm-up{Enter}');
    expect(await screen.findByRole('button', { name: /remove tag warm-up/i })).toBeInTheDocument();

    await user.clear(titleInput);
    await user.type(titleInput, 'Sound & Rhythm Matching');
    fireEvent.blur(titleInput);

    // Bundle drawer immediately reflects the updated title while preserving cover thumbnail
    await waitFor(() => {
      expect(within(drawer).getByText('Sound & Rhythm Matching')).toBeInTheDocument();
      expect(
        within(drawer).getByRole('button', { name: /remove sound & rhythm matching from bundle/i })
      ).toBeInTheDocument();
    });
    expect(within(drawer).getByRole('img', { name: /poster\.png/i })).toBeInTheDocument();

    // Return to library, switch to Assets tab, and delete poster.png via Asset Inspector
    await user.click(screen.getByRole('button', { name: /back to/i }));
    await user.click(await screen.findByRole('tab', { name: /^Assets$/i }));
    const posterCard = await screen.findByTestId(`asset-card-${ctx.assets.poster.id}`);
    await user.click(within(posterCard).getByRole('button', { name: /inspect poster\.png/i }));
    const inspector = await screen.findByRole('dialog', { name: /poster\.png/i });
    await user.click(within(inspector).getByRole('button', { name: /delete asset/i }));
    const confirmDialog = await screen.findByRole('dialog', { name: /delete asset/i });
    await user.click(within(confirmDialog).getByRole('button', { name: /^delete asset$/i }));

    // Bundle drawer immediately removes the deleted cover thumbnail from the non-active queued Lesson
    await waitFor(() => {
      expect(within(drawer).queryByRole('img', { name: /poster\.png/i })).not.toBeInTheDocument();
    });
    expect(within(drawer).getByText('Sound & Rhythm Matching')).toBeInTheDocument();
  });

  it('displays live WeChat size tier, Asset Group missing-file context, and exports group subfolders when queuing a Lesson linked to an Asset Group', async () => {
    const user = userEvent.setup();
    const MB = 1024 * 1024;
    const ctx = await renderLibraryApp(App, {
      vaultName: 'GroupBundleAppVault',
      exportDate: '2026-11-30',
      seed: {
        lessons: [{ key: 'winter', title: 'Winter Craft' }],
        fileAssets: [
          { key: 'template', filename: 'body.pdf', sizeBytes: 4096 },
          { key: 'video', filename: 'demo.mp4', sizeBytes: 120 * MB },
          { key: 'missingHat', filename: 'hat_template.pdf', sizeBytes: 1024 },
        ],
      },
    });

    const group = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [
          ctx.assets.template.id,
          ctx.assets.video.id,
          ctx.assets.missingHat.id,
        ],
      },
    });
    await ctx.vault.mutate({
      op: 'updateAssetGroup',
      input: {
        id: group.id,
        notesMarkdown: 'Bring safety scissors.',
      },
    });
    await ctx.unlinkAssetFile(ctx.assets.missingHat);
    await ctx.vault.mutate({
      op: 'linkAssetGroupsToLesson',
      lessonId: ctx.lessons.winter.id,
      groupIds: [group.id],
    });

    // Queue Winter Craft and open the Bundle drawer
    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await screen.findByText('Winter Craft');
    await user.click(screen.getByRole('button', { name: /add winter craft to bundle/i }));
    await user.click(screen.getByRole('button', { name: /toggle bundle drawer/i }));
    const drawer = await screen.findByTestId('bundle-drawer');

    // Amber WeChat tier (120 MB inside linked Asset Group) & missing-file warning with Lesson + Group context
    await waitFor(() => {
      expect(within(drawer).getByTestId('bundle-size-indicator')).toHaveAttribute(
        'data-tier',
        'amber'
      );
      const warnings = within(drawer).getByTestId('bundle-missing-warnings');
      expect(within(warnings).getByText(/hat_template\.pdf/)).toBeInTheDocument();
      expect(within(warnings).getByText(/Winter Craft · Snowman Craft/)).toBeInTheDocument();
    });

    // Export ZIP and verify group subfolder + Lesson Prep Guide PDF on disk
    await user.click(within(drawer).getByRole('button', { name: /export \.zip for wechat/i }));
    expect(
      await within(drawer).findByText(/Week_Prep_2026-11-30\.zip/, {}, { timeout: 10000 })
    ).toBeInTheDocument();

    const exportedZipPath = path.join(ctx.paths.exportsDir, 'Week_Prep_2026-11-30.zip');
    expect(fs.existsSync(exportedZipPath)).toBe(true);
    const entryNames = readZipEntryNames(exportedZipPath);
    expect(entryNames).toEqual([
      'Lesson Prep Guide (2026-11-30).pdf',
      '01_Winter_Craft/Snowman_Craft/body.pdf',
      '01_Winter_Craft/Snowman_Craft/demo.mp4',
    ]);
    expect(entryNames.some((n) => n.endsWith('.txt'))).toBe(false);
    const pdfText = readZipTextEntry(exportedZipPath, 'Lesson Prep Guide (2026-11-30).pdf');
    expect(pdfText).toContain('Winter Craft');
    expect(pdfText).toContain('Snowman Craft');
  });
});

describe('Reusable Assets, Lessons | Assets Theme switcher & Unlink workflow', () => {
  it('switches between Lessons and Assets across All, Unassigned, and Themes in Grid/List views, unlinks Assets inside Lesson detail, and confirms safe Theme deletion', async () => {
    const user = userEvent.setup();
    const ctx = await renderLibraryApp(App, {
      vaultName: 'HolidayVault',
      seed: {
        themes: [{ key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' }],
        lessons: [
          { key: 'jingle', title: 'Jingle Bells Circle', themeKeys: ['christmas'] },
        ],
        fileAssets: [
          {
            key: 'star',
            filename: 'star.png',
            sizeBytes: 2048,
            title: 'Star Craft Template',
            notesMarkdown: 'Fold along the dotted line.',
            themeKeys: ['christmas'],
            tagNames: ['Craft'],
            lessonKey: 'jingle',
          },
        ],
        textAssets: [
          {
            key: 'game',
            title: 'Freeze Dance Game',
            notesMarkdown: 'Stop moving whenever the bells pause.',
            tagNames: ['Game'],
          },
        ],
        coverAssets: [{ lessonKey: 'jingle', assetKey: 'star' }],
      },
    });

    // Sidebar has "All" (renamed from "All Lessons") and header has Lessons | Assets tabs
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    expect(within(nav).getByRole('button', { name: /^All$/i })).toBeInTheDocument();

    const tablist = screen.getByRole('tablist', { name: /vault view/i });
    const lessonsTab = within(tablist).getByRole('tab', { name: /^Lessons$/i });
    const assetsTab = within(tablist).getByRole('tab', { name: /^Assets$/i });
    expect(assetsTab).toHaveAttribute('aria-selected', 'true');

    // Assets tab is active by default under All -> shows both Star Craft Template (1 Lesson, Craft, notes) and Freeze Dance Game (0 Lessons, Game)
    const assetGrid = await screen.findByTestId('asset-grid');
    expect(within(assetGrid).getByText('Star Craft Template')).toBeInTheDocument();
    expect(within(assetGrid).getByText('Freeze Dance Game')).toBeInTheDocument();
    expect(within(assetGrid).getByText(/1 Lesson/i)).toBeInTheDocument();
    expect(within(assetGrid).getByText(/Unused/i)).toBeInTheDocument();

    // Switching to Lessons and then clicking a Theme or All defaults back to Assets
    await user.click(lessonsTab);
    expect(lessonsTab).toHaveAttribute('aria-selected', 'true');
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    expect(assetsTab).toHaveAttribute('aria-selected', 'true');
    await user.click(lessonsTab);
    expect(lessonsTab).toHaveAttribute('aria-selected', 'true');
    await user.click(within(nav).getByRole('button', { name: /^All$/i }));
    expect(assetsTab).toHaveAttribute('aria-selected', 'true');

    // Toggle List view on Assets tab
    await user.click(screen.getByRole('button', { name: /list view/i }));
    expect(screen.getByTestId('asset-list')).toBeInTheDocument();
    expect(screen.getByText('Star Craft Template')).toBeInTheDocument();

    // Switch to No Theme -> only Freeze Dance Game appears
    await user.click(within(nav).getByRole('button', { name: /no theme/i }));
    await waitFor(() => {
      expect(screen.queryByText('Star Craft Template')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Freeze Dance Game')).toBeInTheDocument();

    // Switch to Christmas -> only Star Craft Template appears
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    expect(await screen.findByText('Star Craft Template')).toBeInTheDocument();
    expect(screen.queryByText('Freeze Dance Game')).not.toBeInTheDocument();

    // Switch back to Lessons, open Jingle Bells Circle, unlink Star Craft Template -> stays in Assets tab!
    await user.click(lessonsTab);
    await user.click(await screen.findByText('Jingle Bells Circle'));
    await user.click(
      await screen.findByRole('button', { name: /unlink star craft template from lesson/i })
    );

    await waitFor(() => {
      expect(screen.queryByTestId(`asset-tile-${ctx.assets.star.id}`)).not.toBeInTheDocument();
    });
    expect(await ctx.trashedPaths()).toEqual([]);

    // Return to library and switch to Assets tab -> Star Craft Template is still in Christmas with Unused badge
    await user.click(screen.getByRole('button', { name: /back to/i }));
    await user.click(await screen.findByRole('tab', { name: /^Assets$/i }));
    expect(await screen.findByText('Star Craft Template')).toBeInTheDocument();

    // Open Delete Theme dialog -> copy mentions both Lessons and Assets remain safe
    await user.click(screen.getByRole('button', { name: /delete theme christmas/i }));
    const deleteDialog = await screen.findByRole('dialog');
    expect(within(deleteDialog).getByText(/lessons and assets/i)).toBeInTheDocument();
  });
});

describe('Standalone file Asset import and ⌘ Copy vs. Move UX', () => {
  function renderImportTestApp() {
    return renderLibraryApp(App, {
      vaultName: 'ImportUXVault',
      seed: {
        themes: [{ key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' }],
        lessons: [{ key: 'holiday', title: 'Holiday Crafts', themeKeys: ['christmas'] }],
      },
    });
  }

  it('supports split Add Files | ▾ Copy default, explicit Move menu item, and live ⌘ key flip in Assets tab', async () => {
    const user = userEvent.setup();
    const ctx = await renderImportTestApp();

    const treeSheet = await ctx.createFixtureFile('downloads/tree-sheet.pdf', {
      content: '%PDF-1.4 tree',
    });
    const ornament = await ctx.createFixtureFile('downloads/ornament.png', {
      content: 'png-ornament',
    });
    const bells = await ctx.createFixtureFile('downloads/bells.mp3', {
      content: 'ID3-bells',
    });

    // Navigate to Christmas -> Assets tab
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    // Split button defaults to Copy ("Add Files"); New Text Asset and New Asset Group are consolidated into its menu in the top bar
    const topBar = screen.getByRole('banner');
    const primaryBtn = await within(topBar).findByRole('button', { name: /^Add Files$/i });
    expect(primaryBtn).toHaveAttribute('data-mode', 'copy');
    expect(within(topBar).queryByRole('button', { name: /^New Text Asset$/i })).not.toBeInTheDocument();
    expect(within(topBar).queryByRole('button', { name: /^New Asset Group$/i })).not.toBeInTheDocument();

    // 1. Default click copies into Christmas Assets and shows opt-in "Move originals to Trash?" toast
    ctx.shell.queueFileResponse([treeSheet]);
    await user.click(primaryBtn);

    expect(await screen.findByText('tree-sheet.pdf')).toBeInTheDocument();
    expect(
      await screen.findByRole('button', { name: /move originals to trash/i })
    ).toBeInTheDocument();
    expect(await ctx.trashedPaths()).toEqual([]);

    // 2. Open ▾ menu and verify Copy, Move, New Text Asset, and New Group items, then choose Move
    await user.click(screen.getByRole('button', { name: /more file import options/i }));
    const moveMenuItem = await screen.findByRole('menuitem', {
      name: /move files into vault.*originals → trash/i,
    });
    expect(
      screen.getByRole('menuitem', { name: /copy files into vault/i })
    ).toBeInTheDocument();
    expect(screen.getByRole('menuitem', { name: /new text asset/i })).toBeInTheDocument();
    expect(screen.getByRole('menuitem', { name: /new asset group/i })).toBeInTheDocument();

    ctx.shell.queueFileResponse([ornament]);
    await user.click(moveMenuItem);

    expect(await screen.findByText('ornament.png')).toBeInTheDocument();
    expect(await ctx.trashedPaths()).toEqual([ornament]);
    // Redundant trash toast is skipped; clean move confirmation toast is shown instead
    expect(
      screen.queryByRole('button', { name: /move originals to trash/i })
    ).not.toBeInTheDocument();
    expect(await screen.findByTestId('import-move-toast')).toHaveTextContent(
      /moved 1 file into your vault/i
    );

    // 3. Holding ⌘ Command flips the primary button live to amber "⌘ Move Files"
    await fireEvent.keyDown(window, { key: 'Meta', metaKey: true });
    const movePrimaryBtn = await screen.findByRole('button', { name: /⌘ move files/i });
    expect(movePrimaryBtn).toHaveAttribute('data-mode', 'move');

    ctx.shell.queueFileResponse([bells]);
    await user.click(movePrimaryBtn);

    expect(await screen.findByText('bells.mp3')).toBeInTheDocument();
    expect(await ctx.trashedPaths()).toEqual([ornament, bells]);

    // Releasing ⌘ flips primary button back to "Add Files"
    await fireEvent.keyUp(window, { key: 'Meta', metaKey: false });
    expect(await screen.findByRole('button', { name: /^Add Files$/i })).toHaveAttribute(
      'data-mode',
      'copy'
    );
  });

  it('flips live drag-and-drop overlay between Copy and ⌘ Move in both Assets tab and Lesson detail', async () => {
    const user = userEvent.setup();
    const ctx = await renderImportTestApp();

    const santaPdf = await ctx.createFixtureFile('downloads/santa.pdf', {
      content: '%PDF-1.4 santa',
    });
    const wreathPng = await ctx.createFixtureFile('downloads/wreath.png', {
      content: 'png-wreath',
    });

    // 1. Assets tab under Christmas: enter shows Copy overlay, holding ⌘ flips live to Move overlay, drop moves originals
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));
    await screen.findByRole('button', { name: /^Add Files$/i });

    ctx.shell.setCommandKeyPressed(false);
    ctx.shell.emitFileDrop({ type: 'enter', paths: [santaPdf] });

    const overlay = await screen.findByTestId('file-drop-overlay');
    expect(overlay).toHaveAttribute('data-mode', 'copy');
    expect(within(overlay).getByText(/drop to copy into vault/i)).toBeInTheDocument();

    // Simulate holding ⌘ while dragging from Finder (polled via isCommandKeyPressed)
    ctx.shell.setCommandKeyPressed(true);
    await waitFor(() => {
      expect(screen.getByTestId('file-drop-overlay')).toHaveAttribute('data-mode', 'move');
    });
    expect(
      screen.getByText(/⌘ held — drop to move into vault \(originals will be moved to macos trash\)/i)
    ).toBeInTheDocument();

    // Drop while ⌘ is held -> copies, persists under Christmas, and trashes original immediately
    ctx.shell.emitFileDrop({ type: 'drop', paths: [santaPdf] });

    await waitFor(() => {
      expect(screen.queryByTestId('file-drop-overlay')).not.toBeInTheDocument();
    });
    expect(await screen.findByText('santa.pdf')).toBeInTheDocument();
    expect(await ctx.trashedPaths()).toEqual([santaPdf]);
    expect(
      screen.queryByRole('button', { name: /move originals to trash/i })
    ).not.toBeInTheDocument();

    // 2. Lesson detail: verify same live overlay & Move drop behavior inside a Lesson
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByText('Holiday Crafts'));
    await screen.findByTestId('asset-drop-zone');

    ctx.shell.setCommandKeyPressed(false);
    ctx.shell.emitFileDrop({ type: 'enter', paths: [wreathPng] });
    expect(await screen.findByTestId('file-drop-overlay')).toHaveAttribute('data-mode', 'copy');

    ctx.shell.setCommandKeyPressed(true);
    await waitFor(() => {
      expect(screen.getByTestId('file-drop-overlay')).toHaveAttribute('data-mode', 'move');
    });

    ctx.shell.emitFileDrop({ type: 'drop', paths: [wreathPng] });
    expect(await screen.findByText('wreath.png')).toBeInTheDocument();
    expect(await ctx.trashedPaths()).toEqual([santaPdf, wreathPng]);
  });

  it('keeps the Move originals to Trash toast visible across navigation, tab switches, Lesson close, and search', async () => {
    const user = userEvent.setup();
    const ctx = await renderImportTestApp();

    const posterPdf = await ctx.createFixtureFile('downloads/poster.pdf', {
      content: '%PDF-1.4 poster',
    });

    // Import in Copy mode under Christmas -> Assets tab
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    ctx.shell.queueFileResponse([posterPdf]);
    await user.click(await screen.findByRole('button', { name: /^Add Files$/i }));
    expect(await screen.findByText('poster.pdf')).toBeInTheDocument();
    expect(
      await screen.findByRole('button', { name: /move originals to trash/i })
    ).toBeInTheDocument();

    // Switch Themes (All) and tabs (Lessons) -> toast stays visible
    await user.click(within(nav).getByRole('button', { name: /^All$/i }));
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    expect(
      screen.getByRole('button', { name: /move originals to trash/i })
    ).toBeInTheDocument();

    // Open a Lesson and return to library -> switch back to Assets -> toast stays visible
    await user.click(await screen.findByText('Holiday Crafts'));
    await screen.findByTestId('asset-drop-zone');
    await user.click(screen.getByRole('button', { name: /back to/i }));
    await user.click(await screen.findByRole('tab', { name: /^Assets$/i }));
    expect(
      screen.getByRole('button', { name: /move originals to trash/i })
    ).toBeInTheDocument();

    // Type in search -> toast stays visible
    const searchInput = screen.getByRole('searchbox');
    await user.type(searchInput, 'poster');
    expect(
      screen.getByRole('button', { name: /move originals to trash/i })
    ).toBeInTheDocument();

    // Clicking the persistent toast trashes the original and dismisses it
    await user.click(screen.getByRole('button', { name: /move originals to trash/i }));
    await waitFor(() => {
      expect(
        screen.queryByRole('button', { name: /move originals to trash/i })
      ).not.toBeInTheDocument();
    });
    expect(await ctx.trashedPaths()).toEqual([posterPdf]);
  });
});

describe('Assets filter bar (Multi-Tag AND, Kind, Unused) and expanded Search', () => {
  function renderFilterTestApp() {
    return renderLibraryApp(App, {
      vaultName: 'InspirationVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          {
            key: 'christmasParty',
            title: 'Christmas Party Lesson',
            aimsMarkdown: 'Celebrate together.',
            themeKeys: ['christmas'],
            tags: ['LessonOnly'],
          },
        ],
        fileAssets: [
          {
            key: 'rainAudio',
            filename: 'raindrop_loop.mp3',
            sizeBytes: 4096,
            title: 'Raindrop Rhythm Track',
            notesMarkdown: 'Play softly during rest.',
            themeKeys: ['weather'],
            tagNames: ['Song'],
          },
          {
            key: 'santaImg',
            filename: 'santa_hat.png',
            sizeBytes: 1024,
            title: 'Santa Hat Flashcard',
            notesMarkdown: 'Laminate for circle time.',
            themeKeys: ['christmas'],
            tagNames: ['Worksheet'],
          },
          {
            key: 'treePdf',
            filename: 'scan_04_final.pdf',
            sizeBytes: 2048,
            title: 'Origami Paper Tree',
            notesMarkdown: 'Fold along the gold dotted line.',
            themeKeys: ['christmas'],
            tagNames: ['Craft', 'Worksheet'],
            lessonKey: 'christmasParty',
          },
        ],
        textAssets: [
          {
            key: 'freezeGame',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze whenever sleigh bells stop.',
            themeKeys: ['christmas'],
            tagNames: ['Craft', 'Game'],
          },
        ],
      },
    });
  }

  it('filters Assets with scope-retained multi-Tag AND pills, kind selector, Unused toggle, and Clear filters', async () => {
    const user = userEvent.setup();
    await renderFilterTestApp();

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    const filterBar = await screen.findByTestId('asset-filter-bar');

    // No inline Tag chips rendered before selection; Tags popover holds only scoped Christmas Asset Tags
    expect(within(filterBar).queryByText('Craft')).not.toBeInTheDocument();
    const tagsTrigger = within(filterBar).getByRole('button', { name: /^tags/i });
    expect(within(tagsTrigger).queryByTestId('tag-filter-count')).not.toBeInTheDocument();
    await user.click(tagsTrigger);

    const tagSearch = within(filterBar).getByRole('searchbox', { name: /filter tags/i });
    const tagMenu = within(filterBar).getByRole('menu', { name: /asset tags/i });
    expect(within(tagMenu).getByRole('menuitemcheckbox', { name: /craft/i })).toBeInTheDocument();
    expect(within(tagMenu).getByRole('menuitemcheckbox', { name: /game/i })).toBeInTheDocument();
    expect(
      within(tagMenu).getByRole('menuitemcheckbox', { name: /worksheet/i })
    ).toBeInTheDocument();
    expect(
      within(tagMenu).queryByRole('menuitemcheckbox', { name: /song/i })
    ).not.toBeInTheDocument();
    expect(
      within(tagMenu).queryByRole('menuitemcheckbox', { name: /lessononly/i })
    ).not.toBeInTheDocument();

    // Live filter inside Tags popover narrows list and clears cleanly
    await user.type(tagSearch, 'cra');
    expect(within(tagMenu).getByRole('menuitemcheckbox', { name: /craft/i })).toBeInTheDocument();
    expect(
      within(tagMenu).queryByRole('menuitemcheckbox', { name: /game/i })
    ).not.toBeInTheDocument();

    // Click Craft -> matches Origami Paper Tree & Christmas Freeze Dance; popover stays open for multi-select
    await user.click(within(tagMenu).getByRole('menuitemcheckbox', { name: /craft/i }));
    await waitFor(() => {
      expect(screen.queryByText('Santa Hat Flashcard')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Origami Paper Tree')).toBeInTheDocument();
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(within(tagsTrigger).getByTestId('tag-filter-count')).toHaveTextContent('1');

    // Clear tag search to verify Game & Worksheet are still scope-retained, then add Game (AND semantics)
    await user.click(within(filterBar).getByRole('button', { name: /clear tag filter search/i }));
    expect(within(tagMenu).getByRole('menuitemcheckbox', { name: /game/i })).toBeInTheDocument();
    expect(
      within(tagMenu).getByRole('menuitemcheckbox', { name: /worksheet/i })
    ).toBeInTheDocument();

    await user.click(within(tagMenu).getByRole('menuitemcheckbox', { name: /game/i }));
    await waitFor(() => {
      expect(screen.queryByText('Origami Paper Tree')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(within(tagsTrigger).getByTestId('tag-filter-count')).toHaveTextContent('2');
    expect(
      within(tagMenu).getByRole('menuitemcheckbox', { name: /worksheet/i })
    ).toBeInTheDocument();

    // Close popover: only active Tags render inline as removable chips; removing Game chip widens back to Craft
    await user.keyboard('{Escape}');
    expect(within(filterBar).queryByRole('menu', { name: /asset tags/i })).not.toBeInTheDocument();
    expect(
      within(filterBar).getByRole('button', { name: /remove tag filter craft/i })
    ).toBeInTheDocument();
    expect(
      within(filterBar).getByRole('button', { name: /remove tag filter game/i })
    ).toBeInTheDocument();
    expect(within(filterBar).queryByText('Worksheet')).not.toBeInTheDocument();

    await user.click(within(filterBar).getByRole('button', { name: /remove tag filter game/i }));
    expect(await screen.findByText('Origami Paper Tree')).toBeInTheDocument();
    expect(within(tagsTrigger).getByTestId('tag-filter-count')).toHaveTextContent('1');

    // One-click Clear filters restores all 3 Christmas Assets and hides count badge
    await user.click(within(filterBar).getByRole('button', { name: /clear filters/i }));
    expect(await screen.findByText('Santa Hat Flashcard')).toBeInTheDocument();
    expect(screen.getByText('Origami Paper Tree')).toBeInTheDocument();
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(within(tagsTrigger).queryByTestId('tag-filter-count')).not.toBeInTheDocument();

    // Opening Type dropdown while Tags popover is open dismisses Tags cleanly without stealing focus back
    const kindTrigger = within(filterBar).getByRole('button', { name: /asset kind/i });
    await user.click(tagsTrigger);
    expect(within(filterBar).getByRole('menu', { name: /asset tags/i })).toBeInTheDocument();
    await user.click(kindTrigger);
    expect(within(filterBar).queryByRole('menu', { name: /asset tags/i })).not.toBeInTheDocument();
    expect(within(filterBar).getByRole('menu', { name: /asset kind/i })).toBeInTheDocument();
    expect(tagsTrigger).not.toHaveFocus();

    // Kind selector dropdown: Text -> only Christmas Freeze Dance
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^Text$/i }
      )
    );
    expect(kindTrigger).toHaveTextContent('Text');
    await waitFor(() => {
      expect(screen.queryByText('Origami Paper Tree')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();

    // Kind All + Unused toggle -> excludes linked Origami Paper Tree, keeps Christmas Freeze Dance & Santa Hat Flashcard
    await user.click(kindTrigger);
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^All$/i }
      )
    );
    expect(kindTrigger).toHaveTextContent('Type');
    await user.click(within(filterBar).getByRole('button', { name: /^Unused$/i }));
    await waitFor(() => {
      expect(screen.queryByText('Origami Paper Tree')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(screen.getByText('Santa Hat Flashcard')).toBeInTheDocument();
  });

  it('searches Assets across title, filename, notes, and Tags with Search All Assets scope banner, and searches Lessons by linked Asset title and notes', async () => {
    const user = userEvent.setup();
    await renderFilterTestApp();

    // In Lessons tab: search matches linked Asset display title & notes_markdown
    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    const lessonSearch = await screen.findByRole('searchbox', { name: /search lessons/i });
    await user.type(lessonSearch, 'gold dotted line');
    expect(await screen.findByText('Christmas Party Lesson')).toBeInTheDocument();

    await user.clear(lessonSearch);
    await user.type(lessonSearch, 'Origami Paper Tree');
    expect(await screen.findByText('Christmas Party Lesson')).toBeInTheDocument();
    await user.clear(lessonSearch);

    // Switch to Christmas -> Assets tab
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    const assetSearch = await screen.findByRole('searchbox', { name: /search assets/i });

    // Search by original filename within Christmas
    await user.type(assetSearch, 'scan_04_final');
    await waitFor(() => {
      expect(screen.queryByText('Christmas Freeze Dance')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Origami Paper Tree')).toBeInTheDocument();

    // Scope banner appears when searching inside a Theme, with Search All Assets action
    const scopeBanner = screen.getByTestId('search-scope-banner');
    expect(within(scopeBanner).getByText(/Christmas/i)).toBeInTheDocument();

    // Search for an item in Weather ("raindrop_loop") -> 0 matches in Christmas, click Search All Assets
    await user.clear(assetSearch);
    await user.type(assetSearch, 'raindrop_loop');
    await waitFor(() => {
      expect(screen.queryByText('Origami Paper Tree')).not.toBeInTheDocument();
    });
    await user.click(
      within(screen.getByTestId('search-scope-banner')).getByRole('button', {
        name: /search all assets/i,
      })
    );

    // Broadens to All Assets and displays Raindrop Rhythm Track
    expect(await screen.findByText('Raindrop Rhythm Track')).toBeInTheDocument();
  });
});

describe('Lesson-first linking (Link Existing Asset modal inside Lesson Detail)', () => {
  async function renderLinkModalApp() {
    const MB = 1024 * 1024;
    const ctx = await renderLibraryApp(App, {
      vaultName: 'LinkModalVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          { key: 'unassigned', title: 'Loose Draft Lesson' },
          {
            key: 'christmas',
            title: 'Christmas Circle Time',
            aimsMarkdown: 'Holiday songs and movement.',
            themeKeys: ['christmas'],
          },
        ],
        fileAssets: [
          {
            key: 'jingle',
            filename: 'jingle.mp3',
            sizeBytes: 1 * MB,
            title: 'Jingle Bells Audio',
            notesMarkdown: 'Play softly during welcome.',
            themeKeys: ['christmas'],
            tagNames: ['Song'],
            lessonKey: 'christmas',
          },
          {
            key: 'star',
            filename: 'star.png',
            sizeBytes: 110 * MB,
            title: 'Star Flashcard',
            notesMarkdown: 'Print in color.',
            themeKeys: ['christmas'],
            tagNames: ['Craft', 'Worksheet'],
          },
          {
            key: 'rain',
            filename: 'raindrop.pdf',
            sizeBytes: 2 * MB,
            title: 'Raindrop Counting Sheet',
            notesMarkdown: 'Count the raindrops.',
            themeKeys: ['weather'],
            tagNames: ['Worksheet'],
          },
        ],
        textAssets: [
          {
            key: 'freeze',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze when the music stops.',
            themeKeys: ['christmas'],
            tagNames: ['Game'],
          },
          {
            key: 'stretches',
            title: 'Quick Stretches',
            notesMarkdown: 'Reach for the sky.',
            tagNames: ['Warmup'],
          },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('defaults to Lesson first Theme, filters by Theme/Tag/Kind/Search, marks already-linked Assets, links selected Assets, auto-selects cover, and updates Bundle estimate', async () => {
    const user = userEvent.setup();
    const ctx = await renderLinkModalApp();

    // Open Christmas Circle Time and add it to the Bundle (currently 1 MB audio -> green tier, no cover)
    await user.click(await screen.findByText('Christmas Circle Time'));
    await screen.findByTestId(`asset-tile-${ctx.assets.jingle.id}`);

    await user.click(screen.getByRole('button', { name: /add christmas circle time to bundle/i }));
    await user.click(screen.getByRole('button', { name: /toggle bundle drawer/i }));
    const drawer = await screen.findByTestId('bundle-drawer');
    await waitFor(() => {
      expect(within(drawer).getByTestId('bundle-size-indicator')).toHaveAttribute(
        'data-tier',
        'green'
      );
    });

    // Link Existing Asset… button appears alongside Add Files…
    const dropZone = screen.getByTestId('asset-drop-zone');
    expect(within(dropZone).getByRole('button', { name: /add files/i })).toBeInTheDocument();
    const linkBtn = within(dropZone).getByRole('button', { name: /link existing asset/i });
    await user.click(linkBtn);

    // Modal opens defaulting to Lesson's first Theme (Christmas)
    const dialog = await screen.findByRole('dialog', { name: /link existing asset/i });
    const scopeSelect = within(dialog).getByRole('combobox', { name: /theme scope/i });
    expect(scopeSelect).toHaveValue(`theme:${ctx.themes.christmas.id}`);

    // Shows Christmas Assets, NOT Weather or Unassigned
    await within(dialog).findByText('Star Flashcard');
    expect(within(dialog).getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(within(dialog).getByText('Jingle Bells Audio')).toBeInTheDocument();
    expect(within(dialog).queryByText('Raindrop Counting Sheet')).not.toBeInTheDocument();
    expect(within(dialog).queryByText('Quick Stretches')).not.toBeInTheDocument();

    // Already-linked Asset (Jingle Bells Audio) is clearly marked and its checkbox is disabled
    const linkedRow = within(dialog).getByTestId(`link-asset-row-${ctx.assets.jingle.id}`);
    expect(within(linkedRow).getByText(/already linked/i)).toBeInTheDocument();
    const linkedCheckbox = within(linkedRow).getByRole('checkbox');
    expect(linkedCheckbox).toBeDisabled();
    expect(linkedCheckbox).toBeChecked();

    // Filter by Tag (#Craft) via Tags popover -> narrows to Star Flashcard
    await user.click(within(dialog).getByRole('button', { name: /^tags/i }));
    await user.click(
      within(within(dialog).getByRole('menu', { name: /asset tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /craft/i }
      )
    );
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(within(dialog).queryByText('Christmas Freeze Dance')).not.toBeInTheDocument();
    });
    expect(within(dialog).getByText('Star Flashcard')).toBeInTheDocument();

    // Select Star Flashcard (110 MB sparse image)
    const starRow = within(dialog).getByTestId(`link-asset-row-${ctx.assets.star.id}`);
    await user.click(within(starRow).getByRole('checkbox'));

    // Clear Tag filter via inline chip, filter by Kind (Text) -> shows Christmas Freeze Dance, select it too
    await user.click(within(dialog).getByRole('button', { name: /remove tag filter craft/i }));
    const modalKindTrigger = within(dialog).getByRole('button', { name: /asset kind/i });
    await user.click(modalKindTrigger);
    await user.click(
      within(within(dialog).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^Text$/i }
      )
    );
    await waitFor(() => {
      expect(within(dialog).queryByText('Star Flashcard')).not.toBeInTheDocument();
    });
    const freezeRow = await within(dialog).findByTestId(`link-asset-row-${ctx.assets.freeze.id}`);
    await user.click(within(freezeRow).getByRole('checkbox'));

    // Switch scope to Unassigned -> shows Quick Stretches
    await user.click(modalKindTrigger);
    await user.click(
      within(within(dialog).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^All$/i }
      )
    );
    await user.selectOptions(scopeSelect, 'unassigned');
    expect(await within(dialog).findByText('Quick Stretches')).toBeInTheDocument();
    expect(within(dialog).queryByText('Raindrop Counting Sheet')).not.toBeInTheDocument();

    // Switch scope to All and search for "raindrop" -> finds Raindrop Counting Sheet
    await user.selectOptions(scopeSelect, 'all');
    const modalSearch = within(dialog).getByRole('searchbox', { name: /search assets/i });
    await user.type(modalSearch, 'raindrop');
    await waitFor(() => {
      expect(within(dialog).queryByText('Quick Stretches')).not.toBeInTheDocument();
    });
    expect(within(dialog).getByText('Raindrop Counting Sheet')).toBeInTheDocument();

    // Confirm linking the 2 selected Assets (Star Flashcard + Christmas Freeze Dance)
    const confirmBtn = within(dialog).getByRole('button', { name: /link 2 assets/i });
    await user.click(confirmBtn);

    // Modal closes, Lesson Assets list updates immediately, Star Flashcard auto-selected as Cover
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /link existing asset/i })).not.toBeInTheDocument();
    });
    const starTile = await screen.findByTestId(`asset-tile-${ctx.assets.star.id}`);
    expect(within(starTile).getByText(/^cover$/i)).toBeInTheDocument();
    expect(screen.getByTestId(`asset-tile-${ctx.assets.freeze.id}`)).toBeInTheDocument();
    expect(screen.getByTestId(`asset-tile-${ctx.assets.jingle.id}`)).toBeInTheDocument();

    // Bundle size estimate updated from green (<100 MB) to amber (111 MB)
    await waitFor(() => {
      expect(within(drawer).getByTestId('bundle-size-indicator')).toHaveAttribute(
        'data-tier',
        'amber'
      );
    });
  });

  it('defaults Link Existing Asset modal scope to All when the open Lesson is Unassigned', async () => {
    const user = userEvent.setup();
    await renderLinkModalApp();

    await user.click(await screen.findByText('Loose Draft Lesson'));
    const dropZone = await screen.findByTestId('asset-drop-zone');
    await user.click(within(dropZone).getByRole('button', { name: /link existing asset/i }));

    const dialog = await screen.findByRole('dialog', { name: /link existing asset/i });
    const scopeSelect = within(dialog).getByRole('combobox', { name: /theme scope/i });
    expect(scopeSelect).toHaveValue('all');

    // Shows Assets across all Themes + Unassigned
    expect(await within(dialog).findByText('Star Flashcard')).toBeInTheDocument();
    expect(within(dialog).getByText('Raindrop Counting Sheet')).toBeInTheDocument();
    expect(within(dialog).getByText('Quick Stretches')).toBeInTheDocument();
  });
});

describe('Text Assets, Asset Inspector Drawer, live sync & Vault deletion', () => {
  function renderInspectorApp() {
    return renderLibraryApp(App, {
      vaultName: 'HolidayVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          { key: 'winter', title: 'Winter Crafts', themeKeys: ['christmas'] },
          {
            key: 'jingle',
            title: 'Jingle Bells Circle',
            aimsMarkdown: 'Sing together.',
            themeKeys: ['christmas'],
          },
        ],
        fileAssets: [
          {
            key: 'star',
            filename: 'scan_04_star.png',
            sizeBytes: 32000,
            themeKeys: ['christmas'],
            tagNames: ['Craft'],
            lessonKeys: ['jingle', 'winter'],
          },
          {
            key: 'tree',
            filename: 'tree.pdf',
            sizeBytes: 12000,
            title: 'Tree Worksheet',
            themeKeys: ['christmas'],
            lessonKey: 'jingle',
          },
        ],
        coverAssets: [{ lessonKey: 'jingle', assetKey: 'star' }],
      },
    });
  }

  it('creates Text Assets from Assets tab and Lesson detail, cancels without placeholder, and renders note-preview cards', async () => {
    const user = userEvent.setup();
    const ctx = await renderInspectorApp();

    // Select Christmas Theme and switch to Assets tab
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    // Open New Text Asset modal via Add Files menu and cancel via Escape -> creates no placeholder
    await user.click(screen.getByRole('button', { name: /more file import options/i }));
    await user.click(await screen.findByRole('menuitem', { name: /new text asset/i }));
    const cancelDialog = await screen.findByRole('dialog', { name: /new text asset/i });
    expect(within(cancelDialog).getByText('Christmas')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });
    expect(
      (await ctx.vault.query({ op: 'getVaultSnapshot', input: { navSelection: { kind: 'all' } } }))
        .assets
    ).toHaveLength(2);

    // Open New Text Asset modal again via Add Files menu and submit a standalone text Asset
    await user.click(screen.getByRole('button', { name: /more file import options/i }));
    await user.click(await screen.findByRole('menuitem', { name: /new text asset/i }));
    const createDialog = await screen.findByRole('dialog', { name: /new text asset/i });
    await user.type(within(createDialog).getByLabelText(/asset title/i), 'Christmas Freeze Dance');
    await user.type(
      within(createDialog).getByLabelText(/notes & instructions/i),
      'Play jingle bells and **freeze** when music stops!'
    );
    const tagInput = within(createDialog).getByPlaceholderText(/add tag/i);
    await user.type(tagInput, 'Game{Enter}');
    await user.click(within(createDialog).getByRole('button', { name: /create text asset/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });

    // Appears in Assets Grid as a readable note-preview card with excerpt, Theme, Tag, and Unused count
    const assetGrid = await screen.findByTestId('asset-grid');
    expect(within(assetGrid).getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(
      within(assetGrid).getByText(/Play jingle bells and freeze when music stops!/i)
    ).toBeInTheDocument();
    expect(within(assetGrid).getByText('Game')).toBeInTheDocument();
    expect(within(assetGrid).getByText('Unused')).toBeInTheDocument();

    // Activate Asset Tag filter "Game" -> New Text Asset from Add Files menu inherits both Theme & Asset Tag filter
    const filterBar = screen.getByTestId('asset-filter-bar');
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /game/i }
      )
    );
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: /more file import options/i }));
    await user.click(await screen.findByRole('menuitem', { name: /new text asset/i }));
    const inheritedDialog = await screen.findByRole('dialog', { name: /new text asset/i });
    expect(within(inheritedDialog).getByText('Christmas')).toBeInTheDocument();
    expect(within(inheritedDialog).getByRole('button', { name: /remove tag game/i })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });

    // Switch to Lessons tab, open Jingle Bells Circle, and verify LessonAssetsZone's split menu omits New Text Asset / New Group
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByText('Jingle Bells Circle'));
    await user.click(await screen.findByRole('button', { name: /more file import options/i }));
    expect(screen.getByRole('menuitem', { name: /copy files into vault/i })).toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: /new text asset/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: /new group/i })).not.toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(await screen.findByRole('button', { name: /new text asset/i }));
    const lessonDialog = await screen.findByRole('dialog', { name: /new text asset/i });
    expect(within(lessonDialog).getByText('Christmas')).toBeInTheDocument();
    await user.type(within(lessonDialog).getByLabelText(/asset title/i), 'Sleigh Bell Echo');
    await user.type(
      within(lessonDialog).getByLabelText(/notes & instructions/i),
      'Shake rhythm and let students echo.'
    );
    await user.click(within(lessonDialog).getByRole('button', { name: /create text asset/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });
    expect(await screen.findByText('Sleigh Bell Echo')).toBeInTheDocument();
    expect(screen.getByText(/Shake rhythm and let students echo/i)).toBeInTheDocument();
  });

  it('allows removing a pre-populated Lesson Theme when creating a Text Asset inside a Lesson', async () => {
    const user = userEvent.setup();
    const ctx = await renderInspectorApp();

    // Open Jingle Bells Circle (in Theme Christmas) and open New Text Asset
    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByText('Jingle Bells Circle'));
    await user.click(await screen.findByRole('button', { name: /new text asset/i }));

    const dialog = await screen.findByRole('dialog', { name: /new text asset/i });
    expect(within(dialog).getByText('Christmas')).toBeInTheDocument();

    // Remove pre-populated Christmas Theme before submitting
    await user.click(within(dialog).getByRole('button', { name: /remove theme christmas/i }));
    expect(within(dialog).queryByText('Christmas')).not.toBeInTheDocument();

    await user.type(within(dialog).getByLabelText(/asset title/i), 'Theme-Free Rhythm');
    await user.click(within(dialog).getByRole('button', { name: /create text asset/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });

    const { assets: allAssets } = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'all' } },
    });
    const created = allAssets.find((a) => a.title === 'Theme-Free Rhythm');
    expect(created).toBeDefined();
    expect(created?.themeIds).toEqual([]);
    expect(created?.lessonIds).toEqual([ctx.lessons.jingle.id]);
  });

  it('opens slide-over Asset Inspector, live-syncs title/notes/Themes/Tags, jumps to Lessons, and warns on Vault deletion', async () => {
    const user = userEvent.setup();
    const ctx = await renderInspectorApp();
    const starId = ctx.assets.star.id;
    const expectedTrashedFilePath = path.join(ctx.vaultInfo!.path, ctx.assets.star.relativePath!);

    // Switch to Assets tab and click scan_04_star.png -> opens slide-over Asset Inspector over grid
    await user.click(await screen.findByRole('tab', { name: /^Assets$/i }));
    const card = await screen.findByTestId(`asset-card-${starId}`);
    await user.click(within(card).getByRole('button', { name: /inspect scan_04_star\.png/i }));

    const inspector = await screen.findByRole('dialog', { name: /scan_04_star\.png/i });
    // Grid remains mounted underneath
    expect(screen.getByTestId('asset-grid')).toBeInTheDocument();

    // Shows file metadata, preview image, Open/Reveal, and Used in Lessons
    expect(within(inspector).getByRole('img', { name: /scan_04_star\.png/i })).toBeInTheDocument();
    expect(within(inspector).getByText('scan_04_star.png')).toBeInTheDocument();
    expect(await within(inspector).findByText('Jingle Bells Circle')).toBeInTheDocument();
    expect(within(inspector).getByText('Winter Crafts')).toBeInTheDocument();

    // Edit display title (autosaves on blur) and add Markdown notes
    const titleInput = within(inspector).getByLabelText(/asset title/i);
    await user.clear(titleInput);
    await user.type(titleInput, 'Gold Star Template');
    fireEvent.blur(titleInput);

    await waitFor(() => {
      expect(
        within(screen.getByTestId(`asset-card-${starId}`)).getByText('Gold Star Template')
      ).toBeInTheDocument();
    });

    // Add notes in TipTap notes editor -> shows subtle Notes indicator badge on card
    const notesBox = within(inspector).getByRole('textbox', { name: /asset notes/i });
    fireEvent.focus(notesBox);
    notesBox.innerHTML = '<p>Cut along the gold border.</p>';
    fireEvent.input(notesBox);
    fireEvent.blur(notesBox);

    await waitFor(() => {
      expect(
        within(screen.getByTestId(`asset-card-${starId}`)).getByLabelText(/has notes/i)
      ).toBeInTheDocument();
    });

    // Add Music Theme inside Inspector
    await user.click(within(inspector).getByRole('button', { name: /add theme/i }));
    await user.click(within(inspector).getByRole('menuitemcheckbox', { name: /music/i }));
    await waitFor(() => {
      expect(
        within(screen.getByTestId(`asset-card-${starId}`)).getByText('Music')
      ).toBeInTheDocument();
    });

    // Click Jingle Bells Circle in Used in Lessons -> jumps straight to that Lesson with live-synced title
    await user.click(within(inspector).getByRole('button', { name: /jingle bells circle/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
    expect(await screen.findByLabelText(/lesson title/i)).toHaveValue('Jingle Bells Circle');
    expect(await screen.findByText('Gold Star Template')).toBeInTheDocument();

    // Click Gold Star Template inside Lesson detail -> opens Inspector -> click Delete Asset
    const starTile = screen.getByTestId(`asset-tile-${starId}`);
    await user.click(within(starTile).getByRole('button', { name: /preview gold star template/i }));
    const inspectorAgain = await screen.findByRole('dialog', { name: /gold star template/i });
    await user.click(within(inspectorAgain).getByRole('button', { name: /delete asset/i }));

    // Delete confirmation dialog lists both Lessons currently using this Asset
    const deleteDialog = await screen.findByRole('dialog', { name: /delete asset/i });
    expect(await within(deleteDialog).findByText('Jingle Bells Circle')).toBeInTheDocument();
    expect(within(deleteDialog).getByText('Winter Crafts')).toBeInTheDocument();

    // Confirm deletion -> trashes real Vault file via FakeTrashAdapter, closes Inspector, removes from Lesson, prunes orphaned Craft tag
    await user.click(within(deleteDialog).getByRole('button', { name: /^delete asset$/i }));
    await waitFor(() => {
      expect(screen.queryByTestId(`asset-tile-${starId}`)).not.toBeInTheDocument();
    });
    expect(await ctx.trashedPaths()).toEqual([expectedTrashedFilePath]);
    expect((await ctx.vault.query({ op: 'getVaultSnapshot' })).tags).toEqual([]);
  });
});

describe('Persistent multi-select in Assets tab — Create Lesson, Add to Lesson & atomic bulk Tag/Theme', () => {
  function renderBulkTestApp() {
    return renderLibraryApp(App, {
      vaultName: 'InspirationVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          {
            key: 'christmasParty',
            title: 'Christmas Party Lesson',
            aimsMarkdown: 'Celebrate together.',
            themeKeys: ['christmas'],
          },
        ],
        fileAssets: [
          {
            key: 'rainAudio',
            filename: 'raindrop_loop.mp3',
            sizeBytes: 4096,
            title: 'Raindrop Rhythm Track',
            notesMarkdown: 'Soft rainfall loop.',
            themeKeys: ['weather'],
            tagNames: ['Song'],
          },
          {
            key: 'treePdf',
            filename: 'scan_04_final.pdf',
            sizeBytes: 2048,
            title: 'Origami Paper Tree',
            notesMarkdown: 'Fold along the gold dotted line.',
            themeKeys: ['christmas'],
            tagNames: ['Craft', 'Preschool'],
            lessonKey: 'christmasParty',
          },
        ],
        textAssets: [
          {
            key: 'freezeGame',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze whenever sleigh bells stop.',
            themeKeys: ['christmas'],
            tagNames: ['Game'],
          },
        ],
      },
    });
  }

  it('persists selection across Tag, kind, Unused, search, and view-mode changes and creates a Lesson with inherited Theme, ordered Assets, and union of Tags', async () => {
    const user = userEvent.setup();
    await renderBulkTestApp();

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    // Filter to #Craft via Tags popover and check Origami Paper Tree
    const filterBar = await screen.findByTestId('asset-filter-bar');
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /craft/i }
      )
    );
    await user.keyboard('{Escape}');
    const treeCheckbox = await screen.findByRole('checkbox', {
      name: /select origami paper tree/i,
    });
    await user.click(treeCheckbox);
    expect(treeCheckbox).toBeChecked();

    // Floating action bar appears with 1 Asset selected
    const selectionBar = await screen.findByTestId('asset-selection-bar');
    expect(within(selectionBar).getByText(/1 Asset selected/i)).toBeInTheDocument();

    // Switch filter to #Game -> Origami Paper Tree is hidden, selection persists, check Christmas Freeze Dance
    await user.click(within(filterBar).getByRole('button', { name: /remove tag filter craft/i }));
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /game/i }
      )
    );
    await user.keyboard('{Escape}');
    const freezeCheckbox = await screen.findByRole('checkbox', {
      name: /select christmas freeze dance/i,
    });
    await user.click(freezeCheckbox);
    expect(within(selectionBar).getByText(/2 Assets selected/i)).toBeInTheDocument();

    // Switch to List view and clear filters -> both checkboxes remain checked
    await user.click(within(filterBar).getByRole('button', { name: /clear/i }));
    await user.click(screen.getByRole('button', { name: /list view/i }));
    expect(
      await screen.findByRole('checkbox', { name: /select origami paper tree/i })
    ).toBeChecked();
    expect(
      screen.getByRole('checkbox', { name: /select christmas freeze dance/i })
    ).toBeChecked();

    // Click Create Lesson -> creates Lesson in Christmas, links both Assets, copies union of Tags, clears selection, opens Lesson detail
    await user.click(within(selectionBar).getByRole('button', { name: /^Create Lesson$/i }));

    const titleInput = await screen.findByLabelText(/lesson title/i);
    expect(titleInput).toHaveValue('Untitled Lesson');

    // Lesson detail shows Christmas Theme active, both linked Assets, and union of Tags (#Craft, #Game, #Preschool)
    expect(screen.getByRole('button', { name: /remove theme christmas/i })).toBeInTheDocument();
    expect(screen.getByText('Origami Paper Tree')).toBeInTheDocument();
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /remove tag craft/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /remove tag game/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /remove tag preschool/i })).toBeInTheDocument();

    // Selection bar is gone because selection was cleared
    expect(screen.queryByTestId('asset-selection-bar')).not.toBeInTheDocument();
  });

  it('links selected Assets idempotently via Add to Existing Lesson searchable picker and supports atomic bulk Add Tags / Themes and Clear', async () => {
    const user = userEvent.setup();
    const ctx = await renderBulkTestApp();
    const freezeId = ctx.assets.freezeGame.id;
    const treeId = ctx.assets.treePdf.id;

    // Assets tab is active by default under All
    // Select already-linked Origami Paper Tree + unused Christmas Freeze Dance
    await user.click(
      await screen.findByRole('checkbox', { name: /select origami paper tree/i })
    );
    await user.click(
      screen.getByRole('checkbox', { name: /select christmas freeze dance/i })
    );

    const selectionBar = await screen.findByTestId('asset-selection-bar');
    expect(within(selectionBar).getByText(/2 Assets selected/i)).toBeInTheDocument();

    // Atomic bulk Tags & Themes: single bulkUpdateAssetMetadata mutation applies both #Holiday and Weather
    const mutateSpy = vi.spyOn(ctx.vault, 'mutate');
    await user.click(within(selectionBar).getByRole('button', { name: /tags & themes/i }));
    const bulkModal = await screen.findByRole('dialog', { name: /add tags & themes/i });
    const tagInput = within(bulkModal).getByLabelText(/add tags/i);
    await user.type(tagInput, 'Holiday{Enter}');
    await user.click(within(bulkModal).getByRole('button', { name: /^Weather$/i }));
    await user.click(within(bulkModal).getByRole('button', { name: /apply to 2 assets/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /add tags & themes/i })).not.toBeInTheDocument();
    });

    expect(mutateSpy).toHaveBeenCalledTimes(1);
    expect(mutateSpy).toHaveBeenCalledWith({
      op: 'bulkUpdateAssetMetadata',
      input: {
        assetIds: [treeId, freezeId],
        tagNames: ['Holiday'],
        themeIds: [ctx.themes.weather.id],
      },
    });

    // Card displays Weather + existing chips capped at 3 with +1 overflow for #Holiday, and selection is preserved
    const freezeCard = screen.getByTestId(`asset-card-${freezeId}`);
    expect(within(freezeCard).getByText('Weather')).toBeInTheDocument();
    expect(within(freezeCard).getByText('+1')).toBeInTheDocument();
    expect(
      within(screen.getByTestId('asset-selection-bar')).getByText(/2 Assets selected/i)
    ).toBeInTheDocument();

    // Add to Existing Lesson… searchable picker via consolidated Add to… menu
    await user.click(
      within(screen.getByTestId('asset-selection-bar')).getByRole('button', {
        name: /add to…/i,
      })
    );
    await user.click(
      await screen.findByRole('menuitem', {
        name: /add to existing lesson/i,
      })
    );
    const pickerDialog = await screen.findByRole('dialog', { name: /add to existing lesson/i });
    const searchInput = within(pickerDialog).getByRole('searchbox', { name: /search lessons/i });
    await user.type(searchInput, 'Christmas Party');
    await user.click(
      within(pickerDialog).getByRole('button', { name: /christmas party lesson/i })
    );

    // Selection cleared and Freeze Dance now shows 1 Lesson (Origami Paper Tree remains 1 Lesson, not 2!)
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: /add to existing lesson/i })
      ).not.toBeInTheDocument();
      expect(screen.queryByTestId('asset-selection-bar')).not.toBeInTheDocument();
      expect(
        within(screen.getByTestId(`asset-card-${freezeId}`)).getByText('1 Lesson')
      ).toBeInTheDocument();
      expect(
        within(screen.getByTestId(`asset-card-${treeId}`)).getByText('1 Lesson')
      ).toBeInTheDocument();
    });

    // Select an Asset again and click Clear selection
    await user.click(screen.getByRole('checkbox', { name: /select christmas freeze dance/i }));
    const barAgain = await screen.findByTestId('asset-selection-bar');
    await user.click(within(barAgain).getByRole('button', { name: /clear selection/i }));
    expect(screen.queryByTestId('asset-selection-bar')).not.toBeInTheDocument();
  });

  it('does not leak Lessons-tab activeTag into New Text Asset opened from the Assets tab', async () => {
    const user = userEvent.setup();
    const ctx = await renderLibraryApp(App, {
      vaultName: 'TagLeakVault',
      seed: {
        themes: [{ key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' }],
        lessons: [
          {
            key: 'jingle',
            title: 'Jingle Bells Circle',
            themeKeys: ['christmas'],
            tags: ['Warm-up'],
          },
        ],
      },
    });

    // Select Lessons-tab Tag filter "Warm-up" by clicking its Tag pill on the Lesson card
    await user.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByRole('button', { name: /filter by tag warm-up/i }));

    // Switch to Assets tab (no assetFilterTagIds active) and open New Text Asset via Add Files menu
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));
    await user.click(screen.getByRole('button', { name: /more file import options/i }));
    await user.click(await screen.findByRole('menuitem', { name: /new text asset/i }));

    const dialog = await screen.findByRole('dialog', { name: /new text asset/i });
    expect(within(dialog).queryByText('Warm-up')).not.toBeInTheDocument();

    await user.type(within(dialog).getByLabelText(/asset title/i), 'Standalone Chant');
    await user.click(within(dialog).getByRole('button', { name: /create text asset/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });

    const { assets } = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'all' } },
    });
    expect(assets).toHaveLength(1);
    expect(assets[0].tags).toEqual([]);
  });
});

describe('Shared TagPicker & ThemePicker accessibility and dismissal ergonomics', () => {
  async function renderPickerApp() {
    const ctx = await renderLibraryApp(App, {
      vaultName: 'PickerErgonomicsVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          {
            key: 'jingle',
            title: 'Jingle Bells Circle',
            themeKeys: ['christmas'],
            tags: ['Warm-up'],
          },
        ],
        fileAssets: [
          {
            key: 'star',
            filename: 'star_template.png',
            sizeBytes: 32000,
            title: 'Star Template',
            themeKeys: ['christmas'],
            tagNames: ['Craft'],
            lessonKey: 'jingle',
          },
        ],
      },
    });
    await fireEvent.click(await screen.findByRole('tab', { name: /^Lessons$/i }));
    return ctx;
  }

  it('gives simultaneous Lesson and Asset Inspector TagPicker comboboxes distinct aria-controls and listbox IDs', async () => {
    const user = userEvent.setup();
    const ctx = await renderPickerApp();

    // Open Lesson detail and Asset Inspector simultaneously
    await user.click(await screen.findByText('Jingle Bells Circle'));
    const starTile = await screen.findByTestId(`asset-tile-${ctx.assets.star.id}`);
    await user.click(within(starTile).getByRole('button', { name: /preview star template/i }));
    const inspector = await screen.findByRole('dialog', { name: /star template/i });

    const comboboxes = screen.getAllByRole('combobox', { name: /add tag/i });
    expect(comboboxes).toHaveLength(2);

    const inspectorCombobox = within(inspector).getByRole('combobox', { name: /add tag/i });
    const lessonCombobox = comboboxes.find((el) => el !== inspectorCombobox)!;

    const lessonControlsId = lessonCombobox.getAttribute('aria-controls')!;
    const inspectorControlsId = inspectorCombobox.getAttribute('aria-controls')!;
    expect(lessonControlsId).toBeTruthy();
    expect(inspectorControlsId).toBeTruthy();
    expect(lessonControlsId).not.toBe(inspectorControlsId);

    // Focus the Inspector TagPicker combobox and verify its listbox id matches its aria-controls
    await user.click(inspectorCombobox);
    const inspectorListbox = await within(inspector).findByRole('listbox', {
      name: /tag suggestions/i,
    });
    expect(inspectorListbox.id).toBe(inspectorControlsId);
    expect(document.querySelectorAll(`[id="${inspectorControlsId}"]`)).toHaveLength(1);

    // Focus the Lesson TagPicker combobox too and verify both listboxes have unique matching IDs
    fireEvent.focus(lessonCombobox);
    await waitFor(() => {
      const lessonListbox = document.getElementById(lessonControlsId);
      expect(lessonListbox).not.toBeNull();
      expect(lessonListbox).toHaveAttribute('role', 'listbox');
    });
    expect(document.querySelectorAll(`[id="${lessonControlsId}"]`)).toHaveLength(1);
    expect(document.querySelectorAll(`[id="${inspectorControlsId}"]`)).toHaveLength(1);
  });

  it('closes only open TagPicker or ThemePicker popups on first Escape and closes the Asset Inspector or New Text Asset modal on second Escape', async () => {
    const user = userEvent.setup();
    const ctx = await renderPickerApp();

    // 1. Inside Asset Inspector: TagPicker Escape scoping
    await user.click(await screen.findByText('Jingle Bells Circle'));
    const starTile = await screen.findByTestId(`asset-tile-${ctx.assets.star.id}`);
    await user.click(within(starTile).getByRole('button', { name: /preview star template/i }));
    const inspector = await screen.findByRole('dialog', { name: /star template/i });

    const inspectorTagInput = within(inspector).getByRole('combobox', { name: /add tag/i });
    await user.click(inspectorTagInput);
    expect(
      await within(inspector).findByRole('listbox', { name: /tag suggestions/i })
    ).toBeInTheDocument();

    // First Escape closes only the TagPicker dropdown
    await user.keyboard('{Escape}');
    expect(
      within(inspector).queryByRole('listbox', { name: /tag suggestions/i })
    ).not.toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: /star template/i })).toBeInTheDocument();

    // ThemePicker inside Asset Inspector: first Escape closes only the Theme menu
    await user.click(within(inspector).getByRole('button', { name: /add theme/i }));
    expect(
      await within(inspector).findByRole('menu', { name: /assign themes/i })
    ).toBeInTheDocument();

    await user.keyboard('{Escape}');
    expect(
      within(inspector).queryByRole('menu', { name: /assign themes/i })
    ).not.toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: /star template/i })).toBeInTheDocument();

    // Second Escape closes the Asset Inspector drawer itself
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /star template/i })).not.toBeInTheDocument();
    });

    // 2. Inside New Text Asset modal: TagPicker & ThemePicker Escape scoping + comma/auto-commit
    await user.click(screen.getByRole('button', { name: /new text asset/i }));
    const modal = await screen.findByRole('dialog', { name: /new text asset/i });

    const modalTagInput = within(modal).getByRole('combobox', { name: /add tag/i });
    await user.click(modalTagInput);
    expect(
      await within(modal).findByRole('listbox', { name: /tag suggestions/i })
    ).toBeInTheDocument();

    await user.keyboard('{Escape}');
    expect(
      within(modal).queryByRole('listbox', { name: /tag suggestions/i })
    ).not.toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: /new text asset/i })).toBeInTheDocument();

    // Open ThemePicker inside modal, Escape closes only the menu
    await user.click(within(modal).getByRole('button', { name: /add theme/i }));
    expect(await within(modal).findByRole('menu')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(within(modal).queryByRole('menu')).not.toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: /new text asset/i })).toBeInTheDocument();

    // Second Escape closes the New Text Asset modal
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });
  });

  it('dismisses an open ThemePicker menu when clicking outside and supports comma + submit Tag capture in New Text Asset modal', async () => {
    const user = userEvent.setup();
    const ctx = await renderPickerApp();

    // Click outside ThemePicker menu in Lesson detail
    await user.click(await screen.findByText('Jingle Bells Circle'));
    await user.click(await screen.findByRole('button', { name: /add theme/i }));
    expect(await screen.findByRole('menu', { name: /assign themes/i })).toBeInTheDocument();

    // Click on the Lesson title outside the ThemePicker
    await user.click(screen.getByLabelText(/lesson title/i));
    expect(screen.queryByRole('menu', { name: /assign themes/i })).not.toBeInTheDocument();

    // Verify comma commit + pending Tag capture on form submit in New Text Asset modal
    await user.click(screen.getByRole('button', { name: /new text asset/i }));
    const modal = await screen.findByRole('dialog', { name: /new text asset/i });
    await user.type(within(modal).getByLabelText(/asset title/i), 'Snowflake Dance');

    const modalTagInput = within(modal).getByRole('combobox', { name: /add tag/i });
    await user.type(modalTagInput, 'Movement,Rhythm');
    expect(
      within(modal).getByRole('button', { name: /remove tag movement/i })
    ).toBeInTheDocument();

    // Submit while 'Rhythm' is still in the input -> automatically captured
    await user.click(within(modal).getByRole('button', { name: /create text asset/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });

    const { assets: allAssets } = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'all' } },
    });
    const created = allAssets.find((a) => a.title === 'Snowflake Dance');
    expect(created).toBeDefined();
    expect(created?.tags.map((t) => t.name).sort()).toEqual(['Movement', 'Rhythm']);
  });

  it('surfaces the missing-file warning immediately in the Asset Inspector when a file Asset is unlinked on disk after initial render', async () => {
    const user = userEvent.setup();
    const ctx = await renderLibraryApp(App, {
      vaultName: 'MissingOnOpenVault',
      seed: {
        fileAssets: [
          {
            key: 'poster',
            filename: 'poster.png',
            title: 'Classroom Poster',
            sizeBytes: 2048,
          },
        ],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /assets/i }));
    const posterCard = await screen.findByText('Classroom Poster');

    // Unlink the underlying file on disk AFTER the Assets grid has rendered
    const posterDiskPath = path.join(ctx.vaultInfo!.path, ctx.assets.poster.relativePath!);
    expect(fs.existsSync(posterDiskPath)).toBe(true);
    fs.unlinkSync(posterDiskPath);

    // Click the Asset to open the Asset Inspector drawer -> snapshot check immediately flags missing file
    await user.click(posterCard);
    const drawer = await screen.findByTestId('asset-inspector-drawer');
    expect(await within(drawer).findByText('Missing file')).toBeInTheDocument();
    expect(
      within(drawer).getByText(/could not be found in your vault folder/i)
    ).toBeInTheDocument();
    expect(within(drawer).getByRole('button', { name: /open in default app/i })).toBeDisabled();
    expect(within(drawer).getByRole('button', { name: /reveal in finder/i })).toBeDisabled();
  });

  it('keeps NotesEditor focus and does not reload the PDF preview pane during debounced autosave in the Asset Inspector', async () => {
    const user = userEvent.setup();
    const ctx = await renderLibraryApp(App, {
      vaultName: 'InspectorNotesFocusVault',
      pdfOptions: { pageCount: 3 },
      seed: {
        fileAssets: [
          {
            key: 'sheet',
            filename: 'worksheet.pdf',
            title: 'Worksheet PDF',
          },
        ],
      },
    });

    const sheetId = ctx.assets.sheet.id;
    const getPageCountSpy = vi.spyOn(ctx.pdf, 'getPageCount');

    await user.click(await screen.findByRole('tab', { name: /^Assets$/i }));
    const card = await screen.findByTestId(`asset-card-${sheetId}`);
    await user.click(within(card).getByRole('button', { name: /inspect worksheet pdf/i }));

    const inspector = await screen.findByTestId('asset-inspector-drawer');
    expect(await within(inspector).findByText('Page 1 of 3')).toBeInTheDocument();
    expect(getPageCountSpy).toHaveBeenCalledTimes(1);

    // Navigate to page 2 so we can verify autosave does not reset pagination either
    await user.click(within(inspector).getByRole('button', { name: /next page/i }));
    expect(await within(inspector).findByText('Page 2 of 3')).toBeInTheDocument();

    const notesBox = within(inspector).getByRole('textbox', { name: /asset notes/i });
    notesBox.focus();
    expect(notesBox).toHaveFocus();

    // Edit notes without blurring and wait for debounced autosave to persist
    notesBox.innerHTML = '<p>Print double-sided on cardstock.</p>';
    fireEvent.input(notesBox);

    await waitFor(
      () => {
        expect(
          within(screen.getByTestId(`asset-card-${sheetId}`)).getByLabelText(/has notes/i)
        ).toBeInTheDocument();
      },
      { timeout: 3000 }
    );

    expect(inspector.isConnected).toBe(true);
    expect(getPageCountSpy).toHaveBeenCalledTimes(1);
    expect(within(inspector).getByText('Page 2 of 3')).toBeInTheDocument();
    expect(notesBox.isConnected).toBe(true);
    expect(within(inspector).getByRole('textbox', { name: /asset notes/i })).toBe(notesBox);
    expect(notesBox).toHaveFocus();
  });
});
