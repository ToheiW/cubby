import fs from 'node:fs';
import path from 'node:path';
import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { renderApp } from './test/testVaultHarness';

function writeInboxFile(vaultRoot: string, relativePath: string, content: string | Uint8Array): void {
  const fullPath = path.join(vaultRoot, 'inbox', ...relativePath.split('/'));
  fs.mkdirSync(path.dirname(fullPath), { recursive: true });
  fs.writeFileSync(fullPath, content);
}

describe('Vault Inbox — Office Quick Look previews & native Quick Look panel', () => {
  it('renders high-res Office previews, opens Quick Look on preview click, falls back cleanly on unavailable/corrupt Office files without blocking actions, and exposes Quick Look across all file kinds', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'InboxOfficePreviewVault',
      shellOptions: {
        inboxOfficeThumbnailResolver: async (relativePath, bucket) => {
          if (relativePath.includes('locked')) {
            return null;
          }
          if (relativePath.includes('corrupt')) {
            throw new Error('Quick Look unavailable');
          }
          return `asset://localhost/cache/inbox__${encodeURIComponent(relativePath)}__${bucket}.png`;
        },
      },
      pdfOptions: {
        pageCount: 2,
      },
    });

    const vaultRoot = ctx.vaultInfo!.path;
    writeInboxFile(vaultRoot, '01-deck.pptx', 'fake-pptx');
    writeInboxFile(vaultRoot, '02-locked.docx', 'fake-locked-docx');
    writeInboxFile(vaultRoot, '03-corrupt.xlsx', 'fake-corrupt-xlsx');
    writeInboxFile(vaultRoot, '04-cards.pdf', '%PDF-1.4 cards');
    writeInboxFile(vaultRoot, '05-sun.png', 'fake-png');
    writeInboxFile(vaultRoot, '06-song.mp3', 'fake-mp3');
    writeInboxFile(vaultRoot, '07-roster.csv', 'a,b\n1,2\n');
    writeInboxFile(vaultRoot, '08-notes.rtf', '{\\rtf1 hello}');

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('8');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const queue = await screen.findByTestId('inbox-queue');
    const preview = await screen.findByTestId('inbox-preview-pane');

    // 1. Office PowerPoint with available preview: requests 'inspector' bucket, renders <img>, clicking opens Quick Look
    const pptxImg = await within(preview).findByRole('img', { name: '01-deck.pptx' });
    expect(pptxImg.getAttribute('src')).toContain('inspector');
    expect(within(preview).getByText(/click or press space for quick look/i)).toBeInTheDocument();
    expect(ctx.shell.getInboxOfficeThumbnailCalls()).toContainEqual({
      relativePath: '01-deck.pptx',
      bucket: 'inspector',
    });

    await user.click(pptxImg);
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([
      { relativePath: '01-deck.pptx', mode: 'open' },
    ]);

    // Header Quick Look button also works
    await user.click(within(preview).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([
      { relativePath: '01-deck.pptx', mode: 'open' },
      { relativePath: '01-deck.pptx', mode: 'open' },
    ]);

    // 2. Unavailable Word document (null thumbnail) -> Word badge card fallback; Open/Reveal/Quick Look remain enabled
    ctx.shell.clearRecordedActions();
    await user.click(within(queue).getByRole('button', { name: /02-locked\.docx/i }));
    await waitFor(() => {
      expect(preview.querySelector('[data-office-format="word"]')).not.toBeNull();
    });
    expect(within(preview).queryByRole('img', { name: '02-locked.docx' })).not.toBeInTheDocument();

    await user.click(within(preview).getByRole('button', { name: /^quick look$/i }));
    await user.click(within(preview).getByRole('button', { name: /open in default app/i }));
    await user.click(within(preview).getByRole('button', { name: /reveal in finder/i }));
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([
      { relativePath: '02-locked.docx', mode: 'sync' },
      { relativePath: '02-locked.docx', mode: 'open' },
    ]);
    expect(ctx.shell.getOpenedInboxPaths()).toEqual(['02-locked.docx']);
    expect(ctx.shell.getRevealedInboxPaths()).toEqual(['02-locked.docx']);

    // 3. Corrupt Excel document (rejected thumbnail) -> Excel badge card fallback; Quick Look still works
    ctx.shell.clearRecordedActions();
    await user.click(within(queue).getByRole('button', { name: /03-corrupt\.xlsx/i }));
    await waitFor(() => {
      expect(preview.querySelector('[data-office-format="excel"]')).not.toBeNull();
    });
    await user.click(within(preview).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([
      { relativePath: '03-corrupt.xlsx', mode: 'sync' },
      { relativePath: '03-corrupt.xlsx', mode: 'open' },
    ]);

    // 4. PDF, image, audio, and Other (.csv, .rtf) all expose Quick Look button in header
    for (const filename of [
      '04-cards.pdf',
      '05-sun.png',
      '06-song.mp3',
      '07-roster.csv',
      '08-notes.rtf',
    ]) {
      ctx.shell.clearRecordedActions();
      await user.click(within(queue).getByRole('button', { name: new RegExp(filename.replace('.', '\\.'), 'i') }));
      await waitFor(() => {
        expect(within(preview).getByRole('heading', { name: filename })).toBeInTheDocument();
      });
      await user.click(within(preview).getByRole('button', { name: /^quick look$/i }));
      expect(ctx.shell.getInboxQuickLookCalls()).toEqual([
        { relativePath: filename, mode: 'sync' },
        { relativePath: filename, mode: 'open' },
      ]);
    }
  });

  it('triggers Quick Look toggle on Space outside interactive controls while strictly ignoring Space in search box, buttons, and open dialogs', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'InboxSpaceGuardsVault',
    });
    const vaultRoot = ctx.vaultInfo!.path;
    writeInboxFile(vaultRoot, 'lesson.docx', 'fake-docx');
    writeInboxFile(vaultRoot, 'cards.pdf', '%PDF-1.4');

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));
    const preview = await screen.findByTestId('inbox-preview-pane');

    // Space when focused on Inbox search input types a space and never triggers Quick Look
    const searchBox = screen.getByRole('searchbox', { name: /search inbox/i });
    await user.click(searchBox);
    await user.type(searchBox, ' ');
    expect(searchBox).toHaveValue(' ');
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([]);
    await user.clear(searchBox);

    // Space when focused on a button never triggers Quick Look
    const revealBtn = within(preview).getByRole('button', { name: /reveal in finder/i });
    revealBtn.focus();
    fireEvent.keyDown(revealBtn, { key: ' ' });
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([]);

    // Space when focus is on a non-interactive area (e.g. inbox queue container) toggles Quick Look
    const queue = screen.getByTestId('inbox-queue');
    queue.focus();
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([
      { relativePath: 'cards.pdf', mode: 'toggle' },
    ]);

    // Space while a modal dialog is open (e.g., Create Theme modal) never triggers Quick Look
    ctx.shell.clearRecordedActions();
    await user.click(screen.getByRole('button', { name: /new theme/i }));
    expect(await screen.findByRole('dialog')).toBeInTheDocument();
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([]);
  });

  it('synchronizes Quick Look when switching Inbox items and closes it when leaving Inbox, emptying Inbox, or switching Vaults', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'InboxSyncCloseVault',
    });
    const vaultRoot = ctx.vaultInfo!.path;
    writeInboxFile(vaultRoot, '01-first.docx', 'fake-docx');
    writeInboxFile(vaultRoot, '02-second.pdf', '%PDF-1.4');

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));
    const queue = await screen.findByTestId('inbox-queue');
    const preview = await screen.findByTestId('inbox-preview-pane');

    // Open Quick Look on first item
    await user.click(within(preview).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getInboxQuickLookCalls()).toEqual([
      { relativePath: '01-first.docx', mode: 'open' },
    ]);

    // Switch to second item -> synchronizes Quick Look with mode: 'sync'
    await user.click(within(queue).getByRole('button', { name: /02-second\.pdf/i }));
    await waitFor(() => {
      expect(ctx.shell.getInboxQuickLookCalls()).toEqual([
        { relativePath: '01-first.docx', mode: 'open' },
        { relativePath: '02-second.pdf', mode: 'sync' },
      ]);
    });

    // Leaving Inbox closes Quick Look automatically
    ctx.shell.clearRecordedActions();
    await user.click(within(nav).getByRole('button', { name: /^all$/i }));
    await waitFor(() => {
      expect(ctx.shell.getQuickLookCloseCount()).toBeGreaterThanOrEqual(1);
    });

    // Re-enter Inbox, open Quick Look, filter out all items -> closes Quick Look
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));
    const previewAgain = await screen.findByTestId('inbox-preview-pane');
    ctx.shell.clearRecordedActions();
    await user.click(within(previewAgain).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getInboxQuickLookCalls()).toHaveLength(1);

    const searchBox = screen.getByRole('searchbox', { name: /search inbox/i });
    await user.type(searchBox, 'does-not-match-anything');
    await waitFor(() => {
      expect(ctx.shell.getQuickLookCloseCount()).toBeGreaterThanOrEqual(1);
    });
    await user.clear(searchBox);

    // Re-open Quick Look, then switch Vaults -> closes Quick Look
    const previewBeforeSwitch = await screen.findByTestId('inbox-preview-pane');
    ctx.shell.clearRecordedActions();
    await user.click(within(previewBeforeSwitch).getByRole('button', { name: /^quick look$/i }));

    const vaultTwoPath = path.join(ctx.paths.vaultsDir, 'VaultTwo');
    ctx.shell.queueFolderResponse(vaultTwoPath);
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(screen.getByRole('menuitem', { name: /create new vault/i }));

    await waitFor(() => {
      expect(ctx.shell.getQuickLookCloseCount()).toBeGreaterThanOrEqual(1);
    });
  });

  it('refreshes cached Inbox Office preview cleanly after an external file edit and window focus return', async () => {
    const user = userEvent.setup();
    let version = 1;
    const ctx = await renderApp(App, {
      vaultName: 'InboxExternalEditVault',
      shellOptions: {
        inboxOfficeThumbnailResolver: async (relativePath, bucket) =>
          `asset://localhost/cache/inbox__${encodeURIComponent(relativePath)}__${bucket}__h${version}.png`,
      },
    });
    const vaultRoot = ctx.vaultInfo!.path;
    writeInboxFile(vaultRoot, 'Teachers/Winter/plan.docx', 'v1-content');

    const nowSpy = vi.spyOn(Date, 'now');
    nowSpy.mockReturnValue(10_000);
    try {
      fireEvent.focus(window);
      await waitFor(() => {
        expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
      });

      const nav = screen.getByRole('navigation', { name: /vault navigation/i });
      await user.click(within(nav).getByRole('button', { name: /inbox/i }));
      const preview = await screen.findByTestId('inbox-preview-pane');

      const img = await within(preview).findByRole('img', { name: 'plan.docx' });
      expect(img.getAttribute('src')).toContain('__h1.png');

      // Externally edit the Office file in vault/inbox/ and return window focus past cooldown
      writeInboxFile(vaultRoot, 'Teachers/Winter/plan.docx', 'v2-longer-edited-content');
      version = 2;
      nowSpy.mockReturnValue(15_000);
      fireEvent.focus(window);

      await waitFor(() => {
        const updatedImg = within(preview).getByRole('img', { name: 'plan.docx' });
        expect(updatedImg.getAttribute('src')).toContain('__h2.png');
        expect(updatedImg.getAttribute('src')).toContain('?v=');
      });
    } finally {
      nowSpy.mockRestore();
    }
  });

  it('offers Retry preview on transient Office thumbnail timeout and recovers without caching failure', async () => {
    const user = userEvent.setup();
    let shouldFail = true;
    let attempts = 0;
    const ctx = await renderApp(App, {
      vaultName: 'InboxRetryPreviewVault',
      shellOptions: {
        inboxOfficeThumbnailResolver: async (relativePath, bucket) => {
          attempts += 1;
          if (shouldFail) {
            throw new Error(`Quick Look thumbnail timed out for ${relativePath}`);
          }
          return `asset://localhost/cache/inbox__${encodeURIComponent(relativePath)}__${bucket}__ok.png`;
        },
      },
    });
    const vaultRoot = ctx.vaultInfo!.path;
    writeInboxFile(vaultRoot, 'Animals/Animal Sorting.docx', 'docx-bytes');

    ctx.shell.emitInboxChanged();
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));
    const preview = await screen.findByTestId('inbox-preview-pane');

    const retryBtn = await within(preview).findByRole('button', { name: /retry preview/i });
    const attemptsBeforeRetry = attempts;
    shouldFail = false;
    await user.click(retryBtn);

    const img = await within(preview).findByRole('img', { name: 'Animal Sorting.docx' });
    expect(img.getAttribute('src')).toContain('__ok.png');
    expect(attempts).toBe(attemptsBeforeRetry + 1);
  });
});
