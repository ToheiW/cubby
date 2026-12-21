import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderLibraryApp as renderApp } from './test/testVaultHarness';

const tempDirs: string[] = [];

function makeTempDir(prefix: string): string {
  const dir = path.join(
    os.tmpdir(),
    `${prefix}${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
  );
  fs.mkdirSync(dir, { recursive: true });
  tempDirs.push(dir);
  return dir;
}

function writeExternalFile(dir: string, name: string, content: string): string {
  const fullPath = path.join(dir, name);
  fs.mkdirSync(path.dirname(fullPath), { recursive: true });
  fs.writeFileSync(fullPath, content);
  return fullPath;
}

function writeInboxFile(vaultRoot: string, relativePath: string, content: string): void {
  const fullPath = path.join(vaultRoot, 'inbox', ...relativePath.split('/'));
  fs.mkdirSync(path.dirname(fullPath), { recursive: true });
  fs.writeFileSync(fullPath, content);
}

afterEach(() => {
  tempDirs.length = 0;
});

describe('Duplicate File Detection on Intake & Import', () => {
  it('opens DuplicateImportModal on Direct Import with mixed batch, defaults trash unchecked in Copy mode and checked in Move mode, and prevents duplicate Asset creation', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-import-');
    const ctx = await renderApp(App, { vaultName: 'DupDirectImportVault' });

    const originalPath = writeExternalFile(extDir, 'rain.pdf', '%PDF-1.4 unique-rain-content-123');
    const dupCopyPath = writeExternalFile(extDir, 'rain-again.pdf', '%PDF-1.4 unique-rain-content-123');
    const brandNewPath = writeExternalFile(extDir, 'sun.pdf', '%PDF-1.4 brand-new-sun-content-456');

    const theme = await ctx.vault.mutate({
      op: 'createTheme',
      input: { name: 'Weather', icon: '', color: '' },
    });
    const lesson = await ctx.vault.mutate({
      op: 'createLesson',
      input: { title: 'Rainy Day Circle', themeIds: [theme.id] },
    });

    // Seed original asset directly via real Rust core
    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [originalPath],
        themeIds: [theme.id],
        tagNames: ['Worksheet'],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });
    fireEvent.focus(window);

    // Switch to Lessons view under Weather theme to open the lesson and import into it
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(await within(nav).findByRole('button', { name: /^weather$/i }));
    await user.click(await screen.findByRole('tab', { name: /^lessons/i }));
    const lessonCard = await screen.findByText('Rainy Day Circle');
    await user.click(lessonCard);

    // Queue mixed batch (1 duplicate + 1 new file) and trigger Add/Import files
    ctx.shell.queueFileResponse([dupCopyPath, brandNewPath]);
    const importBtn = await screen.findByRole('button', { name: /add files|import files/i });
    await user.click(importBtn);

    const modal = await screen.findByTestId('duplicate-import-modal');
    expect(within(modal).getByText(/1 file is already in your Vault/i)).toBeInTheDocument();
    expect(within(modal).getByText(/1 new file will import normally/i)).toBeInTheDocument();
    expect(within(modal).getByText('rain-again.pdf')).toBeInTheDocument();

    const trashCheckbox = within(modal).getByRole('checkbox', {
      name: /move skipped\/reused original files to macos trash/i,
    });
    expect(trashCheckbox).not.toBeChecked();

    // Default action with Lesson target is 'reuse'
    const actionSelect = within(modal).getByRole('combobox', {
      name: /action for rain-again\.pdf/i,
    });
    expect(actionSelect).toHaveValue('reuse');

    await user.click(within(modal).getByRole('button', { name: /import 1 & reuse 1/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('duplicate-import-modal')).not.toBeInTheDocument();
    });

    // Should have exactly 2 Assets total (original rain.pdf + sun.pdf), no duplicate rain-again.pdf
    const snapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'all' } },
    });
    expect(snapshot.assets).toHaveLength(2);
    expect(fs.existsSync(dupCopyPath)).toBe(true);

    const weatherAsset = snapshot.assets.find((a) => a.filename === 'rain.pdf');
    expect(weatherAsset).toBeDefined();
    const assetLessons = await ctx.vault.query({
      op: 'listAssetLessons',
      assetId: weatherAsset!.id,
    });
    expect(assetLessons).toHaveLength(1);
    expect(assetLessons[0]?.id).toBe(lesson.id);
  });

  it('shows Duplicate pill and banners in Inbox single and batch triage and reuses existing Assets while trashing Inbox copies', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-inbox-');
    const ctx = await renderApp(App, { vaultName: 'DupInboxVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const existingContent = '%PDF-1.4 inbox-duplicate-pdf-content-999';
    const existingFile = writeExternalFile(extDir, 'song-sheet.pdf', existingContent);
    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [existingFile],
        themeIds: [],
        tagNames: ['Songs'],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });
    await ctx.vault.mutate({
      op: 'createTheme',
      input: { name: 'Music', icon: '', color: '' },
    });

    writeInboxFile(vaultRoot, 'song-sheet-dup.pdf', existingContent);
    writeInboxFile(vaultRoot, 'brand-new.pdf', '%PDF-1.4 completely-fresh-pdf');

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const queue = await screen.findByTestId('inbox-queue');
    // Only 1 Duplicate pill should be shown
    expect(within(queue).getAllByTestId('inbox-duplicate-pill')).toHaveLength(1);

    // Select the duplicate item -> inline banner appears
    await user.click(within(queue).getByRole('button', { name: /song-sheet-dup\.pdf/i }));
    const banner = await screen.findByTestId('inbox-duplicate-banner');
    expect(within(banner).getByText(/Already in Vault: song-sheet\.pdf/i)).toBeInTheDocument();

    // Select both items -> batch duplicate banner appears
    await user.click(within(queue).getByRole('checkbox', { name: /select song-sheet-dup\.pdf/i }));
    await user.click(within(queue).getByRole('checkbox', { name: /select brand-new\.pdf/i }));

    const batchBanner = await screen.findByTestId('inbox-batch-duplicate-banner');
    expect(within(batchBanner).getByText(/1 selected item is already in your Vault/i)).toBeInTheDocument();

    const batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    const themeButton = await within(batchPanel).findByRole('button', { name: /music/i });
    await user.click(themeButton);

    await user.click(within(batchBanner).getByRole('button', { name: /reuse existing & file 1 new/i }));

    await waitFor(() => {
      expect(screen.getByText(/Your Inbox is empty/i)).toBeInTheDocument();
    });

    // Only 2 total Assets exist: original song-sheet.pdf + brand-new.pdf (no duplicate created)
    const snapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'all' } },
    });
    expect(snapshot.assets).toHaveLength(2);
    const original = snapshot.assets.find((a) => a.filename === 'song-sheet.pdf');
    expect(original?.tags.map((t) => t.name)).toContain('Songs');
    expect(original?.themeIds).toHaveLength(1);
  });

  it('Move mode Direct Import defaults trash checked, reuses existing Asset, and trashes redundant external original without UnverifiedTrashPath', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-move-');
    const ctx = await renderApp(App, { vaultName: 'DupMoveImportVault' });

    const payload = '%PDF-1.4 move-mode-dup-payload';
    const originalPath = writeExternalFile(extDir, 'clouds.pdf', payload);
    const dupPath = writeExternalFile(extDir, 'clouds-copy.pdf', payload);

    const lesson = await ctx.vault.mutate({
      op: 'createLesson',
      input: { title: 'Sky Circle', themeIds: [] },
    });
    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [originalPath],
        themeIds: [],
        tagNames: [],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });
    fireEvent.focus(window);

    await user.click(await screen.findByRole('tab', { name: /^lessons/i }));
    await user.click(await screen.findByText('Sky Circle'));

    ctx.shell.queueFileResponse([dupPath]);
    await user.click(await screen.findByRole('button', { name: /more file import options/i }));
    await user.click(
      await screen.findByRole('menuitem', { name: /move files into vault/i })
    );

    const modal = await screen.findByTestId('duplicate-import-modal');
    const trashCheckbox = within(modal).getByRole('checkbox', {
      name: /move skipped\/reused original files to macos trash/i,
    });
    expect(trashCheckbox).toBeChecked();

    await user.click(within(modal).getByRole('button', { name: /reuse 1/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('duplicate-import-modal')).not.toBeInTheDocument();
    });

    const trashed = await ctx.trashedPaths();
    expect(trashed).toHaveLength(1);
    expect(trashed[0]?.endsWith(path.join(path.basename(extDir), 'clouds-copy.pdf'))).toBe(true);
    expect(fs.existsSync(dupPath)).toBe(false);

    const snapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'all' } },
    });
    expect(snapshot.assets).toHaveLength(1);
    const linkedLessons = await ctx.vault.query({
      op: 'listAssetLessons',
      assetId: snapshot.assets[0].id,
    });
    expect(linkedLessons.map((l) => l.id)).toEqual([lesson.id]);
  });

  it('Copy mode Direct Import with trash checkbox explicitly checked reuses existing Asset and trashes redundant external original', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-copy-trash-');
    const ctx = await renderApp(App, { vaultName: 'DupCopyTrashVault' });

    const payload = '%PDF-1.4 copy-mode-trash-dup-payload';
    const originalPath = writeExternalFile(extDir, 'bells.pdf', payload);
    const dupPath = writeExternalFile(extDir, 'bells-dup.pdf', payload);

    await ctx.vault.mutate({
      op: 'createLesson',
      input: { title: 'Music Circle', themeIds: [] },
    });
    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [originalPath],
        themeIds: [],
        tagNames: [],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });
    fireEvent.focus(window);

    await user.click(await screen.findByRole('tab', { name: /^lessons/i }));
    await user.click(await screen.findByText('Music Circle'));

    ctx.shell.queueFileResponse([dupPath]);
    await user.click(await screen.findByRole('button', { name: /add files|import files/i }));

    const modal = await screen.findByTestId('duplicate-import-modal');
    const trashCheckbox = within(modal).getByRole('checkbox', {
      name: /move skipped\/reused original files to macos trash/i,
    });
    expect(trashCheckbox).not.toBeChecked();
    await user.click(trashCheckbox);
    expect(trashCheckbox).toBeChecked();

    await user.click(within(modal).getByRole('button', { name: /reuse 1/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('duplicate-import-modal')).not.toBeInTheDocument();
    });

    const trashed = await ctx.trashedPaths();
    expect(trashed).toHaveLength(1);
    expect(trashed[0]?.endsWith(path.join(path.basename(extDir), 'bells-dup.pdf'))).toBe(true);
    expect(fs.existsSync(dupPath)).toBe(false);
  });

  it('closes DuplicateImportModal and syncs snapshot if trashOriginalFiles fails after reuse already committed', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-partial-fail-');
    const ctx = await renderApp(App, { vaultName: 'DupPartialFailVault' });

    const payload = '%PDF-1.4 partial-fail-payload';
    const originalPath = writeExternalFile(extDir, 'leaf.pdf', payload);
    const dupPath = writeExternalFile(extDir, 'leaf-dup.pdf', payload);

    const lesson = await ctx.vault.mutate({
      op: 'createLesson',
      input: { title: 'Autumn Walk', themeIds: [] },
    });
    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [originalPath],
        themeIds: [],
        tagNames: [],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });
    fireEvent.focus(window);

    await user.click(await screen.findByRole('tab', { name: /^lessons/i }));
    await user.click(await screen.findByText('Autumn Walk'));

    ctx.shell.queueFileResponse([dupPath]);
    await user.click(await screen.findByRole('button', { name: /more file import options/i }));
    await user.click(
      await screen.findByRole('menuitem', { name: /move files into vault/i })
    );

    const modal = await screen.findByTestId('duplicate-import-modal');
    ctx.vault.setFault('trashOriginalFiles', 'Simulated trash failure');

    await user.click(within(modal).getByRole('button', { name: /reuse 1/i }));

    // Modal must close and snapshot must sync so committed link appears and cannot be re-submitted
    await waitFor(() => {
      expect(screen.queryByTestId('duplicate-import-modal')).not.toBeInTheDocument();
    });
    expect(await screen.findByText(/simulated trash failure/i)).toBeInTheDocument();

    const snapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'all' } },
    });
    expect(snapshot.assets).toHaveLength(1);
    const linked = await ctx.vault.query({
      op: 'listAssetLessons',
      assetId: snapshot.assets[0].id,
    });
    expect(linked.map((l) => l.id)).toEqual([lesson.id]);
  });

  it('standalone Direct Import with active Theme filter defaults to reuse and merges Theme onto existing Asset', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-standalone-theme-');
    const ctx = await renderApp(App, { vaultName: 'DupStandaloneThemeVault' });

    const payload = '%PDF-1.4 standalone-theme-merge-payload';
    const originalPath = writeExternalFile(extDir, 'acorn.pdf', payload);
    const dupPath = writeExternalFile(extDir, 'acorn-dup.pdf', payload);

    const autumn = await ctx.vault.mutate({
      op: 'createTheme',
      input: { name: 'Autumn', icon: '', color: '' },
    });
    const spring = await ctx.vault.mutate({
      op: 'createTheme',
      input: { name: 'Spring', icon: '', color: '' },
    });
    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [originalPath],
        themeIds: [autumn.id],
        tagNames: [],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });
    fireEvent.focus(window);

    // Navigate to Spring theme (standalone Direct Import carries Spring in defaults.themeIds)
    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(await within(nav).findByRole('button', { name: /^spring$/i }));

    // Also include duplicate sourcePath twice to verify deduplication does not crash keyed {#each}
    ctx.shell.queueFileResponse([dupPath, dupPath]);
    const addBtn = await screen.findByRole('button', { name: /^add files$/i });
    await user.click(addBtn);

    const modal = await screen.findByTestId('duplicate-import-modal');
    expect(within(modal).getAllByTestId('duplicate-import-row')).toHaveLength(1);

    const actionSelect = within(modal).getByRole('combobox', {
      name: /action for acorn-dup\.pdf/i,
    });
    expect(actionSelect).toHaveValue('reuse');

    await user.click(within(modal).getByRole('button', { name: /reuse 1/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('duplicate-import-modal')).not.toBeInTheDocument();
    });

    // Existing Asset now has BOTH Autumn and Spring themes merged, and no duplicate created
    const snapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'all' } },
    });
    expect(snapshot.assets).toHaveLength(1);
    expect(snapshot.assets[0].themeIds).toContain(autumn.id);
    expect(snapshot.assets[0].themeIds).toContain(spring.id);
  });

  it('standalone Direct Import without active Theme/Tag labels skip clearly, focuses modal on open, and restores focus on Escape', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-focus-');
    const ctx = await renderApp(App, { vaultName: 'DupFocusVault' });

    const payload = '%PDF-1.4 focus-restoration-payload';
    const originalPath = writeExternalFile(extDir, 'star.pdf', payload);
    const dupPath = writeExternalFile(extDir, 'star-dup.pdf', payload);

    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [originalPath],
        themeIds: [],
        tagNames: [],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });
    fireEvent.focus(window);

    ctx.shell.queueFileResponse([dupPath]);
    const addBtn = await screen.findByRole('button', { name: /^add files$/i });
    addBtn.focus();
    await user.click(addBtn);

    const modal = await screen.findByTestId('duplicate-import-modal');
    const actionSelect = within(modal).getByRole('combobox', {
      name: /action for star-dup\.pdf/i,
    });
    expect(actionSelect).toHaveValue('skip');
    expect(
      within(actionSelect).getByRole('option', { name: 'Skip (already in Vault)' })
    ).toBeInTheDocument();

    // Focus moved inside the modal on open
    expect(modal.contains(document.activeElement)).toBe(true);

    // Pressing Escape closes the modal and restores focus to the trigger button
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('duplicate-import-modal')).not.toBeInTheDocument();
    });
    expect(document.activeElement).toBe(addBtn);
  });

  it('Inbox Single and Batch triage honor Create new Asset Group when reusing duplicate items and validate blank title', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-new-group-');
    const ctx = await renderApp(App, { vaultName: 'DupNewGroupVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const theme = await ctx.vault.mutate({
      op: 'createTheme',
      input: { name: 'Winter', icon: '', color: '' },
    });
    const lesson = await ctx.vault.mutate({
      op: 'createLesson',
      input: { title: 'Snow Day', themeIds: [theme.id] },
    });

    const singlePayload = '%PDF-1.4 single-dup-new-group';
    const batchPayload = '%PDF-1.4 batch-dup-new-group';
    const singleOrig = writeExternalFile(extDir, 'mitten.pdf', singlePayload);
    const batchOrig = writeExternalFile(extDir, 'scarf.pdf', batchPayload);

    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [singleOrig, batchOrig],
        themeIds: [],
        tagNames: [],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });

    writeInboxFile(vaultRoot, 'mitten-dup.pdf', singlePayload);
    writeInboxFile(vaultRoot, 'scarf-dup.pdf', batchPayload);
    writeInboxFile(vaultRoot, 'hat-new.pdf', '%PDF-1.4 brand-new-hat');

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('3');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    // 1. Single triage: select mitten-dup.pdf, choose "+ Create new Asset Group…"
    const queue = await screen.findByTestId('inbox-queue');
    await user.click(within(queue).getByRole('button', { name: /mitten-dup\.pdf/i }));
    const triagePanel = await screen.findByTestId('inbox-triage-panel');
    const banner = await within(triagePanel).findByTestId('inbox-duplicate-banner');

    await user.click(within(triagePanel).getByRole('button', { name: /^winter$/i }));
    await user.selectOptions(
      within(triagePanel).getByRole('combobox', { name: /link to lesson/i }),
      lesson.id
    );
    await user.selectOptions(
      within(triagePanel).getByRole('combobox', { name: /asset group/i }),
      '__new__'
    );

    // Blank title disables Reuse button
    const reuseBtn = within(banner).getByRole('button', {
      name: /use existing & trash inbox file/i,
    });
    expect(reuseBtn).toBeDisabled();

    const groupTitleInput = await within(triagePanel).findByPlaceholderText(/new asset group/i);
    await user.type(groupTitleInput, 'Mitten Kit');
    expect(reuseBtn).toBeEnabled();

    await user.click(reuseBtn);

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });

    // Verify new Asset Group "Mitten Kit" created with Winter theme, containing mitten.pdf, linked to Snow Day
    const groupsAfterSingle = await ctx.vault.query({
      op: 'listAssetGroups',
      input: { filter: { kind: 'all' } },
    });
    const mittenKit = groupsAfterSingle.find((g) => g.title === 'Mitten Kit');
    expect(mittenKit).toBeDefined();
    expect(mittenKit?.themeIds).toEqual([theme.id]);
    expect(mittenKit?.assets.map((a) => a.filename)).toEqual(['mitten.pdf']);
    expect(mittenKit?.lessonIds).toContain(lesson.id);

    // 2. Batch triage: select scarf-dup.pdf (duplicate) + hat-new.pdf (new) and create "Scarf & Hat Pack"
    await user.click(within(queue).getByRole('checkbox', { name: /select scarf-dup\.pdf/i }));
    await user.click(within(queue).getByRole('checkbox', { name: /select hat-new\.pdf/i }));

    const batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    const batchBanner = await within(batchPanel).findByTestId('inbox-batch-duplicate-banner');

    await user.click(within(batchPanel).getByRole('button', { name: /^winter$/i }));
    await user.selectOptions(
      within(batchPanel).getByRole('combobox', { name: /link to lesson/i }),
      lesson.id
    );
    await user.selectOptions(
      within(batchPanel).getByRole('combobox', { name: /asset group/i }),
      '__new__'
    );

    const batchReuseBtn = within(batchBanner).getByRole('button', {
      name: /reuse existing & file 1 new/i,
    });
    expect(batchReuseBtn).toBeDisabled();

    const batchGroupInput = await within(batchPanel).findByPlaceholderText(/new asset group/i);
    await user.type(batchGroupInput, 'Scarf & Hat Pack');
    expect(batchReuseBtn).toBeEnabled();

    await user.click(batchReuseBtn);

    await waitFor(() => {
      expect(screen.getByText(/Your Inbox is empty/i)).toBeInTheDocument();
    });

    const groupsAfterBatch = await ctx.vault.query({
      op: 'listAssetGroups',
      input: { filter: { kind: 'all' } },
    });
    const scarfPack = groupsAfterBatch.find((g) => g.title === 'Scarf & Hat Pack');
    expect(scarfPack).toBeDefined();
    expect(scarfPack?.themeIds).toEqual([theme.id]);
    expect(scarfPack?.assets.map((a) => a.filename).sort()).toEqual(['hat-new.pdf', 'scarf.pdf']);
    expect(scarfPack?.lessonIds).toContain(lesson.id);
  });

  it('Inbox batch duplicate resolution syncs snapshot on partial failure so already-trashed items do not remain stale', async () => {
    const user = userEvent.setup();
    const extDir = makeTempDir('cubby-dup-batch-fail-');
    const ctx = await renderApp(App, { vaultName: 'DupBatchPartialFailVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    await ctx.vault.mutate({
      op: 'createTheme',
      input: { name: 'Art', icon: '', color: '' },
    });
    const dupContent = '%PDF-1.4 batch-partial-fail-dup';
    const orig = writeExternalFile(extDir, 'paint.pdf', dupContent);
    await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [orig],
        themeIds: [],
        tagNames: [],
        lessonId: null,
        groupId: null,
        moveOriginals: false,
      },
    });

    writeInboxFile(vaultRoot, 'paint-dup.pdf', dupContent);
    writeInboxFile(vaultRoot, 'brush-new.pdf', '%PDF-1.4 fresh-brush');

    fireEvent.focus(window);
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('2');
    });

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /inbox/i }));

    const queue = await screen.findByTestId('inbox-queue');
    await user.click(within(queue).getByRole('checkbox', { name: /select paint-dup\.pdf/i }));
    await user.click(within(queue).getByRole('checkbox', { name: /select brush-new\.pdf/i }));

    const batchPanel = await screen.findByTestId('inbox-batch-triage-panel');
    const batchBanner = await within(batchPanel).findByTestId('inbox-batch-duplicate-banner');
    await user.click(within(batchPanel).getByRole('button', { name: /^art$/i }));

    // Let reuseExistingAsset succeed, then fail fileInboxItems
    ctx.vault.setFault('fileInboxItems', 'Simulated filing error');

    await user.click(
      within(batchBanner).getByRole('button', { name: /reuse existing & file 1 new/i })
    );

    // Error shown AND snapshot synced: paint-dup.pdf is gone from Inbox queue, only brush-new.pdf remains
    expect(await screen.findByText(/simulated filing error/i)).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
    });
    expect(within(queue).queryByText('paint-dup.pdf')).not.toBeInTheDocument();
    expect(within(queue).getByText('brush-new.pdf')).toBeInTheDocument();
  });
});
