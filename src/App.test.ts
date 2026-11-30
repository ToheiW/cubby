import { render, screen } from '@testing-library/svelte';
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
