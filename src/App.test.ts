import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { InMemoryVaultAdapter } from '$lib/adapter/inMemoryVaultAdapter';
import { resetPdfRenderer, setPdfRenderer, type PdfRenderer } from '$lib/pdf/pdfRenderer';
import App from './App.svelte';

describe('App walking skeleton & Vault picker flows', () => {
  it('shows the Vault picker on first launch and opens a new empty Vault when created', async () => {
    const user = userEvent.setup();
    const adapter = new InMemoryVaultAdapter({
      folderResponses: ['/Users/teacher/MyTeachingVault'],
    });

    render(App, { adapter });

    const createBtn = await screen.findByRole('button', { name: /create new vault/i });
    expect(screen.getByRole('button', { name: /open existing vault/i })).toBeInTheDocument();

    await user.click(createBtn);

    const switcher = await screen.findByRole('button', { name: /switch vault/i });
    expect(switcher).toHaveTextContent('MyTeachingVault');
    expect(screen.getByRole('button', { name: /^All$/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /unassigned/i })).toBeInTheDocument();
    expect(screen.getByText(/your vault is empty/i)).toBeInTheDocument();
  });

  it('auto-opens the last active Vault on launch and lets the user switch sidebar views', async () => {
    const user = userEvent.setup();
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/AutumnVault',
          name: 'AutumnVault',
          themeCount: 0,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/AutumnVault',
    });

    render(App, { adapter });

    expect(await screen.findByRole('button', { name: /switch vault/i })).toHaveTextContent(
      'AutumnVault'
    );
    expect(screen.queryByRole('button', { name: /create new vault/i })).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /unassigned/i }));
    expect(screen.getByRole('heading', { name: /unassigned/i })).toBeInTheDocument();
  });

  it('falls back to the Vault picker with a clear message when the saved Vault folder is missing', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [],
      lastVaultPath: '/Users/teacher/DeletedVault',
    });

    render(App, { adapter });

    expect(await screen.findByRole('button', { name: /create new vault/i })).toBeInTheDocument();
    expect(screen.getByText(/could not be found/i)).toBeInTheDocument();
    expect(screen.getByText(/\/Users\/teacher\/DeletedVault/)).toBeInTheDocument();
  });

  it('displays the actual error message in VaultPicker when startup fails for a non-missing reason', async () => {
    const adapter = new InMemoryVaultAdapter({
      startupError: {
        path: '/Users/teacher/BrokenVault',
        message: 'Selected folder is not an existing Vault (missing vault.db)',
      },
    });

    render(App, { adapter });

    expect(await screen.findByRole('button', { name: /create new vault/i })).toBeInTheDocument();
    expect(screen.queryByText(/could not be found/i)).not.toBeInTheDocument();
    expect(
      screen.getByText(/Selected folder is not an existing Vault \(missing vault\.db\)/i)
    ).toBeInTheDocument();
    expect(screen.getByText(/\/Users\/teacher\/BrokenVault/)).toBeInTheDocument();
  });

  it('switches to another existing Vault from the Vault switcher in the shell without restarting', async () => {
    const user = userEvent.setup();
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/VaultOne',
          name: 'VaultOne',
          themeCount: 1,
          lessonCount: 2,
          assetCount: 3,
        },
        {
          path: '/Users/teacher/VaultTwo',
          name: 'VaultTwo',
          themeCount: 3,
          lessonCount: 7,
          assetCount: 14,
        },
      ],
      lastVaultPath: '/Users/teacher/VaultOne',
      folderResponses: ['/Users/teacher/VaultTwo'],
    });

    render(App, { adapter });

    const switcher = await screen.findByRole('button', { name: /switch vault/i });
    expect(switcher).toHaveTextContent('VaultOne');

    await user.click(switcher);
    await user.click(screen.getByRole('menuitem', { name: /open existing vault/i }));

    expect(await screen.findByRole('button', { name: /switch vault/i })).toHaveTextContent(
      'VaultTwo'
    );
    expect(adapter.getLastVaultPath()).toBe('/Users/teacher/VaultTwo');
  });
});

describe('Theme management & sidebar navigation', () => {
  function createAdapterWithThemes() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 2,
          lessonCount: 4,
          assetCount: 2,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            lessonCount: 2,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-weather',
            name: 'Weather & Seasons',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            lessonCount: 2,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('creates a new Theme with name, icon, and color accent, selects it, and updates the heading', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithThemes();

    render(App, { adapter });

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
    const adapter = createAdapterWithThemes();

    render(App, { adapter });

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

    const persisted = await adapter.listThemes();
    const updated = persisted.find((t) => t.id === 't-senses');
    expect(updated?.name).toBe('Five Senses');
    expect(updated?.icon).toBe('sparkles');
    expect(updated?.color).toBe('rose');
  });

  it('drags to reorder Themes in the sidebar and persists the updated order', async () => {
    const adapter = createAdapterWithThemes();

    render(App, { adapter });

    await screen.findByRole('button', { name: 'The Senses' });

    const items = screen.getAllByTestId('sidebar-theme-item');
    expect(items.map((el) => el.textContent?.trim())).toEqual(['The Senses', 'Weather & Seasons']);

    const dataTransfer = {
      effectAllowed: 'move',
      dropEffect: 'move',
      setData: () => {},
      getData: () => 't-weather',
    };

    await fireEvent.dragStart(items[1], { dataTransfer });
    await fireEvent.dragOver(items[0], { dataTransfer });
    await fireEvent.drop(items[0], { dataTransfer });
    await fireEvent.dragEnd(items[1], { dataTransfer });

    const reorderedItems = await screen.findAllByTestId('sidebar-theme-item');
    expect(reorderedItems.map((el) => el.textContent?.trim())).toEqual([
      'Weather & Seasons',
      'The Senses',
    ]);

    const persisted = await adapter.listThemes();
    expect(persisted.map((t) => t.name)).toEqual(['Weather & Seasons', 'The Senses']);
  });

  it('deletes a Theme safely after confirmation and falls back to All Lessons when active', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithThemes();

    render(App, { adapter });

    const weatherBtn = await screen.findByRole('button', { name: 'Weather & Seasons' });
    await user.click(weatherBtn);
    expect(
      screen.getByRole('heading', { level: 1, name: 'Weather & Seasons' })
    ).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /delete theme weather & seasons/i }));

    const dialog = screen.getByRole('dialog', { name: /delete theme/i });
    expect(within(dialog).getByText(/lessons.*will not be deleted/i)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: /^delete theme$/i }));

    expect(screen.queryByRole('button', { name: 'Weather & Seasons' })).not.toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 1, name: 'All' })).toBeInTheDocument();
    expect((await adapter.listThemes()).map((t) => t.name)).toEqual(['The Senses']);
  });
});

describe('Lesson CRUD, visual grid/list views & M:N Theme assignment', () => {
  function createAdapterWithThemesAndLessons() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 2,
          lessonCount: 2,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            lessonCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-music',
            name: 'Music',
            icon: 'music',
            color: 'violet',
            sortOrder: 1,
            lessonCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 'l-1',
            title: 'Listening Walk',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-senses', 't-music'],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'l-2',
            title: 'Loose Draft Idea',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: [],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('creates a Lesson pre-linked to the active Theme (or unassigned in All Lessons) and opens its detail view', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithThemesAndLessons();

    render(App, { adapter });

    // Select The Senses first, then click "+ New Lesson"
    await user.click(await screen.findByRole('button', { name: 'The Senses' }));
    await user.click(screen.getByRole('button', { name: /new lesson/i }));

    const titleInput = await screen.findByLabelText(/lesson title/i);
    expect(titleInput).toHaveValue('Untitled Lesson');
    // Should be pre-linked to The Senses
    expect(screen.getByRole('button', { name: /remove theme the senses/i })).toBeInTheDocument();

    // Go back to All and create an unassigned Lesson
    await user.click(screen.getByRole('button', { name: /^All$/i }));
    await user.click(screen.getByRole('button', { name: /new lesson/i }));

    await screen.findByLabelText(/lesson title/i);
    expect(screen.queryByRole('button', { name: /remove theme/i })).not.toBeInTheDocument();
  });

  it('renders Lessons in visual grid and compact list views with Theme pills and filters by All, Unassigned, and Theme', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithThemesAndLessons();

    render(App, { adapter });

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

    // Filter Unassigned -> only Loose Draft Idea
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /unassigned/i }));
    const unassignedGrid = await screen.findByTestId('lesson-grid');
    expect(within(unassignedGrid).getByText('Loose Draft Idea')).toBeInTheDocument();
    expect(within(unassignedGrid).queryByText('Listening Walk')).not.toBeInTheDocument();

    // Filter specific Theme -> only Listening Walk
    await user.click(within(nav).getByRole('button', { name: 'Music' }));
    const musicGrid = await screen.findByTestId('lesson-grid');
    expect(within(musicGrid).getByText('Listening Walk')).toBeInTheDocument();
    expect(within(musicGrid).queryByText('Loose Draft Idea')).not.toBeInTheDocument();
  });

  it('auto-saves inline title edits after a short debounce, shows save errors, and edits M:N Themes', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithThemesAndLessons();

    render(App, { adapter });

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
        const persisted = await adapter.getLesson('l-2');
        expect(persisted.title).toBe('Rainstick Craft');
      },
      { timeout: 2000 }
    );

    // Add two Themes (M:N)
    await user.click(screen.getByRole('button', { name: /add theme/i }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: /the senses/i }));
    await user.click(screen.getByRole('menuitemcheckbox', { name: /music/i }));

    await waitFor(async () => {
      const persisted = await adapter.getLesson('l-2');
      expect(persisted.themeIds).toEqual(['t-senses', 't-music']);
    });

    // Remove one Theme chip
    await user.click(screen.getByRole('button', { name: /remove theme music/i }));
    await waitFor(async () => {
      const persisted = await adapter.getLesson('l-2');
      expect(persisted.themeIds).toEqual(['t-senses']);
    });

    // Trigger a save error and verify subtle feedback
    adapter.setUpdateLessonError('Unable to save changes');
    await user.type(titleInput, ' v2');
    expect(await screen.findByText(/unable to save changes/i, {}, { timeout: 2000 })).toBeInTheDocument();
  });

  it('flushes pending title edits on unmount when navigating away via sidebar and on Lesson switch within the debounce window', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithThemesAndLessons();

    render(App, { adapter });

    // Open Loose Draft Idea
    await user.click(await screen.findByText('Loose Draft Idea'));
    const titleInput = await screen.findByLabelText(/lesson title/i);
    expect(titleInput).toHaveValue('Loose Draft Idea');

    // Edit title without firing blur, then immediately click a sidebar view within the 350ms debounce window
    fireEvent.input(titleInput, { target: { value: 'Flushed On Sidebar Nav' } });
    const sidebarNav = screen.getByRole('navigation', { name: /vault navigation/i });
    fireEvent.click(within(sidebarNav).getByRole('button', { name: /^all$/i }));

    await waitFor(async () => {
      const persisted = await adapter.getLesson('l-2');
      expect(persisted.title).toBe('Flushed On Sidebar Nav');
    });

    // Re-open the Lesson, edit title without blur, then immediately switch via "+ New Lesson"
    await user.click(await screen.findByText('Flushed On Sidebar Nav'));
    const reopenedTitleInput = await screen.findByLabelText(/lesson title/i);
    fireEvent.input(reopenedTitleInput, { target: { value: 'Flushed On Lesson Switch' } });
    fireEvent.click(screen.getByRole('button', { name: /\+ new lesson|new lesson/i }));

    await waitFor(async () => {
      const persisted = await adapter.getLesson('l-2');
      expect(persisted.title).toBe('Flushed On Lesson Switch');
    });
  });

  it('keeps Lessons intact and visible under All Lessons and Unassigned after deleting their only Theme', async () => {
    const user = userEvent.setup();
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 1,
          lessonCount: 1,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-only',
            name: 'Autumn Leaves',
            icon: 'leaf',
            color: 'orange',
            sortOrder: 0,
            lessonCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 'l-leaf',
            title: 'Leaf Rubbing Art',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-only'],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    render(App, { adapter });

    await screen.findByText('Leaf Rubbing Art');

    await user.click(screen.getByRole('button', { name: /delete theme autumn leaves/i }));
    const dialog = screen.getByRole('dialog', { name: /delete theme/i });
    await user.click(within(dialog).getByRole('button', { name: /^delete theme$/i }));

    // Still visible under All Lessons
    expect(await screen.findByText('Leaf Rubbing Art')).toBeInTheDocument();

    // Now visible under Unassigned as well
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /unassigned/i }));
    expect(await screen.findByText('Leaf Rubbing Art')).toBeInTheDocument();
  });

  it('prompts for confirmation before deleting a Lesson and moves it to Trash', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithThemesAndLessons();

    render(App, { adapter });

    await user.click(await screen.findByText('Listening Walk'));
    await screen.findByLabelText(/lesson title/i);

    await user.click(screen.getByRole('button', { name: /delete lesson/i }));
    const dialog = screen.getByRole('dialog', { name: /delete lesson/i });
    expect(within(dialog).getByText(/trash/i)).toBeInTheDocument();

    // Confirm deletion
    await user.click(within(dialog).getByRole('button', { name: /^delete lesson$/i }));

    // Returned to browse view and Listening Walk is gone
    const grid = await screen.findByTestId('lesson-grid');
    expect(within(grid).queryByText('Listening Walk')).not.toBeInTheDocument();
    expect(within(grid).getByText('Loose Draft Idea')).toBeInTheDocument();
    expect(adapter.getTrashedLessonIds()).toEqual(['l-1']);
  });
});

describe('Freeform Tags, inline autocomplete & pill filtering', () => {
  function createAdapterWithTaggedLessons() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 2,
          lessonCount: 3,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            lessonCount: 2,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-music',
            name: 'Music',
            icon: 'music',
            color: 'violet',
            sortOrder: 1,
            lessonCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 'l-1',
            title: 'Tambourine Circle',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-senses', 't-music'],
            tags: [
              {
                id: 'tag-songs',
                name: 'Songs/Tambourins',
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-03T00:00:00Z',
          },
          {
            id: 'l-2',
            title: 'Texture Collage',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-senses'],
            tags: [
              {
                id: 'tag-craft',
                name: 'Craft',
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'l-3',
            title: 'Unassigned Paper Hats',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: [],
            tags: [
              {
                id: 'tag-craft',
                name: 'Craft',
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('suggests existing Tags case-insensitively, creates on Enter without case duplicates, and prunes orphaned Tags on detach', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithTaggedLessons();

    render(App, { adapter });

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

    const allTagsBeforeDetach = await adapter.listTags();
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
      const remaining = await adapter.listTags();
      expect(remaining.map((t) => t.name)).toEqual(['Craft', 'Songs/Tambourins']);
    });

    // Verify pruned Tag no longer appears in autocomplete suggestions
    await user.type(tagInput, 'sensory');
    expect(screen.queryByRole('option', { name: /^sensory play$/i })).not.toBeInTheDocument();
  });

  it('displays Tag pills distinctly on grid cards and list rows and filters composed with Theme/All/Unassigned with a clearable top chip', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithTaggedLessons();

    render(App, { adapter });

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
    const filteredGrid = screen.getByTestId('lesson-grid');
    expect(within(filteredGrid).getByText('Texture Collage')).toBeInTheDocument();
    expect(within(filteredGrid).getByText('Unassigned Paper Hats')).toBeInTheDocument();
    expect(within(filteredGrid).queryByText('Tambourine Circle')).not.toBeInTheDocument();

    // Compose with Theme(The Senses) -> only Texture Collage
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: 'The Senses' }));
    await waitFor(() => {
      const sensesGrid = screen.getByTestId('lesson-grid');
      expect(within(sensesGrid).getByText('Texture Collage')).toBeInTheDocument();
      expect(within(sensesGrid).queryByText('Unassigned Paper Hats')).not.toBeInTheDocument();
      expect(within(sensesGrid).queryByText('Tambourine Circle')).not.toBeInTheDocument();
    });

    // Compose with Unassigned -> only Unassigned Paper Hats
    await user.click(within(nav).getByRole('button', { name: /unassigned/i }));
    await waitFor(() => {
      const unassignedGrid = screen.getByTestId('lesson-grid');
      expect(within(unassignedGrid).getByText('Unassigned Paper Hats')).toBeInTheDocument();
      expect(within(unassignedGrid).queryByText('Texture Collage')).not.toBeInTheDocument();
    });

    // Clear active Tag filter chip -> returns to unfiltered All when we switch to All
    await user.click(within(nav).getByRole('button', { name: /^All$/i }));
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
});

describe('TipTap WYSIWYG Markdown editor for Lesson aims & notes', () => {
  function createAdapterWithMarkdownLessons() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 1,
          lessonCount: 2,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            lessonCount: 2,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 'l-1',
            title: 'Sound Safari',
            aimsMarkdown:
              '## Aims\n\nIdentify **loud** and *quiet* sounds.\n\n- Shake tambourine\n- Ring triangle',
            coverAssetId: null,
            themeIds: ['t-senses'],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'l-2',
            title: 'Texture Mystery Box',
            aimsMarkdown: '### Steps\n\n1. Feel inside the box\n2. Describe the texture',
            coverAssetId: null,
            themeIds: ['t-senses'],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('loads persisted Markdown into the TipTap editor, auto-saves edits without a Save button, and flushes cleanly when navigating away', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithMarkdownLessons();

    const { container } = render(App, { adapter });

    await user.click(await screen.findByText('Sound Safari'));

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
        const persisted = await adapter.getLesson('l-1');
        expect(persisted.aimsMarkdown).toContain('### Aims');
      },
      { timeout: 1500 }
    );
  });

  it('switches between Lessons accurately without leaking notes and surfaces visible save errors', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithMarkdownLessons();

    const { container } = render(App, { adapter });

    // Open Lesson 1
    await user.click(await screen.findByText('Sound Safari'));
    const aimsSlot1 = container.querySelector('[data-slot="lesson-aims"]') as HTMLElement;
    await within(aimsSlot1).findByRole('textbox', { name: /learning aims & notes/i });
    expect(aimsSlot1).toHaveTextContent('Shake tambourine');

    // Create a brand new Lesson while viewing Lesson 1 (direct Lesson-to-Lesson switch)
    await user.click(screen.getByRole('button', { name: /new lesson/i }));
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

    const aimsSlot2 = container.querySelector('[data-slot="lesson-aims"]') as HTMLElement;
    await within(aimsSlot2).findByRole('textbox', { name: /learning aims & notes/i });
    expect(aimsSlot2.querySelector('h3')).toHaveTextContent('Steps');
    expect(Array.from(aimsSlot2.querySelectorAll('ol li')).map((li) => li.textContent)).toEqual([
      'Feel inside the box',
      'Describe the texture',
    ]);
    expect(aimsSlot2).not.toHaveTextContent('Shake tambourine');

    // Simulate persistence failure when editing notes -> visible error alert shown
    adapter.setUpdateLessonError('Disk is read-only');
    await user.click(within(aimsSlot2).getByRole('button', { name: /heading 2/i }));

    const alert = await screen.findByRole('alert', {}, { timeout: 2000 });
    expect(alert).toHaveTextContent(/disk is read-only/i);

    await user.click(within(alert).getByRole('button', { name: /dismiss/i }));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

describe('Stateless Props list on Lessons', () => {
  function createAdapterWithPropsLesson() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 0,
          lessonCount: 1,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      lessonsByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 'l-rhythm',
            title: 'Rhythm Circle',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: [],
            tags: [],
            props: [
              {
                id: 'p-1',
                lessonId: 'l-rhythm',
                label: 'Tambourine',
                sortOrder: 0,
                createdAt: '2026-01-01T00:00:00Z',
              },
              {
                id: 'p-2',
                lessonId: 'l-rhythm',
                label: 'Bongo Drums',
                sortOrder: 1,
                createdAt: '2026-01-01T00:00:01Z',
              },
            ],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('displays stateless Props without checkboxes, quick-adds on Enter, edits inline, and deletes with one click', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithPropsLesson();

    render(App, { adapter });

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
      const persisted = await adapter.getLesson('l-rhythm');
      expect(persisted.props.map((p) => p.label)).toEqual([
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
      const persisted = await adapter.getLesson('l-rhythm');
      expect(persisted.props.map((p) => p.label)).toEqual(['Hand Bongo Drums', 'Blindfolds']);
    });
  });

  it('drags to reorder Props on a Lesson and persists the updated order across reloads', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterWithPropsLesson();

    const { unmount } = render(App, { adapter });

    await user.click(await screen.findByText('Rhythm Circle'));
    await screen.findByLabelText(/lesson title/i);

    const propsSection = screen.getByRole('region', { name: /physical props/i });
    const items = within(propsSection).getAllByTestId('lesson-prop-item');
    expect(items.map((el) => el.textContent?.trim())).toEqual(['Tambourine', 'Bongo Drums']);

    const dataTransfer = {
      effectAllowed: 'move',
      dropEffect: 'move',
      setData: () => {},
      getData: () => 'p-2',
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
      const persisted = await adapter.getLesson('l-rhythm');
      expect(persisted.props.map((p) => p.label)).toEqual(['Bongo Drums', 'Tambourine']);
    });

    // Unmount and remount App against the same adapter to verify persistence across reloads
    unmount();
    render(App, { adapter });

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

describe('Copy-on-import Assets, duplicate renaming & post-import Trash toast', () => {
  function createAdapterForAssets() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 0,
          lessonCount: 1,
          assetCount: 2,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      fileResponses: [['/Users/teacher/Desktop/flashcards.pdf', '/Users/teacher/Desktop/song.mp3']],
      sourceFileSizes: {
        '/Users/teacher/Desktop/flashcards.pdf': 153600,
        '/Users/teacher/Desktop/song.mp3': 2097152,
        '/Users/teacher/Downloads/flashcards.pdf': 204800,
      },
      lessonsByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 'l-assets',
            title: 'Sound Safari',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: [],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-existing',
                lessonId: 'l-assets',
                filename: 'poster.png',
                relativePath: 'assets/l-assets/poster.png',
                mimeType: 'image/png',
                kind: 'image',
                sizeBytes: 51200,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
              {
                id: 'a-missing',
                lessonId: 'l-assets',
                filename: 'moved-worksheet.pdf',
                relativePath: 'assets/l-assets/moved-worksheet.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 10240,
                isMissing: true,
                createdAt: '2026-01-01T00:01:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
        ],
      },
    });
  }

  it('imports files via native picker and Tauri drag-and-drop with collision renaming, and trashes originals only when toast action is clicked', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterForAssets();

    render(App, { adapter });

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
    expect(adapter.getTrashedOriginalPaths()).toEqual([]);

    // Click "Move originals to Trash?" -> trashes only verified originals and hides toast
    await user.click(trashBtn);
    await waitFor(() => {
      expect(adapter.getTrashedOriginalPaths()).toEqual([
        '/Users/teacher/Desktop/flashcards.pdf',
        '/Users/teacher/Desktop/song.mp3',
      ]);
    });
    expect(screen.queryByRole('button', { name: /move originals to trash/i })).not.toBeInTheDocument();

    // Drop a duplicate filename via native Tauri file drop event -> auto-renamed to flashcards (2).pdf
    adapter.emitFileDrop({
      type: 'drop',
      paths: ['/Users/teacher/Downloads/flashcards.pdf'],
    });

    expect(await screen.findByText('flashcards (2).pdf')).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: /move originals to trash/i })).toBeInTheDocument();

    // Dismissing toast leaves the dropped original untouched
    await user.click(screen.getByRole('button', { name: /dismiss trash toast/i }));
    expect(screen.queryByRole('button', { name: /move originals to trash/i })).not.toBeInTheDocument();
    expect(adapter.getTrashedOriginalPaths()).toEqual([
      '/Users/teacher/Desktop/flashcards.pdf',
      '/Users/teacher/Desktop/song.mp3',
    ]);
  });

  it('supports Open in Default App, Reveal in Finder, Delete to Trash, and shows Missing file badge while keeping other Assets usable', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterForAssets();

    render(App, { adapter });

    await user.click(await screen.findByText('Sound Safari'));
    await screen.findByText('poster.png');

    // Missing Asset shows a clear "Missing file" badge and disables Open/Reveal
    const missingTile = screen.getByTestId('asset-tile-a-missing');
    expect(within(missingTile).getByText(/missing file/i)).toBeInTheDocument();
    expect(
      within(missingTile).getByRole('button', { name: /open moved-worksheet\.pdf in default app/i })
    ).toBeDisabled();
    expect(
      within(missingTile).getByRole('button', { name: /reveal moved-worksheet\.pdf in finder/i })
    ).toBeDisabled();

    // Healthy Asset remains fully usable
    const healthyTile = screen.getByTestId('asset-tile-a-existing');
    await user.click(
      within(healthyTile).getByRole('button', { name: /open poster\.png in default app/i })
    );
    await user.click(
      within(healthyTile).getByRole('button', { name: /reveal poster\.png in finder/i })
    );
    expect(adapter.getOpenedAssetIds()).toEqual(['a-existing']);
    expect(adapter.getRevealedAssetIds()).toEqual(['a-existing']);

    // Unlink healthy Asset -> removes tile from Lesson without trashing the Vault file
    await user.click(
      within(healthyTile).getByRole('button', { name: /unlink poster\.png from lesson/i })
    );
    await waitFor(() => {
      expect(screen.queryByText('poster.png')).not.toBeInTheDocument();
    });
    expect(adapter.getTrashedAssetIds()).toEqual([]);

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
});

describe('Multi-field instant search across the Vault', () => {
  function createAdapterForSearch() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SearchVault',
          name: 'SearchVault',
          themeCount: 2,
          lessonCount: 3,
          assetCount: 2,
        },
      ],
      lastVaultPath: '/Users/teacher/SearchVault',
      themesByVault: {
        '/Users/teacher/SearchVault': [
          {
            id: 'theme-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 'theme-weather',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SearchVault': [
          {
            id: 'lesson-1',
            title: 'Listening Walk',
            aimsMarkdown: 'Practice auditory focus outdoors.',
            coverAssetId: null,
            themeIds: ['theme-senses'],
            tags: [{ id: 'tag-songs', name: 'Songs/Tambourins', createdAt: '2026-01-01T00:00:00Z' }],
            props: [
              {
                id: 'prop-1',
                lessonId: 'lesson-1',
                label: 'Wooden Tambourine',
                sortOrder: 0,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            assets: [
              {
                id: 'asset-1',
                lessonId: 'lesson-1',
                filename: 'forest_chimes.mp3',
                relativePath: 'assets/lesson-1/forest_chimes.mp3',
                mimeType: 'audio/mpeg',
                kind: 'audio',
                sizeBytes: 2048,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-03T00:00:00Z',
          },
          {
            id: 'lesson-2',
            title: 'Cloud Collage',
            aimsMarkdown: 'Glue fluffy cotton balls onto blue cardstock.',
            coverAssetId: null,
            themeIds: ['theme-weather'],
            tags: [{ id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' }],
            props: [
              {
                id: 'prop-2',
                lessonId: 'lesson-2',
                label: 'Safety Scissors',
                sortOrder: 0,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            assets: [
              {
                id: 'asset-2',
                lessonId: 'lesson-2',
                filename: 'cumulus_worksheet.pdf',
                relativePath: 'assets/lesson-2/cumulus_worksheet.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 4096,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'lesson-3',
            title: 'Circle Warm-Up',
            aimsMarkdown: 'Quick rhythm greeting.',
            coverAssetId: null,
            themeIds: [],
            tags: [],
            props: [
              {
                id: 'prop-3',
                lessonId: 'lesson-3',
                label: 'Silk Scarves',
                sortOrder: 0,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('filters Lessons immediately across title, aims, Props, Tags, and Asset filenames and clears search', async () => {
    const user = userEvent.setup();
    const adapter = createAdapterForSearch();

    render(App, { adapter });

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
    const adapter = createAdapterForSearch();

    render(App, { adapter });

    await screen.findByText('Listening Walk');

    // Select Weather Theme
    const sidebarNav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(sidebarNav).getByRole('button', { name: 'Weather' }));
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
  afterEach(() => {
    resetPdfRenderer();
  });

  function createStubPdfRenderer(pageCount = 3) {
    const renderThumbnail = vi.fn(
      async (url: string) => `data:image/png;base64,pdf-thumb-${encodeURIComponent(url)}`
    );
    const getPageCount = vi.fn(async () => pageCount);
    const renderPageToCanvas = vi.fn(async (_url: string, pageNumber: number, canvas: HTMLCanvasElement) => {
      canvas.dataset.renderedPage = String(pageNumber);
      return { width: 640, height: 820 };
    });
    const clearCache = vi.fn();

    const renderer: PdfRenderer = {
      renderThumbnail,
      getPageCount,
      renderPageToCanvas,
      clearCache,
    };
    setPdfRenderer(renderer);
    return { renderer, renderThumbnail, getPageCount, renderPageToCanvas, clearCache };
  }

  function createAdapterForVisualPreview() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 1,
          lessonCount: 1,
          assetCount: 4,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 'l-preview',
            title: 'Visual Senses Pack',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-senses'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-audio',
                lessonId: 'l-preview',
                filename: 'rain-song.mp3',
                relativePath: 'assets/l-preview/rain-song.mp3',
                mimeType: 'audio/mpeg',
                kind: 'audio',
                sizeBytes: 120000,
                isMissing: false,
                createdAt: '2026-01-01T00:00:01Z',
              },
              {
                id: 'a-pdf',
                lessonId: 'l-preview',
                filename: 'worksheet.pdf',
                relativePath: 'assets/l-preview/worksheet.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 240000,
                isMissing: false,
                createdAt: '2026-01-01T00:00:02Z',
              },
              {
                id: 'a-img',
                lessonId: 'l-preview',
                filename: 'flashcard.png',
                relativePath: 'assets/l-preview/flashcard.png',
                mimeType: 'image/png',
                kind: 'image',
                sizeBytes: 64000,
                isMissing: false,
                createdAt: '2026-01-01T00:00:03Z',
              },
              {
                id: 'a-other',
                lessonId: 'l-preview',
                filename: 'template.docx',
                relativePath: 'assets/l-preview/template.docx',
                mimeType:
                  'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
                kind: 'other',
                sizeBytes: 18000,
                isMissing: false,
                createdAt: '2026-01-01T00:00:04Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('auto-selects earliest visual Asset as Lesson grid cover, supports Set as Cover, and falls back on delete', async () => {
    const user = userEvent.setup();
    const pdfStub = createStubPdfRenderer(3);
    const adapter = createAdapterForVisualPreview();

    render(App, { adapter });

    // Grid card should auto-select the earliest visual Asset (worksheet.pdf) and render its PDF thumbnail
    const grid = await screen.findByTestId('lesson-grid');
    const coverImg = await within(grid).findByRole('img', { name: /worksheet\.pdf/i });
    expect(coverImg.getAttribute('src')).toContain('data:image/png;base64,pdf-thumb-');
    expect(pdfStub.renderThumbnail).toHaveBeenCalled();

    // Open Lesson detail -> PDF and image tiles render real thumbnails, audio/other show icons
    await user.click(screen.getByText('Visual Senses Pack'));

    const pdfTile = await screen.findByTestId('asset-tile-a-pdf');
    expect(await within(pdfTile).findByRole('img', { name: /worksheet\.pdf/i })).toBeInTheDocument();
    expect(within(pdfTile).getByText(/^cover$/i)).toBeInTheDocument();

    const imgTile = screen.getByTestId('asset-tile-a-img');
    const imgThumb = within(imgTile).getByRole('img', { name: /flashcard\.png/i });
    expect(imgThumb.getAttribute('src')).toContain('asset://');

    const audioTile = screen.getByTestId('asset-tile-a-audio');
    expect(within(audioTile).queryByRole('img')).not.toBeInTheDocument();
    expect(within(audioTile).queryByRole('button', { name: /set .* as cover/i })).not.toBeInTheDocument();

    // Click "Set as Cover" on flashcard.png -> updates cover immediately
    await user.click(within(imgTile).getByRole('button', { name: /set flashcard\.png as cover/i }));
    await waitFor(() => {
      expect(within(imgTile).getByText(/^cover$/i)).toBeInTheDocument();
    });

    // Return to grid -> Lesson card cover now displays flashcard.png
    await user.click(screen.getByRole('button', { name: /back to all/i }));
    const updatedGrid = await screen.findByTestId('lesson-grid');
    const newCoverImg = await within(updatedGrid).findByRole('img', { name: /flashcard\.png/i });
    expect(newCoverImg.getAttribute('src')).toContain('asset://');

    // Reopen Lesson and unlink flashcard.png -> cover falls back to worksheet.pdf
    await user.click(screen.getByText('Visual Senses Pack'));
    const imgTileAgain = await screen.findByTestId('asset-tile-a-img');
    await user.click(
      within(imgTileAgain).getByRole('button', { name: /unlink flashcard\.png from lesson/i })
    );
    await waitFor(() => {
      expect(screen.queryByTestId('asset-tile-a-img')).not.toBeInTheDocument();
    });

    await user.click(screen.getByRole('button', { name: /back to all/i }));
    const fallbackGrid = await screen.findByTestId('lesson-grid');
    expect(await within(fallbackGrid).findByRole('img', { name: /worksheet\.pdf/i })).toBeInTheDocument();
  });

  it('opens Quick Preview modal for image, page-navigable PDF, inline audio, and generic Assets with actions', async () => {
    const user = userEvent.setup();
    const pdfStub = createStubPdfRenderer(3);
    const adapter = createAdapterForVisualPreview();

    render(App, { adapter });

    await user.click(await screen.findByText('Visual Senses Pack'));
    await screen.findByTestId('asset-tile-a-img');

    // 1. Image Quick Preview lightbox + Set as Cover + Open/Reveal
    await user.click(
      within(screen.getByTestId('asset-tile-a-img')).getByRole('button', {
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
    expect(adapter.getOpenedAssetIds()).toEqual(['a-img']);
    expect(adapter.getRevealedAssetIds()).toEqual(['a-img']);

    await user.click(within(imgModal).getByRole('button', { name: /close preview/i }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    // 2. PDF Quick Preview with page navigation (Page 1 of 3 -> Next -> Page 2 of 3 -> Previous -> Page 1 of 3)
    await user.click(
      within(screen.getByTestId('asset-tile-a-pdf')).getByRole('button', {
        name: /preview worksheet\.pdf/i,
      })
    );
    const pdfModal = await screen.findByRole('dialog', { name: /worksheet\.pdf/i });
    expect(await within(pdfModal).findByText(/page 1 of 3/i)).toBeInTheDocument();
    expect(pdfStub.getPageCount).toHaveBeenCalled();
    expect(pdfStub.renderPageToCanvas).toHaveBeenCalledWith(
      expect.stringContaining('worksheet.pdf'),
      1,
      expect.any(HTMLCanvasElement)
    );

    await user.click(within(pdfModal).getByRole('button', { name: /next page/i }));
    expect(await within(pdfModal).findByText(/page 2 of 3/i)).toBeInTheDocument();
    expect(pdfStub.renderPageToCanvas).toHaveBeenCalledWith(
      expect.stringContaining('worksheet.pdf'),
      2,
      expect.any(HTMLCanvasElement)
    );

    await user.click(within(pdfModal).getByRole('button', { name: /previous page/i }));
    expect(await within(pdfModal).findByText(/page 1 of 3/i)).toBeInTheDocument();
    expect(within(pdfModal).getByRole('button', { name: /set as cover/i })).toBeInTheDocument();

    await user.click(within(pdfModal).getByRole('button', { name: /close preview/i }));

    // 3. Audio Quick Preview with inline HTML5 audio player (no Set as Cover)
    await user.click(
      within(screen.getByTestId('asset-tile-a-audio')).getByRole('button', {
        name: /preview rain-song\.mp3/i,
      })
    );
    const audioModal = await screen.findByRole('dialog', { name: /rain-song\.mp3/i });
    const audioEl = audioModal.querySelector('audio');
    expect(audioEl).not.toBeNull();
    expect(audioEl?.hasAttribute('controls')).toBe(true);
    expect(audioEl?.getAttribute('src')).toContain('asset://');
    expect(within(audioModal).queryByRole('button', { name: /set as cover/i })).not.toBeInTheDocument();
    expect(within(audioModal).getByRole('button', { name: /open in default app/i })).toBeInTheDocument();
    expect(within(audioModal).getByRole('button', { name: /reveal in finder/i })).toBeInTheDocument();

    await user.click(within(audioModal).getByRole('button', { name: /close preview/i }));

    // 4. Generic file Quick Preview summary card (no Set as Cover)
    await user.click(
      within(screen.getByTestId('asset-tile-a-other')).getByRole('button', {
        name: /preview template\.docx/i,
      })
    );
    const otherModal = await screen.findByRole('dialog', { name: /template\.docx/i });
    expect(within(otherModal).getByText(/preview not available/i)).toBeInTheDocument();
    expect(within(otherModal).queryByRole('button', { name: /set as cover/i })).not.toBeInTheDocument();
    expect(within(otherModal).getByRole('button', { name: /open in default app/i })).toBeInTheDocument();
    expect(within(otherModal).getByRole('button', { name: /reveal in finder/i })).toBeInTheDocument();
  });
});

describe('Weekly Bundle drawer & WeChat ZIP export', () => {
  it('queues Lessons across Themes from Grid, List, and Detail views into the collapsible Bundle drawer, reorders, shows green/amber/red WeChat tiers, and exports with missing-file warnings', async () => {
    const user = userEvent.setup();
    const MB = 1024 * 1024;
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/BundleVault',
          name: 'BundleVault',
          themeCount: 2,
          lessonCount: 3,
          assetCount: 4,
        },
      ],
      lastVaultPath: '/Users/teacher/BundleVault',
      themesByVault: {
        '/Users/teacher/BundleVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-weather',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/BundleVault': [
          {
            id: 'l-senses',
            title: 'Sound Matching',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-senses'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-1',
                lessonId: 'l-senses',
                filename: 'poster.png',
                relativePath: 'assets/l-senses/poster.png',
                mimeType: 'image/png',
                kind: 'image',
                sizeBytes: 30 * MB,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 'l-rain',
            title: 'Rainstorm Pack',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-weather'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-2',
                lessonId: 'l-rain',
                filename: 'storm.mp3',
                relativePath: 'assets/l-rain/storm.mp3',
                mimeType: 'audio/mpeg',
                kind: 'audio',
                sizeBytes: 90 * MB,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 'l-season',
            title: 'Seasons Giant Pack',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-weather'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-3',
                lessonId: 'l-season',
                filename: 'giant.zip',
                relativePath: 'assets/l-season/giant.zip',
                mimeType: 'application/octet-stream',
                kind: 'other',
                sizeBytes: 100 * MB,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
              {
                id: 'a-missing',
                lessonId: 'l-season',
                filename: 'missing_cutouts.pdf',
                relativePath: 'assets/l-season/missing_cutouts.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 2 * MB,
                isMissing: true,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    render(App, { adapter });

    // Top-bar Bundle toggle button shows 0 initially and drawer is closed
    const bundleToggle = await screen.findByRole('button', { name: /toggle bundle drawer/i });
    expect(within(bundleToggle).getByText('0')).toBeInTheDocument();
    expect(screen.queryByTestId('bundle-drawer')).not.toBeInTheDocument();

    // 1. Add Sound Matching from Grid view (under The Senses Theme) -> green tier
    await user.click(screen.getByRole('button', { name: 'The Senses' }));
    await screen.findByText('Sound Matching');
    await user.click(screen.getByRole('button', { name: /add sound matching to bundle/i }));
    expect(within(bundleToggle).getByText('1')).toBeInTheDocument();

    // Open Bundle drawer -> verify green WeChat size badge
    await user.click(bundleToggle);
    const drawer = await screen.findByTestId('bundle-drawer');
    await waitFor(() => {
      expect(within(drawer).getByTestId('bundle-size-indicator')).toHaveAttribute(
        'data-tier',
        'green'
      );
    });

    // 2. Switch to Weather Theme & List view, add Rainstorm Pack -> amber tier (120 MB)
    await user.click(screen.getByRole('button', { name: 'Weather' }));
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
      'l-senses',
      'l-rain',
      'l-season',
    ]);
    await fireEvent.dragStart(itemsBefore[2]);
    await fireEvent.dragOver(itemsBefore[0]);
    await fireEvent.drop(itemsBefore[0]);
    await fireEvent.dragEnd(itemsBefore[2]);

    const itemsAfter = within(drawer).getAllByTestId('bundle-queue-item');
    expect(itemsAfter.map((el) => el.getAttribute('data-lesson-id'))).toEqual([
      'l-season',
      'l-senses',
      'l-rain',
    ]);

    // Export button is NOT disabled even in red > 200 MB state
    const exportBtn = within(drawer).getByRole('button', { name: /export \.zip for wechat/i });
    expect(exportBtn).not.toBeDisabled();
    await user.click(exportBtn);

    await waitFor(() => {
      expect(adapter.getExportedBundleCalls()).toEqual([['l-season', 'l-senses', 'l-rain']]);
    });

    // Export success + missing-file warning are clearly surfaced in the drawer
    expect(await within(drawer).findByText(/Week_Prep_2026-11-30\.zip/)).toBeInTheDocument();
    expect(within(drawer).getByText(/missing_cutouts\.pdf/)).toBeInTheDocument();

    // Remove individual item & Clear All
    await user.click(
      within(drawer).getByRole('button', { name: /remove rainstorm pack from bundle/i })
    );
    expect(within(bundleToggle).getByText('2')).toBeInTheDocument();

    await user.click(within(drawer).getByRole('button', { name: /clear all/i }));
    expect(within(bundleToggle).getByText('0')).toBeInTheDocument();
  });
});

describe('Reusable Assets, Lessons | Assets Theme switcher & Unlink workflow', () => {
  it('switches between Lessons and Assets across All, Unassigned, and Themes in Grid/List views, unlinks Assets inside Lesson detail, and confirms safe Theme deletion', async () => {
    const user = userEvent.setup();
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/HolidayVault',
          name: 'HolidayVault',
          themeCount: 1,
          lessonCount: 1,
          assetCount: 2,
        },
      ],
      lastVaultPath: '/Users/teacher/HolidayVault',
      themesByVault: {
        '/Users/teacher/HolidayVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            lessonCount: 1,
            assetCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/HolidayVault': [
          {
            id: 'l-jingle',
            title: 'Jingle Bells Circle',
            aimsMarkdown: '',
            coverAssetId: 'a-star',
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-star',
                title: 'Star Craft Template',
                notesMarkdown: 'Fold along the dotted line.',
                filename: 'star.png',
                relativePath: 'assets/a-star/star.png',
                mimeType: 'image/png',
                kind: 'image',
                sizeBytes: 2048,
                isMissing: false,
                themeIds: ['t-christmas'],
                tags: [{ id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' }],
                lessonIds: ['l-jingle'],
                createdAt: '2026-01-01T00:00:00Z',
                updatedAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      assetsByVault: {
        '/Users/teacher/HolidayVault': [
          {
            id: 'a-game',
            title: 'Freeze Dance Game',
            notesMarkdown: 'Stop moving whenever the bells pause.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            isMissing: false,
            themeIds: [],
            tags: [{ id: 'tag-game', name: 'Game', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:01:00Z',
            updatedAt: '2026-01-01T00:01:00Z',
          },
        ],
      },
    });

    render(App, { props: { adapter } });

    // Sidebar has "All" (renamed from "All Lessons") and header has Lessons | Assets tabs
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    expect(within(nav).getByRole('button', { name: /^All$/i })).toBeInTheDocument();

    const tablist = screen.getByRole('tablist', { name: /vault view/i });
    const lessonsTab = within(tablist).getByRole('tab', { name: /^Lessons$/i });
    const assetsTab = within(tablist).getByRole('tab', { name: /^Assets$/i });
    expect(lessonsTab).toHaveAttribute('aria-selected', 'true');

    // Switch to Assets tab under All -> shows both Star Craft Template (1 Lesson, Craft, notes) and Freeze Dance Game (0 Lessons, Game)
    await user.click(assetsTab);
    expect(assetsTab).toHaveAttribute('aria-selected', 'true');
    const assetGrid = await screen.findByTestId('asset-grid');
    expect(within(assetGrid).getByText('Star Craft Template')).toBeInTheDocument();
    expect(within(assetGrid).getByText('Freeze Dance Game')).toBeInTheDocument();
    expect(within(assetGrid).getByText(/1 Lesson/i)).toBeInTheDocument();
    expect(within(assetGrid).getByText(/Unused/i)).toBeInTheDocument();

    // Toggle List view on Assets tab
    await user.click(screen.getByRole('button', { name: /list view/i }));
    expect(screen.getByTestId('asset-list')).toBeInTheDocument();
    expect(screen.getByText('Star Craft Template')).toBeInTheDocument();

    // Switch to Unassigned -> only Freeze Dance Game appears
    await user.click(within(nav).getByRole('button', { name: /unassigned/i }));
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
      expect(screen.queryByTestId('asset-tile-a-star')).not.toBeInTheDocument();
    });
    expect(adapter.getTrashedAssetIds()).toEqual([]);

    // Switch to Assets tab -> Star Craft Template is still in Christmas with Unused badge
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));
    expect(await screen.findByText('Star Craft Template')).toBeInTheDocument();

    // Open Delete Theme dialog -> copy mentions both Lessons and Assets remain safe
    await user.click(screen.getByRole('button', { name: /delete theme christmas/i }));
    const deleteDialog = await screen.findByRole('dialog');
    expect(within(deleteDialog).getByText(/lessons and assets/i)).toBeInTheDocument();
  });
});

describe('Standalone file Asset import and ⌘ Copy vs. Move UX', () => {
  function createImportTestAdapter() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/ImportUXVault',
          name: 'ImportUXVault',
          themeCount: 1,
          lessonCount: 1,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/ImportUXVault',
      themesByVault: {
        '/Users/teacher/ImportUXVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            lessonCount: 1,
            assetCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/ImportUXVault': [
          {
            id: 'l-holiday',
            title: 'Holiday Crafts',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('supports split Add Files | ▾ Copy default, explicit Move menu item, and live ⌘ key flip in Assets tab', async () => {
    const user = userEvent.setup();
    const adapter = createImportTestAdapter();

    render(App, { props: { adapter } });

    // Navigate to Christmas -> Assets tab
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    // Split button defaults to Copy ("Add Files")
    const primaryBtn = await screen.findByRole('button', { name: /^Add Files$/i });
    expect(primaryBtn).toHaveAttribute('data-mode', 'copy');

    // 1. Default click copies into Christmas Assets and shows opt-in "Move originals to Trash?" toast
    adapter.queueFileResponse(['/Users/teacher/Downloads/tree-sheet.pdf']);
    await user.click(primaryBtn);

    expect(await screen.findByText('tree-sheet.pdf')).toBeInTheDocument();
    expect(
      await screen.findByRole('button', { name: /move originals to trash/i })
    ).toBeInTheDocument();
    expect(adapter.getTrashedOriginalPaths()).toEqual([]);

    // 2. Open ▾ menu and choose explicit "Move Files into Vault… (originals → Trash)"
    await user.click(screen.getByRole('button', { name: /more file import options/i }));
    const moveMenuItem = await screen.findByRole('menuitem', {
      name: /move files into vault.*originals → trash/i,
    });
    expect(
      screen.getByRole('menuitem', { name: /copy files into vault/i })
    ).toBeInTheDocument();

    adapter.queueFileResponse(['/Users/teacher/Downloads/ornament.png']);
    await user.click(moveMenuItem);

    expect(await screen.findByText('ornament.png')).toBeInTheDocument();
    expect(adapter.getTrashedOriginalPaths()).toEqual(['/Users/teacher/Downloads/ornament.png']);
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

    adapter.queueFileResponse(['/Users/teacher/Downloads/bells.mp3']);
    await user.click(movePrimaryBtn);

    expect(await screen.findByText('bells.mp3')).toBeInTheDocument();
    expect(adapter.getTrashedOriginalPaths()).toEqual([
      '/Users/teacher/Downloads/ornament.png',
      '/Users/teacher/Downloads/bells.mp3',
    ]);

    // Releasing ⌘ flips primary button back to "Add Files"
    await fireEvent.keyUp(window, { key: 'Meta', metaKey: false });
    expect(await screen.findByRole('button', { name: /^Add Files$/i })).toHaveAttribute(
      'data-mode',
      'copy'
    );
  });

  it('flips live drag-and-drop overlay between Copy and ⌘ Move in both Assets tab and Lesson detail', async () => {
    const user = userEvent.setup();
    const adapter = createImportTestAdapter();

    render(App, { props: { adapter } });

    // 1. Assets tab under Christmas: enter shows Copy overlay, holding ⌘ flips live to Move overlay, drop moves originals
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));
    await screen.findByRole('button', { name: /^Add Files$/i });

    adapter.setCommandKeyPressed(false);
    adapter.emitFileDrop({ type: 'enter', paths: ['/Users/teacher/Downloads/santa.pdf'] });

    const overlay = await screen.findByTestId('file-drop-overlay');
    expect(overlay).toHaveAttribute('data-mode', 'copy');
    expect(within(overlay).getByText(/drop to copy into vault/i)).toBeInTheDocument();

    // Simulate holding ⌘ while dragging from Finder (polled via isCommandKeyPressed)
    adapter.setCommandKeyPressed(true);
    await waitFor(() => {
      expect(screen.getByTestId('file-drop-overlay')).toHaveAttribute('data-mode', 'move');
    });
    expect(
      screen.getByText(/⌘ held — drop to move into vault \(originals will be moved to macos trash\)/i)
    ).toBeInTheDocument();

    // Drop while ⌘ is held -> copies, persists under Christmas, and trashes original immediately
    adapter.emitFileDrop({ type: 'drop', paths: ['/Users/teacher/Downloads/santa.pdf'] });

    await waitFor(() => {
      expect(screen.queryByTestId('file-drop-overlay')).not.toBeInTheDocument();
    });
    expect(await screen.findByText('santa.pdf')).toBeInTheDocument();
    expect(adapter.getTrashedOriginalPaths()).toEqual(['/Users/teacher/Downloads/santa.pdf']);
    expect(
      screen.queryByRole('button', { name: /move originals to trash/i })
    ).not.toBeInTheDocument();

    // 2. Lesson detail: verify same live overlay & Move drop behavior inside a Lesson
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByText('Holiday Crafts'));
    await screen.findByTestId('asset-drop-zone');

    adapter.setCommandKeyPressed(false);
    adapter.emitFileDrop({ type: 'enter', paths: ['/Users/teacher/Downloads/wreath.png'] });
    expect(await screen.findByTestId('file-drop-overlay')).toHaveAttribute('data-mode', 'copy');

    adapter.setCommandKeyPressed(true);
    await waitFor(() => {
      expect(screen.getByTestId('file-drop-overlay')).toHaveAttribute('data-mode', 'move');
    });

    adapter.emitFileDrop({ type: 'drop', paths: ['/Users/teacher/Downloads/wreath.png'] });
    expect(await screen.findByText('wreath.png')).toBeInTheDocument();
    expect(adapter.getTrashedOriginalPaths()).toEqual([
      '/Users/teacher/Downloads/santa.pdf',
      '/Users/teacher/Downloads/wreath.png',
    ]);
  });
});

describe('Assets filter bar (Multi-Tag AND, Kind, Unused) and expanded Search', () => {
  function createFilterTestAdapter() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/InspirationVault',
          name: 'InspirationVault',
          themeCount: 2,
          lessonCount: 1,
          assetCount: 4,
        },
      ],
      lastVaultPath: '/Users/teacher/InspirationVault',
      themesByVault: {
        '/Users/teacher/InspirationVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            lessonCount: 1,
            assetCount: 3,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-weather',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            lessonCount: 0,
            assetCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/InspirationVault': [
          {
            id: 'l-christmas-party',
            title: 'Christmas Party Lesson',
            aimsMarkdown: 'Celebrate together.',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-lesson-only', name: 'LessonOnly', createdAt: '2026-01-01T00:00:00Z' }],
            props: [],
            assets: [
              {
                id: 'a-tree-pdf',
                title: 'Origami Paper Tree',
                notesMarkdown: 'Fold along the gold dotted line.',
                filename: 'scan_04_final.pdf',
                relativePath: 'assets/a-tree-pdf/scan_04_final.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 2048,
                themeIds: ['t-christmas'],
                tags: [
                  { id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' },
                  { id: 'tag-worksheet', name: 'Worksheet', createdAt: '2026-01-01T00:00:00Z' },
                ],
                createdAt: '2026-01-01T00:00:00Z',
                updatedAt: '2026-01-04T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-04T00:00:00Z',
          },
        ],
      },
      assetsByVault: {
        '/Users/teacher/InspirationVault': [
          {
            id: 'a-freeze-game',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze whenever sleigh bells stop.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            themeIds: ['t-christmas'],
            tags: [
              { id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' },
              { id: 'tag-game', name: 'Game', createdAt: '2026-01-01T00:00:00Z' },
            ],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-03T00:00:00Z',
          },
          {
            id: 'a-santa-img',
            title: 'Santa Hat Flashcard',
            notesMarkdown: 'Laminate for circle time.',
            filename: 'santa_hat.png',
            relativePath: 'assets/a-santa-img/santa_hat.png',
            mimeType: 'image/png',
            kind: 'image',
            sizeBytes: 1024,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-worksheet', name: 'Worksheet', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'a-rain-audio',
            title: 'Raindrop Rhythm Track',
            notesMarkdown: 'Play softly during rest.',
            filename: 'raindrop_loop.mp3',
            relativePath: 'assets/a-rain-audio/raindrop_loop.mp3',
            mimeType: 'audio/mpeg',
            kind: 'audio',
            sizeBytes: 4096,
            themeIds: ['t-weather'],
            tags: [{ id: 'tag-song', name: 'Song', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('filters Assets with scope-retained multi-Tag AND pills, kind selector, Unused toggle, and Clear filters', async () => {
    const user = userEvent.setup();
    const adapter = createFilterTestAdapter();
    render(App, { props: { adapter } });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    const filterBar = await screen.findByTestId('asset-filter-bar');

    // Scoped Tag pills show only Tags used by Assets in Christmas (Craft, Game, Worksheet), NOT Song or LessonOnly
    expect(within(filterBar).getByRole('button', { name: /craft/i })).toBeInTheDocument();
    expect(within(filterBar).getByRole('button', { name: /game/i })).toBeInTheDocument();
    expect(within(filterBar).getByRole('button', { name: /worksheet/i })).toBeInTheDocument();
    expect(within(filterBar).queryByRole('button', { name: /song/i })).not.toBeInTheDocument();
    expect(within(filterBar).queryByRole('button', { name: /lessononly/i })).not.toBeInTheDocument();

    // Click Craft -> matches Origami Paper Tree & Christmas Freeze Dance, while Game & Worksheet pills stay visible
    await user.click(within(filterBar).getByRole('button', { name: /craft/i }));
    await waitFor(() => {
      expect(screen.queryByText('Santa Hat Flashcard')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Origami Paper Tree')).toBeInTheDocument();
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(within(filterBar).getByRole('button', { name: /game/i })).toBeInTheDocument();
    expect(within(filterBar).getByRole('button', { name: /worksheet/i })).toBeInTheDocument();

    // Add Game -> AND semantics narrow to ONLY Christmas Freeze Dance; Worksheet pill still visible!
    await user.click(within(filterBar).getByRole('button', { name: /game/i }));
    await waitFor(() => {
      expect(screen.queryByText('Origami Paper Tree')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(within(filterBar).getByRole('button', { name: /worksheet/i })).toBeInTheDocument();

    // One-click Clear filters restores all 3 Christmas Assets
    await user.click(within(filterBar).getByRole('button', { name: /clear filters/i }));
    expect(await screen.findByText('Santa Hat Flashcard')).toBeInTheDocument();
    expect(screen.getByText('Origami Paper Tree')).toBeInTheDocument();
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();

    // Kind selector: Text -> only Christmas Freeze Dance
    const kindGroup = within(filterBar).getByRole('group', { name: /asset kind/i });
    await user.click(within(kindGroup).getByRole('button', { name: /^Text$/i }));
    await waitFor(() => {
      expect(screen.queryByText('Origami Paper Tree')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();

    // Kind All + Unused toggle -> excludes linked Origami Paper Tree, keeps Christmas Freeze Dance & Santa Hat Flashcard
    await user.click(within(kindGroup).getByRole('button', { name: /^All$/i }));
    await user.click(within(filterBar).getByRole('button', { name: /^Unused$/i }));
    await waitFor(() => {
      expect(screen.queryByText('Origami Paper Tree')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(screen.getByText('Santa Hat Flashcard')).toBeInTheDocument();
  });

  it('searches Assets across title, filename, notes, and Tags with Search All Assets scope banner, and searches Lessons by linked Asset title and notes', async () => {
    const user = userEvent.setup();
    const adapter = createFilterTestAdapter();
    render(App, { props: { adapter } });

    // In Lessons tab: search matches linked Asset display title & notes_markdown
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
    await user.click(within(screen.getByTestId('search-scope-banner')).getByRole('button', { name: /search all assets/i }));

    // Broadens to All Assets and displays Raindrop Rhythm Track
    expect(await screen.findByText('Raindrop Rhythm Track')).toBeInTheDocument();
  });
});

describe('Lesson-first linking (Link Existing Asset modal inside Lesson Detail)', () => {
  function createLinkModalAdapter() {
    const MB = 1024 * 1024;
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/LinkModalVault',
          name: 'LinkModalVault',
          themeCount: 2,
          lessonCount: 2,
          assetCount: 4,
        },
      ],
      lastVaultPath: '/Users/teacher/LinkModalVault',
      themesByVault: {
        '/Users/teacher/LinkModalVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-weather',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/LinkModalVault': [
          {
            id: 'l-christmas',
            title: 'Christmas Circle Time',
            aimsMarkdown: 'Holiday songs and movement.',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-jingle-audio',
                title: 'Jingle Bells Audio',
                notesMarkdown: 'Play softly during welcome.',
                filename: 'jingle.mp3',
                relativePath: 'assets/a-jingle-audio/jingle.mp3',
                mimeType: 'audio/mpeg',
                kind: 'audio',
                sizeBytes: 1 * MB,
                themeIds: ['t-christmas'],
                tags: [{ id: 'tag-song', name: 'Song', createdAt: '2026-01-01T00:00:00Z' }],
                createdAt: '2026-01-01T00:00:00Z',
                updatedAt: '2026-01-04T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-04T00:00:00Z',
          },
          {
            id: 'l-unassigned',
            title: 'Loose Draft Lesson',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: [],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-03T00:00:00Z',
          },
        ],
      },
      assetsByVault: {
        '/Users/teacher/LinkModalVault': [
          {
            id: 'a-star-img',
            title: 'Star Flashcard',
            notesMarkdown: 'Print in color.',
            filename: 'star.png',
            relativePath: 'assets/a-star-img/star.png',
            mimeType: 'image/png',
            kind: 'image',
            sizeBytes: 110 * MB,
            themeIds: ['t-christmas'],
            tags: [
              { id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' },
              { id: 'tag-worksheet', name: 'Worksheet', createdAt: '2026-01-01T00:00:00Z' },
            ],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-03T00:00:00Z',
          },
          {
            id: 'a-freeze-game',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze when the music stops.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-game', name: 'Game', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'a-rain-pdf',
            title: 'Raindrop Counting Sheet',
            notesMarkdown: 'Count the raindrops.',
            filename: 'raindrop.pdf',
            relativePath: 'assets/a-rain-pdf/raindrop.pdf',
            mimeType: 'application/pdf',
            kind: 'pdf',
            sizeBytes: 2 * MB,
            themeIds: ['t-weather'],
            tags: [{ id: 'tag-worksheet', name: 'Worksheet', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 'a-unassigned-note',
            title: 'Quick Stretches',
            notesMarkdown: 'Reach for the sky.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            themeIds: [],
            tags: [{ id: 'tag-warmup', name: 'Warmup', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('defaults to Lesson first Theme, filters by Theme/Tag/Kind/Search, marks already-linked Assets, links selected Assets, auto-selects cover, and updates Bundle estimate', async () => {
    const user = userEvent.setup();
    const adapter = createLinkModalAdapter();
    render(App, { props: { adapter } });

    // Open Christmas Circle Time and add it to the Bundle (currently 1 MB audio -> green tier, no cover)
    await user.click(await screen.findByText('Christmas Circle Time'));
    await screen.findByTestId('asset-tile-a-jingle-audio');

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
    expect(scopeSelect).toHaveValue('theme:t-christmas');

    // Shows Christmas Assets, NOT Weather or Unassigned
    await within(dialog).findByText('Star Flashcard');
    expect(within(dialog).getByText('Christmas Freeze Dance')).toBeInTheDocument();
    expect(within(dialog).getByText('Jingle Bells Audio')).toBeInTheDocument();
    expect(within(dialog).queryByText('Raindrop Counting Sheet')).not.toBeInTheDocument();
    expect(within(dialog).queryByText('Quick Stretches')).not.toBeInTheDocument();

    // Already-linked Asset (Jingle Bells Audio) is clearly marked and its checkbox is disabled
    const linkedRow = within(dialog).getByTestId('link-asset-row-a-jingle-audio');
    expect(within(linkedRow).getByText(/already linked/i)).toBeInTheDocument();
    const linkedCheckbox = within(linkedRow).getByRole('checkbox');
    expect(linkedCheckbox).toBeDisabled();
    expect(linkedCheckbox).toBeChecked();

    // Filter by Tag pill (#Craft) -> narrows to Star Flashcard
    const tagGroup = within(dialog).getByRole('group', { name: /asset tags/i });
    await user.click(within(tagGroup).getByRole('button', { name: /craft/i }));
    await waitFor(() => {
      expect(within(dialog).queryByText('Christmas Freeze Dance')).not.toBeInTheDocument();
    });
    expect(within(dialog).getByText('Star Flashcard')).toBeInTheDocument();

    // Select Star Flashcard (110 MB image)
    const starRow = within(dialog).getByTestId('link-asset-row-a-star-img');
    await user.click(within(starRow).getByRole('checkbox'));

    // Clear Tag filter, filter by Kind (Text) -> shows Christmas Freeze Dance, select it too
    await user.click(within(tagGroup).getByRole('button', { name: /craft/i }));
    const kindGroup = within(dialog).getByRole('group', { name: /asset kind/i });
    await user.click(within(kindGroup).getByRole('button', { name: /^Text$/i }));
    await waitFor(() => {
      expect(within(dialog).queryByText('Star Flashcard')).not.toBeInTheDocument();
    });
    const freezeRow = await within(dialog).findByTestId('link-asset-row-a-freeze-game');
    await user.click(within(freezeRow).getByRole('checkbox'));

    // Switch scope to Unassigned -> shows Quick Stretches
    await user.click(within(kindGroup).getByRole('button', { name: /^All$/i }));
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
    const starTile = await screen.findByTestId('asset-tile-a-star-img');
    expect(within(starTile).getByText(/^cover$/i)).toBeInTheDocument();
    expect(screen.getByTestId('asset-tile-a-freeze-game')).toBeInTheDocument();
    expect(screen.getByTestId('asset-tile-a-jingle-audio')).toBeInTheDocument();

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
    const adapter = createLinkModalAdapter();
    render(App, { props: { adapter } });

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

describe('Text Assets, Asset Inspector Drawer, live sync & Vault deletion (Ticket 04)', () => {
  function createTicket04Adapter() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/HolidayVault',
          name: 'HolidayVault',
          themeCount: 2,
          lessonCount: 2,
          assetCount: 2,
        },
      ],
      lastVaultPath: '/Users/teacher/HolidayVault',
      themesByVault: {
        '/Users/teacher/HolidayVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            lessonCount: 2,
            assetCount: 2,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-music',
            name: 'Music',
            icon: 'music',
            color: 'violet',
            sortOrder: 1,
            lessonCount: 0,
            assetCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/HolidayVault': [
          {
            id: 'l-jingle',
            title: 'Jingle Bells Circle',
            aimsMarkdown: 'Sing together.',
            coverAssetId: 'a-star',
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-star',
                title: 'scan_04_star.png',
                notesMarkdown: '',
                filename: 'scan_04_star.png',
                relativePath: 'assets/a-star/scan_04_star.png',
                mimeType: 'image/png',
                kind: 'image',
                sizeBytes: 32000,
                isMissing: false,
                themeIds: ['t-christmas'],
                tags: [{ id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' }],
                lessonIds: ['l-jingle', 'l-winter'],
                createdAt: '2026-01-01T00:00:00Z',
              },
              {
                id: 'a-tree',
                title: 'Tree Worksheet',
                notesMarkdown: '',
                filename: 'tree.pdf',
                relativePath: 'assets/a-tree/tree.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 12000,
                isMissing: false,
                themeIds: ['t-christmas'],
                tags: [],
                lessonIds: ['l-jingle'],
                createdAt: '2026-01-01T00:01:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'l-winter',
            title: 'Winter Crafts',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-star',
                title: 'scan_04_star.png',
                notesMarkdown: '',
                filename: 'scan_04_star.png',
                relativePath: 'assets/a-star/scan_04_star.png',
                mimeType: 'image/png',
                kind: 'image',
                sizeBytes: 32000,
                isMissing: false,
                themeIds: ['t-christmas'],
                tags: [{ id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' }],
                lessonIds: ['l-jingle', 'l-winter'],
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
  }

  it('creates Text Assets from Assets tab and Lesson detail, cancels without placeholder, and renders note-preview cards', async () => {
    const user = userEvent.setup();
    const adapter = createTicket04Adapter();

    render(App, { props: { adapter } });

    // Select Christmas Theme and switch to Assets tab
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    // Open New Text Asset modal and cancel via Escape -> creates no placeholder
    await user.click(screen.getByRole('button', { name: /new text asset/i }));
    const cancelDialog = await screen.findByRole('dialog', { name: /new text asset/i });
    expect(within(cancelDialog).getByText('Christmas')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });
    expect(await adapter.listAssets({ filter: { kind: 'all' } })).toHaveLength(2);

    // Open New Text Asset modal again and submit a standalone text Asset
    await user.click(screen.getByRole('button', { name: /new text asset/i }));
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

    // Switch to Lessons tab, open Jingle Bells Circle, and create a Text Asset inside Lesson detail
    await user.click(screen.getByRole('tab', { name: /^Lessons$/i }));
    await user.click(await screen.findByText('Jingle Bells Circle'));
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
    const adapter = createTicket04Adapter();

    render(App, { props: { adapter } });

    // Open Jingle Bells Circle (in Theme Christmas) and open New Text Asset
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

    const allAssets = await adapter.listAssets({ filter: { kind: 'all' } });
    const created = allAssets.find((a) => a.title === 'Theme-Free Rhythm');
    expect(created).toBeDefined();
    expect(created?.themeIds).toEqual([]);
    expect(created?.lessonIds).toEqual(['l-jingle']);
  });

  it('opens slide-over Asset Inspector, live-syncs title/notes/Themes/Tags, jumps to Lessons, and warns on Vault deletion', async () => {
    const user = userEvent.setup();
    const adapter = createTicket04Adapter();

    render(App, { props: { adapter } });

    // Switch to Assets tab and click scan_04_star.png -> opens slide-over Asset Inspector over grid
    await user.click(await screen.findByRole('tab', { name: /^Assets$/i }));
    const card = await screen.findByTestId('asset-card-a-star');
    await user.click(within(card).getByRole('button', { name: /inspect scan_04_star\.png/i }));

    const inspector = await screen.findByRole('dialog', { name: /scan_04_star\.png/i });
    // Grid remains mounted underneath
    expect(screen.getByTestId('asset-grid')).toBeInTheDocument();

    // Shows file metadata, preview image, Open/Reveal, and Used in Lessons
    expect(within(inspector).getByRole('img', { name: /scan_04_star\.png/i })).toBeInTheDocument();
    expect(within(inspector).getByText('scan_04_star.png')).toBeInTheDocument();
    expect(within(inspector).getByText('Jingle Bells Circle')).toBeInTheDocument();
    expect(within(inspector).getByText('Winter Crafts')).toBeInTheDocument();

    // Edit display title (autosaves on blur) and add Markdown notes
    const titleInput = within(inspector).getByLabelText(/asset title/i);
    await user.clear(titleInput);
    await user.type(titleInput, 'Gold Star Template');
    fireEvent.blur(titleInput);

    await waitFor(() => {
      expect(within(screen.getByTestId('asset-card-a-star')).getByText('Gold Star Template')).toBeInTheDocument();
    });

    // Add notes in TipTap notes editor -> shows subtle Notes indicator badge on card
    const notesBox = within(inspector).getByRole('textbox', { name: /asset notes/i });
    fireEvent.focus(notesBox);
    notesBox.innerHTML = '<p>Cut along the gold border.</p>';
    fireEvent.input(notesBox);
    fireEvent.blur(notesBox);

    await waitFor(() => {
      expect(
        within(screen.getByTestId('asset-card-a-star')).getByLabelText(/has notes/i)
      ).toBeInTheDocument();
    });

    // Add Music Theme and attach Holiday Tag inside Inspector
    await user.click(within(inspector).getByRole('button', { name: /add theme/i }));
    await user.click(within(inspector).getByRole('menuitemcheckbox', { name: /music/i }));
    await waitFor(() => {
      expect(within(screen.getByTestId('asset-card-a-star')).getByText('Music')).toBeInTheDocument();
    });

    // Click Jingle Bells Circle in Used in Lessons -> jumps straight to that Lesson with live-synced title
    await user.click(within(inspector).getByRole('button', { name: /jingle bells circle/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
    expect(await screen.findByLabelText(/lesson title/i)).toHaveValue('Jingle Bells Circle');
    expect(await screen.findByText('Gold Star Template')).toBeInTheDocument();

    // Click Gold Star Template inside Lesson detail -> opens Inspector -> click Delete Asset
    const starTile = screen.getByTestId('asset-tile-a-star');
    await user.click(within(starTile).getByRole('button', { name: /preview gold star template/i }));
    const inspectorAgain = await screen.findByRole('dialog', { name: /gold star template/i });
    await user.click(within(inspectorAgain).getByRole('button', { name: /delete asset/i }));

    // Delete confirmation dialog lists both Lessons currently using this Asset
    const deleteDialog = await screen.findByRole('dialog', { name: /delete asset/i });
    expect(within(deleteDialog).getByText('Jingle Bells Circle')).toBeInTheDocument();
    expect(within(deleteDialog).getByText('Winter Crafts')).toBeInTheDocument();

    // Confirm deletion -> trashes file, closes Inspector, removes from Lesson, prunes orphaned Craft tag
    await user.click(within(deleteDialog).getByRole('button', { name: /^delete asset$/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('asset-tile-a-star')).not.toBeInTheDocument();
    });
    expect(adapter.getTrashedAssetIds()).toEqual(['a-star']);
    expect(await adapter.listTags()).toEqual([]);
  });
});

describe('Persistent multi-select in Assets tab — Create Lesson, Add to Lesson & bulk Tag/Theme', () => {
  function createBulkTestAdapter() {
    return new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/InspirationVault',
          name: 'InspirationVault',
          themeCount: 2,
          lessonCount: 1,
          assetCount: 3,
        },
      ],
      lastVaultPath: '/Users/teacher/InspirationVault',
      themesByVault: {
        '/Users/teacher/InspirationVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            lessonCount: 1,
            assetCount: 2,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-weather',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            lessonCount: 0,
            assetCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/InspirationVault': [
          {
            id: 'l-christmas-party',
            title: 'Christmas Party Lesson',
            aimsMarkdown: 'Celebrate together.',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-tree-pdf',
                title: 'Origami Paper Tree',
                notesMarkdown: 'Fold along the gold dotted line.',
                filename: 'scan_04_final.pdf',
                relativePath: 'assets/a-tree-pdf/scan_04_final.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 2048,
                themeIds: ['t-christmas'],
                tags: [
                  { id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' },
                  { id: 'tag-preschool', name: 'Preschool', createdAt: '2026-01-01T00:00:01Z' },
                ],
                createdAt: '2026-01-01T00:00:00Z',
                updatedAt: '2026-01-04T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-04T00:00:00Z',
          },
        ],
      },
      assetsByVault: {
        '/Users/teacher/InspirationVault': [
          {
            id: 'a-freeze-game',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze whenever sleigh bells stop.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-game', name: 'Game', createdAt: '2026-01-01T00:00:02Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-03T00:00:00Z',
          },
          {
            id: 'a-rain-audio',
            title: 'Raindrop Rhythm Track',
            notesMarkdown: 'Soft rainfall loop.',
            filename: 'raindrop_loop.mp3',
            relativePath: 'assets/a-rain-audio/raindrop_loop.mp3',
            mimeType: 'audio/mpeg',
            kind: 'audio',
            sizeBytes: 4096,
            themeIds: ['t-weather'],
            tags: [{ id: 'tag-song', name: 'Song', createdAt: '2026-01-01T00:00:03Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
        ],
      },
    });
  }

  it('persists selection across Tag, kind, Unused, search, and view-mode changes and creates a Lesson with inherited Theme, ordered Assets, and union of Tags', async () => {
    const user = userEvent.setup();
    const adapter = createBulkTestAdapter();
    render(App, { props: { adapter } });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^Christmas$/i }));
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    // Filter to #Craft and check Origami Paper Tree
    const filterBar = await screen.findByTestId('asset-filter-bar');
    await user.click(within(filterBar).getByRole('button', { name: /#?Craft/i }));
    const treeCheckbox = await screen.findByRole('checkbox', {
      name: /select origami paper tree/i,
    });
    await user.click(treeCheckbox);
    expect(treeCheckbox).toBeChecked();

    // Floating action bar appears with 1 Asset selected
    const selectionBar = await screen.findByTestId('asset-selection-bar');
    expect(within(selectionBar).getByText(/1 Asset selected/i)).toBeInTheDocument();

    // Switch filter to #Game -> Origami Paper Tree is hidden, selection persists, check Christmas Freeze Dance
    await user.click(within(filterBar).getByRole('button', { name: /#?Craft/i }));
    await user.click(within(filterBar).getByRole('button', { name: /#?Game/i }));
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

  it('links selected Assets idempotently via Add to Existing Lesson searchable picker and supports bulk Add Tags / Themes and Clear', async () => {
    const user = userEvent.setup();
    const adapter = createBulkTestAdapter();
    render(App, { props: { adapter } });

    // Switch to All -> Assets tab
    await screen.findByText('Christmas Party Lesson');
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));

    // Select already-linked Origami Paper Tree + unused Christmas Freeze Dance
    await user.click(
      await screen.findByRole('checkbox', { name: /select origami paper tree/i })
    );
    await user.click(
      screen.getByRole('checkbox', { name: /select christmas freeze dance/i })
    );

    const selectionBar = await screen.findByTestId('asset-selection-bar');
    expect(within(selectionBar).getByText(/2 Assets selected/i)).toBeInTheDocument();

    // Bulk Add Tags / Themes: add #Holiday tag and Weather theme
    await user.click(within(selectionBar).getByRole('button', { name: /add tags \/ themes/i }));
    const bulkModal = await screen.findByRole('dialog', { name: /add tags & themes/i });
    const tagInput = within(bulkModal).getByLabelText(/add tags/i);
    await user.type(tagInput, 'Holiday{Enter}');
    await user.click(within(bulkModal).getByRole('button', { name: /^Weather$/i }));
    await user.click(within(bulkModal).getByRole('button', { name: /apply to 2 assets/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /add tags & themes/i })).not.toBeInTheDocument();
    });

    // Both cards now display #Holiday and Weather, and selection is preserved
    const freezeCard = screen.getByTestId('asset-card-a-freeze-game');
    expect(within(freezeCard).getByText('Holiday')).toBeInTheDocument();
    expect(within(freezeCard).getByText('Weather')).toBeInTheDocument();
    expect(within(screen.getByTestId('asset-selection-bar')).getByText(/2 Assets selected/i)).toBeInTheDocument();

    // Add to Existing Lesson… searchable picker
    await user.click(
      within(screen.getByTestId('asset-selection-bar')).getByRole('button', {
        name: /add to existing lesson/i,
      })
    );
    const pickerDialog = await screen.findByRole('dialog', { name: /add to existing lesson/i });
    const searchInput = within(pickerDialog).getByRole('searchbox', { name: /search lessons/i });
    await user.type(searchInput, 'Christmas Party');
    await user.click(
      within(pickerDialog).getByRole('button', { name: /christmas party lesson/i })
    );

    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: /add to existing lesson/i })
      ).not.toBeInTheDocument();
    });

    // Selection cleared and Freeze Dance now shows 1 Lesson (Origami Paper Tree remains 1 Lesson, not 2!)
    expect(screen.queryByTestId('asset-selection-bar')).not.toBeInTheDocument();
    expect(within(screen.getByTestId('asset-card-a-freeze-game')).getByText('1 Lesson')).toBeInTheDocument();
    expect(within(screen.getByTestId('asset-card-a-tree-pdf')).getByText('1 Lesson')).toBeInTheDocument();

    // Select an Asset again and click Clear
    await user.click(screen.getByRole('checkbox', { name: /select christmas freeze dance/i }));
    const barAgain = await screen.findByTestId('asset-selection-bar');
    await user.click(within(barAgain).getByRole('button', { name: /^Clear$/i }));
    expect(screen.queryByTestId('asset-selection-bar')).not.toBeInTheDocument();
  });

  it('does not leak Lessons-tab activeTag into New Text Asset opened from the Assets tab', async () => {
    const user = userEvent.setup();
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/TagLeakVault',
          name: 'TagLeakVault',
          themeCount: 1,
          lessonCount: 1,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/TagLeakVault',
      themesByVault: {
        '/Users/teacher/TagLeakVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            lessonCount: 1,
            assetCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/TagLeakVault': [
          {
            id: 'l-jingle',
            title: 'Jingle Bells Circle',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-warmup', name: 'Warm-up', createdAt: '2026-01-01T00:00:00Z' }],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    render(App, { props: { adapter } });

    // Select Lessons-tab Tag filter "Warm-up" by clicking its Tag pill on the Lesson card
    await user.click(await screen.findByRole('button', { name: /filter by tag warm-up/i }));

    // Switch to Assets tab (no assetFilterTagIds active) and open New Text Asset
    await user.click(screen.getByRole('tab', { name: /^Assets$/i }));
    await user.click(screen.getByRole('button', { name: /new text asset/i }));

    const dialog = await screen.findByRole('dialog', { name: /new text asset/i });
    expect(within(dialog).queryByText('Warm-up')).not.toBeInTheDocument();

    await user.type(within(dialog).getByLabelText(/asset title/i), 'Standalone Chant');
    await user.click(within(dialog).getByRole('button', { name: /create text asset/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });

    const assets = await adapter.listAssets({ filter: { kind: 'all' } });
    expect(assets).toHaveLength(1);
    expect(assets[0].tags).toEqual([]);
  });
});
