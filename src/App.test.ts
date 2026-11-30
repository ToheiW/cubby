import { fireEvent, render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { InMemoryVaultAdapter } from '$lib/adapter/inMemoryVaultAdapter';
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
    expect(screen.getByRole('button', { name: /all lessons/i })).toBeInTheDocument();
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

    await user.click(screen.getByRole('button', { name: /all lessons/i }));
    expect(screen.getByRole('button', { name: /all lessons/i })).toHaveAttribute(
      'aria-current',
      'page'
    );
    expect(screen.getByRole('heading', { level: 1, name: 'All Lessons' })).toBeInTheDocument();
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
    expect(screen.getByRole('heading', { level: 1, name: 'All Lessons' })).toBeInTheDocument();
    expect((await adapter.listThemes()).map((t) => t.name)).toEqual(['The Senses']);
  });
});
