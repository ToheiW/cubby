import fs from 'node:fs';
import path from 'node:path';
import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { openLibraryAll, renderApp } from './test/testVaultHarness';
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
    const unassignedIdx = navButtons.findIndex((b) => /no theme/i.test(b.textContent ?? ''));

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
    await openLibraryAll();
    await user.click(screen.getByRole('tab', { name: /^assets$/i }));
    expect(screen.queryByText(/leaf-guide/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/acorn/i)).not.toBeInTheDocument();

    await user.click(within(nav).getByRole('button', { name: /no theme/i }));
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

    // File-type Type dropdown on Row 2 filters the queue
    const inboxKindTrigger = screen.getByRole('button', { name: /filter inbox by file type/i });
    expect(inboxKindTrigger).toHaveTextContent('Type');
    await user.click(inboxKindTrigger);
    await user.click(
      within(screen.getByRole('menu', { name: /filter inbox by file type/i })).getByRole(
        'menuitemradio',
        { name: /^office$/i }
      )
    );
    expect(inboxKindTrigger).toHaveTextContent('Office');
    expect(within(queue).getByText('slides.pptx')).toBeInTheDocument();
    expect(within(queue).queryByText('worksheet.pdf')).not.toBeInTheDocument();

    // Search by subfolder path + clear-filters empty state
    await user.click(inboxKindTrigger);
    await user.click(
      within(screen.getByRole('menu', { name: /filter inbox by file type/i })).getByRole(
        'menuitemradio',
        { name: /^all$/i }
      )
    );
    expect(inboxKindTrigger).toHaveTextContent('Type');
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

  it('files single items with Theme/Tag chips, inline Tag, title/notes, Lesson link, Cmd+Enter, auto-advance, and prunes empty subfolders', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'SingleFilingVault',
      seed: {
        themes: [
          { key: 'autumn', name: 'Autumn', icon: 'leaf', color: 'amber' },
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
        ],
        lessons: [{ key: 'leaves', title: 'Falling Leaves', themeKeys: ['autumn'], tags: ['Craft'] }],
      },
    });
    const vaultRoot = ctx.vaultInfo!.path;

    writeInboxFile(vaultRoot, 'Teachers/Autumn/Crafts/leaf-cutout.pdf', '%PDF-1.4 cutout');
    writeInboxFile(vaultRoot, 'Teachers/Winter/snow-song.mp3', 'mp3-bytes');

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });

    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const triage = await screen.findByTestId('inbox-triage-panel');
    const fileBtn = within(triage).getByRole('button', { name: /file & next/i });
    expect(fileBtn).toBeDisabled();

    // Title defaults to filename stem
    const titleInput = within(triage).getByRole('textbox', { name: /asset title/i });
    expect(titleInput).toHaveValue('leaf-cutout');

    // Edit title & notes, select Theme, existing Tag, inline new Tag, and Lesson
    await user.clear(titleInput);
    await user.type(titleInput, 'Autumn Leaf Cutout');
    await user.type(
      within(triage).getByRole('textbox', { name: /asset notes/i }),
      'Use orange paper'
    );
    await user.click(within(triage).getByRole('button', { name: /^autumn$/i }));
    await user.click(within(triage).getByRole('button', { name: /^craft$/i }));

    const newTagInput = within(triage).getByRole('textbox', { name: /new tag name/i });
    await user.type(newTagInput, 'Printable{Enter}');
    expect(within(triage).getByRole('button', { name: /^printable$/i })).toHaveAttribute(
      'aria-pressed',
      'true'
    );

    const lessonSelect = within(triage).getByRole('combobox', { name: /link to lesson/i });
    await waitFor(() => {
      expect(within(lessonSelect).getByRole('option', { name: 'Falling Leaves' })).toBeInTheDocument();
    });
    await user.selectOptions(lessonSelect, ctx.lessons.leaves.id);

    expect(fileBtn).toBeEnabled();
    await user.click(fileBtn);

    // Advances to next item, badge decrements to 1, and empty nested Autumn subfolder is pruned
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });
    expect(
      within(screen.getByTestId('inbox-preview-pane')).getByRole('heading', {
        name: 'snow-song.mp3',
      })
    ).toBeInTheDocument();
    expect(fs.existsSync(path.join(vaultRoot, 'inbox', 'Teachers', 'Autumn'))).toBe(false);
    expect(fs.existsSync(path.join(vaultRoot, 'inbox'))).toBe(true);

    // Second item: file via Cmd+Enter shortcut
    await user.click(within(triage).getByRole('button', { name: /^winter$/i }));
    fireEvent.keyDown(window, { key: 'Enter', metaKey: true });

    await waitFor(() => {
      expect(screen.queryByTestId('inbox-count-badge')).not.toBeInTheDocument();
    });
    expect(screen.getByText(/your inbox is empty/i)).toBeInTheDocument();
    expect(fs.existsSync(path.join(vaultRoot, 'inbox', 'Teachers'))).toBe(false);
    expect(fs.existsSync(path.join(vaultRoot, 'inbox'))).toBe(true);

    // Verify organized Assets contain the filed items with metadata and files inside assets/
    await user.click(within(nav).getByRole('button', { name: /^autumn$/i }));
    await user.click(screen.getByRole('tab', { name: /^assets$/i }));
    expect(await screen.findByText('Autumn Leaf Cutout')).toBeInTheDocument();

    const autumnSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'theme', themeId: ctx.themes.autumn.id } },
    });
    expect(autumnSnap.assets).toHaveLength(1);
    expect(autumnSnap.assets[0].notesMarkdown).toBe('Use orange paper');
    expect(autumnSnap.assets[0].lessonIds).toEqual([ctx.lessons.leaves.id]);
    expect(autumnSnap.assets[0].tags.map((t) => t.name)).toEqual(['Craft', 'Printable']);
    expect(fs.existsSync(path.join(vaultRoot, autumnSnap.assets[0].relativePath!))).toBe(true);
  });

  it('supports ADR-0006 Asset Group filing (existing & new), sticky Keep selection for next toggle with Vault switch reset, Move to Unassigned, and Trash', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'StickyAndGroupVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'spring', name: 'Spring', icon: 'leaf', color: 'emerald' },
        ],
        textAssets: [
          {
            key: 'seedNote',
            title: 'Existing Group Note',
            themeKeys: ['christmas'],
            tagNames: ['Craft'],
          },
        ],
      },
    });
    const existingGroup = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Christmas Craft Pack',
        assetIds: [ctx.assets.seedNote.id],
        themeIds: [ctx.themes.christmas.id],
        tagNames: ['Craft'],
      },
    });
    const vaultRoot = ctx.vaultInfo!.path;

    writeInboxFile(vaultRoot, '01-sticky-a.pdf', '%PDF-1.4 a');
    writeInboxFile(vaultRoot, '02-sticky-b.pdf', '%PDF-1.4 b');
    writeInboxFile(vaultRoot, '03-existing-group.png', 'png-existing');
    writeInboxFile(vaultRoot, '04-new-group.png', 'png-new');
    writeInboxFile(vaultRoot, '05-unassigned.txt', 'plain text');
    writeInboxFile(vaultRoot, 'TrashFolder/06-trash.pdf', '%PDF-1.4 trash');

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('6');
    });

    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const triage = await screen.findByTestId('inbox-triage-panel');
    const stickyCheckbox = within(triage).getByRole('checkbox', {
      name: /keep selection for next/i,
    });
    expect(stickyCheckbox).not.toBeChecked();

    // 1. Enable "Keep selection for next" and file 01-sticky-a.pdf with Christmas + Craft
    await user.click(stickyCheckbox);
    expect(stickyCheckbox).toBeChecked();
    await user.click(within(triage).getByRole('button', { name: /^christmas$/i }));
    await user.click(within(triage).getByRole('button', { name: /^craft$/i }));
    await user.type(within(triage).getByRole('textbox', { name: /asset notes/i }), 'Item 1 note');
    await user.click(within(triage).getByRole('button', { name: /file & next/i }));

    // 2. Next item (02-sticky-b.pdf) preserves Christmas + Craft but resets title & notes
    await waitFor(() => {
      expect(
        within(screen.getByTestId('inbox-preview-pane')).getByRole('heading', {
          name: '02-sticky-b.pdf',
        })
      ).toBeInTheDocument();
    });
    expect(within(triage).getByRole('textbox', { name: /asset title/i })).toHaveValue('02-sticky-b');
    expect(within(triage).getByRole('textbox', { name: /asset notes/i })).toHaveValue('');
    expect(within(triage).getByRole('button', { name: /^christmas$/i })).toHaveAttribute(
      'aria-pressed',
      'true'
    );
    expect(within(triage).getByRole('button', { name: /^craft$/i })).toHaveAttribute(
      'aria-pressed',
      'true'
    );

    // Disable sticky toggle -> next advance clears selections
    await user.click(stickyCheckbox);
    await user.click(within(triage).getByRole('button', { name: /file & next/i }));

    // 3. 03-existing-group.png: selections cleared; add to existing Asset Group (ADR-0006)
    await waitFor(() => {
      expect(
        within(screen.getByTestId('inbox-preview-pane')).getByRole('heading', {
          name: '03-existing-group.png',
        })
      ).toBeInTheDocument();
    });
    expect(within(triage).getByRole('button', { name: /^christmas$/i })).toHaveAttribute(
      'aria-pressed',
      'false'
    );
    const groupSelect = within(triage).getByRole('combobox', { name: /asset group/i });
    await waitFor(() => {
      expect(
        within(groupSelect).getByRole('option', { name: 'Christmas Craft Pack' })
      ).toBeInTheDocument();
    });
    await user.selectOptions(groupSelect, existingGroup.id);
    expect(within(triage).getByRole('button', { name: /^christmas$/i })).toBeDisabled();
    await user.click(within(triage).getByRole('button', { name: /file & next/i }));

    // 4. 04-new-group.png: create new Asset Group with Spring theme
    await waitFor(() => {
      expect(
        within(screen.getByTestId('inbox-preview-pane')).getByRole('heading', {
          name: '04-new-group.png',
        })
      ).toBeInTheDocument();
    });
    await user.click(within(triage).getByRole('button', { name: /^spring$/i }));
    await user.selectOptions(groupSelect, '__new__');
    await user.type(
      within(triage).getByRole('textbox', { name: /new asset group title/i }),
      'Spring Flashcards'
    );
    await user.click(within(triage).getByRole('button', { name: /file & next/i }));

    // 5. 05-unassigned.txt: Move to Unassigned
    await waitFor(() => {
      expect(
        within(screen.getByTestId('inbox-preview-pane')).getByRole('heading', {
          name: '05-unassigned.txt',
        })
      ).toBeInTheDocument();
    });
    await user.click(within(triage).getByRole('button', { name: /move to unassigned/i }));

    // 6. TrashFolder/06-trash.pdf: Trash via FakeTrashAdapter + prune TrashFolder
    await waitFor(() => {
      expect(
        within(screen.getByTestId('inbox-preview-pane')).getByRole('heading', {
          name: '06-trash.pdf',
        })
      ).toBeInTheDocument();
    });
    // Turn sticky back ON right before switching Vaults later to verify Vault switch resets it
    await user.click(stickyCheckbox);
    expect(stickyCheckbox).toBeChecked();

    await user.click(within(triage).getByRole('button', { name: /^trash$/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('inbox-count-badge')).not.toBeInTheDocument();
    });
    const trashed = await ctx.trashedPaths();
    expect(trashed).toHaveLength(1);
    expect(trashed[0]).toContain('06-trash.pdf');
    expect(fs.existsSync(path.join(vaultRoot, 'inbox', 'TrashFolder'))).toBe(false);
    expect(fs.existsSync(path.join(vaultRoot, 'inbox'))).toBe(true);

    // Verify ADR-0006 group ownership and Unassigned asset
    const groups = await ctx.vault.query({ op: 'listAssetGroups', input: {} });
    const existingReloaded = groups.find((g) => g.id === existingGroup.id)!;
    expect(existingReloaded.assets).toHaveLength(2);
    const createdGroup = groups.find((g) => g.title === 'Spring Flashcards')!;
    expect(createdGroup.themeIds).toEqual([ctx.themes.spring.id]);
    expect(createdGroup.assets).toHaveLength(1);
    expect(createdGroup.assets[0].themeIds).toEqual([]);

    const unassignedSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'unassigned' } },
    });
    expect(unassignedSnap.assets.map((a) => a.title)).toEqual(['05-unassigned']);

    // Verify switching Vaults resets sticky state
    const vaultTwoPath = path.join(ctx.paths.vaultsDir, 'VaultTwoStickyReset');
    ctx.shell.queueFolderResponse(vaultTwoPath);
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(screen.getByRole('menuitem', { name: /create new vault/i }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: /switch vault/i })).toHaveTextContent(
        'VaultTwoStickyReset'
      );
    });
    writeInboxFile(vaultTwoPath, 'fresh.pdf', '%PDF-1.4 fresh');
    await user.click(
      within(screen.getByRole('navigation', { name: /vault navigation/i })).getByRole('button', {
        name: /inbox/i,
      })
    );
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });
    const newVaultTriage = await screen.findByTestId('inbox-triage-panel');
    expect(
      within(newVaultTriage).getByRole('checkbox', { name: /keep selection for next/i })
    ).not.toBeChecked();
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

  it('navigates multi-page PDF previews with ArrowRight and ArrowLeft and ignores arrow keys while typing in inputs', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'PdfArrowNavVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    writeInboxFile(vaultRoot, 'story-book.pdf', '%PDF-1.4 storybook');
    ctx.pdf.setPageCount(3);

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const preview = await screen.findByTestId('inbox-preview-pane');
    await waitFor(() => {
      expect(within(preview).getByText(/page 1 of 3/i)).toBeInTheDocument();
    });

    // ArrowRight advances pages and clamps at last page
    await fireEvent.keyDown(window, { key: 'ArrowRight' });
    await waitFor(() => {
      expect(within(preview).getByText(/page 2 of 3/i)).toBeInTheDocument();
    });

    await fireEvent.keyDown(window, { key: 'ArrowRight' });
    await waitFor(() => {
      expect(within(preview).getByText(/page 3 of 3/i)).toBeInTheDocument();
    });

    await fireEvent.keyDown(window, { key: 'ArrowRight' });
    expect(within(preview).getByText(/page 3 of 3/i)).toBeInTheDocument();

    // ArrowLeft steps back
    await fireEvent.keyDown(window, { key: 'ArrowLeft' });
    await waitFor(() => {
      expect(within(preview).getByText(/page 2 of 3/i)).toBeInTheDocument();
    });

    // Typing in an input (e.g. Asset title) must NOT trigger PDF page navigation
    const triage = screen.getByTestId('inbox-triage-panel');
    const titleInput = within(triage).getByRole('textbox', { name: /asset title/i });
    titleInput.focus();
    await fireEvent.keyDown(titleInput, { key: 'ArrowLeft' });
    await fireEvent.keyDown(titleInput, { key: 'ArrowRight' });
    expect(within(preview).getByText(/page 2 of 3/i)).toBeInTheDocument();

    // Snapshot refreshes (e.g. creating a new Tag while triaging) must NOT reset currentPage or reload the same PDF
    const pageCountCallsBeforeRefresh = ctx.pdf.getPageCount.mock.calls.length;
    const renderCallsBeforeRefresh = ctx.pdf.renderPageToCanvas.mock.calls.length;
    expect(pageCountCallsBeforeRefresh).toBe(1);

    const newTagInput = within(triage).getByPlaceholderText(/new tag/i);
    await user.type(newTagInput, 'Banner{Enter}');
    await waitFor(() => {
      expect(within(triage).getByRole('button', { name: /^banner$/i })).toBeInTheDocument();
    });
    expect(within(preview).getByText(/page 2 of 3/i)).toBeInTheDocument();
    expect(ctx.pdf.getPageCount).toHaveBeenCalledTimes(pageCountCallsBeforeRefresh);
    expect(ctx.pdf.renderPageToCanvas).toHaveBeenCalledTimes(renderCallsBeforeRefresh);
  });
});
