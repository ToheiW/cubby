import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { getSharedStdioVaultClient, StdioVaultClient } from './stdioVaultClient';
import { createTestVault } from './testVaultHarness';

const MB = 1024 * 1024;

describe('vault_test_bridge & StdioVaultClient end-to-end smoke suite', () => {
  it('handles startup states (none, missing, corruptDb, missingDb, opened) via real Rust VaultSession', async () => {
    const bridge = getSharedStdioVaultClient();
    const paths = await bridge.resetSession();

    // 1. Fresh config dir -> none
    const initial = await bridge.session({ op: 'startup' });
    expect(initial).toEqual({ status: 'none' });

    // 2. Saved path that does not exist -> missing
    const missingPath = await bridge.setLastVaultPath('MissingVault');
    const missing = await bridge.session({ op: 'startup' });
    expect(missing).toEqual({ status: 'missing', missingPath });

    // 3. Saved folder missing vault.db -> error
    const missingDbPath = await bridge.writeCorruptVault('EmptyFolder', 'missingDb');
    await bridge.setLastVaultPath(missingDbPath);
    const missingDbState = await bridge.session({ op: 'startup' });
    expect(missingDbState.status).toBe('error');
    if (missingDbState.status === 'error') {
      expect(missingDbState.path).toBe(missingDbPath);
      expect(missingDbState.message).toMatch(/missing vault\.db/i);
    }

    // 4. Saved folder with corrupt vault.db -> error
    const corruptDbPath = await bridge.writeCorruptVault('CorruptVault', 'corruptDb');
    await bridge.setLastVaultPath(corruptDbPath);
    const corruptDbState = await bridge.session({ op: 'startup' });
    expect(corruptDbState.status).toBe('error');
    if (corruptDbState.status === 'error') {
      expect(corruptDbState.path).toBe(corruptDbPath);
      expect(corruptDbState.message).toMatch(/database error/i);
    }

    // 5. Create real Vault -> Startup opens it cleanly
    const realVaultPath = path.join(paths.vaultsDir, 'HealthyVault');
    const created = await bridge.session({ op: 'createVault', path: realVaultPath });
    expect(created.name).toBe('HealthyVault');

    const reopened = await bridge.session({ op: 'startup' });
    expect(reopened.status).toBe('opened');
    if (reopened.status === 'opened') {
      expect(reopened.vault.path).toBe(created.path);
    }
  });

  it('correlates concurrent Promise.all queries accurately over NDJSON and isolates sessions via resetSession', async () => {
    const ctx = await createTestVault({
      seed: {
        themes: [
          { key: 'weather', name: 'Weather', icon: 'cloud', color: 'sky' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          {
            key: 'rain',
            title: 'Rainstorm Song',
            aimsMarkdown: 'Practice soft-to-loud rhythm',
            themeKeys: ['weather', 'music'],
            tags: ['Songs'],
            props: ['Rainstick', 'Hand Drum'],
          },
        ],
        textAssets: [
          {
            key: 'chant',
            title: 'Rain Chant',
            notesMarkdown: 'Clap on beat 1 and 3',
            themeKeys: ['weather'],
            tagNames: ['Warmup'],
            lessonKey: 'rain',
          },
        ],
      },
    });

    // Fire 5 concurrent queries over the single persistent stdio pipe
    const [themes, tags, scopedTags, lessons, assets, lessonDetail] = await Promise.all([
      ctx.vault.query({ op: 'listThemes' }),
      ctx.vault.query({ op: 'listTags' }),
      ctx.vault.query({ op: 'listScopedAssetTags', filter: { kind: 'all' } }),
      ctx.vault.query({ op: 'listLessons' }),
      ctx.vault.query({ op: 'listAssets' }),
      ctx.vault.query({ op: 'getLesson', id: ctx.lessons.rain.id }),
    ]);

    expect(themes.map((t) => t.name)).toEqual(['Weather', 'Music']);
    expect(tags.map((t) => t.name).sort()).toEqual(['Songs', 'Warmup']);
    expect(scopedTags.map((t) => t.name)).toEqual(['Warmup']);
    expect(lessons.map((l) => l.title)).toEqual(['Rainstorm Song']);
    expect(assets.map((a) => a.title)).toEqual(['Rain Chant']);
    expect(lessonDetail.props.map((p) => p.label)).toEqual(['Rainstick', 'Hand Drum']);

    // Resetting the persistent worker session isolates completely into a fresh TempDir
    const nextCtx = await createTestVault();
    expect(nextCtx.paths.rootDir).not.toBe(ctx.paths.rootDir);
    expect(await nextCtx.vault.query({ op: 'listThemes' })).toEqual([]);
    expect(await nextCtx.vault.query({ op: 'listLessons' })).toEqual([]);
  });

  it('estimates 210+ MB sparse-file Bundles across tiers, flags unlinked missing Assets, and exports a real ZIP', async () => {
    const ctx = await createTestVault({
      exportDate: '2026-11-30',
      seed: {
        lessons: [
          { key: 'small', title: 'Small Pack', props: ['Crayons'] },
          { key: 'medium', title: 'Medium Pack', props: ['Tambourine'] },
          { key: 'huge', title: 'Huge Pack', props: ['Parachute'] },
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

    // Green tier (~20 MB)
    const green = await ctx.vault.query({
      op: 'estimateBundleSize',
      lessonIds: [ctx.lessons.small.id],
    });
    expect(green.totalBytes).toBeGreaterThanOrEqual(20 * MB);
    expect(green.totalBytes).toBeLessThan(100 * MB);
    expect(green.missingAssets).toEqual([]);

    // Amber tier (~130 MB)
    const amber = await ctx.vault.query({
      op: 'estimateBundleSize',
      lessonIds: [ctx.lessons.small.id, ctx.lessons.medium.id],
    });
    expect(amber.totalBytes).toBeGreaterThanOrEqual(130 * MB);
    expect(amber.totalBytes).toBeLessThan(200 * MB);

    // Red tier (> 210 MB) + missing-Asset warning from real disk unlink
    const red = await ctx.vault.query({
      op: 'estimateBundleSize',
      lessonIds: [ctx.lessons.huge.id, ctx.lessons.small.id, ctx.lessons.medium.id],
    });
    expect(red.totalBytes).toBeGreaterThan(210 * MB);
    expect(red.missingAssets).toHaveLength(1);
    expect(red.missingAssets[0]).toMatchObject({
      lessonId: ctx.lessons.huge.id,
      assetId: ctx.assets.missingPdf.id,
      filename: 'lost_cards.pdf',
    });

    // Real ZIP export on disk with pinned export date
    const exported = await ctx.vault.mutate({
      op: 'exportBundleZip',
      lessonIds: [ctx.lessons.huge.id, ctx.lessons.small.id, ctx.lessons.medium.id],
    });
    expect(exported.zipFilename).toBe('Week_Prep_2026-11-30.zip');
    expect(exported.lessonCount).toBe(3);
    expect(exported.assetCount).toBe(3); // 3 present files; 1 missing skipped with warning
    expect(exported.missingAssets).toHaveLength(1);
    expect(fs.existsSync(exported.zipPath)).toBe(true);

    const zipBytes = fs.readFileSync(exported.zipPath);
    // Standard ZIP local file header magic bytes: PK\x03\x04
    expect(zipBytes[0]).toBe(0x50);
    expect(zipBytes[1]).toBe(0x4b);
    expect(zipBytes[2]).toBe(0x03);
    expect(zipBytes[3]).toBe(0x04);
  });

  it('tracks real FakeTrashAdapter paths (ADR-0003 Lesson retention vs Move/Delete Asset) and injects faults via withVaultFaults', async () => {
    const ctx = await createTestVault({
      seed: {
        lessons: [{ key: 'lesson', title: 'Senses Exploration' }],
      },
    });

    // Import one file with Copy (leaves original intact) and one with Move (trashes original)
    const copySrc = await ctx.createFixtureFile('worksheet.pdf', { content: '%PDF-1.4 copy' });
    const moveSrc = await ctx.createFixtureFile('poster.png', { content: 'fake-png-bytes' });

    const copied = await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [copySrc],
        lessonId: ctx.lessons.lesson.id,
        moveOriginals: false,
      },
    });
    expect(copied.trashedOriginalCount).toBe(0);
    expect(await ctx.trashedPaths()).toEqual([]);

    const moved = await ctx.vault.mutate({
      op: 'importFileAssets',
      input: {
        sourcePaths: [moveSrc],
        lessonId: ctx.lessons.lesson.id,
        moveOriginals: true,
      },
    });
    expect(moved.trashedOriginalCount).toBe(1);
    expect(await ctx.trashedPaths()).toEqual([moveSrc]);

    // ADR-0003: Deleting the Lesson NEVER trashes linked Asset files
    await ctx.vault.mutate({ op: 'deleteLesson', id: ctx.lessons.lesson.id });
    expect(await ctx.trashedPaths()).toEqual([moveSrc]);
    const remainingAssets = await ctx.vault.query({ op: 'listAssets' });
    expect(remainingAssets).toHaveLength(2);

    // Permanently deleting an Asset trashes its canonical Vault file path
    const copiedAsset = copied.assets[0];
    const expectedVaultFilePath = path.join(ctx.vaultInfo!.path, copiedAsset.relativePath!);
    await ctx.vault.mutate({ op: 'deleteAsset', assetId: copiedAsset.id });
    expect(await ctx.trashedPaths()).toEqual([moveSrc, expectedVaultFilePath]);

    // withVaultFaults intercepts targeted mutations without modifying real Rust state
    const freshLesson = await ctx.vault.mutate({
      op: 'createLesson',
      input: { title: 'Original Title' },
    });
    ctx.vault.setFault('updateLesson', 'Disk is read-only');
    await expect(
      ctx.vault.mutate({
        op: 'updateLesson',
        input: { id: freshLesson.id, title: 'Should Not Persist' },
      })
    ).rejects.toThrow('Disk is read-only');

    const persisted = await ctx.vault.query({ op: 'getLesson', id: freshLesson.id });
    expect(persisted.title).toBe('Original Title');

    ctx.vault.setFault('updateLesson', null);
    const updated = await ctx.vault.mutate({
      op: 'updateLesson',
      input: { id: freshLesson.id, title: 'Persisted Title' },
    });
    expect(updated.title).toBe('Persisted Title');
  });

  it('cleanly shuts down a dedicated StdioVaultClient process on close()', async () => {
    const dedicated = new StdioVaultClient();
    const paths = await dedicated.resetSession();
    expect(fs.existsSync(paths.rootDir)).toBe(true);

    await dedicated.close();
    // TempDir is cleaned up by Rust Drop when vault_test_bridge exits on EOF
    expect(fs.existsSync(paths.rootDir)).toBe(false);
  });
});
