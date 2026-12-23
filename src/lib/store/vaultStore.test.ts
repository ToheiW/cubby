import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import type { VaultClient } from '$lib/adapter/vaultClient';
import type { VaultInfo } from '$lib/types';
import { createTestVault, type TestVaultContext } from '../../test/testVaultHarness';
import { withVaultFaults } from '../../test/vaultFaults';
import { readZipEntryNames, readZipTextEntry } from '../../test/zipUtils';
import { createVaultStore } from './vaultStore.svelte';

const MB = 1024 * 1024;

/**
 * Creates and optionally populates an additional real Vault folder inside the active
 * `vault_test_bridge` TempDir session, then restores the previously active Vault and
 * `VaultConfigStore` pointer.
 */
async function createSecondaryVault(
  ctx: TestVaultContext,
  vaultName: string,
  populate?: () => Promise<void>
): Promise<VaultInfo> {
  const previousVaultPath = ctx.vaultInfo?.path ?? null;
  const secondaryPath = path.join(ctx.paths.vaultsDir, vaultName);
  const created = await ctx.bridge.session({ op: 'createVault', path: secondaryPath });
  if (populate) {
    await populate();
  }
  const refreshed = await ctx.bridge.session({ op: 'openVault', path: created.path });
  if (previousVaultPath) {
    await ctx.bridge.session({ op: 'openVault', path: previousVaultPath });
  }
  return refreshed;
}

function wrapVaultSnapshotControl(client: VaultClient) {
  const queryOps: string[] = [];
  const snapshotGates: Array<(error?: Error) => void> = [];
  let holdNextSnapshots = 0;
  let failNextSnapshot: string | null = null;

  const vault: VaultClient = {
    session: (cmd) => client.session(cmd),
    mutate: (m) => client.mutate(m),
    query: async (q) => {
      queryOps.push(q.op);
      if (q.op === 'getVaultSnapshot' && failNextSnapshot) {
        const msg = failNextSnapshot;
        failNextSnapshot = null;
        throw new Error(msg);
      }
      if (q.op === 'getVaultSnapshot' && holdNextSnapshots > 0) {
        holdNextSnapshots -= 1;
        const gate = new Promise<void>((resolve, reject) => {
          snapshotGates.push((error) => (error ? reject(error) : resolve()));
        });
        const [result] = await Promise.all([client.query(q), gate]);
        return result;
      }
      return client.query(q);
    },
  };

  return {
    vault,
    queryOps,
    snapshotGates,
    holdSnapshots(count: number) {
      holdNextSnapshots = count;
    },
    failNext(message: string) {
      failNextSnapshot = message;
    },
  };
}

describe('VaultStore', () => {
  it('reveals a filtered-out Inbox hit from the Command Palette and closes the Lesson and Inspector', async () => {
    const ctx = await createTestVault({
      seed: {
        lessons: [{ key: 'fall', title: 'Autumn' }],
        textAssets: [{ key: 'notes', title: 'Teacher notes' }],
      },
    });
    const folder = path.join(ctx.vaultInfo!.path, 'inbox');
    fs.writeFileSync(path.join(folder, 'leaf.pdf'), '%PDF-1.4 leaf');
    fs.writeFileSync(path.join(folder, 'acorn.png'), 'png');
    const control = wrapVaultSnapshotControl(ctx.vault);
    const store = createVaultStore({ vault: control.vault, shell: ctx.shell });
    await store.initialize();
    await store.lessonEditor.open(ctx.lessons.fall.id);
    await store.inspector.open(store.assets[0]);
    store.inbox.setSearchQuery('acorn');
    store.inbox.setFilterKind('image');
    store.inbox.toggleItemSelected('acorn.png');
    expect(store.inbox.activeItem?.relativePath).toBe('acorn.png');

    control.queryOps.length = 0;
    await store.openInboxItem('leaf.pdf');

    expect(control.queryOps).toEqual(['getVaultSnapshot']);
    expect(store.navSelection.kind).toBe('inbox');
    expect(store.lessonEditor.activeLesson).toBeNull();
    expect(store.inspector.asset).toBeNull();
    expect(store.inbox.hasActiveFilters).toBe(false);
    expect(store.inbox.selectedPaths).toEqual([]);
    expect(store.inbox.activeItem?.relativePath).toBe('leaf.pdf');
  });

  it('clears Inbox filters, sticky choices, selection and warm Dock feedback on Vault switch', async () => {
    const ctx = await createTestVault({
      seed: { themes: [{ key: 'fall', name: 'Autumn', icon: 'leaf', color: 'amber' }] },
    });
    const other = await createSecondaryVault(ctx, 'Spring');
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const file = await ctx.createFixtureFile('leaf.pdf', { content: '%PDF-1.4 leaf' });
    await store.handleDockFilesDropped([file], false);
    const inbox = store.inbox;
    inbox.selectItem('leaf.pdf');
    inbox.toggleItemSelected('leaf.pdf');
    inbox.setSearchQuery('leaf');
    inbox.setKeepSelectionForNext(true);
    inbox.saveStickySelection([ctx.themes.fall.id], ['craft']);
    expect(inbox.warmToast?.addedCount).toBe(1);
    expect(inbox.selectedItems).toHaveLength(1);
    expect(inbox.stickyTagNames).toEqual(['craft']);

    ctx.shell.queueFolderResponse(other.path);
    expect(await store.openExistingVault()).toBe(true);

    expect(inbox.items).toEqual([]);
    expect(inbox.activePath).toBeNull();
    expect(inbox.selectedPaths).toEqual([]);
    expect(inbox.hasActiveFilters).toBe(false);
    expect(inbox.keepSelectionForNext).toBe(false);
    expect(inbox.stickyThemeIds).toEqual([]);
    expect(inbox.stickyTagNames).toEqual([]);
    expect(inbox.warmToast).toBeNull();
    expect(store.import.pendingTrashOriginals).toBeNull();
  });

  it('shows the vault picker on first launch when no vault is saved', async () => {
    const ctx = await createTestVault({ createVault: false });
    const resolveSpy = vi.spyOn(ctx.shell, 'resolveAssetUrl');
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });

    expect(store.resolveAssetUrl('assets/example/poster.png')).toBe('');
    expect(resolveSpy).not.toHaveBeenCalled();

    await store.initialize();

    expect(store.status).toBe('picker');
    expect(store.activeVault).toBeNull();
    expect(store.missingVaultPath).toBeNull();
    expect(store.errorMessage).toBeNull();
    expect(store.resolveAssetUrl('assets/example/poster.png')).toBe('');
    expect(resolveSpy).not.toHaveBeenCalled();
  });

  it('auto-opens the last active vault on startup when it still exists', async () => {
    const ctx = await createTestVault({
      vaultName: 'TeachingVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          { key: 'l1', title: 'Sound Matching', themeKeys: ['senses'] },
          { key: 'l2', title: 'Rainstorm Rhythm', themeKeys: ['weather'] },
          { key: 'l3', title: 'Texture Box', themeKeys: ['senses'] },
        ],
        textAssets: [{ key: 'a1', title: 'Freeze Game', themeKeys: ['senses'] }],
        fileAssets: [
          { key: 'a2', filename: 'cards.pdf', content: '%PDF-1.4', lessonKey: 'l1' },
        ],
      },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });

    await store.initialize();

    expect(store.status).toBe('ready');
    expect(store.activeVault).toEqual({
      path: ctx.vaultInfo!.path,
      name: 'TeachingVault',
      themeCount: 2,
      lessonCount: 3,
      assetCount: 2,
      inboxCount: 0,
    });
  });

  it('falls back to the picker with a missing path notice when the saved vault no longer exists', async () => {
    const ctx = await createTestVault({ createVault: false });
    const missingPath = await ctx.bridge.setLastVaultPath('MovedVault');
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });

    await store.initialize();

    expect(store.status).toBe('picker');
    expect(store.activeVault).toBeNull();
    expect(store.missingVaultPath).toBe(missingPath);
    expect(store.errorMessage).toBeNull();
  });

  it('surfaces the actual startup error instead of missing-folder notice when opening the saved vault fails', async () => {
    const ctx = await createTestVault({ createVault: false });
    const corruptPath = await ctx.bridge.writeCorruptVault('CorruptVault', 'corruptDb');
    await ctx.bridge.setLastVaultPath(corruptPath);
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });

    await store.initialize();

    expect(store.status).toBe('picker');
    expect(store.activeVault).toBeNull();
    expect(store.missingVaultPath).toBeNull();
    expect(store.errorMessage).toContain(corruptPath);
    expect(store.errorMessage).toMatch(/sqlite error/i);

    // Also verify missing vault.db inside an existing folder surfaces an error (not missing-folder)
    const missingDbPath = await ctx.bridge.writeCorruptVault('EmptyFolder', 'missingDb');
    await ctx.bridge.setLastVaultPath(missingDbPath);

    await store.initialize();

    expect(store.status).toBe('picker');
    expect(store.activeVault).toBeNull();
    expect(store.missingVaultPath).toBeNull();
    expect(store.errorMessage).toContain(missingDbPath);
    expect(store.errorMessage).toMatch(/missing vault\.db/i);
  });

  it('creates a brand-new empty vault when the user chooses a folder', async () => {
    const ctx = await createTestVault({ createVault: false });
    const springVaultPath = path.join(ctx.paths.vaultsDir, 'SpringVault');
    ctx.shell.queueFolderResponse(springVaultPath);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    const created = await store.createNewVault();

    expect(created).toBe(true);
    expect(store.status).toBe('ready');
    expect(store.activeVault).toEqual({
      path: springVaultPath,
      name: 'SpringVault',
      themeCount: 0,
      lessonCount: 0,
      assetCount: 0,
      inboxCount: 0,
    });
    expect(fs.existsSync(path.join(springVaultPath, 'vault.db'))).toBe(true);

    // Verify VaultConfigStore persisted lastVaultPath by reopening in a fresh VaultStore
    const reopenedStore = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await reopenedStore.initialize();
    expect(reopenedStore.status).toBe('ready');
    expect(reopenedStore.activeVault?.path).toBe(springVaultPath);
  });

  it('switches to another existing vault without restarting and updates stateless asset URLs', async () => {
    const ctx = await createTestVault({
      vaultName: 'VaultA',
      seed: {
        themes: [{ key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' }],
        lessons: [{ key: 'sound', title: 'Sound Matching', themeKeys: ['senses'] }],
        fileAssets: [
          { key: 'posterA', filename: 'poster_a.png', content: 'png-a', lessonKey: 'sound' },
        ],
      },
    });

    let vaultBAssetRelPath = '';
    const vaultBInfo = await createSecondaryVault(ctx, 'VaultB', async () => {
      const weather = await ctx.bridge.mutate({
        op: 'createTheme',
        input: { name: 'Weather', icon: 'sun', color: 'sky' },
      });
      await ctx.bridge.mutate({
        op: 'createTheme',
        input: { name: 'Music', icon: 'music', color: 'violet' },
      });
      const lesson = await ctx.bridge.mutate({
        op: 'createLesson',
        input: { title: 'Rainstorm Pack', themeIds: [weather.id] },
      });
      await ctx.bridge.mutate({
        op: 'createLesson',
        input: { title: 'Cloud Craft', themeIds: [weather.id] },
      });
      const fixtureB = await ctx.createFixtureFile('vault-b/card_b.png', { content: 'png-b' });
      const imported = await ctx.bridge.mutate({
        op: 'importFileAssets',
        input: { sourcePaths: [fixtureB], lessonId: lesson.id },
      });
      vaultBAssetRelPath = imported.assets[0].relativePath!;
    });

    ctx.shell.queueFolderResponse(vaultBInfo.path);
    const resolveSpy = vi.spyOn(ctx.shell, 'resolveAssetUrl');

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    expect(store.activeVault?.name).toBe('VaultA');

    // Stateless resolveAssetUrl passes VaultA's explicit root path
    const relPathA = ctx.assets.posterA.relativePath!;
    const urlA = store.resolveAssetUrl(relPathA);
    expect(resolveSpy).toHaveBeenLastCalledWith(ctx.vaultInfo!.path, relPathA);
    expect(urlA).toBe(
      `asset://localhost/${encodeURIComponent(`${ctx.vaultInfo!.path}/${relPathA}`)}`
    );

    await store.selectNav({ kind: 'unassigned' });

    const switched = await store.openExistingVault();

    expect(switched).toBe(true);
    expect(store.activeVault).toEqual({
      path: vaultBInfo.path,
      name: 'VaultB',
      themeCount: 2,
      lessonCount: 2,
      assetCount: 1,
      inboxCount: 0,
    });
    expect(store.navSelection).toEqual({ kind: 'timetable' });

    // Stateless resolveAssetUrl now passes VaultB's explicit root path with zero stale VaultA state
    const urlB = store.resolveAssetUrl(vaultBAssetRelPath);
    expect(resolveSpy).toHaveBeenLastCalledWith(vaultBInfo.path, vaultBAssetRelPath);
    expect(urlB).toBe(
      `asset://localhost/${encodeURIComponent(`${vaultBInfo.path}/${vaultBAssetRelPath}`)}`
    );
    expect(urlB).not.toContain('VaultA');

    // Persisted lastVaultPath in VaultConfigStore reopens VaultB on next startup
    const reopenedStore = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await reopenedStore.initialize();
    expect(reopenedStore.activeVault?.path).toBe(vaultBInfo.path);
    expect(reopenedStore.activeVault?.name).toBe('VaultB');
  });

  it('keeps current state unchanged if the user cancels folder selection', async () => {
    const ctx = await createTestVault({
      createVault: false,
      shellOptions: { folderResponses: [null] },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    const result = await store.openExistingVault();

    expect(result).toBe(false);
    expect(store.status).toBe('picker');
    expect(store.activeVault).toBeNull();
    expect(store.errorMessage).toBeNull();
  });

  it('loads ordered Themes on startup and supports creating, updating, reordering, and deleting Themes', async () => {
    const ctx = await createTestVault({
      vaultName: 'SpringVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
      },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    expect(store.themes.map((t) => t.name)).toEqual(['The Senses', 'Weather']);

    // Create a new Theme
    const music = await store.createTheme({
      name: 'Music',
      icon: 'music',
      color: 'violet',
    });
    expect(music).not.toBeNull();
    expect(store.themes.map((t) => t.name)).toEqual(['The Senses', 'Weather', 'Music']);
    expect(store.activeVault?.themeCount).toBe(3);

    // Update a Theme
    const updated = await store.updateTheme({
      id: ctx.themes.weather.id,
      name: 'Weather & Seasons',
      icon: 'cloud-rain',
      color: 'teal',
    });
    expect(updated?.name).toBe('Weather & Seasons');
    expect(updated?.icon).toBe('cloud-rain');
    expect(updated?.color).toBe('teal');
    expect(store.themes.find((t) => t.id === ctx.themes.weather.id)?.name).toBe(
      'Weather & Seasons'
    );

    // Updating only the Theme name preserves existing icon and color across the Rust wire contract
    const renameOnly = await store.updateTheme({
      id: ctx.themes.weather.id,
      name: 'Weather & Seasons',
    });
    expect(renameOnly?.icon).toBe('cloud-rain');
    expect(renameOnly?.color).toBe('teal');

    // Reorder Themes and verify persistence across real SQLite reopen
    const reordered = await store.reorderThemes([
      music!.id,
      ctx.themes.senses.id,
      ctx.themes.weather.id,
    ]);
    expect(reordered).toBe(true);
    expect(store.themes.map((t) => t.name)).toEqual(['Music', 'The Senses', 'Weather & Seasons']);

    const reopenedStore = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await reopenedStore.initialize();
    expect(reopenedStore.themes.map((t) => t.name)).toEqual([
      'Music',
      'The Senses',
      'Weather & Seasons',
    ]);

    // Select a Theme then delete it -> resets navSelection to 'all'
    await store.selectNav({ kind: 'theme', themeId: music!.id });
    expect(store.activeTheme?.name).toBe('Music');

    const deleted = await store.deleteTheme(music!.id);
    expect(deleted).toBe(true);
    expect(store.themes.map((t) => t.name)).toEqual(['The Senses', 'Weather & Seasons']);
    expect(store.navSelection).toEqual({ kind: 'all' });
    expect(store.activeTheme).toBeNull();
    expect(store.activeVault?.themeCount).toBe(2);
  });

  it('creates Lessons pre-linked to active Theme or unassigned, filters by navSelection, and toggles grid/list view', async () => {
    const ctx = await createTestVault({
      vaultName: 'SpringVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
      },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    expect(store.viewMode).toBe('grid');
    store.setViewMode('list');
    expect(store.viewMode).toBe('list');

    // Create in All Lessons -> unassigned and opened
    const unassignedLesson = await store.lessonEditor.create();
    expect(unassignedLesson).not.toBeNull();
    expect(unassignedLesson?.themeIds).toEqual([]);
    expect(store.lessonEditor.activeLesson?.id).toBe(unassignedLesson?.id);

    // Switch to The Senses -> closes activeLesson, create pre-links to The Senses
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.senses.id });
    expect(store.lessonEditor.activeLesson).toBeNull();
    expect(store.lessons).toEqual([]);

    const sensesLesson = await store.lessonEditor.create();
    expect(sensesLesson?.themeIds).toEqual([ctx.themes.senses.id]);
    expect(store.lessonEditor.activeLesson?.id).toBe(sensesLesson?.id);
    expect(store.lessons.map((l) => l.id)).toEqual([sensesLesson!.id]);

    // Filter Unassigned -> only unassignedLesson
    await store.selectNav({ kind: 'unassigned' });
    expect(store.lessons.map((l) => l.id)).toEqual([unassignedLesson!.id]);

    // Filter All -> both lessons
    await store.selectNav({ kind: 'all' });
    expect(store.lessons.length).toBe(2);
    expect(store.activeVault?.lessonCount).toBe(2);
  });

  it('retries a failed save only while its Lesson is open', async () => {
    const ctx = await createTestVault({
      vaultName: 'RetryVault',
      seed: {
        lessons: [
          { key: 'first', title: 'First' },
          { key: 'second', title: 'Second' },
        ],
      },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const editor = store.lessonEditor;
    const id = ctx.lessons.first.id;
    await editor.open(id);

    ctx.vault.setFault('updateLesson', 'Disk is read-only');
    await editor.update({ id, title: 'Saved on retry' });
    expect(editor.saveError).toBe('Disk is read-only');
    ctx.vault.clearFaults();
    await editor.retryLastSave();
    expect(editor.saveError).toBeNull();
    expect(editor.activeLesson?.title).toBe('Saved on retry');

    ctx.vault.setFault('updateLesson', 'Disk is read-only');
    await editor.update({ id, title: 'Abandoned edit' });
    ctx.vault.clearFaults();
    await editor.open(ctx.lessons.second.id);
    expect(editor.saveError).toBeNull();
    await editor.retryLastSave();
    expect(editor.activeLesson?.title).toBe('Second');

    // Autosave may flush the previous Lesson's draft after navigation.
    ctx.vault.setFault('updateLesson', 'Disk is read-only');
    await editor.update({ id, title: 'Late draft' });
    ctx.vault.clearFaults();
    expect(editor.saveError).toBeNull();
    await editor.retryLastSave();
    expect((await editor.open(id))?.title).toBe('Saved on retry');
  });

  it('keeps a failed save retryable on the displayed Lesson when opening another Lesson fails', async () => {
    const ctx = await createTestVault({
      seed: {
        lessons: [
          { key: 'first', title: 'First' },
          { key: 'second', title: 'Second' },
        ],
      },
    });
    const control = wrapVaultSnapshotControl(ctx.vault);
    const store = createVaultStore({ vault: control.vault, shell: ctx.shell });
    await store.initialize();
    const editor = store.lessonEditor;
    const id = ctx.lessons.first.id;
    await editor.open(id);

    ctx.vault.setFault('updateLesson', 'Disk is read-only');
    const saving = editor.update({ id, title: 'Saved on retry' });
    control.holdSnapshots(1);
    const opening = editor.open(ctx.lessons.second.id);
    expect(editor.activeLesson?.id).toBe(id);
    expect(editor.isSaving).toBe(true);

    await saving;
    expect(editor.isSaving).toBe(false);
    expect(editor.saveError).toBe('Disk is read-only');
    control.snapshotGates.shift()!(new Error('Could not open second Lesson'));
    expect(await opening).toBeNull();
    expect(editor.activeLesson?.id).toBe(id);
    expect(editor.saveError).toBe('Disk is read-only');

    ctx.vault.clearFaults();
    await editor.retryLastSave();
    expect(editor.saveError).toBeNull();
    expect(editor.activeLesson?.title).toBe('Saved on retry');
  });

  it('updates Lesson title, manages M:N Themes, surfaces save errors via fault injection, preserves Lessons on Theme delete, and preserves linked Assets on Lesson delete', async () => {
    const ctx = await createTestVault({
      vaultName: 'SpringVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
      },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    const created = await store.lessonEditor.create();
    expect(created).not.toBeNull();

    // Update title
    const updated = await store.lessonEditor.update({ id: created!.id, title: 'Listening Walk' });
    expect(updated?.title).toBe('Listening Walk');
    expect(store.lessonEditor.activeLesson?.title).toBe('Listening Walk');
    expect(store.lessonEditor.saveError).toBeNull();

    // Surface save error via withVaultFaults without wiping activeLesson or altering real SQLite
    ctx.vault.setFault('updateLesson', 'Disk is read-only');
    const failed = await store.lessonEditor.update({ id: created!.id, title: 'Will Fail' });
    expect(failed).toBeNull();
    expect(store.lessonEditor.saveError).toBe('Disk is read-only');
    expect(store.lessonEditor.activeLesson?.title).toBe('Listening Walk');
    const { activeLesson: persistedAfterFault } = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { activeLessonId: created!.id },
    });
    expect(persistedAfterFault?.title).toBe('Listening Walk');
    ctx.vault.setFault('updateLesson', null);

    // Assign to two Themes (M:N)
    const assigned = await store.lessonEditor.setThemes(created!.id, [
      ctx.themes.senses.id,
      ctx.themes.music.id,
    ]);
    expect(assigned?.themeIds).toEqual([ctx.themes.senses.id, ctx.themes.music.id]);

    // Narrow to only senses, then delete senses -> Lesson remains in All & Unassigned
    await store.lessonEditor.setThemes(created!.id, [ctx.themes.senses.id]);
    await store.deleteTheme(ctx.themes.senses.id);
    expect(store.lessonEditor.activeLesson?.themeIds).toEqual([]);

    await store.selectNav({ kind: 'unassigned' });
    expect(store.lessons.map((l) => l.id)).toEqual([created!.id]);

    // Link a real file Asset to the Lesson before deleting it (ADR-0003 retention check)
    const fixturePath = await ctx.createFixtureFile('listening_cards.pdf', {
      content: '%PDF-1.4 listening cards',
    });
    const imported = await store.import.importFiles({
      lessonId: created!.id,
      sourcePaths: [fixturePath],
    });
    expect(imported?.assets).toHaveLength(1);
    const linkedAsset = imported!.assets[0];
    const vaultAssetPath = path.join(ctx.vaultInfo!.path, linkedAsset.relativePath!);
    expect(fs.existsSync(vaultAssetPath)).toBe(true);

    // ADR-0003: Deleting Lesson removes only the Lesson; linked Asset stays intact & zero paths trashed
    await store.lessonEditor.open(created!.id);
    const deleted = await store.lessonEditor.delete(created!.id);
    expect(deleted).toBe(true);
    expect(store.lessonEditor.activeLesson).toBeNull();
    expect(store.lessons).toEqual([]);
    expect(store.activeVault?.lessonCount).toBe(0);
    expect(await ctx.trashedPaths()).toEqual([]);
    expect(fs.existsSync(vaultAssetPath)).toBe(true);
    const retainedAsset = store.assets.find((a) => a.id === linkedAsset.id);
    expect(retainedAsset).toBeDefined();
    expect(retainedAsset?.lessonIds).toEqual([]);
    expect(retainedAsset?.isMissing).toBe(false);
  });

  it('attaches and deduplicates Tags case-insensitively, prunes orphaned Tags, and composes Tag filtering with navSelection', async () => {
    const ctx = await createTestVault({
      vaultName: 'SpringVault',
      seed: {
        themes: [{ key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' }],
      },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    // Create one Lesson in The Senses and one Unassigned Lesson
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.senses.id });
    const sensesLesson = await store.lessonEditor.create();
    await store.selectNav({ kind: 'all' });
    const unassignedLesson = await store.lessonEditor.create();

    // Attach Tags with case-variant deduplication
    const afterFirst = await store.lessonEditor.attachTag(sensesLesson!.id, 'Songs/Tambourins');
    expect(afterFirst?.tags.map((t) => t.name)).toEqual(['Songs/Tambourins']);
    const songsTagId = afterFirst!.tags[0].id;

    const afterSecond = await store.lessonEditor.attachTag(unassignedLesson!.id, 'songs/tambourins');
    expect(afterSecond?.tags.map((t) => t.id)).toEqual([songsTagId]);
    expect(store.tags.map((t) => t.name)).toEqual(['Songs/Tambourins']);

    const afterCraft = await store.lessonEditor.attachTag(sensesLesson!.id, 'Craft');
    const craftTagId = afterCraft!.tags.find((t) => t.name === 'Craft')!.id;
    expect(store.tags.map((t) => t.name)).toEqual(['Craft', 'Songs/Tambourins']);

    // Filter by Songs/Tambourins in All Lessons -> both Lessons
    await store.selectTagFilter(songsTagId);
    expect(store.activeTag?.name).toBe('Songs/Tambourins');
    expect(store.lessons.length).toBe(2);

    // Compose with Theme(The Senses) -> only sensesLesson
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.senses.id });
    expect(store.activeTag?.id).toBe(songsTagId);
    expect(store.lessons.map((l) => l.id)).toEqual([sensesLesson!.id]);

    // Compose with Unassigned -> only unassignedLesson
    await store.selectNav({ kind: 'unassigned' });
    expect(store.lessons.map((l) => l.id)).toEqual([unassignedLesson!.id]);

    // Clear Tag filter -> back to all Unassigned
    await store.clearTagFilter();
    expect(store.activeTag).toBeNull();
    expect(store.lessons.map((l) => l.id)).toEqual([unassignedLesson!.id]);

    // Filter by Craft, then detach Craft from its only Lesson -> pruned & activeTag cleared
    await store.selectNav({ kind: 'all' });
    await store.selectTagFilter(craftTagId);
    expect(store.lessons.map((l) => l.id)).toEqual([sensesLesson!.id]);

    await store.lessonEditor.detachTag(sensesLesson!.id, craftTagId);
    expect(store.tags.map((t) => t.name)).toEqual(['Songs/Tambourins']);
    expect(store.activeTag).toBeNull();
    expect(store.lessons.length).toBe(2);
  });

  it('adds, edits, reorders, deletes, and cascades stateless Props on a Lesson', async () => {
    const ctx = await createTestVault({ vaultName: 'SpringVault' });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    const lesson = await store.lessonEditor.create();
    expect(lesson).not.toBeNull();
    expect(store.lessonEditor.activeLesson?.props).toEqual([]);

    // Add 3 Props in order
    const p1 = await store.lessonEditor.addProp(lesson!.id, '  Tambourine  ');
    const p2 = await store.lessonEditor.addProp(lesson!.id, 'Bongo Drums');
    const p3 = await store.lessonEditor.addProp(lesson!.id, 'Blindfolds');
    expect(p1?.label).toBe('Tambourine');
    expect(store.lessonEditor.activeLesson?.props.map((p) => p.label)).toEqual([
      'Tambourine',
      'Bongo Drums',
      'Blindfolds',
    ]);
    expect(store.lessonEditor.activeLesson?.props.map((p) => p.sortOrder)).toEqual([0, 1, 2]);

    // Reject blank Prop label and surface error
    const blank = await store.lessonEditor.addProp(lesson!.id, '   ');
    expect(blank).toBeNull();
    expect(store.lessonEditor.saveError).toMatch(/empty/i);

    // Edit Prop inline
    const updated = await store.lessonEditor.updateProp(p2!.id, 'Hand Bongo Drums');
    expect(updated?.label).toBe('Hand Bongo Drums');
    expect(store.lessonEditor.activeLesson?.props.map((p) => p.label)).toEqual([
      'Tambourine',
      'Hand Bongo Drums',
      'Blindfolds',
    ]);
    expect(store.lessonEditor.saveError).toBeNull();

    // Reorder Props and verify persistence across real SQLite reload
    const reordered = await store.lessonEditor.reorderProps(lesson!.id, [p3!.id, p1!.id, p2!.id]);
    expect(reordered).toBe(true);
    expect(store.lessonEditor.activeLesson?.props.map((p) => p.label)).toEqual([
      'Blindfolds',
      'Tambourine',
      'Hand Bongo Drums',
    ]);

    const reloadedStore = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await reloadedStore.initialize();
    await reloadedStore.lessonEditor.open(lesson!.id);
    expect(reloadedStore.lessonEditor.activeLesson?.props.map((p) => p.label)).toEqual([
      'Blindfolds',
      'Tambourine',
      'Hand Bongo Drums',
    ]);

    // Delete a single Prop
    const deletedProp = await store.lessonEditor.deleteProp(p1!.id);
    expect(deletedProp).toBe(true);
    expect(store.lessonEditor.activeLesson?.props.map((p) => p.label)).toEqual([
      'Blindfolds',
      'Hand Bongo Drums',
    ]);

    // Deleting the Lesson cascades and removes its Props
    const deletedLesson = await store.lessonEditor.delete(lesson!.id);
    expect(deletedLesson).toBe(true);
    const snapAfterDelete = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { activeLessonId: lesson!.id },
    });
    expect(snapAfterDelete.activeLesson).toBeNull();
    expect(snapAfterDelete.lessons.map((l) => l.id)).not.toContain(lesson!.id);
  });

  it('imports Assets preserving original filenames in asset-scoped folders, stages Trash toast without auto-trashing, handles import faults, trashes only on explicit action, and deletes/opens/reveals Assets', async () => {
    const ctx = await createTestVault({ vaultName: 'SpringVault' });
    const worksheetSrc = await ctx.createFixtureFile('desktop-1/worksheet.pdf', {
      sizeBytes: 125_000,
    });
    const songSrc = await ctx.createFixtureFile('desktop-1/song.mp3', {
      sizeBytes: 3_400_000,
    });
    ctx.shell.queueFileResponse([worksheetSrc, songSrc]);

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    const lesson = await store.lessonEditor.create();
    expect(lesson).not.toBeNull();

    // Simulated disk error during import via withVaultFaults leaves real Vault state untouched
    const faultSrc = await ctx.createFixtureFile('desktop-fault/fail.pdf', { sizeBytes: 1024 });
    ctx.vault.setFault('importFileAssets', 'Disk full while copying files');
    const failedImport = await store.import.importFiles({
      lessonId: lesson!.id,
      sourcePaths: [faultSrc],
    });
    expect(failedImport).toBeNull();
    expect(store.errorMessage).toBe('Disk full while copying files');
    expect(store.lessonEditor.activeLesson?.assets).toEqual([]);
    expect(store.activeVault?.assetCount).toBe(0);
    expect(store.import.pendingTrashOriginals).toBeNull();
    expect(await ctx.trashedPaths()).toEqual([]);
    ctx.vault.setFault('importFileAssets', null);

    // Pick and import two files
    const result = await store.import.pickAndImport({ lessonId: lesson!.id });
    expect(result?.assets.map((a) => a.filename)).toEqual(['worksheet.pdf', 'song.mp3']);
    expect(result?.assets.map((a) => a.sizeBytes)).toEqual([125_000, 3_400_000]);
    expect(store.lessonEditor.activeLesson?.assets.length).toBe(2);
    expect(store.activeVault?.assetCount).toBe(2);

    // Trash toast is staged with verified original paths, and nothing has been trashed yet
    expect(store.import.pendingTrashOriginals).toEqual({
      lessonId: lesson!.id,
      importedCount: 2,
      originalPaths: [worksheetSrc, songSrc],
    });
    expect(await ctx.trashedPaths()).toEqual([]);

    // Explicit Trash toast action trashes only those verified originals and clears toast
    const trashed = await store.import.trashPendingOriginals();
    expect(trashed).toBe(true);
    expect(await ctx.trashedPaths()).toEqual([worksheetSrc, songSrc]);
    expect(fs.existsSync(worksheetSrc)).toBe(false);
    expect(fs.existsSync(songSrc)).toBe(false);
    expect(store.import.pendingTrashOriginals).toBeNull();

    // ADR-0003: Re-importing duplicate filename preserves original filename inside distinct asset-scoped folder (NO "(2)" renaming)
    const duplicateWorksheetSrc = await ctx.createFixtureFile('desktop-2/worksheet.pdf', {
      sizeBytes: 64_000,
    });
    await store.import.importFiles({
      lessonId: lesson!.id,
      sourcePaths: [duplicateWorksheetSrc],
    });
    expect(store.lessonEditor.activeLesson?.assets.map((a) => a.filename)).toEqual([
      'worksheet.pdf',
      'song.mp3',
      'worksheet.pdf',
    ]);
    const firstWorksheet = store.lessonEditor.activeLesson!.assets[0];
    const secondWorksheet = store.lessonEditor.activeLesson!.assets[2];
    expect(firstWorksheet.id).not.toBe(secondWorksheet.id);
    expect(firstWorksheet.relativePath).toBe(`assets/${firstWorksheet.id}/worksheet.pdf`);
    expect(secondWorksheet.relativePath).toBe(`assets/${secondWorksheet.id}/worksheet.pdf`);
    expect(fs.existsSync(path.join(ctx.vaultInfo!.path, firstWorksheet.relativePath!))).toBe(true);
    expect(fs.existsSync(path.join(ctx.vaultInfo!.path, secondWorksheet.relativePath!))).toBe(true);
    expect(store.import.pendingTrashOriginals?.importedCount).toBe(1);

    // Dismissing toast leaves duplicate original untouched
    store.import.dismissTrashToast();
    expect(store.import.pendingTrashOriginals).toBeNull();
    expect(await ctx.trashedPaths()).toEqual([worksheetSrc, songSrc]);
    expect(fs.existsSync(duplicateWorksheetSrc)).toBe(true);

    // Open in Default App & Reveal in Finder (OS-only DesktopShellAdapter)
    await store.openAssetInDefaultApp(firstWorksheet.id);
    await store.revealAssetInFinder(firstWorksheet.id);
    expect(ctx.shell.getOpenedAssetIds()).toEqual([firstWorksheet.id]);
    expect(ctx.shell.getRevealedAssetIds()).toEqual([firstWorksheet.id]);

    // Delete first Asset moves its Vault file to Trash and removes from activeLesson
    const firstVaultFilePath = path.join(ctx.vaultInfo!.path, firstWorksheet.relativePath!);
    const deleted = await store.deleteAsset(firstWorksheet.id);
    expect(deleted).toBe(true);
    expect(await ctx.trashedPaths()).toEqual([worksheetSrc, songSrc, firstVaultFilePath]);
    expect(fs.existsSync(firstVaultFilePath)).toBe(false);
    expect(store.lessonEditor.activeLesson?.assets.map((a) => a.filename)).toEqual([
      'song.mp3',
      'worksheet.pdf',
    ]);
    expect(store.lessonEditor.activeLesson?.assets[1].id).toBe(secondWorksheet.id);
    expect(store.activeVault?.assetCount).toBe(2);
  });

  it('searches across title, aims, Props, Tags, and Assets, composes filters, and broadens via searchAllLessons', async () => {
    const ctx = await createTestVault({
      vaultName: 'SearchVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          {
            key: 'l1',
            title: 'Listening Walk',
            aimsMarkdown: 'Explore **auditory** cues outdoors.',
            themeKeys: ['senses'],
            tags: ['Songs/Tambourins'],
            props: ['Wooden Tambourine'],
          },
          {
            key: 'l2',
            title: 'Cloud Collage',
            aimsMarkdown: 'Glue fluffy cotton balls onto blue cardstock.',
            themeKeys: ['weather'],
            tags: ['Craft'],
            props: ['Safety Scissors'],
          },
          {
            key: 'l3',
            title: 'Unassigned Draft',
            aimsMarkdown: 'Quick circle warm-up.',
            props: ['Silk Scarves'],
          },
        ],
        fileAssets: [
          {
            key: 'a1',
            filename: 'forest_audio_clip.mp3',
            sizeBytes: 2048,
            lessonKey: 'l1',
          },
          {
            key: 'a2',
            filename: 'cumulus_worksheet.pdf',
            sizeBytes: 4096,
            lessonKey: 'l2',
          },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });
    expect(store.lessons).toHaveLength(3);

    // Search by title
    await store.setSearchQuery('listening');
    expect(store.searchQuery).toBe('listening');
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.l1.id]);

    // Search by aimsMarkdown
    await store.setSearchQuery('CARDSTOCK');
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.l2.id]);

    // Search by Prop label
    await store.setSearchQuery('silk scarves');
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.l3.id]);

    // Search by Tag name
    await store.setSearchQuery('tambourins');
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.l1.id]);

    // Search by Asset filename
    await store.setSearchQuery('cumulus_worksheet.pdf');
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.l2.id]);

    // Scope to Weather + Craft tag while searching for "tambourine" -> 0 matches
    const craftTagId = store.tags.find((t) => t.name === 'Craft')!.id;
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.weather.id });
    await store.selectTagFilter(craftTagId);
    await store.setSearchQuery('tambourine');
    expect(store.lessons).toHaveLength(0);

    // searchAllLessons keeps searchQuery, switches nav to 'all', and clears activeTagId
    await store.searchAllLessons();
    expect(store.navSelection).toEqual({ kind: 'all' });
    expect(store.activeTagId).toBeNull();
    expect(store.searchQuery).toBe('tambourine');
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.l1.id]);

    // clearSearch resets query and restores all lessons
    await store.clearSearch();
    expect(store.searchQuery).toBe('');
    expect(store.lessons).toHaveLength(3);
  });

  it('auto-selects cover Asset, supports explicit Set as Cover, resolves asset URLs, and falls back on delete', async () => {
    const ctx = await createTestVault({ vaultName: 'SpringVault' });
    const songSrc = await ctx.createFixtureFile('song.mp3', { content: 'ID3' });
    const worksheetSrc = await ctx.createFixtureFile('worksheet.pdf', { content: '%PDF-1.4' });
    const flashcardSrc = await ctx.createFixtureFile('flashcard.png', { content: 'PNG' });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    const lesson = await store.lessonEditor.create();
    expect(lesson).not.toBeNull();
    expect(store.lessonEditor.activeLesson?.coverAsset).toBeNull();

    // Import audio first -> still no visual cover
    await store.import.importFiles({ lessonId: lesson!.id, sourcePaths: [songSrc] });
    expect(store.lessonEditor.activeLesson?.coverAsset).toBeNull();
    expect(store.lessons[0]?.coverAsset).toBeNull();

    // Import PDF then PNG -> earliest visual (PDF) auto-selected as cover
    await store.import.importFiles({
      lessonId: lesson!.id,
      sourcePaths: [worksheetSrc, flashcardSrc],
    });
    const pdfAsset = store.lessonEditor.activeLesson!.assets.find((a) => a.kind === 'pdf')!;
    const imgAsset = store.lessonEditor.activeLesson!.assets.find((a) => a.kind === 'image')!;
    const audioAsset = store.lessonEditor.activeLesson!.assets.find((a) => a.kind === 'audio')!;

    expect(store.lessonEditor.activeLesson?.coverAsset?.id).toBe(pdfAsset.id);
    expect(store.lessons[0]?.coverAsset?.id).toBe(pdfAsset.id);

    // resolveAssetUrl builds an asset URL for relativePath under active Vault
    const imgUrl = store.resolveAssetUrl(imgAsset.relativePath!);
    expect(imgUrl).toContain('asset://');
    expect(imgUrl).toContain(
      encodeURIComponent(`${ctx.vaultInfo!.path}/${imgAsset.relativePath}`)
    );

    // Explicitly Set as Cover to image -> updates activeLesson and lessons list immediately
    const updated = await store.lessonEditor.setCoverAsset(lesson!.id, imgAsset.id);
    expect(updated?.coverAssetId).toBe(imgAsset.id);
    expect(store.lessonEditor.activeLesson?.coverAsset?.id).toBe(imgAsset.id);
    expect(store.lessons[0]?.coverAsset?.id).toBe(imgAsset.id);

    // Rejects setting non-visual audio asset as cover
    const rejected = await store.lessonEditor.setCoverAsset(lesson!.id, audioAsset.id);
    expect(rejected).toBeNull();
    expect(store.errorMessage).toMatch(/image, pdf, and office/i);
    store.clearError();

    // Deleting current cover image falls back to PDF immediately in both detail & grid summary
    await store.deleteAsset(imgAsset.id);
    expect(store.lessonEditor.activeLesson?.coverAssetId).toBeNull();
    expect(store.lessonEditor.activeLesson?.coverAsset?.id).toBe(pdfAsset.id);
    expect(store.lessons[0]?.coverAsset?.id).toBe(pdfAsset.id);
  });

  it('queues Lessons across Themes into an ephemeral Bundle, reorders, tracks WeChat size tiers with sparse files, exports a real ZIP with missing-Asset warnings, handles export faults, and clears on Vault switch', async () => {
    const ctx = await createTestVault({
      vaultName: 'SpringVault',
      exportDate: '2026-11-30',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'ear', color: 'amber' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          {
            key: 'small',
            title: 'Listening Walk',
            themeKeys: ['senses'],
            props: ['Blindfolds'],
          },
          {
            key: 'medium',
            title: 'Rainstorm Video Pack',
            themeKeys: ['weather'],
            props: ['Rainstick'],
          },
          {
            key: 'huge',
            title: 'Full Term Pack',
            themeKeys: ['weather'],
            props: ['Parachute'],
          },
        ],
        fileAssets: [
          { key: 'smallPdf', filename: 'small.pdf', sizeBytes: 20 * MB, lessonKey: 'small' },
          { key: 'rainMp3', filename: 'rain.mp3', sizeBytes: 110 * MB, lessonKey: 'medium' },
          { key: 'hugeZip', filename: 'huge.zip', sizeBytes: 100 * MB, lessonKey: 'huge' },
          {
            key: 'missingPdf',
            filename: 'lost_cards.pdf',
            sizeBytes: 5 * MB,
            lessonKey: 'huge',
            missingOnDisk: true,
          },
        ],
      },
    });
    const fallVaultInfo = await createSecondaryVault(ctx, 'FallVault');

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    // Select first Theme and add small -> green (< 100 MB)
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.senses.id });
    expect(store.bundle.drawerOpen).toBe(false);
    store.bundle.toggleDrawer();
    expect(store.bundle.drawerOpen).toBe(true);
    await store.bundle.toggleLesson(store.lessons[0]);
    expect(store.bundle.items.map((l) => l.id)).toEqual([ctx.lessons.small.id]);
    expect(store.bundle.lessonIds).toEqual([ctx.lessons.small.id]);
    expect(store.bundle.sizeTier).toBe('green');
    expect(store.bundle.estimate.totalBytes).toBeGreaterThanOrEqual(20 * MB);
    expect(store.bundle.estimate.totalBytes).toBeLessThan(100 * MB);

    // Switch to second Theme and add medium -> amber (~130 MB)
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.weather.id });
    const medium = store.lessons.find((l) => l.id === ctx.lessons.medium.id)!;
    const huge = store.lessons.find((l) => l.id === ctx.lessons.huge.id)!;
    await store.bundle.toggleLesson(medium);
    expect(store.bundle.items.map((l) => l.id)).toEqual([
      ctx.lessons.small.id,
      ctx.lessons.medium.id,
    ]);
    expect(store.bundle.sizeTier).toBe('amber');
    expect(store.bundle.estimate.totalBytes).toBeGreaterThanOrEqual(130 * MB);
    expect(store.bundle.estimate.totalBytes).toBeLessThan(200 * MB);

    // Add huge -> red (> 200 MB) and reports missing Asset from real disk unlink
    await store.bundle.toggleLesson(huge);
    expect(store.bundle.sizeTier).toBe('red');
    expect(store.bundle.estimate.totalBytes).toBeGreaterThan(210 * MB);
    expect(store.bundle.estimate.missingAssets).toHaveLength(1);
    expect(store.bundle.estimate.missingAssets[0]).toMatchObject({
      lessonId: ctx.lessons.huge.id,
      assetId: ctx.assets.missingPdf.id,
      filename: 'lost_cards.pdf',
    });

    // Reorder queue
    store.bundle.reorder([ctx.lessons.huge.id, ctx.lessons.small.id, ctx.lessons.medium.id]);
    expect(store.bundle.items.map((l) => l.id)).toEqual([
      ctx.lessons.huge.id,
      ctx.lessons.small.id,
      ctx.lessons.medium.id,
    ]);

    // Simulated disk error during Bundle export via withVaultFaults writes nothing to disk
    ctx.vault.setFault('exportBundleZip', 'Downloads folder is not writable');
    const failedExport = await store.bundle.exportZip();
    expect(failedExport).toBeNull();
    expect(store.bundle.exportError).toBe('Downloads folder is not writable');
    expect(store.bundle.lastExport).toBeNull();
    expect(fs.readdirSync(ctx.paths.exportsDir)).toEqual([]);
    store.bundle.clearExportError();
    expect(store.bundle.exportError).toBeNull();
    ctx.vault.setFault('exportBundleZip', null);

    // Real export still succeeds even when red (> 200 MB), writing a real ZIP in queue order
    const exported = await store.bundle.exportZip();
    expect(exported).not.toBeNull();
    expect(exported?.zipFilename).toBe('Week_Prep_2026-11-30.zip');
    expect(exported?.lessonCount).toBe(3);
    expect(exported?.assetCount).toBe(3);
    expect(exported?.missingAssets).toHaveLength(1);
    expect(store.bundle.lastExport?.zipFilename).toBe('Week_Prep_2026-11-30.zip');
    expect(store.bundle.lastExportRevealed).toBe(true);
    expect(ctx.shell.getRevealedPaths()).toEqual([exported!.zipPath]);
    expect(fs.existsSync(exported!.zipPath)).toBe(true);
    const entryNames = readZipEntryNames(exported!.zipPath);
    expect(entryNames).toEqual([
      'Lesson Prep Guide (2026-11-30).pdf',
      '01_Full_Term_Pack/huge.zip',
      '02_Listening_Walk/small.pdf',
      '03_Rainstorm_Video_Pack/rain.mp3',
    ]);
    expect(entryNames.some((n) => n.endsWith('.txt'))).toBe(false);
    const pdfText = readZipTextEntry(exported!.zipPath, 'Lesson Prep Guide (2026-11-30).pdf');
    expect(pdfText).toContain('Full Term Pack');
    expect(pdfText).toContain('Listening Walk');
    expect(pdfText).toContain('Rainstorm Video Pack');

    // Switching Vault clears ephemeral Bundle state and updates stateless resolveAssetUrl
    ctx.shell.queueFolderResponse(fallVaultInfo.path);
    await store.openExistingVault();
    expect(store.activeVault?.path).toBe(fallVaultInfo.path);
    expect(store.bundle.items).toEqual([]);
    expect(store.bundle.drawerOpen).toBe(false);
    expect(store.bundle.estimate.totalBytes).toBe(0);
    expect(store.bundle.lastExport).toBeNull();
    expect(store.bundle.lastExportRevealed).toBe(false);
    expect(store.resolveAssetUrl('assets/example/test.pdf')).toContain(
      encodeURIComponent(`${fallVaultInfo.path}/assets/example/test.pdf`)
    );
  });

  it('keeps Bundle export succeeded when Finder reveal fails and allows manual retry via DesktopShellAdapter', async () => {
    const ctx = await createTestVault({
      vaultName: 'BundleRevealRetryVault',
      exportDate: '2026-11-30',
      seed: {
        lessons: [{ key: 'senses', title: 'Listening Walk' }],
        fileAssets: [
          { key: 'card', filename: 'card.pdf', content: 'pdf-bytes', lessonKey: 'senses' },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });
    await store.bundle.toggleLesson(store.lessons[0]);

    ctx.shell.setRevealPathError('Finder process is not responding');
    const exported = await store.bundle.exportZip();

    // ZIP succeeded on disk and lastExport remains populated despite Finder failure
    expect(exported).not.toBeNull();
    expect(fs.existsSync(exported!.zipPath)).toBe(true);
    expect(store.bundle.lastExport?.zipFilename).toBe('Week_Prep_2026-11-30.zip');
    expect(store.bundle.lastExportRevealed).toBe(false);
    expect(store.bundle.exportError).toMatch(/Week_Prep_2026-11-30\.zip/);
    expect(store.bundle.exportError).toMatch(/Finder process is not responding/);
    expect(ctx.shell.getRevealedPaths()).toEqual([]);

    // Manual retry succeeds once Finder recovers
    ctx.shell.setRevealPathError(null);
    await store.bundle.revealLastExport();
    expect(ctx.shell.getRevealedPaths()).toEqual([exported!.zipPath]);
    expect(store.bundle.lastExportRevealed).toBe(true);
    expect(store.bundle.exportError).toBeNull();

    // Dismissing the export card while a manual reveal is in flight must not surface a stale error
    let rejectReveal!: (err: Error) => void;
    vi.spyOn(ctx.shell, 'revealPathInFinder').mockImplementationOnce(
      () =>
        new Promise<void>((_resolve, reject) => {
          rejectReveal = reject;
        })
    );
    const pendingReveal = store.bundle.revealLastExport();
    store.bundle.dismissExportResult();
    rejectReveal(new Error('Stale Finder error'));
    await pendingReveal;
    expect(store.bundle.lastExport).toBeNull();
    expect(store.bundle.exportError).toBeNull();
  });

  it('updates queued Bundle item thumbnail when Lesson Cover Asset changes', async () => {
    const ctx = await createTestVault({
      vaultName: 'CoverVault',
      seed: {
        lessons: [{ key: 'autumn', title: 'Autumn Leaves' }],
        fileAssets: [
          { key: 'leaf1', filename: 'leaf1.png', sizeBytes: 1024, lessonKey: 'autumn' },
          { key: 'leaf2', filename: 'leaf2.png', sizeBytes: 2048, lessonKey: 'autumn' },
        ],
        coverAssets: [{ lessonKey: 'autumn', assetKey: 'leaf1' }],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });
    await store.bundle.toggleLesson(store.lessons[0]);
    expect(store.bundle.items[0].coverAsset?.id).toBe(ctx.assets.leaf1.id);

    await store.lessonEditor.setCoverAsset(ctx.lessons.autumn.id, ctx.assets.leaf2.id);

    expect(store.bundle.items[0].coverAssetId).toBe(ctx.assets.leaf2.id);
    expect(store.bundle.items[0].coverAsset?.id).toBe(ctx.assets.leaf2.id);
    expect(store.bundle.items[0].coverAsset?.filename).toBe('leaf2.png');
  });

  it('estimates live Bundle size tiers and exports group subfolders with missing-file group context for Lessons linked to Asset Groups', async () => {
    const ctx = await createTestVault({
      vaultName: 'GroupBundleVault',
      exportDate: '2026-11-30',
      seed: {
        lessons: [{ key: 'winter', title: 'Winter Craft' }],
        fileAssets: [
          { key: 'body', filename: 'body.pdf', sizeBytes: 4096 },
          { key: 'video', filename: 'craft_demo.mp4', sizeBytes: 120 * MB },
          { key: 'missingHat', filename: 'hat_template.pdf', sizeBytes: 1024 },
        ],
        textAssets: [{ key: 'tips', title: 'Glue Tips', notesMarkdown: 'Use glue sticks.' }],
      },
    });

    const group = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [
          ctx.assets.body.id,
          ctx.assets.video.id,
          ctx.assets.missingHat.id,
          ctx.assets.tips.id,
        ],
      },
    });
    await ctx.vault.mutate({
      op: 'updateAssetGroup',
      input: {
        id: group.id,
        notesMarkdown: 'Pre-cut circles before class.',
      },
    });
    await ctx.unlinkAssetFile(ctx.assets.missingHat);
    await ctx.vault.mutate({
      op: 'linkAssetGroupsToLesson',
      lessonId: ctx.lessons.winter.id,
      groupIds: [group.id],
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });
    await store.bundle.toggleLesson(store.lessons[0]);

    expect(store.bundle.sizeTier).toBe('amber');
    expect(store.bundle.estimate.assetCount).toBe(2);
    expect(store.bundle.estimate.totalBytes).toBeGreaterThanOrEqual(120 * MB);
    expect(store.bundle.estimate.missingAssets).toEqual([
      {
        lessonId: ctx.lessons.winter.id,
        lessonTitle: 'Winter Craft',
        assetGroupId: group.id,
        assetGroupTitle: 'Snowman Craft',
        assetId: ctx.assets.missingHat.id,
        filename: 'hat_template.pdf',
      },
    ]);

    const exported = await store.bundle.exportZip();
    expect(exported).not.toBeNull();
    expect(exported?.assetCount).toBe(2);
    expect(exported?.missingAssets).toEqual([
      {
        lessonId: ctx.lessons.winter.id,
        lessonTitle: 'Winter Craft',
        assetGroupId: group.id,
        assetGroupTitle: 'Snowman Craft',
        assetId: ctx.assets.missingHat.id,
        filename: 'hat_template.pdf',
      },
    ]);
    const entryNames = readZipEntryNames(exported!.zipPath);
    expect(entryNames).toEqual([
      'Lesson Prep Guide (2026-11-30).pdf',
      '01_Winter_Craft/Snowman_Craft/body.pdf',
      '01_Winter_Craft/Snowman_Craft/craft_demo.mp4',
    ]);
    expect(entryNames.some((n) => n.endsWith('.txt'))).toBe(false);
    const pdfText = readZipTextEntry(exported!.zipPath, 'Lesson Prep Guide (2026-11-30).pdf');
    expect(pdfText).toContain('Winter Craft');
    expect(pdfText).toContain('Snowman Craft');
  });

  it('snapshots Lesson Themes on import, unlinks Assets with cover fallback, preserves Assets on Lesson/Theme deletion, and browses Assets across scopes', async () => {
    const ctx = await createTestVault({
      vaultName: 'ReusableVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
      },
    });
    const treeSrc = await ctx.createFixtureFile('tree.pdf', { content: '%PDF-1.4 tree' });
    const starSrc = await ctx.createFixtureFile('star.png', { content: 'PNG star' });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    // Create a Lesson inside Christmas and import two visual files
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.christmas.id });
    const lesson = await store.lessonEditor.create();
    expect(lesson).not.toBeNull();

    const imported = await store.import.importFiles({
      lessonId: lesson!.id,
      sourcePaths: [treeSrc, starSrc],
    });
    expect(imported?.assets.length).toBe(2);
    const [pdfAsset, imgAsset] = imported!.assets;

    // Newly imported Assets snapshotted Christmas Theme
    expect(pdfAsset.themeIds).toEqual([ctx.themes.christmas.id]);
    expect(imgAsset.themeIds).toEqual([ctx.themes.christmas.id]);

    // Editing Lesson Themes later does NOT alter already-snapshotted Asset Themes
    await store.lessonEditor.setThemes(lesson!.id, [ctx.themes.music.id]);

    // Explicitly set star.png as cover, then unlink it -> falls back to tree.pdf without trashing
    await store.lessonEditor.setCoverAsset(lesson!.id, imgAsset.id);
    expect(store.lessonEditor.activeLesson?.coverAsset?.id).toBe(imgAsset.id);

    const unlinked = await store.lessonEditor.unlinkAsset(lesson!.id, imgAsset.id);
    expect(unlinked).toBe(true);
    expect(store.lessonEditor.activeLesson?.assets.map((a) => a.id)).toEqual([pdfAsset.id]);
    expect(store.lessonEditor.activeLesson?.coverAssetId).toBeNull();
    expect(store.lessonEditor.activeLesson?.coverAsset?.id).toBe(pdfAsset.id);
    expect(await ctx.trashedPaths()).toEqual([]);

    // Switch to Assets tab under Christmas -> both snapshotted Assets are present
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.christmas.id });
    await store.setActiveTab('assets');
    expect(store.activeTab).toBe('assets');
    expect(store.assets.map((a) => a.id).sort()).toEqual([pdfAsset.id, imgAsset.id].sort());

    const christmasTheme = store.themes.find((t) => t.id === ctx.themes.christmas.id);
    expect(christmasTheme?.assetCount).toBe(2);

    // ADR-0003: Deleting the Lesson keeps pdfAsset intact in the Vault (0 linked Lessons, 0 trashed paths)
    await store.lessonEditor.delete(lesson!.id);
    expect(await ctx.trashedPaths()).toEqual([]);
    await store.setActiveTab('assets');
    expect(store.assets.length).toBe(2);
    expect(store.assets.every((a) => a.lessonIds.length === 0)).toBe(true);

    // Deleting Christmas Theme preserves both Assets and moves them to Unassigned
    await store.deleteTheme(ctx.themes.christmas.id);
    await store.selectNav({ kind: 'unassigned' });
    expect(store.assets.length).toBe(2);
  });

  it('imports standalone file Assets inheriting active Theme and active Tag filters in both Copy and Move modes', async () => {
    const ctx = await createTestVault({
      vaultName: 'ImportVault',
      seed: {
        themes: [{ key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' }],
        // Seed an unassigned text Asset so real SQLite tags ('Worksheet', 'Craft') exist to filter by
        textAssets: [{ key: 'seedTags', title: 'Tag Seed Note', tagNames: ['Worksheet', 'Craft'] }],
      },
    });
    const snowmanSrc = await ctx.createFixtureFile('downloads/snowman.pdf', {
      content: '%PDF-1.4 snowman',
    });
    const reindeerSrc = await ctx.createFixtureFile('downloads/reindeer.png', {
      content: 'PNG reindeer',
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const worksheetTagId = store.tags.find((t) => t.name === 'Worksheet')!.id;

    await store.selectNav({ kind: 'theme', themeId: ctx.themes.christmas.id });
    await store.setActiveTab('assets');
    await store.setAssetFilterTagIds([worksheetTagId]);

    // Copy mode: inherits Christmas + Worksheet, stages opt-in trash toast, does NOT trash yet
    const copyResult = await store.import.importFiles({
      lessonId: null,
      sourcePaths: [snowmanSrc],
      moveOriginals: false,
    });
    expect(copyResult?.assets.length).toBe(1);
    expect(copyResult?.assets[0].themeIds).toEqual([ctx.themes.christmas.id]);
    expect(copyResult?.assets[0].tags.map((t) => t.name)).toEqual(['Worksheet']);
    expect(copyResult?.assets[0].lessonIds).toEqual([]);
    expect(store.import.pendingTrashOriginals).toEqual({
      lessonId: null,
      importedCount: 1,
      originalPaths: [snowmanSrc],
    });
    expect(store.import.moveNotice).toBeNull();
    expect(await ctx.trashedPaths()).toEqual([]);

    // Opt-in trash works for standalone imports too
    const trashed = await store.import.trashPendingOriginals();
    expect(trashed).toBe(true);
    expect(await ctx.trashedPaths()).toEqual([snowmanSrc]);
    expect(fs.existsSync(snowmanSrc)).toBe(false);
    expect(store.import.pendingTrashOriginals).toBeNull();

    // Move mode: trashes immediately, suppresses opt-in toast, sets clean move confirmation notice
    const moveResult = await store.import.importFiles({
      lessonId: null,
      sourcePaths: [reindeerSrc],
      moveOriginals: true,
    });
    expect(moveResult?.assets.length).toBe(1);
    expect(moveResult?.trashedOriginalCount).toBe(1);
    expect(moveResult?.verifiedOriginalPaths).toEqual([]);
    expect(store.import.pendingTrashOriginals).toBeNull();
    expect(store.import.moveNotice).toEqual({ importedCount: 1, trashedCount: 1 });
    expect(await ctx.trashedPaths()).toEqual([snowmanSrc, reindeerSrc]);
    expect(fs.existsSync(reindeerSrc)).toBe(false);
    store.import.dismissMoveNotice();
    expect(store.import.moveNotice).toBeNull();
  });

  it('filters Assets by scoped Tags (AND), kind, Unused, and synchronized search with Search All Assets', async () => {
    const ctx = await createTestVault({
      vaultName: 'FilterVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
        ],
        lessons: [
          {
            key: 'holiday',
            title: 'Holiday Circle',
            aimsMarkdown: 'Warm-up songs.',
            themeKeys: ['christmas'],
            tags: ['LessonOnly'],
          },
        ],
        // textAssets are seeded before fileAssets, so treePdf has a strictly newer updatedAt than freezeGame
        textAssets: [
          {
            key: 'looseNote',
            title: 'Quick Icebreaker',
            notesMarkdown: 'Stand in a circle and wave.',
            tagNames: ['Draft'],
          },
          {
            key: 'freezeGame',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze when jingle bells stop.',
            themeKeys: ['christmas'],
            tagNames: ['Craft', 'Game'],
          },
        ],
        fileAssets: [
          {
            key: 'rainSong',
            filename: 'raindrop.mp3',
            title: 'Raindrop Song',
            notesMarkdown: 'Clap along slowly.',
            sizeBytes: 4096,
            themeKeys: ['weather'],
            tagNames: ['Song'],
          },
          {
            key: 'treePdf',
            filename: 'scan_04.pdf',
            title: 'Origami Paper Tree',
            notesMarkdown: 'Fold along the gold dotted line.',
            sizeBytes: 2048,
            themeKeys: ['christmas'],
            tagNames: ['Craft', 'Worksheet'],
            lessonKey: 'holiday',
          },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    // Expanded Lesson search matches linked Asset display title and notes
    await store.setSearchQuery('Origami Paper Tree');
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.holiday.id]);
    await store.setSearchQuery('gold dotted line');
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.holiday.id]);
    await store.clearSearch();

    // Switch to Assets tab under Christmas -> scopedAssetTags lists only Christmas Asset tags
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.christmas.id });
    await store.setActiveTab('assets');
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual(['Craft', 'Game', 'Worksheet']);
    expect(store.assets.map((a) => a.id)).toEqual([ctx.assets.treePdf.id, ctx.assets.freezeGame.id]);

    const craftTagId = store.scopedAssetTags.find((t) => t.name === 'Craft')!.id;
    const gameTagId = store.scopedAssetTags.find((t) => t.name === 'Game')!.id;

    // Toggle #Craft -> matches both Christmas assets, and scopedAssetTags stays intact
    await store.toggleAssetFilterTag(craftTagId);
    expect(store.assetFilterTagIds).toEqual([craftTagId]);
    expect(store.assets.map((a) => a.id)).toEqual([ctx.assets.treePdf.id, ctx.assets.freezeGame.id]);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual(['Craft', 'Game', 'Worksheet']);

    // Add #Game -> AND matching narrows to only freezeGame, scopedAssetTags still shows all 3
    await store.toggleAssetFilterTag(gameTagId);
    expect(store.assetFilterTagIds).toEqual([craftTagId, gameTagId]);
    expect(store.assets.map((a) => a.id)).toEqual([ctx.assets.freezeGame.id]);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual(['Craft', 'Game', 'Worksheet']);

    // Clear filters -> restores all Christmas assets
    await store.clearAssetFilters();
    expect(store.assetFilterTagIds).toEqual([]);
    expect(store.assetFilterKind).toBeNull();
    expect(store.assetUnusedOnly).toBe(false);
    expect(store.assets.map((a) => a.id)).toEqual([ctx.assets.treePdf.id, ctx.assets.freezeGame.id]);

    // Kind filter: pdf -> only treePdf
    await store.setAssetFilterKind('pdf');
    expect(store.assets.map((a) => a.id)).toEqual([ctx.assets.treePdf.id]);

    // Combine with Unused -> 0 matches because treePdf is linked to holiday
    await store.toggleAssetUnusedOnly();
    expect(store.assetUnusedOnly).toBe(true);
    expect(store.assets).toEqual([]);

    // Switch kind to All (null) with Unused still active -> only freezeGame
    await store.setAssetFilterKind(null);
    expect(store.assets.map((a) => a.id)).toEqual([ctx.assets.freezeGame.id]);

    // Search for "raindrop" while scoped to Christmas + Unused -> 0 matches
    await store.setSearchQuery('raindrop');
    expect(store.assets).toEqual([]);

    // searchAllAssets resets Theme + Asset filters while keeping searchQuery
    await store.searchAllAssets();
    expect(store.navSelection).toEqual({ kind: 'all' });
    expect(store.assetFilterTagIds).toEqual([]);
    expect(store.assetFilterKind).toBeNull();
    expect(store.assetUnusedOnly).toBe(false);
    expect(store.searchQuery).toBe('raindrop');
    expect(store.assets.map((a) => a.id)).toEqual([ctx.assets.rainSong.id]);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual([
      'Craft',
      'Draft',
      'Game',
      'Song',
      'Worksheet',
    ]);
  });

  it('links existing Assets to a Lesson without duplicates, auto-selects cover thumbnail, refreshes Assets, and updates Bundle estimate', async () => {
    const ctx = await createTestVault({
      vaultName: 'LinkVault',
      seed: {
        themes: [{ key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' }],
        lessons: [{ key: 'holiday', title: 'Holiday Circle', themeKeys: ['christmas'] }],
        textAssets: [
          {
            key: 'freezeGame',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze when the bells stop.',
            themeKeys: ['christmas'],
            tagNames: ['Game'],
          },
        ],
        fileAssets: [
          {
            key: 'treePdf',
            filename: 'tree.pdf',
            title: 'Origami Tree',
            notesMarkdown: 'Fold carefully',
            sizeBytes: MB,
            themeKeys: ['christmas'],
            tagNames: ['Craft'],
          },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    // Add lesson to Bundle and open it
    await store.bundle.toggleLesson(store.lessons[0]);
    const bytesBefore = store.bundle.estimate.totalBytes;
    expect(store.bundle.estimate.assetCount).toBe(0);

    await store.lessonEditor.open(ctx.lessons.holiday.id);
    expect(store.lessonEditor.activeLesson?.assets).toEqual([]);
    expect(store.lessonEditor.activeLesson?.coverAsset).toBeNull();

    // Link both existing Assets (passing a duplicate ID to verify deduplication)
    const updated = await store.lessonEditor.linkItems(ctx.lessons.holiday.id, {
      assetIds: [ctx.assets.treePdf.id, ctx.assets.freezeGame.id, ctx.assets.treePdf.id],
      assetGroupIds: [],
    });
    expect(updated).not.toBeNull();
    expect(store.lessonEditor.activeLesson?.assets.map((a) => a.id)).toEqual([
      ctx.assets.treePdf.id,
      ctx.assets.freezeGame.id,
    ]);
    expect(store.lessonEditor.activeLesson?.coverAsset?.id).toBe(ctx.assets.treePdf.id);
    expect(store.lessons[0]?.coverAsset?.id).toBe(ctx.assets.treePdf.id);
    expect(store.bundle.items[0]?.coverAsset?.id).toBe(ctx.assets.treePdf.id);

    // Bundle estimate updated with the newly linked 1 MB PDF
    expect(store.bundle.estimate.assetCount).toBe(1);
    expect(store.bundle.estimate.totalBytes).toBeGreaterThan(bytesBefore);

    // Assets list refreshed with updated lessonIds
    const refreshedPdf = store.assets.find((a) => a.id === ctx.assets.treePdf.id);
    expect(refreshedPdf?.lessonIds).toEqual([ctx.lessons.holiday.id]);
  });

  it('estimates Bundle size with nominal text overhead for text Assets without flagging them as missing', async () => {
    const ctx = await createTestVault({
      vaultName: 'TextBundleVault',
      seed: {
        lessons: [
          { key: 'empty', title: 'Baseline Lesson' },
          { key: 'withText', title: 'Text & File Lesson' },
        ],
        textAssets: [
          {
            key: 'textAsset',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Play holiday music and freeze when paused.',
            lessonKey: 'withText',
          },
        ],
        fileAssets: [
          {
            key: 'pdf',
            filename: 'craft.pdf',
            title: 'Craft Template',
            notesMarkdown: 'Print on A4 cardstock.',
            sizeBytes: 4096,
            lessonKey: 'withText',
          },
          {
            key: 'missing',
            filename: 'missing.mp3',
            title: 'Missing Audio',
            sizeBytes: 2048,
            lessonKey: 'withText',
            missingOnDisk: true,
          },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    const emptyLesson = store.lessons.find((l) => l.id === ctx.lessons.empty.id)!;
    const withTextLesson = store.lessons.find((l) => l.id === ctx.lessons.withText.id)!;

    await store.bundle.toggleLesson(emptyLesson);
    const baselineBytes = store.bundle.estimate.totalBytes;
    expect(store.bundle.estimate.assetCount).toBe(0);
    expect(store.bundle.estimate.missingAssets).toEqual([]);

    store.bundle.clear();
    await store.bundle.toggleLesson(withTextLesson);

    expect(store.bundle.estimate.assetCount).toBe(1);
    expect(store.bundle.estimate.missingAssets).toHaveLength(1);
    expect(store.bundle.estimate.missingAssets[0].filename).toBe('missing.mp3');
    // Must exceed baseline + binary file size (4096) due to text Asset nominal overhead + file notes
    expect(store.bundle.estimate.totalBytes).toBeGreaterThan(baselineBytes + 4096);
  });

  it('creates text Assets, inspects and live-syncs edits across Lessons, manages Themes/Tags, and deletes Assets with cleanup', async () => {
    const ctx = await createTestVault({
      vaultName: 'InspectorVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [{ key: 'holiday', title: 'Holiday Circle', themeKeys: ['christmas'] }],
        fileAssets: [
          {
            key: 'pdf',
            filename: 'scan_04.pdf',
            sizeBytes: 2048,
            themeKeys: ['christmas'],
            lessonKey: 'holiday',
          },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    // 1. Create a standalone text Asset under Christmas with tags
    const standalone = await store.createTextAsset({
      title: 'Christmas Freeze Dance',
      notesMarkdown: 'Freeze when the music stops!',
      themeIds: [ctx.themes.christmas.id],
      tagNames: ['Game', 'Movement'],
      lessonId: null,
    });
    expect(standalone).not.toBeNull();
    expect(standalone?.kind).toBe('text');
    expect(standalone?.themeIds).toEqual([ctx.themes.christmas.id]);
    expect(standalone?.tags.map((t) => t.name)).toEqual(['Game', 'Movement']);
    expect(store.assets.some((a) => a.id === standalone!.id)).toBe(true);
    expect(store.tags.map((t) => t.name)).toEqual(['Game', 'Movement']);

    // 2. Open Lesson and create a text Asset inside it -> snapshots Lesson's Themes when omitted
    await store.lessonEditor.open(ctx.lessons.holiday.id);
    const inLessonText = await store.createTextAsset({
      title: 'Sleigh Bell Echo',
      notesMarkdown: 'Shake bells in rhythm.',
      tagNames: ['game'],
      lessonId: ctx.lessons.holiday.id,
    });
    expect(inLessonText).not.toBeNull();
    expect(inLessonText?.themeIds).toEqual([ctx.themes.christmas.id]);
    expect(inLessonText?.lessonIds).toEqual([ctx.lessons.holiday.id]);
    expect(store.lessonEditor.activeLesson?.assets.some((a) => a.id === inLessonText!.id)).toBe(true);

    // 3. Inspect pdf while holiday is open -> edit title, notes, Themes, Tags -> live sync everywhere
    const pdfId = ctx.assets.pdf.id;
    const pdfAsset = store.lessonEditor.activeLesson!.assets.find((a) => a.id === pdfId)!;
    await store.inspector.open(pdfAsset);
    expect(store.inspector.asset?.id).toBe(pdfId);
    expect(store.inspector.lessons.map((l) => l.id)).toEqual([ctx.lessons.holiday.id]);

    await store.inspector.updateAsset({
      id: pdfId,
      title: 'Paper Tree Template',
      notesMarkdown: 'Fold along **dotted** lines.',
    });
    expect(store.inspector.asset?.title).toBe('Paper Tree Template');
    expect(store.inspector.asset?.filename).toBe('scan_04.pdf');
    expect(store.lessonEditor.activeLesson?.assets.find((a) => a.id === pdfId)?.title).toBe(
      'Paper Tree Template'
    );
    expect(store.lessonEditor.activeLesson?.assets.find((a) => a.id === pdfId)?.notesMarkdown).toBe(
      'Fold along **dotted** lines.'
    );
    expect(store.assets.find((a) => a.id === pdfId)?.title).toBe('Paper Tree Template');

    await store.inspector.setThemes(pdfId, [ctx.themes.christmas.id, ctx.themes.music.id]);
    expect(store.inspector.asset?.themeIds).toEqual([ctx.themes.christmas.id, ctx.themes.music.id]);
    expect(store.lessonEditor.activeLesson?.assets.find((a) => a.id === pdfId)?.themeIds).toEqual([
      ctx.themes.christmas.id,
      ctx.themes.music.id,
    ]);

    const tagged = await store.inspector.attachTag(pdfId, 'Craft');
    expect(tagged?.tags.map((t) => t.name)).toEqual(['Craft']);
    expect(store.tags.some((t) => t.name === 'Craft')).toBe(true);

    // 4. Jump to Lesson from Inspector closes Inspector and opens the Lesson
    await store.setActiveTab('assets');
    await store.inspector.open(store.assets.find((a) => a.id === pdfId)!);
    await store.inspector.jumpToLesson(ctx.lessons.holiday.id);
    expect(store.inspector.asset).toBeNull();
    expect(store.activeTab).toBe('lessons');
    expect(store.lessonEditor.activeLesson?.id).toBe(ctx.lessons.holiday.id);

    // 5. Deleting pdf closes Inspector, unlinks from Lesson, prunes orphaned Craft tag, and trashes real file
    const pdfVaultPath = path.join(ctx.vaultInfo!.path, ctx.assets.pdf.relativePath!);
    expect(fs.existsSync(pdfVaultPath)).toBe(true);
    await store.inspector.open(store.assets.find((a) => a.id === pdfId)!);
    const deleted = await store.deleteAsset(pdfId);
    expect(deleted).toBe(true);
    expect(store.inspector.asset).toBeNull();
    expect(store.lessonEditor.activeLesson?.assets.some((a) => a.id === pdfId)).toBe(false);
    expect(store.tags.some((t) => t.name === 'Craft')).toBe(false);
    expect(await ctx.trashedPaths()).toEqual([pdfVaultPath]);
    expect(fs.existsSync(pdfVaultPath)).toBe(false);
  });

  it('retains hidden Assets and Groups across filters and clears both on Vault switch', async () => {
    const ctx = await createTestVault({
      seed: { textAssets: [{ key: 'notes', title: 'Teacher notes' }] },
    });
    const other = await createSecondaryVault(ctx, 'OtherVault');
    const group = await ctx.vault.mutate({ op: 'createAssetGroup', input: { title: 'Songs' } });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    const selection = store.assetSelection;
    selection.toggleAsset(ctx.assets.notes.id);
    expect(selection.canAddToGroup).toBe(true);
    await store.setSearchQuery('Songs');
    selection.toggleGroup(group.id);
    await store.setSearchQuery('No matches');
    expect(store.assetLibraryItems).toEqual([]);
    expect(selection.assetIds).toEqual([ctx.assets.notes.id]);
    expect(selection.groupIds).toEqual([group.id]);
    expect(selection.canAddToGroup).toBe(false);
    expect(selection.count).toBe(2);

    ctx.shell.queueFolderResponse(other.path);
    await store.openExistingVault();
    expect(selection.count).toBe(0);
  });

  it('removes only the affected selections when grouping, ungrouping and deleting', async () => {
    const ctx = await createTestVault({
      seed: {
        textAssets: [
          { key: 'song', title: 'Song' },
          { key: 'game', title: 'Game' },
          { key: 'notes', title: 'Notes' },
        ],
      },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    const selection = store.assetSelection;
    const { song, game, notes } = ctx.assets;

    selection.toggleAsset(song.id);
    selection.toggleAsset(game.id);
    expect(selection.canGroup).toBe(true);
    const created = await selection.createGroup();
    expect(store.inspector.group?.id).toBe(created!.id);
    expect(selection.count).toBe(0);

    selection.toggleGroup(created!.id);
    selection.toggleAsset(notes.id);
    expect(selection.canGroup).toBe(false);
    await store.ungroupAssetGroup(created!.id);
    expect(selection.groupIds).toEqual([]);
    expect(selection.assetIds).toEqual([notes.id]);

    selection.toggleAsset(song.id);
    const dragged = await store.createAssetGroupFromAssets([song.id, game.id]);
    expect(selection.assetIds).toEqual([notes.id]);
    selection.toggleGroup(dragged!.id);
    await store.deleteAsset(notes.id);
    expect(selection.assetIds).toEqual([]);
    expect(selection.groupIds).toEqual([dragged!.id]);
    await store.deleteAssetGroup(dragged!.id, false);
    expect(selection.count).toBe(0);
  });

  it('persists Asset selection across filters, creates Lessons with inherited Themes & Tag union, links idempotently with Bundle refresh, and runs atomic bulk Tag/Theme updates', async () => {
    const ctx = await createTestVault({
      vaultName: 'BulkVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
        ],
        lessons: [{ key: 'existing', title: 'Existing Holiday Plan', themeKeys: ['christmas'] }],
        textAssets: [
          {
            key: 'game',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze when bells stop.',
            themeKeys: ['christmas', 'winter'],
            tagNames: ['Game'],
          },
        ],
        fileAssets: [
          {
            key: 'sheet',
            filename: 'tree.pdf',
            title: 'Tree Worksheet',
            notesMarkdown: 'Print double sided',
            sizeBytes: 50_000,
            themeKeys: ['christmas', 'winter'],
            tagNames: ['Worksheet'],
            lessonKey: 'existing',
          },
          {
            key: 'craft',
            filename: 'star.png',
            title: 'Star Template',
            notesMarkdown: 'Fold along dotted lines',
            sizeBytes: 80_000,
            themeKeys: ['christmas'],
            tagNames: ['Craft'],
          },
        ],
      },
    });
    const otherVaultInfo = await createSecondaryVault(ctx, 'OtherVault');

    const control = wrapVaultSnapshotControl(ctx.vault);
    const store = createVaultStore({ vault: control.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    const sheetId = ctx.assets.sheet.id;
    const gameId = ctx.assets.game.id;
    const craftId = ctx.assets.craft.id;
    const existingLessonId = ctx.lessons.existing.id;

    // Queue existing Lesson into Bundle so we can verify Bundle estimate refresh on linking
    const existingSummary = store.lessons.find((l) => l.id === existingLessonId)!;
    await store.bundle.toggleLesson(existingSummary);
    const initialBundleBytes = store.bundle.estimate.totalBytes;

    // Browse Christmas Assets and select across multiple filter switches
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.christmas.id });
    await store.setActiveTab('assets');

    const worksheetTagId = store.scopedAssetTags.find((t) => t.name === 'Worksheet')!.id;
    const gameTagId = store.scopedAssetTags.find((t) => t.name === 'Game')!.id;

    await store.toggleAssetFilterTag(worksheetTagId);
    store.assetSelection.toggleAsset(sheetId);
    expect(store.assetSelection.assetIds).toEqual([sheetId]);

    // Switch Tag filter to #Game -> sheet disappears from view, but remains selected
    await store.toggleAssetFilterTag(worksheetTagId);
    await store.toggleAssetFilterTag(gameTagId);
    expect(store.assets.map((a) => a.id)).toEqual([gameId]);
    expect(store.assetSelection.assetIds).toEqual([sheetId]);
    store.assetSelection.toggleAsset(gameId);
    expect(store.assetSelection.assetIds).toEqual([sheetId, gameId]);

    // Switch kind & Unused & search filters -> selection still persists
    await store.clearAssetFilters();
    await store.setAssetFilterKind('image');
    await store.toggleAssetUnusedOnly();
    await store.setSearchQuery('star');
    expect(store.assets.map((a) => a.id)).toEqual([craftId]);
    store.assetSelection.toggleAsset(craftId);
    expect(store.assetSelection.assetIds).toEqual([sheetId, gameId, craftId]);

    // Atomic bulk Tag + Theme update fires ONE single bulkUpdateAssetMetadata mutation in real SQLite
    const mutateSpy = vi.spyOn(ctx.vault, 'mutate');
    const metadata = store.assetSelection.addMetadata(['Preschool'], [ctx.themes.winter.id]);
    expect(store.assetSelection.isBusy).toBe(true);
    expect(await metadata).toBe(true);
    expect(store.assetSelection.isBusy).toBe(false);
    expect(mutateSpy).toHaveBeenCalledTimes(1);
    expect(mutateSpy).toHaveBeenCalledWith({
      op: 'bulkUpdateAssetMetadata',
      input: {
        assetIds: [sheetId, gameId, craftId],
        tagNames: ['Preschool'],
        themeIds: [ctx.themes.winter.id],
      },
    });
    expect(store.assetSelection.assetIds).toEqual([sheetId, gameId, craftId]);
    await store.clearSearch();
    await store.clearAssetFilters();
    for (const asset of store.assets) {
      expect(asset.tags.some((t) => t.name === 'Preschool')).toBe(true);
      expect(asset.themeIds).toContain(ctx.themes.winter.id);
    }

    // Atomic rollback in real SQLite: invalid Theme ID fails whole transaction with zero partial Tags persisted
    mutateSpy.mockClear();
    const bulkRollback = await store.assetSelection.addMetadata(
      ['RollbackOnlyTag'],
      ['nonexistent-theme-id']
    );
    expect(bulkRollback).toBe(false);
    expect(store.errorMessage).toMatch(/theme not found/i);
    expect(mutateSpy).toHaveBeenCalledTimes(1);
    const { tags: persistedTags } = await ctx.vault.query({ op: 'getVaultSnapshot' });
    expect(persistedTags.map((t) => t.name)).not.toContain('RollbackOnlyTag');
    store.clearError();

    // Create Lesson from selected Assets inside Christmas Theme
    control.queryOps.length = 0;
    const created = await store.assetSelection.createLesson();
    expect(control.queryOps).toEqual(['getVaultSnapshot']);
    expect(created).not.toBeNull();
    expect(created?.themeIds).toEqual([ctx.themes.christmas.id]);
    expect(created?.assets.map((a) => a.id)).toEqual([sheetId, gameId, craftId]);
    expect(created?.coverAsset?.id).toBe(sheetId);
    expect(created?.tags.map((t) => t.name)).toEqual(['Craft', 'Game', 'Preschool', 'Worksheet']);
    expect(store.assetSelection.assetIds).toEqual([]);
    expect(store.lessonEditor.activeLesson?.id).toBe(created?.id);
    expect(store.activeVault?.lessonCount).toBe(2);

    // Create Lesson from All scope (shared Themes intersection across selected Assets)
    store.lessonEditor.close();
    await store.selectNav({ kind: 'all' });
    await store.setActiveTab('assets');
    store.assetSelection.toggleAsset(gameId);
    store.assetSelection.toggleAsset(craftId);
    const sharedLesson = await store.assetSelection.createLesson();
    expect(sharedLesson?.themeIds).toEqual([ctx.themes.christmas.id, ctx.themes.winter.id]);
    expect(store.assetSelection.assetIds).toEqual([]);

    // Link selected Assets idempotently to existing (already has sheet, adds craft 80KB)
    store.lessonEditor.close();
    await store.setActiveTab('assets');
    store.assetSelection.toggleAsset(sheetId);
    store.assetSelection.toggleAsset(craftId);
    control.queryOps.length = 0;
    const linked = await store.assetSelection.linkToLesson(existingLessonId);
    expect(control.queryOps).toEqual(['getVaultSnapshot']);
    expect(linked).not.toBeNull();
    expect(linked?.assets.map((a) => a.id)).toEqual([sheetId, craftId]);
    expect(store.assetSelection.assetIds).toEqual([]);
    expect(store.bundle.estimate.totalBytes).toBeGreaterThan(initialBundleBytes);

    // Explicit clear & Vault switch clear selection
    store.assetSelection.toggleAsset(gameId);
    expect(store.assetSelection.assetIds).toEqual([gameId]);
    store.assetSelection.clear();
    expect(store.assetSelection.assetIds).toEqual([]);

    store.assetSelection.toggleAsset(gameId);
    ctx.shell.queueFolderResponse(otherVaultInfo.path);
    await store.openExistingVault();
    expect(store.assetSelection.assetIds).toEqual([]);
  });

  it('refreshes scopedAssetTags on setAssetThemes and refreshes bundleEstimate on updateAsset', async () => {
    const ctx = await createTestVault({
      vaultName: 'SyncVault',
      seed: {
        themes: [
          { key: 'christmas', name: 'Christmas', icon: 'sparkles', color: 'rose' },
          { key: 'music', name: 'Music', icon: 'music', color: 'amber' },
        ],
        lessons: [{ key: 'holiday', title: 'Holiday Fun', themeKeys: ['christmas'] }],
        textAssets: [
          {
            key: 'song',
            title: 'Jingle Bells',
            notesMarkdown: 'Short notes.',
            themeKeys: ['christmas'],
            tagNames: ['Choir'],
            lessonKey: 'holiday',
          },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    // Scope Assets tab to Music theme -> Choir tag is not in Music yet
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.music.id });
    await store.setActiveTab('assets');
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual([]);

    // Moving song into Music refreshes scopedAssetTags
    await store.inspector.setThemes(ctx.assets.song.id, [ctx.themes.christmas.id, ctx.themes.music.id]);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual(['Choir']);

    // Removing song from Music refreshes scopedAssetTags again
    await store.inspector.setThemes(ctx.assets.song.id, [ctx.themes.christmas.id]);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual([]);

    // Add holiday to Bundle and edit song's notesMarkdown -> bundle.estimate refreshes immediately
    await store.lessonEditor.linkItems(ctx.lessons.holiday.id, {
      assetIds: [ctx.assets.song.id],
      assetGroupIds: [],
    });
    await store.selectNav({ kind: 'all' });
    await store.bundle.toggleLesson(store.lessons[0]);
    const beforeBytes = store.bundle.estimate.totalBytes;

    await store.inspector.updateAsset({
      id: ctx.assets.song.id,
      title: 'Jingle Bells Extended',
      notesMarkdown: 'Verse '.repeat(400),
    });
    expect(store.bundle.estimate.totalBytes).toBeGreaterThan(beforeBytes);
  });

  it('keeps queued Bundle items in sync across setLessonThemes, attachTagToLesson, detachTagFromLesson, and deleteTheme', async () => {
    const ctx = await createTestVault({
      vaultName: 'BundleCoherenceVault',
      seed: {
        themes: [
          { key: 'autumn', name: 'Autumn', icon: 'leaf', color: 'amber' },
          { key: 'music', name: 'Music', icon: 'music', color: 'sky' },
        ],
        lessons: [{ key: 'leaves', title: 'Falling Leaves', themeKeys: ['autumn'] }],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    await store.bundle.toggleLesson(store.lessons[0]);
    expect(store.bundle.items[0].themeIds).toEqual([ctx.themes.autumn.id]);
    expect(store.bundle.items[0].tags).toEqual([]);

    // setLessonThemes updates queued Bundle item
    await store.lessonEditor.setThemes(ctx.lessons.leaves.id, [ctx.themes.autumn.id, ctx.themes.music.id]);
    expect(store.bundle.items[0].themeIds).toEqual([ctx.themes.autumn.id, ctx.themes.music.id]);

    // attachTagToLesson updates queued Bundle item
    await store.lessonEditor.attachTag(ctx.lessons.leaves.id, 'Outdoor');
    expect(store.bundle.items[0].tags.map((t) => t.name)).toEqual(['Outdoor']);
    const outdoorTagId = store.bundle.items[0].tags[0].id;

    // detachTagFromLesson updates queued Bundle item
    await store.lessonEditor.detachTag(ctx.lessons.leaves.id, outdoorTagId);
    expect(store.bundle.items[0].tags).toEqual([]);

    // deleteTheme removes deleted Theme ID from queued Bundle item
    await store.deleteTheme(ctx.themes.music.id);
    expect(store.bundle.items[0].themeIds).toEqual([ctx.themes.autumn.id]);
  });

  it('updates non-active Bundle Lesson covers and auto-closes Asset Inspector on deleteAsset in 1 getVaultSnapshot call', async () => {
    const ctx = await createTestVault({
      vaultName: 'DeleteAssetSyncVault',
      seed: {
        themes: [{ key: 'art', name: 'Art', icon: 'palette', color: 'rose' }],
        lessons: [{ key: 'paint', title: 'Finger Painting', themeKeys: ['art'] }],
        fileAssets: [
          {
            key: 'cover1',
            filename: 'cover1.png',
            sizeBytes: 1024,
            lessonKey: 'paint',
          },
          {
            key: 'cover2',
            filename: 'cover2.png',
            sizeBytes: 2048,
            lessonKey: 'paint',
          },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    // Queue Lesson in Bundle WITHOUT opening it as activeLesson
    await store.bundle.toggleLesson(store.lessons[0]);
    expect(store.lessonEditor.activeLesson).toBeNull();
    expect(store.bundle.items[0].coverAsset?.id).toBe(ctx.assets.cover1.id);
    const bytesBefore = store.bundle.estimate.totalBytes;

    // Open cover1 in Asset Inspector
    await store.setActiveTab('assets');
    const cover1 = store.assets.find((a) => a.id === ctx.assets.cover1.id)!;
    await store.inspector.open(cover1);
    expect(store.inspector.asset?.id).toBe(ctx.assets.cover1.id);

    // Spy on vault.query during deleteAsset: must issue exactly 1 getVaultSnapshot
    const querySpy = vi.spyOn(ctx.vault, 'query');
    const deleted = await store.deleteAsset(ctx.assets.cover1.id);

    expect(deleted).toBe(true);
    expect(querySpy).toHaveBeenCalledTimes(1);
    expect(querySpy).toHaveBeenCalledWith(
      expect.objectContaining({ op: 'getVaultSnapshot' })
    );
    expect(store.inspector.asset).toBeNull();
    expect(store.inspector.lessons).toEqual([]);
    expect(store.bundle.items[0].coverAsset?.id).toBe(ctx.assets.cover2.id);
    expect(store.bundle.estimate.totalBytes).toBeLessThan(bytesBefore);
    expect(store.activeVault?.assetCount).toBe(1);
  });

  it('keeps exact VaultInfo.lessonCount without issuing listLessons(all) count scans on create/delete Lesson', async () => {
    const ctx = await createTestVault({
      vaultName: 'NoCountScanVault',
      seed: {
        themes: [{ key: 'math', name: 'Math', icon: 'calculator', color: 'indigo' }],
        textAssets: [{ key: 'abacus', title: 'Abacus Guide', themeKeys: ['math'] }],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    expect(store.activeVault?.lessonCount).toBe(0);

    const querySpy = vi.spyOn(ctx.vault, 'query');

    const created = await store.lessonEditor.create();
    expect(created).not.toBeNull();
    expect(store.activeVault?.lessonCount).toBe(1);

    await store.setActiveTab('assets');
    store.assetSelection.toggleAsset(ctx.assets.abacus.id);
    const fromAssets = await store.assetSelection.createLesson();
    expect(fromAssets).not.toBeNull();
    expect(store.activeVault?.lessonCount).toBe(2);

    const deleted = await store.lessonEditor.delete(created!.id);
    expect(deleted).toBe(true);
    expect(store.activeVault?.lessonCount).toBe(1);

    const listLessonCalls = querySpy.mock.calls.filter(([q]) => q.op === 'listLessons');
    expect(listLessonCalls).toEqual([]);
  });

  it('refreshes inspectedAsset and inspectedAssetLessons even when the inspected Asset is excluded by active grid filters', async () => {
    const ctx = await createTestVault({
      vaultName: 'FilteredInspectorVault',
      seed: {
        themes: [
          { key: 'nature', name: 'Nature', icon: 'leaf', color: 'emerald' },
          { key: 'music', name: 'Music', icon: 'music', color: 'amber' },
        ],
        lessons: [
          { key: 'l1', title: 'Forest Walk', themeKeys: ['nature'] },
          { key: 'l2', title: 'Bird Songs', themeKeys: ['nature'] },
        ],
        textAssets: [
          {
            key: 'guide',
            title: 'Trail Notes',
            themeKeys: ['nature'],
            lessonKey: 'l1',
          },
        ],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    // Open Trail Notes in Inspector, then switch to Music Theme so Trail Notes is filtered out of store.assets
    await store.setActiveTab('assets');
    const guide = store.assets.find((a) => a.id === ctx.assets.guide.id)!;
    await store.inspector.open(guide);
    expect(store.inspector.lessons.map((l) => l.id)).toEqual([ctx.lessons.l1.id]);

    await store.selectNav({ kind: 'theme', themeId: ctx.themes.music.id });
    expect(store.assets.some((a) => a.id === ctx.assets.guide.id)).toBe(false);

    // 1. linkAssetsToLesson refreshes inspector lessons even while filtered out
    await store.lessonEditor.linkItems(ctx.lessons.l2.id, {
      assetIds: [ctx.assets.guide.id],
      assetGroupIds: [],
    });
    expect(store.inspector.lessons.map((l) => l.id).sort()).toEqual(
      [ctx.lessons.l1.id, ctx.lessons.l2.id].sort()
    );

    // 2. unlinkAssetFromLesson refreshes inspector lessons even while filtered out
    await store.lessonEditor.unlinkAsset(ctx.lessons.l1.id, ctx.assets.guide.id);
    expect(store.inspector.lessons.map((l) => l.id)).toEqual([ctx.lessons.l2.id]);

    // 3. Bulk metadata updates refresh inspector asset metadata even while filtered out
    store.assetSelection.toggleAsset(ctx.assets.guide.id);
    await store.assetSelection.addMetadata(['FieldTrip'], []);
    expect(store.inspector.asset?.tags.map((t) => t.name)).toContain('FieldTrip');

    // 4. deleteLesson refreshes inspector lessons even while filtered out
    await store.lessonEditor.delete(ctx.lessons.l2.id);
    expect(store.inspector.lessons).toEqual([]);
    expect(store.inspector.asset?.lessonIds).toEqual([]);
  });

  it('normalizes stale Theme and Tag filters in one snapshot when deleting the active Theme or detaching the last Tag', async () => {
    const ctx = await createTestVault({
      vaultName: 'FilterNormVault',
      seed: {
        themes: [
          { key: 'space', name: 'Space', icon: 'rocket', color: 'indigo' },
          { key: 'ocean', name: 'Ocean', icon: 'waves', color: 'sky' },
        ],
        lessons: [{ key: 'planets', title: 'Solar System', themeKeys: ['space'], tags: ['STEM'] }],
        textAssets: [{ key: 'quiz', title: 'Planet Quiz', themeKeys: ['space'], tagNames: ['QuizOnly'] }],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    // Filter by Space Theme and STEM Tag
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.space.id });
    const stemTag = store.tags.find((t) => t.name === 'STEM')!;
    const quizTag = store.tags.find((t) => t.name === 'QuizOnly')!;
    await store.selectTagFilter(stemTag.id);
    await store.setAssetFilterTagIds([quizTag.id]);
    expect(store.navSelection).toEqual({ kind: 'theme', themeId: ctx.themes.space.id });
    expect(store.activeTagId).toBe(stemTag.id);
    expect(store.assetFilterTagIds).toEqual([quizTag.id]);

    // Detach last STEM Tag from Lesson -> activeTagId clears in 1 snapshot
    const querySpy = vi.spyOn(ctx.vault, 'query');
    await store.lessonEditor.detachTag(ctx.lessons.planets.id, stemTag.id);
    expect(store.activeTagId).toBeNull();
    expect(querySpy).toHaveBeenCalledTimes(1);
    expect(querySpy).toHaveBeenCalledWith(expect.objectContaining({ op: 'getVaultSnapshot' }));

    // Detach last QuizOnly Tag from Asset -> assetFilterTagIds clears in 1 snapshot
    querySpy.mockClear();
    await store.inspector.detachTag(ctx.assets.quiz.id, quizTag.id);
    expect(store.assetFilterTagIds).toEqual([]);
    expect(querySpy).toHaveBeenCalledTimes(1);
    expect(querySpy).toHaveBeenCalledWith(expect.objectContaining({ op: 'getVaultSnapshot' }));

    // Delete active Space Theme -> navSelection falls back to all in 1 snapshot
    querySpy.mockClear();
    await store.deleteTheme(ctx.themes.space.id);
    expect(store.navSelection).toEqual({ kind: 'all' });
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.planets.id]);
    expect(querySpy).toHaveBeenCalledTimes(1);
    expect(querySpy).toHaveBeenCalledWith(expect.objectContaining({ op: 'getVaultSnapshot' }));
  });

  it('advances vaultGeneration and resets all state consistently on initialize() and Vault switching', async () => {
    const ctx = await createTestVault({
      vaultName: 'ResetVaultA',
      seed: {
        themes: [{ key: 'music', name: 'Music', icon: 'music', color: 'amber' }],
        lessons: [{ key: 'l1', title: 'Rhythm', themeKeys: ['music'] }],
        textAssets: [{ key: 'a1', title: 'Beat Guide', themeKeys: ['music'], lessonKey: 'l1' }],
      },
    });
    const vaultB = await createSecondaryVault(ctx, 'ResetVaultB');

    const store = createVaultStore({
      vault: ctx.vault,
      shell: ctx.shell,
    });
    expect(store.vaultGeneration).toBe(0);

    await store.initialize();
    const genAfterInit = store.vaultGeneration;
    expect(genAfterInit).toBeGreaterThan(0);
    expect(store.status).toBe('ready');

    // Dirty every slice of state
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.music.id });
    await store.setActiveTab('lessons');
    await store.setAssetFilterKind('text');
    await store.setSearchQuery('Beat');
    store.assetSelection.toggleAsset(ctx.assets.a1.id);
    await store.inspector.open(store.assets[0]);
    await store.bundle.toggleLesson(store.lessons[0]);
    expect(store.bundle.items).toHaveLength(1);
    expect(store.inspector.asset).not.toBeNull();

    // Switch to Vault B -> vaultGeneration advances and all state resets
    ctx.shell.queueFolderResponse(vaultB.path);
    const switched = await store.openExistingVault();
    expect(switched).toBe(true);
    const genAfterSwitch = store.vaultGeneration;
    expect(genAfterSwitch).toBeGreaterThan(genAfterInit);
    expect(store.activeVault?.name).toBe('ResetVaultB');
    expect(store.navSelection).toEqual({ kind: 'timetable' });
    expect(store.activeTab).toBe('assets');
    expect(store.searchQuery).toBe('');
    expect(store.assetFilterKind).toBeNull();
    expect(store.assetSelection.assetIds).toEqual([]);
    expect(store.inspector.asset).toBeNull();
    expect(store.bundle.items).toEqual([]);

    // Re-initialize with a missing saved vault -> resets all state and advances vaultGeneration
    const missingPath = await ctx.bridge.setLastVaultPath('MissingVault');
    await store.setActiveTab('lessons');
    await store.setSearchQuery('stale');

    await store.initialize();
    expect(store.vaultGeneration).toBeGreaterThan(genAfterSwitch);
    expect(store.status).toBe('picker');
    expect(store.missingVaultPath).toBe(missingPath);
    expect(store.activeVault).toBeNull();
    expect(store.activeTab).toBe('assets');
    expect(store.navSelection).toEqual({ kind: 'timetable' });
    expect(store.searchQuery).toBe('');
    expect(store.assets).toEqual([]);
  });

  it('defaults activeTab to assets on init and resets to assets when navigating to All or a Theme', async () => {
    const ctx = await createTestVault({
      vaultName: 'DefaultAssetsTabVault',
      seed: {
        themes: [{ key: 'music', name: 'Music', icon: 'music', color: 'amber' }],
      },
    });
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    expect(store.navSelection).toEqual({ kind: 'timetable' });
    expect(store.activeTab).toBe('assets');

    // Switch to Lessons, then click a Theme -> defaults back to Assets
    await store.setActiveTab('lessons');
    expect(store.activeTab).toBe('lessons');

    await store.selectNav({ kind: 'theme', themeId: ctx.themes.music.id });
    expect(store.navSelection).toEqual({ kind: 'theme', themeId: ctx.themes.music.id });
    expect(store.activeTab).toBe('assets');

    // Switch to Lessons inside Theme, then click All -> defaults back to Assets
    await store.setActiveTab('lessons');
    expect(store.activeTab).toBe('lessons');

    await store.selectNav({ kind: 'all' });
    expect(store.navSelection).toEqual({ kind: 'all' });
    expect(store.activeTab).toBe('assets');
  });

  it('preserves direct Lesson refreshes and shared errors without activating a late creation after a Vault switch', async () => {
    const ctx = await createTestVault({
      seed: { lessons: [{ key: 'first', title: 'First' }] },
    });
    const other = await createSecondaryVault(ctx, 'Other');
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const control = wrapVaultSnapshotControl({
      ...ctx.vault,
      mutate: (mutation) => ctx.vault.mutate(mutation).finally(() => gate),
    });
    const store = createVaultStore({ vault: control.vault, shell: ctx.shell });
    await store.initialize();
    ctx.vault.setFault('setLessonCoverAsset', 'Cover unavailable');
    const cover = store.lessonEditor.setCoverAsset(ctx.lessons.first.id, null);
    const created = store.lessonEditor.create();
    const deleted = store.lessonEditor.delete(ctx.lessons.first.id);

    ctx.shell.queueFolderResponse(other.path);
    await store.openExistingVault();
    control.queryOps.length = 0;
    release();
    expect(await created).not.toBeNull();
    expect(await deleted).toBe(true);
    expect(await cover).toBeNull();
    expect(store.errorMessage).toBe('Cover unavailable');
    expect(store.lessonEditor.activeLesson).toBeNull();
    expect(control.queryOps).toEqual(['getVaultSnapshot']);
  });

  it('discards in-flight snapshots from a previous Vault on Vault switch and resolves overlapping snapshots latest-wins', async () => {
    const ctx = await createTestVault({
      vaultName: 'RaceVaultA',
      seed: {
        themes: [
          { key: 'music', name: 'Music', icon: 'music', color: 'amber' },
          { key: 'art', name: 'Art', icon: 'palette', color: 'rose' },
        ],
        lessons: [
          { key: 'lMusic', title: 'Rhythm Circle', themeKeys: ['music'] },
          { key: 'lArt', title: 'Clay Sculpting', themeKeys: ['art'] },
        ],
      },
    });
    const vaultB = await createSecondaryVault(ctx, 'RaceVaultB', async () => {
      const theme = await ctx.bridge.mutate({
        op: 'createTheme',
        input: { name: 'Science', icon: 'flask', color: 'emerald' },
      });
      await ctx.bridge.mutate({
        op: 'createLesson',
        input: { title: 'Volcano Lab', themeIds: [theme.id] },
      });
    });

    const gates: Array<() => void> = [];
    let holdNextSnapshot = false;
    const gatedVault: VaultClient = {
      session: (cmd) => ctx.vault.session(cmd),
      mutate: (m) => ctx.vault.mutate(m),
      query: async (q) => {
        if (q.op === 'getVaultSnapshot' && holdNextSnapshot) {
          holdNextSnapshot = false;
          const gate = new Promise<void>((resolve) => {
            gates.push(resolve);
          });
          const [result] = await Promise.all([ctx.vault.query(q), gate]);
          return result;
        }
        return ctx.vault.query(q);
      },
    };

    const store = createVaultStore({ vault: gatedVault, shell: ctx.shell });
    await store.initialize();

    // 1. Overlapping snapshots resolve latest-wins (syncSeq)
    holdNextSnapshot = true;
    const olderNav = store.selectNav({ kind: 'theme', themeId: ctx.themes.music.id });
    // Second nav completes immediately while olderNav is still held
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.art.id });
    expect(store.navSelection).toEqual({ kind: 'theme', themeId: ctx.themes.art.id });
    expect(store.lessons.map((l) => l.title)).toEqual(['Clay Sculpting']);

    // Release older snapshot -> must be discarded
    expect(gates).toHaveLength(1);
    gates.shift()!();
    await olderNav;
    expect(store.navSelection).toEqual({ kind: 'theme', themeId: ctx.themes.art.id });
    expect(store.lessons.map((l) => l.title)).toEqual(['Clay Sculpting']);

    // 2. In-flight snapshot from Vault A is discarded after switching to Vault B (vaultGeneration)
    holdNextSnapshot = true;
    const staleVaultASync = store.setSearchQuery('Clay');
    ctx.shell.queueFolderResponse(vaultB.path);
    await store.openExistingVault();
    expect(store.activeVault?.name).toBe('RaceVaultB');
    await store.selectNav({ kind: 'all' });
    expect(store.lessons.map((l) => l.title)).toEqual(['Volcano Lab']);

    expect(gates).toHaveLength(1);
    gates.shift()!();
    await staleVaultASync;
    expect(store.activeVault?.name).toBe('RaceVaultB');
    expect(store.themes.map((t) => t.name)).toEqual(['Science']);
    expect(store.lessons.map((l) => l.title)).toEqual(['Volcano Lab']);
  });

  it('never clobbers concurrent openLesson, closeLesson, inspectAsset, closeAssetInspector, or local Bundle edits during an in-flight snapshot', async () => {
    const ctx = await createTestVault({
      vaultName: 'NonClobberVault',
      seed: {
        themes: [{ key: 'stem', name: 'STEM', icon: 'rocket', color: 'indigo' }],
        lessons: [
          { key: 'l1', title: 'Bridge Builders', themeKeys: ['stem'] },
          { key: 'l2', title: 'Paper Rockets', themeKeys: ['stem'] },
        ],
        textAssets: [{ key: 'a1', title: 'Safety Rules', themeKeys: ['stem'], lessonKey: 'l1' }],
      },
    });

    const gates: Array<() => void> = [];
    let holdNextSnapshot = false;
    const gatedVault: VaultClient = {
      session: (cmd) => ctx.vault.session(cmd),
      mutate: (m) => ctx.vault.mutate(m),
      query: async (q) => {
        if (q.op === 'getVaultSnapshot' && holdNextSnapshot) {
          holdNextSnapshot = false;
          const gate = new Promise<void>((resolve) => {
            gates.push(resolve);
          });
          const [result] = await Promise.all([ctx.vault.query(q), gate]);
          return result;
        }
        return ctx.vault.query(q);
      },
    };

    const store = createVaultStore({ vault: gatedVault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    const l1Summary = store.lessons.find((l) => l.id === ctx.lessons.l1.id)!;
    const l2Summary = store.lessons.find((l) => l.id === ctx.lessons.l2.id)!;
    const a1 = store.assets.find((a) => a.id === ctx.assets.a1.id)!;

    // Start a snapshot while activeLesson=null, inspectedAsset=null, bundle.items=[]
    holdNextSnapshot = true;
    const inFlightOpen = store.setAssetFilterKind('text');

    // Concurrently open Lesson, open Inspector, and queue + reorder Bundle
    await store.lessonEditor.open(ctx.lessons.l1.id);
    await store.inspector.open(a1);
    await store.bundle.toggleLesson(l1Summary);
    await store.bundle.toggleLesson(l2Summary);
    store.bundle.reorder([l2Summary.id, l1Summary.id]);

    // Release the in-flight snapshot -> must NOT clobber newer local focus/bundle state
    expect(gates).toHaveLength(1);
    gates.shift()!();
    await inFlightOpen;

    expect(store.lessonEditor.activeLesson?.id).toBe(ctx.lessons.l1.id);
    expect(store.inspector.asset?.id).toBe(a1.id);
    expect(store.bundle.items.map((l) => l.id)).toEqual([l2Summary.id, l1Summary.id]);

    // Inverse: start a snapshot while Lesson + Inspector are open, then close both while in flight
    holdNextSnapshot = true;
    const inFlightClose = store.setAssetFilterKind(null);
    store.lessonEditor.close();
    store.inspector.close();
    store.bundle.clear();

    expect(gates).toHaveLength(1);
    gates.shift()!();
    await inFlightClose;

    expect(store.lessonEditor.activeLesson).toBeNull();
    expect(store.inspector.asset).toBeNull();
    expect(store.bundle.items).toEqual([]);
  });

  it('applies optimistic ordering for reorderThemes and reorderProps and rolls back cleanly on injected faults', async () => {
    const ctx = await createTestVault({
      vaultName: 'OptimisticReorderVault',
      seed: {
        themes: [
          { key: 't1', name: 'First Theme', icon: 'sun', color: 'amber' },
          { key: 't2', name: 'Second Theme', icon: 'moon', color: 'indigo' },
        ],
        lessons: [
          { key: 'l1', title: 'Props Lesson', themeKeys: ['t1'], props: ['Prop A', 'Prop B'] },
        ],
      },
    });

    const faultVault = withVaultFaults(ctx.vault);
    const mutateGates: Array<() => void> = [];
    let holdNextMutate = false;
    const gatedFaultVault: VaultClient = {
      session: (cmd) => faultVault.session(cmd),
      query: (q) => faultVault.query(q),
      mutate: async (m) => {
        if (holdNextMutate) {
          holdNextMutate = false;
          await new Promise<void>((resolve) => {
            mutateGates.push(resolve);
          });
        }
        return faultVault.mutate(m);
      },
    };

    const store = createVaultStore({ vault: gatedFaultVault, shell: ctx.shell });
    await store.initialize();
    await store.lessonEditor.open(ctx.lessons.l1.id);

    const [t1Id, t2Id] = store.themes.map((t) => t.id);
    const [p1Id, p2Id] = store.lessonEditor.activeLesson!.props.map((p) => p.id);

    // 1. reorderThemes: optimistic update visible before mutation settles, rolls back on fault
    faultVault.setFault('reorderThemes', 'disk write failed');
    holdNextMutate = true;
    const themeFailPromise = store.reorderThemes([t2Id, t1Id]);
    expect(store.themes.map((t) => t.id)).toEqual([t2Id, t1Id]);

    mutateGates.shift()!();
    expect(await themeFailPromise).toBe(false);
    expect(store.themes.map((t) => t.id)).toEqual([t1Id, t2Id]);
    expect(store.errorMessage).toContain('disk write failed');

    // Clear fault -> succeeds and confirms via syncSnapshot
    faultVault.clearFaults();
    expect(await store.reorderThemes([t2Id, t1Id])).toBe(true);
    expect(store.themes.map((t) => t.id)).toEqual([t2Id, t1Id]);
    expect(store.errorMessage).toBeNull();

    // 2. reorderProps: optimistic update visible before mutation settles, rolls back on fault
    faultVault.setFault('reorderProps', 'prop reorder failed');
    holdNextMutate = true;
    const propFailPromise = store.lessonEditor.reorderProps(ctx.lessons.l1.id, [p2Id, p1Id]);
    expect(store.lessonEditor.activeLesson?.props.map((p) => p.id)).toEqual([p2Id, p1Id]);

    mutateGates.shift()!();
    expect(await propFailPromise).toBe(false);
    expect(store.lessonEditor.activeLesson?.props.map((p) => p.id)).toEqual([p1Id, p2Id]);
    expect(store.lessonEditor.saveError).toContain('prop reorder failed');

    // Clear fault -> succeeds and confirms via syncSnapshot
    faultVault.clearFaults();
    expect(await store.lessonEditor.reorderProps(ctx.lessons.l1.id, [p2Id, p1Id])).toBe(true);
    expect(store.lessonEditor.activeLesson?.props.map((p) => p.id)).toEqual([p2Id, p1Id]);
    expect(store.lessonEditor.saveError).toBeNull();
  });

  it('clears copy feedback and its timers on Vault switch without extra snapshots', async () => {
    const ctx = await createTestVault({
      vaultName: 'ShareVaultA',
      seed: { fileAssets: [{ key: 'sheet', filename: 'sheet.pdf' }] },
    });
    const vaultB = await createSecondaryVault(ctx, 'ShareVaultB');
    const ctrl = wrapVaultSnapshotControl(ctx.vault);
    const store = createVaultStore({ vault: ctrl.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });
    ctrl.queryOps.length = 0;

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    try {
      const id = ctx.assets.sheet.id;
      const anchor = { x: 10, y: 20, width: 24, height: 24 };
      expect(await store.sharing.shareAsset(id, anchor)).toBe(true);
      expect(store.sharing.toast).toBeNull();

      expect(await store.sharing.copyAssetToClipboard(id)).toBe(true);
      expect(store.sharing.isCopiedTarget(`asset:${id}`)).toBe(true);
      expect(store.sharing.toast?.title).toBe('Copied file to clipboard.');
      expect(vi.getTimerCount()).toBeGreaterThan(0);
      expect(ctrl.queryOps).toEqual([]);

      ctx.shell.queueFolderResponse(vaultB.path);
      expect(await store.openExistingVault()).toBe(true);
      expect(store.sharing.isCopiedTarget(`asset:${id}`)).toBe(false);
      expect(store.sharing.toast).toBeNull();
      expect(vi.getTimerCount()).toBe(0);
      expect(ctrl.queryOps).toEqual(['getVaultSnapshot']);
    } finally {
      vi.useRealTimers();
    }
  });

  it('keeps store.import.pendingTrashOriginals Vault-scoped across navigation, tabs, search, and Lesson close/delete, clearing only on Vault switch, dismiss, trash, or subsequent import', async () => {
    const ctx = await createTestVault({
      vaultName: 'TrashToastVaultA',
      seed: {
        themes: [
          { key: 't1', name: 'Music', icon: 'music', color: 'amber' },
          { key: 't2', name: 'Art', icon: 'palette', color: 'rose' },
        ],
        lessons: [{ key: 'l1', title: 'Rhythm Lesson', themeKeys: ['t1'] }],
      },
    });
    const vaultB = await createSecondaryVault(ctx, 'TrashToastVaultB');

    const file1 = await ctx.createFixtureFile('toast-scope/song1.mp3', { content: 'audio-1' });
    const file2 = await ctx.createFixtureFile('toast-scope/song2.mp3', { content: 'audio-2' });
    const file2b = await ctx.createFixtureFile('toast-scope/song2b.mp3', { content: 'audio-2b' });
    const file3 = await ctx.createFixtureFile('toast-scope/song3.mp3', { content: 'audio-3' });
    const file4 = await ctx.createFixtureFile('toast-scope/song4.mp3', { content: 'audio-4' });
    const file5 = await ctx.createFixtureFile('toast-scope/song5.mp3', { content: 'audio-5' });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();

    // Pure shell pass-throughs are no longer on VaultStore
    expect('subscribeFileDrop' in store).toBe(false);
    expect('isCommandKeyPressed' in store).toBe(false);

    // Import into l1 in Copy mode -> stages pendingTrashOriginals
    await store.lessonEditor.open(ctx.lessons.l1.id);
    await store.import.importFiles({
      lessonId: ctx.lessons.l1.id,
      sourcePaths: [file1],
      moveOriginals: false,
    });
    const expectedPending = {
      lessonId: ctx.lessons.l1.id,
      importedCount: 1,
      originalPaths: [file1],
    };
    expect(store.import.pendingTrashOriginals).toEqual(expectedPending);

    // Survives closeLesson
    store.lessonEditor.close();
    expect(store.import.pendingTrashOriginals).toEqual(expectedPending);

    // Survives selectNav
    await store.selectNav({ kind: 'theme', themeId: ctx.themes.t2.id });
    expect(store.import.pendingTrashOriginals).toEqual(expectedPending);

    // Survives setActiveTab (including closing an open Lesson when switching to Assets)
    await store.lessonEditor.open(ctx.lessons.l1.id);
    await store.setActiveTab('assets');
    expect(store.import.pendingTrashOriginals).toEqual(expectedPending);

    // Survives setSearchQuery, searchAllLessons, and searchAllAssets
    await store.lessonEditor.open(ctx.lessons.l1.id);
    await store.setSearchQuery('Rhythm');
    expect(store.import.pendingTrashOriginals).toEqual(expectedPending);
    await store.searchAllLessons();
    expect(store.import.pendingTrashOriginals).toEqual(expectedPending);
    await store.searchAllAssets();
    expect(store.import.pendingTrashOriginals).toEqual(expectedPending);

    // Survives deleting the Lesson it was imported into (ADR-0003: Asset & original stay independent)
    const deleted = await store.lessonEditor.delete(ctx.lessons.l1.id);
    expect(deleted).toBe(true);
    expect(store.import.pendingTrashOriginals).toEqual(expectedPending);

    // Subsequent copy import replaces pendingTrashOriginals
    await store.import.importFiles({
      lessonId: null,
      sourcePaths: [file2],
      moveOriginals: false,
    });
    expect(store.import.pendingTrashOriginals).toEqual({
      lessonId: null,
      importedCount: 1,
      originalPaths: [file2],
    });

    // Explicit dismiss clears pendingTrashOriginals without trashing
    store.import.dismissTrashToast();
    expect(store.import.pendingTrashOriginals).toBeNull();
    expect(await ctx.trashedPaths()).toEqual([]);

    // Trashing originals clears pendingTrashOriginals and trashes the staged file
    await store.import.importFiles({
      lessonId: null,
      sourcePaths: [file2b],
      moveOriginals: false,
    });
    expect(await store.import.trashPendingOriginals()).toBe(true);
    expect(store.import.pendingTrashOriginals).toBeNull();
    expect(await ctx.trashedPaths()).toEqual([file2b]);

    // Subsequent move import clears pendingTrashOriginals and sets moveNotice
    await store.import.importFiles({
      lessonId: null,
      sourcePaths: [file3],
      moveOriginals: false,
    });
    expect(store.import.pendingTrashOriginals?.originalPaths).toEqual([file3]);
    await store.import.importFiles({
      lessonId: null,
      sourcePaths: [file4],
      moveOriginals: true,
    });
    expect(store.import.pendingTrashOriginals).toBeNull();
    expect(store.import.moveNotice).toEqual({ importedCount: 1, trashedCount: 1 });

    // Vault switch resets pendingTrashOriginals and moveNotice
    await store.import.importFiles({
      lessonId: null,
      sourcePaths: [file5],
      moveOriginals: false,
    });
    expect(store.import.pendingTrashOriginals).not.toBeNull();

    ctx.shell.queueFolderResponse(vaultB.path);
    expect(await store.openExistingVault()).toBe(true);
    expect(store.activeVault?.name).toBe('TrashToastVaultB');
    expect(store.import.pendingTrashOriginals).toBeNull();
    expect(store.import.moveNotice).toBeNull();
    expect(store.import.isImporting).toBe(false);
    expect(store.import.isTrashingOriginals).toBe(false);
  });

  it('routes Inspector metadata mutation errors to inspector.saveError without polluting global errorMessage', async () => {
    const ctx = await createTestVault({
      vaultName: 'InspectorErrorVault',
      seed: {
        textAssets: [{ key: 'note', title: 'Warmup Notes', notesMarkdown: 'Initial' }],
      },
    });

    const faultVault = withVaultFaults(ctx.vault);
    const store = createVaultStore({ vault: faultVault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    const note = store.assets.find((a) => a.id === ctx.assets.note.id)!;
    await store.inspector.open(note);
    expect(store.inspector.saveError).toBeNull();

    faultVault.setFault('updateAsset', 'Asset write failed');
    const failed = await store.inspector.updateAsset({
      id: note.id,
      title: 'Should Fail',
      notesMarkdown: 'Initial',
    });
    expect(failed).toBeNull();
    expect(store.inspector.saveError).toContain('Asset write failed');
    expect(store.inspector.isSaving).toBe(false);
    expect(store.errorMessage).toBeNull();

    store.inspector.clearSaveError();
    expect(store.inspector.saveError).toBeNull();
  });

  it('converges inspector.open onto getVaultSnapshot, refreshes live disk isMissing/sizeBytes, auto-closes deleted Assets, routes faults to saveError, and handles overlapping opens', async () => {
    const ctx = await createTestVault({
      vaultName: 'InspectorSnapshotVault',
      seed: {
        lessons: [{ key: 'l1', title: 'Rhythm Circle' }],
        fileAssets: [
          {
            key: 'poster',
            filename: 'poster.png',
            title: 'Classroom Poster',
            sizeBytes: 1024,
            lessonKey: 'l1',
          },
          {
            key: 'worksheet',
            filename: 'sheet.pdf',
            title: 'Counting Sheet',
            sizeBytes: 2048,
          },
        ],
      },
    });

    const ctrl = wrapVaultSnapshotControl(ctx.vault);

    const store = createVaultStore({ vault: ctrl.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    const cachedPoster = store.assets.find((a) => a.id === ctx.assets.poster.id)!;
    const cachedSheet = store.assets.find((a) => a.id === ctx.assets.worksheet.id)!;
    expect(cachedPoster.isMissing).toBe(false);
    expect(cachedSheet.sizeBytes).toBe(2048);

    // 1. Unlink poster on disk after initial load; opening Inspector stages preview + loading,
    // then hydrates live isMissing=true & linked Lessons in 1 getVaultSnapshot (zero listAssetLessons)
    const posterDiskPath = path.join(ctx.vaultInfo!.path, cachedPoster.relativePath!);
    fs.unlinkSync(posterDiskPath);

    ctrl.queryOps.length = 0;
    ctrl.holdSnapshots(1);
    const openPosterPromise = store.inspector.open(cachedPoster);
    expect(store.inspector.asset?.id).toBe(cachedPoster.id);
    expect(store.inspector.isLoadingLessons).toBe(true);
    expect(store.inspector.lessons).toEqual([]);

    expect(ctrl.snapshotGates).toHaveLength(1);
    ctrl.snapshotGates.shift()!();
    await openPosterPromise;

    expect(ctrl.queryOps).toEqual(['getVaultSnapshot']);
    expect(store.inspector.isLoadingLessons).toBe(false);
    expect(store.inspector.asset?.isMissing).toBe(true);
    expect(store.inspector.lessons.map((l) => l.id)).toEqual([ctx.lessons.l1.id]);

    // 2. Grow worksheet file externally on disk; opening Inspector refreshes sizeBytes
    const sheetDiskPath = path.join(ctx.vaultInfo!.path, cachedSheet.relativePath!);
    fs.writeFileSync(sheetDiskPath, new Uint8Array(4096));
    await store.inspector.open(cachedSheet);
    expect(store.inspector.asset?.sizeBytes).toBe(4096);
    expect(store.assets.find((a) => a.id === cachedSheet.id)?.sizeBytes).toBe(4096);

    // 3. Overlapping rapid opens: older snapshot resolving first must NOT clear isLoadingLessons
    // while the newer open's snapshot is still in flight
    ctrl.holdSnapshots(2);
    const firstOpen = store.inspector.open(cachedPoster);
    const secondOpen = store.inspector.open(cachedSheet);
    expect(store.inspector.asset?.id).toBe(cachedSheet.id);
    expect(store.inspector.isLoadingLessons).toBe(true);
    expect(ctrl.snapshotGates).toHaveLength(2);

    // Release older snapshot first -> superseded, must keep isLoadingLessons true and asset = cachedSheet
    ctrl.snapshotGates.shift()!();
    await firstOpen;
    expect(store.inspector.asset?.id).toBe(cachedSheet.id);
    expect(store.inspector.isLoadingLessons).toBe(true);

    // Release newer snapshot -> settles cleanly
    ctrl.snapshotGates.shift()!();
    await secondOpen;
    expect(store.inspector.asset?.id).toBe(cachedSheet.id);
    expect(store.inspector.isLoadingLessons).toBe(false);

    // 4. Transport fault on inspector.open routes exclusively to inspector.saveError
    ctrl.failNext('Inspector snapshot failed');
    await store.inspector.open(cachedPoster);
    expect(store.inspector.saveError).toContain('Inspector snapshot failed');
    expect(store.inspector.isLoadingLessons).toBe(false);
    expect(store.inspector.lessons).toEqual([]);
    expect(store.errorMessage).toBeNull();

    // 5. Opening an externally deleted Asset auto-closes the Inspector drawer
    await ctx.bridge.mutate({ op: 'deleteAsset', assetId: cachedSheet.id });
    await store.inspector.open(cachedSheet);
    expect(store.inspector.asset).toBeNull();
    expect(store.inspector.lessons).toEqual([]);
    expect(store.inspector.isLoadingLessons).toBe(false);
  });

  it('preserves reordered Bundle order and updates Bundle estimate when reorder() races an in-flight snapshot', async () => {
    const ctx = await createTestVault({
      vaultName: 'BundleReorderRaceVault',
      seed: {
        lessons: [
          { key: 'l1', title: 'First Lesson' },
          { key: 'l2', title: 'Second Lesson' },
        ],
        fileAssets: [
          {
            key: 'bigPdf',
            filename: 'poster.pdf',
            title: 'Large Poster',
            sizeBytes: 2 * MB,
          },
        ],
      },
    });

    let releaseSnapshot: (() => void) | null = null;
    let notifySnapshotStarted: (() => void) | null = null;
    const snapshotStarted = new Promise<void>((resolve) => {
      notifySnapshotStarted = resolve;
    });
    let holdNextSnapshot = false;

    const gatedVault: VaultClient = {
      session: (cmd) => ctx.vault.session(cmd),
      mutate: (m) => ctx.vault.mutate(m),
      query: async (q) => {
        if (q.op === 'getVaultSnapshot' && holdNextSnapshot) {
          holdNextSnapshot = false;
          const gate = new Promise<void>((resolve) => {
            releaseSnapshot = resolve;
          });
          notifySnapshotStarted?.();
          const [result] = await Promise.all([ctx.vault.query(q), gate]);
          return result;
        }
        return ctx.vault.query(q);
      },
    };

    const store = createVaultStore({ vault: gatedVault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });

    const l1 = store.lessons.find((l) => l.id === ctx.lessons.l1.id)!;
    const l2 = store.lessons.find((l) => l.id === ctx.lessons.l2.id)!;
    await store.bundle.toggleLesson(l1);
    await store.bundle.toggleLesson(l2);
    const bytesBefore = store.bundle.estimate.totalBytes;
    expect(store.bundle.estimate.assetCount).toBe(0);

    // Link a 2 MB asset to l1; hold its post-mutation snapshot in flight
    holdNextSnapshot = true;
    const linkPromise = store.lessonEditor.linkItems(l1.id, {
      assetIds: [ctx.assets.bigPdf.id],
      assetGroupIds: [],
    });
    await snapshotStarted;

    // Reorder the Bundle queue synchronously while the snapshot is in flight
    store.bundle.reorder([l2.id, l1.id]);

    // Release snapshot -> reordered order is preserved AND estimate updates to include the 2 MB asset
    releaseSnapshot!();
    await linkPromise;

    expect(store.bundle.items.map((l) => l.id)).toEqual([l2.id, l1.id]);
    expect(store.bundle.items[1]?.coverAsset?.id).toBe(ctx.assets.bigPdf.id);
    expect(store.bundle.estimate.assetCount).toBe(1);
    expect(store.bundle.estimate.totalBytes).toBeGreaterThanOrEqual(bytesBefore + 2 * MB);
  });

  it('converges openLesson onto getVaultSnapshot, handles missing Lessons without error, and routes transport faults cleanly', async () => {
    const ctx = await createTestVault({
      vaultName: 'OpenLessonSyncVault',
      seed: {
        themes: [{ key: 'music', name: 'Music', icon: 'music', color: 'amber' }],
        lessons: [
          { key: 'l1', title: 'Rhythm Circle', themeKeys: ['music'], props: ['Drums'] },
          { key: 'l2', title: 'Bell Choir', themeKeys: ['music'] },
        ],
      },
    });

    const ctrl = wrapVaultSnapshotControl(ctx.vault);

    const store = createVaultStore({ vault: ctrl.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });
    ctrl.queryOps.length = 0;

    // 1. openLesson issues getVaultSnapshot exclusively (zero getLesson calls)
    const opened = await store.lessonEditor.open(ctx.lessons.l1.id);
    expect(opened?.id).toBe(ctx.lessons.l1.id);
    expect(opened?.props.map((p) => p.label)).toEqual(['Drums']);
    expect(store.lessonEditor.activeLesson?.id).toBe(ctx.lessons.l1.id);
    expect(ctrl.queryOps).toEqual(['getVaultSnapshot']);

    // 2. Opening an externally deleted Lesson resolves to null, refreshes store.lessons, and leaves errorMessage null
    await ctx.bridge.mutate({ op: 'deleteLesson', id: ctx.lessons.l2.id });
    ctrl.queryOps.length = 0;
    const missing = await store.lessonEditor.open(ctx.lessons.l2.id);
    expect(missing).toBeNull();
    expect(store.lessonEditor.activeLesson).toBeNull();
    expect(store.errorMessage).toBeNull();
    expect(store.lessons.map((l) => l.id)).toEqual([ctx.lessons.l1.id]);
    expect(ctrl.queryOps).toEqual(['getVaultSnapshot']);

    // 3. Re-open l1, then trigger a snapshot transport fault on openLesson('unknown-id'):
    // routes to errorMessage and restores activeLessonId so subsequent snapshots keep l1 open
    await store.lessonEditor.open(ctx.lessons.l1.id);
    expect(store.lessonEditor.activeLesson?.id).toBe(ctx.lessons.l1.id);

    ctrl.failNext('Snapshot transport failed');
    const failed = await store.lessonEditor.open('nonexistent-lesson-id');
    expect(failed).toBeNull();
    expect(store.errorMessage).toContain('Snapshot transport failed');
    expect(store.lessonEditor.activeLesson?.id).toBe(ctx.lessons.l1.id);

    // Subsequent snapshot should keep l1 open (proving activeLessonId was restored)
    await store.setAssetFilterKind('text');
    expect(store.lessonEditor.activeLesson?.id).toBe(ctx.lessons.l1.id);
  });

  it('converges BundleQueue membership edits onto getVaultSnapshot, empties synchronously with zero IPC, routes faults to exportError, and handles overlapping toggles', async () => {
    const ctx = await createTestVault({
      vaultName: 'BundleSnapshotVault',
      seed: {
        lessons: [
          { key: 'l1', title: 'Lesson One' },
          { key: 'l2', title: 'Lesson Two' },
        ],
        fileAssets: [
          {
            key: 'a1',
            filename: 'one.pdf',
            sizeBytes: 100_000,
            lessonKey: 'l1',
          },
          {
            key: 'a2',
            filename: 'two.pdf',
            sizeBytes: 250_000,
            lessonKey: 'l2',
          },
        ],
      },
    });

    const ctrl = wrapVaultSnapshotControl(ctx.vault);

    const store = createVaultStore({ vault: ctrl.vault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'all' });
    expect('refreshEstimate' in store.bundle).toBe(false);

    const l1 = store.lessons.find((l) => l.id === ctx.lessons.l1.id)!;
    const l2 = store.lessons.find((l) => l.id === ctx.lessons.l2.id)!;

    // 1. toggleLesson stages item + isEstimating immediately and uses getVaultSnapshot exclusively
    ctrl.queryOps.length = 0;
    ctrl.holdSnapshots(1);
    const addL1Promise = store.bundle.toggleLesson(l1);
    expect(store.bundle.items.map((l) => l.id)).toEqual([l1.id]);
    expect(store.bundle.isEstimating).toBe(true);
    expect(ctrl.snapshotGates).toHaveLength(1);
    ctrl.snapshotGates.shift()!();
    await addL1Promise;

    expect(ctrl.queryOps).toEqual(['getVaultSnapshot']);
    expect(store.bundle.isEstimating).toBe(false);
    expect(store.bundle.estimate.assetCount).toBe(1);
    expect(store.bundle.estimate.totalBytes).toBeGreaterThanOrEqual(100_000);

    // 2. Overlapping rapid toggles: older snapshot resolving first must NOT clear isEstimating early
    ctrl.queryOps.length = 0;
    ctrl.holdSnapshots(2);
    const addL2Promise = store.bundle.toggleLesson(l2);
    const removeL1Promise = store.bundle.removeLesson(l1.id);
    expect(store.bundle.items.map((l) => l.id)).toEqual([l2.id]);
    expect(store.bundle.isEstimating).toBe(true);
    expect(ctrl.snapshotGates).toHaveLength(2);

    // Release older snapshot first -> superseded, isEstimating stays true
    ctrl.snapshotGates.shift()!();
    await addL2Promise;
    expect(store.bundle.isEstimating).toBe(true);

    // Release newer snapshot -> settles cleanly with l2 estimate
    ctrl.snapshotGates.shift()!();
    await removeL1Promise;
    expect(ctrl.queryOps).toEqual(['getVaultSnapshot', 'getVaultSnapshot']);
    expect(store.bundle.isEstimating).toBe(false);
    expect(store.bundle.items.map((l) => l.id)).toEqual([l2.id]);
    expect(store.bundle.estimate.totalBytes).toBeGreaterThanOrEqual(250_000);

    // 3. Transport fault on toggleLesson routes exclusively to bundle.exportError
    ctrl.failNext('Bundle snapshot failed');
    await store.bundle.toggleLesson(l1);
    expect(store.bundle.exportError).toContain('Bundle snapshot failed');
    expect(store.bundle.isEstimating).toBe(false);
    expect(store.errorMessage).toBeNull();

    // 4. Removing the final Lesson or clearing the Bundle resets synchronously with ZERO IPC queries
    await store.bundle.removeLesson(l2.id);
    expect(store.bundle.items.map((l) => l.id)).toEqual([l1.id]);

    ctrl.queryOps.length = 0;
    await store.bundle.removeLesson(l1.id);
    expect(ctrl.queryOps).toEqual([]);
    expect(store.bundle.items).toEqual([]);
    expect(store.bundle.estimate).toEqual({ totalBytes: 0, assetCount: 0, missingAssets: [] });
    expect(store.bundle.isEstimating).toBe(false);

    await store.bundle.toggleLesson(l1);
    ctrl.queryOps.length = 0;
    store.bundle.clear();
    expect(ctrl.queryOps).toEqual([]);
    expect(store.bundle.items).toEqual([]);
    expect(store.bundle.estimate).toEqual({ totalBytes: 0, assetCount: 0, missingAssets: [] });
    expect(store.bundle.isEstimating).toBe(false);
  });

  it('queries unified Asset picker results via getAssetPickerItems with includeGroups toggling, stale-Tag pruning, and empty fallback when no Vault is active', async () => {
    const ctx = await createTestVault({
      vaultName: 'PickerQueryVault',
      seed: {
        themes: [
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
          { key: 'spring', name: 'Spring', icon: 'sun', color: 'emerald' },
        ],
        fileAssets: [
          {
            key: 'hat',
            filename: 'hat.pdf',
            title: 'Hat Template',
            themeKeys: ['winter'],
            tagNames: ['Craft'],
          },
          {
            key: 'banner',
            filename: 'banner.png',
            title: 'Winter Banner',
            themeKeys: ['winter'],
            tagNames: ['Decor'],
          },
          {
            key: 'flower',
            filename: 'flower.pdf',
            title: 'Flower Sheet',
            themeKeys: ['spring'],
            tagNames: ['Worksheet'],
          },
        ],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft Pack',
        assetIds: [ctx.assets.hat.id],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['GroupOnlyTag'],
      },
    });

    const querySpy = vi.spyOn(ctx.vault, 'query');
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });

    // Before initialize (no active Vault): returns empty picker result with zero IPC
    const emptyResult = await store.queryAssetPicker({ filter: { kind: 'all' } });
    expect(emptyResult).toEqual({ scopedTags: [], effectiveTagIds: [], items: [] });
    expect(querySpy).not.toHaveBeenCalled();

    await store.initialize();
    querySpy.mockClear();

    const decorTag = store.tags.find((t) => t.name === 'Decor')!;
    const groupOnlyTag = store.tags.find((t) => t.name === 'GroupOnlyTag')!;

    // 1. includeGroups: true under Winter -> returns both standalone Asset + Asset Group and combined Tags
    const withGroups = await store.queryAssetPicker({
      filter: { kind: 'theme', themeId: ctx.themes.winter.id },
      includeGroups: true,
    });
    expect(withGroups.scopedTags.map((t) => t.name)).toContain('Decor');
    expect(withGroups.scopedTags.map((t) => t.name)).toContain('GroupOnlyTag');
    expect(withGroups.items.some((i) => i.itemKind === 'group' && i.group.id === group.id)).toBe(
      true
    );
    expect(
      withGroups.items.some((i) => i.itemKind === 'asset' && i.asset.id === ctx.assets.banner.id)
    ).toBe(true);

    // 2. includeGroups: false under Winter -> excludes Asset Groups and Group-only Tags
    const standaloneOnly = await store.queryAssetPicker({
      filter: { kind: 'theme', themeId: ctx.themes.winter.id },
      tagIds: [decorTag.id, groupOnlyTag.id],
      includeGroups: false,
    });
    expect(standaloneOnly.scopedTags.map((t) => t.name)).toEqual(['Decor']);
    expect(standaloneOnly.effectiveTagIds).toEqual([decorTag.id]);
    expect(standaloneOnly.items).toHaveLength(1);
    expect(standaloneOnly.items[0].itemKind).toBe('asset');

    // 3. Stale Tag pruning when switching to Spring scope -> returns pruned effectiveTagIds & Spring items
    const pruned = await store.queryAssetPicker({
      filter: { kind: 'theme', themeId: ctx.themes.spring.id },
      tagIds: [decorTag.id],
      includeGroups: true,
    });
    expect(pruned.effectiveTagIds).toEqual([]);
    expect(pruned.scopedTags.map((t) => t.name)).toEqual(['Worksheet']);
    expect(pruned.items).toHaveLength(1);
    expect(pruned.items[0].itemKind).toBe('asset');

    // All three calls used getAssetPickerItems exclusively
    expect(querySpy.mock.calls.map(([q]) => q.op)).toEqual([
      'getAssetPickerItems',
      'getAssetPickerItems',
      'getAssetPickerItems',
    ]);
  });
});
