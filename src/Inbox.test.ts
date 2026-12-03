import fs from 'node:fs';
import path from 'node:path';
import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { renderApp } from './test/testVaultHarness';
import App from './App.svelte';

function writeInboxFile(vaultRoot: string, relativePath: string, content: string | Uint8Array): void {
  const fullPath = path.join(vaultRoot, 'inbox', ...relativePath.split('/'));
  fs.mkdirSync(path.dirname(fullPath), { recursive: true });
  fs.writeFileSync(fullPath, content);
}

describe('Vault Inbox — sidebar badge, Split-Triage shell, previews & external refresh', () => {
  it('shows Inbox above All and Unassigned with a live count badge and keeps untriaged files out of organized views and modals', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'InboxIsolationVault',
      seed: {
        themes: [{ key: 'autumn', name: 'Autumn', icon: 'leaf', color: 'amber' }],
        lessons: [{ key: 'leaves', title: 'Falling Leaves', themeKeys: ['autumn'] }],
      },
    });

    const vaultRoot = ctx.vaultInfo!.path;
    expect(fs.existsSync(path.join(vaultRoot, 'inbox'))).toBe(true);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    const navButtons = within(nav).getAllByRole('button');
    const inboxIdx = navButtons.findIndex((b) => /inbox/i.test(b.textContent ?? ''));
    const allIdx = navButtons.findIndex((b) => /^all$/i.test((b.textContent ?? '').trim()));
    const unassignedIdx = navButtons.findIndex((b) => /unassigned/i.test(b.textContent ?? ''));

    expect(inboxIdx).toBeGreaterThanOrEqual(0);
    expect(inboxIdx).toBeLessThan(allIdx);
    expect(allIdx).toBeLessThan(unassignedIdx);

    // Badge hidden when count is 0
    expect(screen.queryByTestId('inbox-count-badge')).not.toBeInTheDocument();

    // Place real files in vault/inbox/ (including ignored hygiene files) and trigger focus refresh
    writeInboxFile(vaultRoot, 'leaf-guide.pdf', '%PDF-1.4 autumn leaf guide');
    writeInboxFile(vaultRoot, 'Teachers/Autumn/acorn.png', 'fake-png-bytes');
    writeInboxFile(vaultRoot, '.DS_Store', 'finder-junk');
    writeInboxFile(vaultRoot, '~$leaf-guide.docx', 'office-lock');
    writeInboxFile(vaultRoot, 'pending.pdf.crdownload', 'partial');

    fireEvent.focus(window);

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });

    // Switch to Assets tab under All, Unassigned, and Autumn Theme — untriaged files never appear
    await user.click(screen.getByRole('tab', { name: /^assets$/i }));
    expect(screen.queryByText(/leaf-guide/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/acorn/i)).not.toBeInTheDocument();

    await user.click(within(nav).getByRole('button', { name: /unassigned/i }));
    expect(screen.queryByText(/leaf-guide/i)).not.toBeInTheDocument();

    await user.click(within(nav).getByRole('button', { name: /^autumn$/i }));
    expect(screen.queryByText(/leaf-guide/i)).not.toBeInTheDocument();

    // Global search in All Assets never surfaces Inbox files
    await user.click(within(nav).getByRole('button', { name: /^all$/i }));
    const searchInput = screen.getByRole('searchbox', { name: /search assets/i });
    await user.type(searchInput, 'leaf-guide');
    await waitFor(() => {
      expect(screen.queryByText(/leaf-guide\.pdf/i)).not.toBeInTheDocument();
    });
    await user.clear(searchInput);

    // Link Existing Asset modal on a Lesson never surfaces Inbox files
    await user.click(screen.getByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Falling Leaves'));
    await user.click(await screen.findByRole('button', { name: /link existing/i }));
    const linkModal = await screen.findByRole('dialog');
    expect(within(linkModal).queryByText(/leaf-guide/i)).not.toBeInTheDocument();
    expect(within(linkModal).queryByText(/acorn/i)).not.toBeInTheDocument();
  });

  it('opens Split-Triage workspace with Inbox top bar, collapsible subfolder queue, keyboard nav, previews, and OS actions', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'SplitTriageVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    writeInboxFile(vaultRoot, 'root-song.mp3', 'fake-mp3-data');
    writeInboxFile(vaultRoot, 'Teachers/Winter/worksheet.pdf', '%PDF-1.4 worksheet');
    writeInboxFile(vaultRoot, 'Teachers/Winter/flashcard.png', 'fake-png-data');
    writeInboxFile(vaultRoot, 'Teachers/Winter/slides.pptx', 'fake-pptx-data');
    writeInboxFile(vaultRoot, 'Teachers/Notes/readme.txt', 'hello teacher');

    ctx.pdf.setPageCount(3);

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('5');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    // Lessons | Assets tab switcher is hidden in Inbox view
    expect(screen.queryByRole('tablist', { name: /vault view/i })).not.toBeInTheDocument();
    expect(screen.getByRole('heading', { name: /^inbox$/i })).toBeInTheDocument();

    // Open Folder in Finder button works
    await user.click(screen.getByRole('button', { name: /open folder in finder/i }));
    expect(ctx.shell.getOpenInboxFolderCount()).toBe(1);

    // Subfolder groups render and can collapse/expand
    const queue = screen.getByTestId('inbox-queue');
    expect(within(queue).getByText('root-song.mp3')).toBeInTheDocument();
    expect(within(queue).getByText('Teachers/Winter')).toBeInTheDocument();
    expect(within(queue).getByText('worksheet.pdf')).toBeInTheDocument();

    const winterToggle = within(queue).getByRole('button', { name: /teachers\/winter/i });
    await user.click(winterToggle);
    expect(within(queue).queryByText('worksheet.pdf')).not.toBeInTheDocument();
    await user.click(winterToggle);
    expect(within(queue).getByText('worksheet.pdf')).toBeInTheDocument();

    // First item (audio) is selected by default and renders inline audio player
    const preview = screen.getByTestId('inbox-preview-pane');
    expect(within(preview).getByRole('heading', { name: 'root-song.mp3' })).toBeInTheDocument();
    expect(preview.querySelector('audio')).toBeInTheDocument();

    // Keyboard navigation moves selection down through queue items
    await fireEvent.keyDown(queue, { key: 'ArrowDown' });
    await waitFor(() => {
      expect(within(preview).getByRole('heading', { name: 'readme.txt' })).toBeInTheDocument();
    });
    expect(within(preview).getByText('Teachers/Notes')).toBeInTheDocument();

    // Clicking the PDF item renders inline PDF preview with page controls and breadcrumb
    await user.click(within(queue).getByRole('button', { name: /worksheet\.pdf/i }));
    await waitFor(() => {
      expect(within(preview).getByText(/page 1 of 3/i)).toBeInTheDocument();
    });
    expect(within(preview).getByText('Teachers/Winter')).toBeInTheDocument();

    await user.click(within(preview).getByRole('button', { name: /next page/i }));
    await waitFor(() => {
      expect(within(preview).getByText(/page 2 of 3/i)).toBeInTheDocument();
    });

    // OS actions in preview pane invoke DesktopShellAdapter with relative path
    await user.click(within(preview).getByRole('button', { name: /open in default app/i }));
    await user.click(within(preview).getByRole('button', { name: /reveal in finder/i }));
    expect(ctx.shell.getOpenedInboxPaths()).toEqual(['Teachers/Winter/worksheet.pdf']);
    expect(ctx.shell.getRevealedInboxPaths()).toEqual(['Teachers/Winter/worksheet.pdf']);

    // Clicking image item renders inline <img>
    await user.click(within(queue).getByRole('button', { name: /flashcard\.png/i }));
    await waitFor(() => {
      const img = preview.querySelector('img');
      expect(img).toBeInTheDocument();
      expect(img?.getAttribute('src')).toContain(encodeURIComponent('flashcard.png'));
    });

    // File-type filter pills filter the queue
    const filterGroup = screen.getByRole('group', { name: /filter inbox by file type/i });
    await user.click(within(filterGroup).getByRole('button', { name: /^office$/i }));
    expect(within(queue).getByText('slides.pptx')).toBeInTheDocument();
    expect(within(queue).queryByText('worksheet.pdf')).not.toBeInTheDocument();

    // Search by subfolder path + clear-filters empty state
    await user.click(within(filterGroup).getByRole('button', { name: /^all$/i }));
    const inboxSearch = screen.getByRole('searchbox', { name: /search inbox/i });
    await user.type(inboxSearch, 'Teachers/Notes');
    expect(within(queue).getByText('readme.txt')).toBeInTheDocument();
    expect(within(queue).queryByText('root-song.mp3')).not.toBeInTheDocument();

    await user.clear(inboxSearch);
    await user.type(inboxSearch, 'nonexistent-file-xyz');
    expect(screen.getByText(/no inbox items match/i)).toBeInTheDocument();
    await user.click(
      within(screen.getByRole('main')).getByRole('button', { name: /clear filters/i })
    );
    expect(within(screen.getByTestId('inbox-queue')).getByText('root-song.mp3')).toBeInTheDocument();
  });

  it('shows a calm empty state with Open Folder in Finder and refreshes cleanly on external changes and Vault switch', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'VaultOne' });
    const vaultOneRoot = ctx.vaultInfo!.path;

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    // Calm empty state with Open Folder in Finder shortcut
    expect(screen.getByText(/your inbox is empty/i)).toBeInTheDocument();
    const emptyOpenButtons = screen.getAllByRole('button', { name: /open folder in finder/i });
    await user.click(emptyOpenButtons[emptyOpenButtons.length - 1]);
    expect(ctx.shell.getOpenInboxFolderCount()).toBe(1);

    // Externally add a file, regain focus -> appears cleanly
    writeInboxFile(vaultOneRoot, 'fresh-card.png', 'png-1');
    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });
    expect(screen.getByTestId('inbox-queue')).toHaveTextContent('fresh-card.png');

    // Externally rename & delete -> refreshes cleanly with zero error alerts
    fs.unlinkSync(path.join(vaultOneRoot, 'inbox', 'fresh-card.png'));
    writeInboxFile(vaultOneRoot, 'renamed-card.png', 'png-2');
    // Wait >1s cooldown or bypass by advancing date? Actually App.svelte has 1000ms cooldown;
    // let's advance Date.now() or check how focus cooldown works in App.svelte.
    // Let's switch Vaults to test Vault switch reset as well!
    const vaultTwoPath = path.join(ctx.paths.vaultsDir, 'VaultTwo');
    ctx.shell.queueFolderResponse(vaultTwoPath);
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(screen.getByRole('menuitem', { name: /create new vault/i }));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: /switch vault/i })).toHaveTextContent('VaultTwo');
    });
    expect(screen.queryByTestId('inbox-count-badge')).not.toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();

    // Switch back to VaultOne -> sees renamed-card.png with zero errors
    ctx.shell.queueFolderResponse(vaultOneRoot);
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(screen.getByRole('menuitem', { name: /open existing vault/i }));

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });
    const navAfterSwitch = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(navAfterSwitch).getByRole('button', { name: /inbox/i }));
    expect(await screen.findByTestId('inbox-queue')).toHaveTextContent('renamed-card.png');
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('updates badge, queue, and preview selection live via onInboxChanged without window focus', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'LiveWatcherVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    expect(screen.queryByTestId('inbox-count-badge')).not.toBeInTheDocument();

    // 1. Externally add three files and emit inbox-changed (no window focus)
    writeInboxFile(vaultRoot, 'alpha.pdf', '%PDF-1.4 alpha');
    writeInboxFile(vaultRoot, 'beta.png', 'png-beta');
    writeInboxFile(vaultRoot, 'gamma.mp3', 'mp3-gamma');
    ctx.shell.emitInboxChanged();

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('3');
    });

    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const queue = await screen.findByTestId('inbox-queue');
    const preview = screen.getByTestId('inbox-preview-pane');

    // Select the middle item (beta.png)
    await user.click(within(queue).getByRole('button', { name: /beta\.png/i }));
    await waitFor(() => {
      expect(within(preview).getByRole('heading', { name: 'beta.png' })).toBeInTheDocument();
    });

    // 2. Externally delete the currently previewed middle item -> advances to next item (gamma.mp3)
    fs.unlinkSync(path.join(vaultRoot, 'inbox', 'beta.png'));
    ctx.shell.emitInboxChanged();

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
      expect(within(preview).getByRole('heading', { name: 'gamma.mp3' })).toBeInTheDocument();
    });
    expect(within(queue).queryByText('beta.png')).not.toBeInTheDocument();

    // 3. Externally rename the currently previewed last item (gamma.mp3 -> zeta.mp3)
    fs.renameSync(
      path.join(vaultRoot, 'inbox', 'gamma.mp3'),
      path.join(vaultRoot, 'inbox', 'zeta.mp3')
    );
    ctx.shell.emitInboxChanged();

    await waitFor(() => {
      expect(within(queue).getByText('zeta.mp3')).toBeInTheDocument();
      expect(within(queue).queryByText('gamma.mp3')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');

    // 4. Externally remove all remaining items -> calm empty state and badge hidden
    fs.unlinkSync(path.join(vaultRoot, 'inbox', 'alpha.pdf'));
    fs.unlinkSync(path.join(vaultRoot, 'inbox', 'zeta.mp3'));
    ctx.shell.emitInboxChanged();

    await waitFor(() => {
      expect(screen.getByText(/your inbox is empty/i)).toBeInTheDocument();
    });
    expect(screen.queryByTestId('inbox-count-badge')).not.toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('ignores inbox-changed events safely while on Vault Picker and refreshes once a Vault is active', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { createVault: false });

    // Vault Picker is visible; firing inbox-changed is a safe no-op
    expect(await screen.findByRole('button', { name: /create new vault/i })).toBeInTheDocument();
    ctx.shell.emitInboxChanged();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();

    // Create a Vault, write a file into its inbox, and emit inbox-changed
    const newVaultPath = path.join(ctx.paths.vaultsDir, 'FreshLiveVault');
    ctx.shell.queueFolderResponse(newVaultPath);
    await user.click(screen.getByRole('button', { name: /create new vault/i }));

    await waitFor(() => {
      expect(screen.getByRole('navigation', { name: /vault navigation/i })).toBeInTheDocument();
    });

    writeInboxFile(newVaultPath, 'incoming.pdf', '%PDF-1.4 incoming');
    ctx.shell.emitInboxChanged();

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });
  });
});
