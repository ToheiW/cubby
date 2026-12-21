import fs from 'node:fs';
import path from 'node:path';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import { createTestVault, renderApp, renderLibraryApp } from '../../test/testVaultHarness';

describe('Inbox in-app intake and macOS Dock drops (real Rust stdio bridge)', () => {
  it('supports Add Files… and window drag-and-drop on Inbox with collision suffixing and folder trash', async () => {
    const ctx = await renderLibraryApp(App, {
      seed: {
        themes: [{ key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' }],
      },
    });

    await screen.findByRole('heading', { name: 'All' });

    // Open Inbox view
    await fireEvent.click(screen.getByRole('button', { name: /^Inbox/i }));
    await screen.findByText('Your Inbox is empty');

    // 1. Add Files… in Inbox top bar
    const firstFile = await ctx.createFixtureFile('worksheet.pdf', {
      content: '%PDF-1.4 worksheet-1',
    });
    ctx.shell.queueFileResponse([firstFile]);

    await fireEvent.click(screen.getByRole('button', { name: /Add Files/i }));

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
      expect(screen.getByTestId('inbox-queue')).toHaveTextContent('worksheet.pdf');
    });

    // Optional "Move originals to Trash?" toast works and preserves Inbox copy
    const trashBtn = await screen.findByRole('button', { name: /Move originals to Trash\?/i });
    await fireEvent.click(trashBtn);
    await waitFor(() => {
      expect(
        screen.queryByRole('button', { name: /Move originals to Trash\?/i })
      ).not.toBeInTheDocument();
    });
    expect(fs.existsSync(firstFile)).toBe(false);
    expect(fs.existsSync(path.join(ctx.vaultInfo!.path, 'inbox', 'worksheet.pdf'))).toBe(true);

    // 2. Window drag-and-drop of a colliding file + nested folder onto Inbox
    const collidingFile = await ctx.createFixtureFile('worksheet.pdf', {
      content: '%PDF-1.4 worksheet-2',
    });
    const externalFolder = path.join(ctx.paths.fixturesDir, 'Teachers');
    fs.mkdirSync(path.join(externalFolder, 'Winter', 'Crafts'), { recursive: true });
    fs.writeFileSync(path.join(externalFolder, 'Winter', 'Crafts', 'snowflake.png'), 'png-snow');
    fs.writeFileSync(path.join(externalFolder, '.DS_Store'), 'ignored-junk');

    ctx.shell.emitFileDrop({ type: 'enter', paths: [collidingFile, externalFolder] });
    const overlay = await screen.findByTestId('file-drop-overlay');
    expect(overlay).toHaveAttribute('data-mode', 'copy');
    expect(overlay).toHaveTextContent(/Drop to copy into Inbox/i);

    ctx.shell.emitFileDrop({ type: 'drop', paths: [collidingFile, externalFolder] });

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('3');
      const queue = screen.getByTestId('inbox-queue');
      expect(queue).toHaveTextContent('worksheet.pdf');
      expect(queue).toHaveTextContent('worksheet-2.pdf');
      expect(queue).toHaveTextContent('snowflake.png');
    });

    // Trash verified loose file + top-level dropped folder via the toast
    const trashFolderBtn = await screen.findByRole('button', {
      name: /Move originals to Trash\?/i,
    });
    await fireEvent.click(trashFolderBtn);

    await waitFor(() => {
      expect(
        screen.queryByRole('button', { name: /Move originals to Trash\?/i })
      ).not.toBeInTheDocument();
    });
    expect(fs.existsSync(collidingFile)).toBe(false);
    expect(fs.existsSync(externalFolder)).toBe(false);
    const batches = await ctx.trashedBatches();
    expect(batches).toHaveLength(2);
    expect(batches[1]).toHaveLength(2);
    expect(
      fs.existsSync(
        path.join(ctx.vaultInfo!.path, 'inbox', 'Teachers', 'Winter', 'Crafts', 'snowflake.png')
      )
    ).toBe(true);
  });

  it('handles warm Dock drops without interrupting active work and shows View Inbox + Trash toasts', async () => {
    const ctx = await renderLibraryApp(App, {
      seed: {
        lessons: [{ key: 'l1', title: 'Rainstorm Song' }],
      },
    });

    // Open the Lesson so the user is actively editing
    await fireEvent.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await screen.findByText('Rainstorm Song');
    await fireEvent.click(screen.getByText('Rainstorm Song'));
    await screen.findByDisplayValue('Rainstorm Song');

    const droppedFile = await ctx.createFixtureFile('flashcards.pdf', {
      content: '%PDF-1.4 flashcards',
    });
    ctx.shell.emitDockFilesDropped({ paths: [droppedFile], coldLaunch: false });

    // Badge updates, user stays on Lesson, and BOTH toasts appear
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });
    expect(screen.getByDisplayValue('Rainstorm Song')).toBeInTheDocument();

    const warmToast = await screen.findByTestId('warm-dock-inbox-toast');
    expect(warmToast).toHaveTextContent(/Added 1 file to Inbox/i);
    expect(screen.getByRole('button', { name: /Move originals to Trash\?/i })).toBeInTheDocument();

    // Clicking "View Inbox" navigates directly to Inbox
    await fireEvent.click(within(warmToast).getByRole('button', { name: 'View Inbox' }));
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Inbox' })).toBeInTheDocument();
      expect(screen.getByTestId('inbox-queue')).toHaveTextContent('flashcards.pdf');
    });
  });

  it('handles cold-launch Dock drops by auto-opening last Vault straight into Inbox', async () => {
    const ctx = await createTestVault();

    const coldFile = await ctx.createFixtureFile('cold-sheet.pdf', {
      content: '%PDF-1.4 cold',
    });
    ctx.shell.queuePendingDockDrops(coldFile);

    render(App, {
      props: {
        vault: ctx.vault,
        shell: ctx.shell,
        pdf: ctx.pdf,
      },
    });

    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Inbox' })).toBeInTheDocument();
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
      expect(screen.getByTestId('inbox-queue')).toHaveTextContent('cold-sheet.pdf');
    });
    expect(screen.getByRole('button', { name: /Move originals to Trash\?/i })).toBeInTheDocument();
    expect(screen.queryByTestId('warm-dock-inbox-toast')).not.toBeInTheDocument();
  });

  it('queues Dock drops on Vault Picker with a notice banner and ingests them once a Vault is created', async () => {
    const ctx = await renderApp(App, {
      createVault: false,
    });

    await screen.findByRole('button', { name: /Create New Vault/i });

    const droppedOne = await ctx.createFixtureFile('queued-1.pdf', { content: '%PDF-1.4 q1' });
    const droppedTwo = await ctx.createFixtureFile('queued-2.png', { content: 'png-q2' });

    ctx.shell.emitDockFilesDropped({ paths: [droppedOne, droppedTwo], coldLaunch: false });

    const banner = await screen.findByTestId('pending-dock-drops-banner');
    expect(banner).toHaveTextContent('2 items waiting for Inbox…');

    const newVaultDir = path.join(ctx.paths.vaultsDir, 'FreshDockVault');
    ctx.shell.queueFolderResponse(newVaultDir);

    await fireEvent.click(screen.getByRole('button', { name: /Create New Vault/i }));

    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Inbox' })).toBeInTheDocument();
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
      const queue = screen.getByTestId('inbox-queue');
      expect(queue).toHaveTextContent('queued-1.pdf');
      expect(queue).toHaveTextContent('queued-2.png');
    });
    expect(screen.getByRole('button', { name: /Move originals to Trash\?/i })).toBeInTheDocument();
  });

  it('preserves cold-launch Dock drops on Vault Picker and ingests them once a Vault is created', async () => {
    const ctx = await createTestVault({ createVault: false });

    const coldOne = await ctx.createFixtureFile('cold-picker-1.pdf', { content: '%PDF-1.4 cp1' });
    const coldTwo = await ctx.createFixtureFile('cold-picker-2.png', { content: 'png-cp2' });
    ctx.shell.queuePendingDockDrops(coldOne, coldTwo);

    render(App, {
      props: {
        vault: ctx.vault,
        shell: ctx.shell,
        pdf: ctx.pdf,
      },
    });

    await screen.findByRole('button', { name: /Create New Vault/i });

    const banner = await screen.findByTestId('pending-dock-drops-banner');
    expect(banner).toHaveTextContent('2 items waiting for Inbox…');

    const newVaultDir = path.join(ctx.paths.vaultsDir, 'ColdPickerVault');
    ctx.shell.queueFolderResponse(newVaultDir);

    await fireEvent.click(screen.getByRole('button', { name: /Create New Vault/i }));

    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Inbox' })).toBeInTheDocument();
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
      const queue = screen.getByTestId('inbox-queue');
      expect(queue).toHaveTextContent('cold-picker-1.pdf');
      expect(queue).toHaveTextContent('cold-picker-2.png');
    });
    expect(fs.existsSync(path.join(newVaultDir, 'inbox', 'cold-picker-1.pdf'))).toBe(true);
    expect(fs.existsSync(path.join(newVaultDir, 'inbox', 'cold-picker-2.png'))).toBe(true);
    expect(screen.getByRole('button', { name: /Move originals to Trash\?/i })).toBeInTheDocument();
  });
});
