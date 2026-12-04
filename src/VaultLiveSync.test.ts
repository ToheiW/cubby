import path from 'node:path';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';

describe('Live background Vault refresh via onVaultChanged', () => {
  it('refreshes themes, lessons, and assets live from external SQLite writes without window focus', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'LiveVaultSync' });
    const vaultRoot = ctx.vaultInfo!.path;

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    expect(within(nav).queryByRole('button', { name: /^weather & seasons$/i })).not.toBeInTheDocument();

    // Open a second independent Rust Vault process against the same vault.db
    // (simulating an external process such as lesson-vault-mcp).
    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });

      const theme = await externalClient.mutate({
        op: 'createTheme',
        input: { name: 'Weather & Seasons', icon: 'sun', color: 'amber' },
      });
      await externalClient.mutate({
        op: 'createLesson',
        input: { title: 'Raindrop Rhythm Circle', themeIds: [theme.id] },
      });
      await externalClient.mutate({
        op: 'createTextAsset',
        input: {
          title: 'Thunder Clap Warmup',
          notesMarkdown: 'Clap softly then louder as the storm builds.',
          themeIds: [theme.id],
          tagNames: ['music'],
          lessonId: null,
          groupId: null,
        },
      });
    } finally {
      await externalClient.close();
    }

    // Emit vault-changed without focusing the window -> Cubby refreshes snapshot live
    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(within(nav).getByRole('button', { name: /^weather & seasons$/i })).toBeInTheDocument();
      expect(screen.getByText('Raindrop Rhythm Circle')).toBeInTheDocument();
    });

    // Switch to Assets tab and verify the externally created Asset is also live in the refreshed snapshot
    await user.click(screen.getByRole('tab', { name: /assets/i }));
    await waitFor(() => {
      expect(screen.getByText('Thunder Clap Warmup')).toBeInTheDocument();
    });
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('ignores vault-changed events safely while on Vault Picker and refreshes once a Vault is active', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { createVault: false });

    // Vault Picker is visible; firing vault-changed is a safe no-op
    expect(await screen.findByRole('button', { name: /create new vault/i })).toBeInTheDocument();
    ctx.shell.emitVaultChanged();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();

    // Create a Vault, commit an external theme write, and emit vault-changed
    const newVaultPath = path.join(ctx.paths.vaultsDir, 'FreshDbSyncVault');
    ctx.shell.queueFolderResponse(newVaultPath);
    await user.click(screen.getByRole('button', { name: /create new vault/i }));

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });

    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: newVaultPath });
      await externalClient.mutate({
        op: 'createTheme',
        input: { name: 'Autumn Harvest', icon: 'leaf', color: 'emerald' },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(within(nav).getByRole('button', { name: /^autumn harvest$/i })).toBeInTheDocument();
    });
  });
});
