import path from 'node:path';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import App from '../App.svelte';
import { createVaultStore } from '$lib/store/vaultStore.svelte';
import { createTestVault, renderApp } from './testVaultHarness';

describe('VaultStore over real StdioVaultClient + MockDesktopShellAdapter', () => {
  it('initializes from real Rust VaultSession and passes explicit activeVault.path to shell.resolveAssetUrl across Vault switches', async () => {
    const ctx = await createTestVault({
      vaultName: 'VaultAlpha',
      seed: {
        themes: [{ key: 'senses', name: 'The Senses', icon: 'eye', color: 'amber' }],
        lessons: [
          {
            key: 'sound',
            title: 'Sound Matching',
            themeKeys: ['senses'],
            tags: ['Game'],
            props: ['Shakers'],
          },
        ],
        fileAssets: [
          {
            key: 'poster',
            filename: 'poster.png',
            content: 'png-bytes',
            lessonKey: 'sound',
          },
        ],
      },
    });

    const resolveSpy = vi.spyOn(ctx.shell, 'resolveAssetUrl');

    // Construct store via { vault, shell } dependency object
    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });

    // Before initialization there is no active Vault -> returns '' without calling shell
    expect(store.resolveAssetUrl('assets/foo/poster.png')).toBe('');
    expect(resolveSpy).not.toHaveBeenCalled();

    await store.initialize();

    expect(store.status).toBe('ready');
    expect(store.activeVault?.path).toBe(ctx.vaultInfo!.path);
    expect(store.themes.map((t) => t.name)).toEqual(['The Senses']);
    expect(store.lessons.map((l) => l.title)).toEqual(['Sound Matching']);
    expect(store.assets.map((a) => a.filename)).toEqual(['poster.png']);

    const relPath = store.assets[0].relativePath!;
    const urlA = store.resolveAssetUrl(relPath);
    expect(resolveSpy).toHaveBeenLastCalledWith(ctx.vaultInfo!.path, relPath);
    expect(urlA).toBe(
      `asset://localhost/${encodeURIComponent(`${ctx.vaultInfo!.path}/${relPath}`)}`
    );

    // Switch to a brand-new second Vault via shell.pickFolder + vault.session(createVault)
    const secondVaultDir = path.join(ctx.paths.vaultsDir, 'VaultBeta');
    ctx.shell.queueFolderResponse(secondVaultDir);
    const created = await store.createNewVault();
    expect(created).toBe(true);
    expect(store.activeVault?.name).toBe('VaultBeta');
    expect(store.activeVault?.path).not.toBe(ctx.vaultInfo!.path);

    // Stateless shell immediately resolves URLs against VaultBeta's root
    const urlB = store.resolveAssetUrl('assets/new-id/card.pdf');
    expect(resolveSpy).toHaveBeenLastCalledWith(
      store.activeVault!.path,
      'assets/new-id/card.pdf'
    );
    expect(urlB).toBe(
      `asset://localhost/${encodeURIComponent(`${store.activeVault!.path}/assets/new-id/card.pdf`)}`
    );
    expect(urlB).not.toContain('VaultAlpha');
  });

  it('commits bulk Tag + Theme updates in a single atomic bulkUpdateAssetMetadata mutation and rolls back completely on invalid Theme', async () => {
    const ctx = await createTestVault({
      seed: {
        themes: [
          { key: 'weather', name: 'Weather', icon: 'cloud', color: 'sky' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        textAssets: [
          { key: 'a1', title: 'Rain Chant', notesMarkdown: 'Clap twice' },
          { key: 'a2', title: 'Thunder Game', notesMarkdown: 'Stomp softly' },
        ],
      },
    });

    // Also verify positional (vault, shell) overload works seamlessly
    const store = createVaultStore(ctx.vault, ctx.shell);
    await store.initialize();

    store.toggleAssetSelection(ctx.assets.a1.id);
    store.toggleAssetSelection(ctx.assets.a2.id);

    const mutateSpy = vi.spyOn(ctx.vault, 'mutate');

    // 1. Atomic success: both Tags and Themes sent in ONE bulkUpdateAssetMetadata mutation
    const ok = await store.bulkAddAssetMetadata(
      ['Worksheet', 'Warmup'],
      [ctx.themes.weather.id, ctx.themes.music.id]
    );
    expect(ok).toBe(true);
    expect(mutateSpy).toHaveBeenCalledTimes(1);
    expect(mutateSpy).toHaveBeenCalledWith({
      op: 'bulkUpdateAssetMetadata',
      input: {
        assetIds: [ctx.assets.a1.id, ctx.assets.a2.id],
        tagNames: ['Worksheet', 'Warmup'],
        themeIds: [ctx.themes.weather.id, ctx.themes.music.id],
      },
    });

    for (const id of [ctx.assets.a1.id, ctx.assets.a2.id]) {
      const asset = store.assets.find((a) => a.id === id);
      expect(asset?.tags.map((t) => t.name).sort()).toEqual(['Warmup', 'Worksheet']);
      expect(asset?.themeIds).toEqual([ctx.themes.weather.id, ctx.themes.music.id]);
    }

    // 2. Atomic rollback: invalid Theme ID rejects and leaves ZERO partial Tag persisted in SQLite
    mutateSpy.mockClear();
    const failed = await store.bulkAddAssetMetadata(
      ['ShouldNeverPersist'],
      ['nonexistent-theme-id']
    );
    expect(failed).toBe(false);
    expect(store.errorMessage).toMatch(/theme not found/i);
    expect(mutateSpy).toHaveBeenCalledTimes(1);

    const tagsAfterFailure = await ctx.vault.query({ op: 'listTags' });
    expect(tagsAfterFailure.map((t) => t.name)).not.toContain('ShouldNeverPersist');
  });

  it('imports files via importFileAssets, records real FakeTrashAdapter paths on Trash/Move, and forwards OS opener/fault actions cleanly', async () => {
    const ctx = await createTestVault({
      seed: {
        lessons: [{ key: 'lesson', title: 'Story Circle' }],
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    await store.openLesson(ctx.lessons.lesson.id);

    const copySrc = await ctx.createFixtureFile('flashcards.pdf', { content: '%PDF-1.4 cards' });
    const moveSrc = await ctx.createFixtureFile('melody.mp3', { content: 'ID3-mp3' });

    // Copy import via native picker -> queues pendingTrashOriginals, leaves original untouched
    ctx.shell.queueFileResponse([copySrc]);
    const copyResult = await store.pickAndImportFileAssets({
      lessonId: ctx.lessons.lesson.id,
      moveOriginals: false,
    });
    expect(copyResult?.assets).toHaveLength(1);
    expect(store.pendingTrashOriginals?.originalPaths).toEqual([copySrc]);
    expect(await ctx.trashedPaths()).toEqual([]);

    // Confirm trashing verified original -> real FakeTrashAdapter records copySrc
    const trashed = await store.trashPendingOriginals();
    expect(trashed).toBe(true);
    expect(store.pendingTrashOriginals).toBeNull();
    expect(await ctx.trashedPaths()).toEqual([copySrc]);

    // Move import via importFileAssets with moveOriginals
    const moveResult = await store.importFileAssets({
      lessonId: ctx.lessons.lesson.id,
      sourcePaths: [moveSrc],
      moveOriginals: true,
    });
    expect(moveResult?.trashedOriginalCount).toBe(1);
    expect(await ctx.trashedPaths()).toEqual([copySrc, moveSrc]);

    // OS opener calls go to DesktopShellAdapter (mocked), NOT VaultClient
    const importedAssetId = copyResult!.assets[0].id;
    await store.openAssetInDefaultApp(importedAssetId);
    await store.revealAssetInFinder(importedAssetId);
    expect(ctx.shell.getOpenedAssetIds()).toEqual([importedAssetId]);
    expect(ctx.shell.getRevealedAssetIds()).toEqual([importedAssetId]);

    // Targeted fault injection via withVaultFaults surfaces lessonSaveError without faking state
    ctx.vault.setFault('updateLesson', 'Disk is read-only');
    const failedUpdate = await store.updateLesson({
      id: ctx.lessons.lesson.id,
      title: 'Unsaved Title',
    });
    expect(failedUpdate).toBeNull();
    expect(store.lessonSaveError).toBe('Disk is read-only');
  });
});

describe('App root over real StdioVaultClient + MockDesktopShellAdapter', () => {
  it('mounts <App {vault, shell} /> via renderApp, resolves cover URL from explicit vaultRoot, and persists real UI mutations', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'ClassroomVault',
      seed: {
        themes: [
          { key: 'senses', name: 'The Senses', icon: 'eye', color: 'amber' },
          { key: 'weather', name: 'Weather', icon: 'cloud', color: 'sky' },
        ],
        lessons: [
          {
            key: 'sound',
            title: 'Sound Matching',
            themeKeys: ['senses'],
            tags: ['Game'],
          },
        ],
        fileAssets: [
          {
            key: 'poster',
            filename: 'poster.png',
            content: 'png-bytes',
            themeKeys: ['senses'],
            lessonKey: 'sound',
          },
        ],
        coverAssets: [{ lessonKey: 'sound', assetKey: 'poster' }],
      },
    });

    // Vault boots straight from real Rust VaultSession via { vault, shell } props
    expect(await screen.findByText('Sound Matching')).toBeInTheDocument();
    expect(screen.getByText('ClassroomVault')).toBeInTheDocument();

    // Cover image URL was resolved statelessly using activeVault.path + relativePath
    const expectedCoverUrl = `asset://localhost/${encodeURIComponent(
      `${ctx.vaultInfo!.path}/${ctx.assets.poster.relativePath!}`
    )}`;
    const coverImg = await screen.findByRole('img', { name: /poster/i });
    expect(coverImg).toHaveAttribute('src', expectedCoverUrl);

    // Switch to Assets tab, select the Asset, and apply Tag + Theme in one atomic mutation
    const mutateSpy = vi.spyOn(ctx.vault, 'mutate');
    await user.click(screen.getByRole('tab', { name: /assets/i }));
    const selectCheckbox = await screen.findByRole('checkbox', { name: /select poster/i });
    await user.click(selectCheckbox);

    await user.click(screen.getByRole('button', { name: /add tags \/ themes/i }));
    const dialog = await screen.findByRole('dialog');
    const tagInput = within(dialog).getByLabelText(/add tags/i);
    await user.type(tagInput, 'Visual{Enter}');
    await user.click(within(dialog).getByRole('button', { name: /weather/i }));
    await user.click(within(dialog).getByRole('button', { name: /apply to 1 asset/i }));

    await waitFor(() => {
      expect(mutateSpy).toHaveBeenCalledWith({
        op: 'bulkUpdateAssetMetadata',
        input: {
          assetIds: [ctx.assets.poster.id],
          tagNames: ['Visual'],
          themeIds: [ctx.themes.weather.id],
        },
      });
    });

    // Verify persisted state directly in real SQLite via Rust VaultClient
    const persistedAssets = await ctx.vault.query({ op: 'listAssets' });
    const persistedPoster = persistedAssets.find((a) => a.id === ctx.assets.poster.id);
    expect(persistedPoster?.tags.map((t) => t.name)).toContain('Visual');
    expect(persistedPoster?.themeIds).toEqual([ctx.themes.senses.id, ctx.themes.weather.id]);
  });
});
