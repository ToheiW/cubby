import fs from 'node:fs';
import path from 'node:path';
import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderApp } from './test/testVaultHarness';

function writeInboxFile(vaultRoot: string, relativePath: string, content: string | Uint8Array): void {
  const fullPath = path.join(vaultRoot, 'inbox', ...relativePath.split('/'));
  fs.mkdirSync(path.dirname(fullPath), { recursive: true });
  fs.writeFileSync(fullPath, content);
}

describe('Vault Inbox — batch triage & per-folder bulk filing', () => {
  it('supports row checkboxes, per-folder and root Select all scoped to visible items, switches to Batch Triage while closing Quick Look, and clears selection', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'BatchSelectionVault',
    });
    const vaultRoot = ctx.vaultInfo!.path;

    writeInboxFile(vaultRoot, 'root-note.pdf', '%PDF-1.4 root');
    writeInboxFile(vaultRoot, 'root-pic.png', 'png-root');
    writeInboxFile(vaultRoot, 'Teachers/Autumn/Senses/sight.pdf', '%PDF-1.4 sight');
    writeInboxFile(vaultRoot, 'Teachers/Autumn/Senses/sound.mp3', 'mp3-sound');
    writeInboxFile(vaultRoot, 'Teachers/Winter/snow.pdf', '%PDF-1.4 snow');

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('5');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const queue = await screen.findByTestId('inbox-queue');
    const preview = await screen.findByTestId('inbox-preview-pane');

    // Open native Quick Look in single-item mode first
    await user.click(within(preview).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getInboxQuickLookCalls()).toHaveLength(1);
    const closeCountBeforeBatch = ctx.shell.getQuickLookCloseCount();

    // Check a single row checkbox -> switches right pane to Batch Triage and closes Quick Look
    const rootNoteCheckbox = within(queue).getByRole('checkbox', { name: /select root-note\.pdf/i });
    await user.click(rootNoteCheckbox);

    const batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    expect(screen.queryByTestId('inbox-preview-pane')).not.toBeInTheDocument();
    expect(ctx.shell.getQuickLookCloseCount()).toBeGreaterThan(closeCountBeforeBatch);
    expect(within(batchPanel).getByRole('heading', { name: /1 item selected/i })).toBeInTheDocument();
    expect(within(batchPanel).getByText('root-note.pdf')).toBeInTheDocument();

    // Root section header has Select all / Deselect toggle
    const rootSection = within(queue).getByRole('region', { name: /inbox root/i });
    await user.click(within(rootSection).getByRole('button', { name: /select all/i }));
    expect(within(batchPanel).getByRole('heading', { name: /2 items selected/i })).toBeInTheDocument();
    expect(within(batchPanel).getByText('root-pic.png')).toBeInTheDocument();

    // Clicking Deselect on root section unchecks both root items and returns to single-item preview
    await user.click(within(rootSection).getByRole('button', { name: /deselect/i }));
    expect(screen.queryByTestId('inbox-batch-triage-panel')).not.toBeInTheDocument();
    expect(await screen.findByTestId('inbox-preview-pane')).toBeInTheDocument();

    // Filter by PDF via Row 2 Type dropdown, then click Select all on Teachers/Autumn/Senses -> selects ONLY visible PDF
    const inboxKindTrigger = screen.getByRole('button', { name: /filter inbox by file type/i });
    await user.click(inboxKindTrigger);
    await user.click(
      within(screen.getByRole('menu', { name: /filter inbox by file type/i })).getByRole(
        'menuitemradio',
        { name: /^pdf$/i }
      )
    );

    const sensesSection = within(queue).getByRole('region', { name: 'Teachers/Autumn/Senses' });
    await user.click(within(sensesSection).getByRole('button', { name: /select all/i }));

    const filteredBatchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    expect(
      within(filteredBatchPanel).getByRole('heading', { name: /1 item selected/i })
    ).toBeInTheDocument();
    expect(within(filteredBatchPanel).getByText('sight.pdf')).toBeInTheDocument();
    expect(within(filteredBatchPanel).queryByText('sound.mp3')).not.toBeInTheDocument();

    // Clear selection returns cleanly to single-item preview
    await user.click(within(filteredBatchPanel).getByRole('button', { name: /clear selection/i }));
    expect(screen.queryByTestId('inbox-batch-triage-panel')).not.toBeInTheDocument();
    expect(await screen.findByTestId('inbox-preview-pane')).toBeInTheDocument();
  });

  it('bulk-files with Themes/Tags, groups into new and existing Asset Groups (ADR-0006), links to Lesson, moves to Unassigned, trashes, and prunes empty subfolders', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'BatchActionsVault',
      seed: {
        themes: [
          { key: 'autumn', name: 'Autumn', icon: 'leaf', color: 'amber' },
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
        ],
        lessons: [{ key: 'senses', title: 'Five Senses', themeKeys: ['autumn'], tags: ['Craft'] }],
        textAssets: [
          {
            key: 'seedCard',
            title: 'Existing Kit Seed',
            themeKeys: ['winter'],
            tagNames: ['Worksheet'],
          },
        ],
      },
    });
    const existingGroup = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Winter Pack',
        assetIds: [ctx.assets.seedCard.id],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['Worksheet'],
      },
    });

    const vaultRoot = ctx.vaultInfo!.path;
    // 1. Subfolder for bulk Theme/Tag + Lesson filing
    writeInboxFile(vaultRoot, 'Teachers/Autumn/Senses/sight.pdf', '%PDF-1.4 sight');
    writeInboxFile(vaultRoot, 'Teachers/Autumn/Senses/touch.png', 'png-touch');
    // 2. Subfolder for new Asset Group
    writeInboxFile(vaultRoot, 'Teachers/Autumn/CraftKit/cutout.pdf', '%PDF-1.4 cutout');
    writeInboxFile(vaultRoot, 'Teachers/Autumn/CraftKit/sample.png', 'png-sample');
    // 3. Subfolder for existing Asset Group (ADR-0006)
    writeInboxFile(vaultRoot, 'Teachers/Winter/snow-1.png', 'png-snow-1');
    writeInboxFile(vaultRoot, 'Teachers/Winter/snow-2.png', 'png-snow-2');
    // 4. Root files for Move to Unassigned
    writeInboxFile(vaultRoot, 'loose-1.txt', 'loose 1');
    writeInboxFile(vaultRoot, 'loose-2.txt', 'loose 2');
    // 5. Subfolder for Batch Trash
    writeInboxFile(vaultRoot, 'Old/trash-1.pdf', '%PDF-1.4 trash 1');
    writeInboxFile(vaultRoot, 'Old/trash-2.pdf', '%PDF-1.4 trash 2');

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    ctx.shell.emitInboxChanged();
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('10');
    });

    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const queue = await screen.findByTestId('inbox-queue');

    // --- Action 1: Select all in Teachers/Autumn/Senses -> bulk file with Theme, Tag, inline Tag, and Lesson ---
    const sensesSection = within(queue).getByRole('region', { name: 'Teachers/Autumn/Senses' });
    await user.click(within(sensesSection).getByRole('button', { name: /select all/i }));

    let batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    expect(within(batchPanel).getByRole('heading', { name: /2 items selected/i })).toBeInTheDocument();

    const fileBtn = within(batchPanel).getByRole('button', { name: /file 2 items/i });
    expect(fileBtn).toBeDisabled();

    await user.click(within(batchPanel).getByRole('button', { name: /^autumn$/i }));
    await user.click(within(batchPanel).getByRole('button', { name: /^craft$/i }));
    await user.type(within(batchPanel).getByRole('textbox', { name: /new tag name/i }), 'Sensory{Enter}');

    const lessonSelect = within(batchPanel).getByRole('combobox', { name: /link to lesson/i });
    await waitFor(() => {
      expect(within(lessonSelect).getByRole('option', { name: 'Five Senses' })).toBeInTheDocument();
    });
    await user.selectOptions(lessonSelect, ctx.lessons.senses.id);

    expect(fileBtn).toBeEnabled();
    await user.click(fileBtn);

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('8');
    });
    expect(screen.queryByTestId('inbox-batch-triage-panel')).not.toBeInTheDocument();
    expect(await screen.findByTestId('inbox-preview-pane')).toBeInTheDocument();
    expect(fs.existsSync(path.join(vaultRoot, 'inbox', 'Teachers', 'Autumn', 'Senses'))).toBe(false);

    // --- Action 2: Select all in Teachers/Autumn/CraftKit -> Group into NEW Asset Group ---
    const craftKitSection = within(queue).getByRole('region', { name: 'Teachers/Autumn/CraftKit' });
    await user.click(within(craftKitSection).getByRole('button', { name: /select all/i }));

    batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    await user.click(within(batchPanel).getByRole('button', { name: /^autumn$/i }));
    const groupSelect = within(batchPanel).getByRole('combobox', { name: /asset group/i });
    await user.selectOptions(groupSelect, '__new__');
    await user.type(
      within(batchPanel).getByRole('textbox', { name: /new asset group title/i }),
      'Autumn Craft Kit'
    );
    await user.click(within(batchPanel).getByRole('button', { name: /file 2 items/i }));

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('6');
    });
    expect(fs.existsSync(path.join(vaultRoot, 'inbox', 'Teachers', 'Autumn'))).toBe(false);

    // --- Action 3: Select all in Teachers/Winter -> Add to EXISTING Asset Group (ADR-0006) ---
    const winterSection = within(queue).getByRole('region', { name: 'Teachers/Winter' });
    await user.click(within(winterSection).getByRole('button', { name: /select all/i }));

    batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    const existingGroupSelect = within(batchPanel).getByRole('combobox', { name: /asset group/i });
    await waitFor(() => {
      expect(
        within(existingGroupSelect).getByRole('option', { name: 'Winter Pack' })
      ).toBeInTheDocument();
    });
    await user.selectOptions(existingGroupSelect, existingGroup.id);
    // Theme chips disabled when adding to existing group (ADR-0006)
    expect(within(batchPanel).getByRole('button', { name: /^autumn$/i })).toBeDisabled();
    await user.click(within(batchPanel).getByRole('button', { name: /file 2 items/i }));

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('4');
    });
    expect(fs.existsSync(path.join(vaultRoot, 'inbox', 'Teachers'))).toBe(false);

    // --- Action 4: Select all in Inbox root -> Move to Unassigned ---
    const rootSection = within(queue).getByRole('region', { name: /inbox root/i });
    await user.click(within(rootSection).getByRole('button', { name: /select all/i }));

    batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    await user.click(within(batchPanel).getByRole('button', { name: /move to unassigned/i }));

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });
    expect(screen.queryByTestId('inbox-batch-triage-panel')).not.toBeInTheDocument();

    // --- Action 5: Select all in Old -> Trash (last remaining items -> calm empty state) ---
    const oldSection = within(queue).getByRole('region', { name: 'Old' });
    await user.click(within(oldSection).getByRole('button', { name: /select all/i }));

    batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    await user.click(within(batchPanel).getByRole('button', { name: /^trash$/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('inbox-count-badge')).not.toBeInTheDocument();
    });
    expect(screen.getByText(/your inbox is empty/i)).toBeInTheDocument();
    expect(fs.existsSync(path.join(vaultRoot, 'inbox', 'Old'))).toBe(false);
    expect(fs.existsSync(path.join(vaultRoot, 'inbox'))).toBe(true);
    expect(await ctx.trashedPaths()).toHaveLength(2);
    const trashedBatches = await ctx.trashedBatches();
    expect(trashedBatches).toHaveLength(1);
    expect(trashedBatches[0]).toHaveLength(2);

    // Verify persisted Vault state across all promoted items
    const autumnSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'theme', themeId: ctx.themes.autumn.id } },
    });
    const standaloneSenses = autumnSnap.assets.filter((a) => a.groupId === null);
    expect(standaloneSenses.map((a) => a.title).sort()).toEqual(['sight', 'touch']);
    for (const asset of standaloneSenses) {
      expect(asset.lessonIds).toEqual([ctx.lessons.senses.id]);
      expect(asset.tags.map((t) => t.name).sort()).toEqual(['Craft', 'Sensory']);
    }

    const groups = await ctx.vault.query({
      op: 'listAssetGroups',
      input: { filter: { kind: 'all' } },
    });
    const newGroup = groups.find((g) => g.title === 'Autumn Craft Kit');
    expect(newGroup).toBeDefined();
    expect(newGroup!.themeIds).toEqual([ctx.themes.autumn.id]);
    expect(newGroup!.assets.map((a) => a.title).sort()).toEqual(['cutout', 'sample']);

    const reloadedWinterGroup = groups.find((g) => g.id === existingGroup.id);
    expect(reloadedWinterGroup!.assets).toHaveLength(3);
    expect(reloadedWinterGroup!.themeIds).toEqual([ctx.themes.winter.id]);

    const unassignedSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'unassigned' } },
    });
    expect(unassignedSnap.assets.map((a) => a.title).sort()).toEqual(['loose-1', 'loose-2']);
  });

  it('never lets filtering, searching, or externally deleted checked files cause stale paths to fail batch actions', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'StalePathSafetyVault',
      seed: {
        themes: [{ key: 'spring', name: 'Spring', icon: 'leaf', color: 'emerald' }],
      },
    });
    const vaultRoot = ctx.vaultInfo!.path;

    writeInboxFile(vaultRoot, 'Teachers/Spring/flower.pdf', '%PDF-1.4 flower');
    writeInboxFile(vaultRoot, 'Teachers/Spring/garden.png', 'png-garden');
    writeInboxFile(vaultRoot, 'Teachers/Spring/vanishing.pdf', '%PDF-1.4 vanish');

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    ctx.shell.emitInboxChanged();
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('3');
    });

    await user.click(within(nav).getByRole('button', { name: /inbox/i }));
    const queue = await screen.findByTestId('inbox-queue');

    // Select all 3 items in Teachers/Spring
    const springSection = within(queue).getByRole('region', { name: 'Teachers/Spring' });
    await user.click(within(springSection).getByRole('button', { name: /select all/i }));

    let batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    expect(within(batchPanel).getByRole('heading', { name: /3 items selected/i })).toBeInTheDocument();

    // 1. Externally delete one checked file in Finder and refresh -> pruned cleanly with zero errors
    fs.unlinkSync(path.join(vaultRoot, 'inbox', 'Teachers', 'Spring', 'vanishing.pdf'));
    ctx.shell.emitInboxChanged();

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });
    expect(within(batchPanel).getByRole('heading', { name: /2 items selected/i })).toBeInTheDocument();
    expect(within(batchPanel).queryByText('vanishing.pdf')).not.toBeInTheDocument();

    // 2. Filter to PDF only via Row 2 Type dropdown -> Batch Triage scopes to visible PDF (flower.pdf) and excludes hidden garden.png
    const inboxKindTrigger = screen.getByRole('button', { name: /filter inbox by file type/i });
    await user.click(inboxKindTrigger);
    await user.click(
      within(screen.getByRole('menu', { name: /filter inbox by file type/i })).getByRole(
        'menuitemradio',
        { name: /^pdf$/i }
      )
    );

    batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    expect(within(batchPanel).getByRole('heading', { name: /1 item selected/i })).toBeInTheDocument();
    expect(within(batchPanel).getByText('flower.pdf')).toBeInTheDocument();
    expect(within(batchPanel).queryByText('garden.png')).not.toBeInTheDocument();

    // File the visible checked item -> succeeds with zero errors, clears selection, and leaves garden.png untouched in inbox
    await user.click(within(batchPanel).getByRole('button', { name: /^spring$/i }));
    await user.click(within(batchPanel).getByRole('button', { name: /file 1 item/i }));

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(fs.existsSync(path.join(vaultRoot, 'inbox', 'Teachers', 'Spring', 'garden.png'))).toBe(
      true
    );

    // Clearing filters returns cleanly to single-item preview of garden.png (not stuck in batch mode)
    await user.click(inboxKindTrigger);
    await user.click(
      within(screen.getByRole('menu', { name: /filter inbox by file type/i })).getByRole(
        'menuitemradio',
        { name: /^all$/i }
      )
    );
    expect(screen.queryByTestId('inbox-batch-triage-panel')).not.toBeInTheDocument();
    const preview = await screen.findByTestId('inbox-preview-pane');
    expect(within(preview).getByRole('heading', { name: 'garden.png' })).toBeInTheDocument();
  });
});
