import { describe, expect, it } from 'vitest';
import { InMemoryVaultAdapter } from '$lib/adapter/inMemoryVaultAdapter';
import { createVaultStore } from './vaultStore.svelte';

describe('VaultStore', () => {
  it('shows the vault picker on first launch when no vault is saved', async () => {
    const adapter = new InMemoryVaultAdapter();
    const store = createVaultStore(adapter);

    await store.initialize();

    expect(store.status).toBe('picker');
    expect(store.activeVault).toBeNull();
    expect(store.missingVaultPath).toBeNull();
  });

  it('auto-opens the last active vault on startup when it still exists', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/TeachingVault',
          name: 'TeachingVault',
          themeCount: 2,
          lessonCount: 5,
          assetCount: 12,
        },
      ],
      lastVaultPath: '/Users/teacher/TeachingVault',
    });
    const store = createVaultStore(adapter);

    await store.initialize();

    expect(store.status).toBe('ready');
    expect(store.activeVault?.name).toBe('TeachingVault');
    expect(store.activeVault?.lessonCount).toBe(5);
  });

  it('falls back to the picker with a missing path notice when the saved vault no longer exists', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [],
      lastVaultPath: '/Users/teacher/MovedVault',
    });
    const store = createVaultStore(adapter);

    await store.initialize();

    expect(store.status).toBe('picker');
    expect(store.activeVault).toBeNull();
    expect(store.missingVaultPath).toBe('/Users/teacher/MovedVault');
    expect(store.errorMessage).toBeNull();
  });

  it('surfaces the actual startup error instead of missing-folder notice when opening the saved vault fails', async () => {
    const adapter = new InMemoryVaultAdapter({
      startupError: {
        path: '/Users/teacher/CorruptVault',
        message: 'Database error: file is not a database',
      },
    });
    const store = createVaultStore(adapter);

    await store.initialize();

    expect(store.status).toBe('picker');
    expect(store.activeVault).toBeNull();
    expect(store.missingVaultPath).toBeNull();
    expect(store.errorMessage).toContain('/Users/teacher/CorruptVault');
    expect(store.errorMessage).toContain('Database error: file is not a database');
  });

  it('creates a brand-new empty vault when the user chooses a folder', async () => {
    const adapter = new InMemoryVaultAdapter({
      folderResponses: ['/Users/teacher/SpringVault'],
    });
    const store = createVaultStore(adapter);
    await store.initialize();

    const created = await store.createNewVault();

    expect(created).toBe(true);
    expect(store.status).toBe('ready');
    expect(store.activeVault).toEqual({
      path: '/Users/teacher/SpringVault',
      name: 'SpringVault',
      themeCount: 0,
      lessonCount: 0,
      assetCount: 0,
    });
    expect(adapter.getLastVaultPath()).toBe('/Users/teacher/SpringVault');
  });

  it('switches to another existing vault without restarting', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/VaultA',
          name: 'VaultA',
          themeCount: 1,
          lessonCount: 3,
          assetCount: 4,
        },
        {
          path: '/Users/teacher/VaultB',
          name: 'VaultB',
          themeCount: 4,
          lessonCount: 9,
          assetCount: 18,
        },
      ],
      lastVaultPath: '/Users/teacher/VaultA',
      folderResponses: ['/Users/teacher/VaultB'],
    });
    const store = createVaultStore(adapter);
    await store.initialize();
    store.selectNav({ kind: 'unassigned' });

    const switched = await store.openExistingVault();

    expect(switched).toBe(true);
    expect(store.activeVault?.name).toBe('VaultB');
    expect(store.activeVault?.lessonCount).toBe(9);
    expect(store.navSelection).toEqual({ kind: 'all' });
    expect(adapter.getLastVaultPath()).toBe('/Users/teacher/VaultB');
  });

  it('keeps current state unchanged if the user cancels folder selection', async () => {
    const adapter = new InMemoryVaultAdapter({
      folderResponses: [null],
    });
    const store = createVaultStore(adapter);
    await store.initialize();

    const result = await store.openExistingVault();

    expect(result).toBe(false);
    expect(store.status).toBe('picker');
    expect(store.errorMessage).toBeNull();
  });

  it('loads ordered Themes on startup and supports creating, updating, reordering, and deleting Themes', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 2,
          lessonCount: 3,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-2',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            lessonCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-1',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            lessonCount: 2,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
    const store = createVaultStore(adapter);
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
      id: 't-2',
      name: 'Weather & Seasons',
      icon: 'cloud-rain',
      color: 'teal',
    });
    expect(updated?.name).toBe('Weather & Seasons');
    expect(updated?.icon).toBe('cloud-rain');
    expect(updated?.color).toBe('teal');
    expect(store.themes.find((t) => t.id === 't-2')?.name).toBe('Weather & Seasons');

    // Reorder Themes and verify persistence across store re-init
    const reordered = await store.reorderThemes([music!.id, 't-1', 't-2']);
    expect(reordered).toBe(true);
    expect(store.themes.map((t) => t.name)).toEqual(['Music', 'The Senses', 'Weather & Seasons']);

    const reopenedStore = createVaultStore(adapter);
    await reopenedStore.initialize();
    expect(reopenedStore.themes.map((t) => t.name)).toEqual([
      'Music',
      'The Senses',
      'Weather & Seasons',
    ]);

    // Select a Theme then delete it -> resets navSelection to 'all'
    store.selectNav({ kind: 'theme', themeId: music!.id });
    expect(store.activeTheme?.name).toBe('Music');

    const deleted = await store.deleteTheme(music!.id);
    expect(deleted).toBe(true);
    expect(store.themes.map((t) => t.name)).toEqual(['The Senses', 'Weather & Seasons']);
    expect(store.navSelection).toEqual({ kind: 'all' });
    expect(store.activeTheme).toBeNull();
    expect(store.activeVault?.themeCount).toBe(2);
  });

  it('creates Lessons pre-linked to active Theme or unassigned, filters by navSelection, and toggles grid/list view', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 2,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            lessonCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-music',
            name: 'Music',
            icon: 'music',
            color: 'violet',
            sortOrder: 1,
            lessonCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
    const store = createVaultStore(adapter);
    await store.initialize();

    expect(store.viewMode).toBe('grid');
    store.setViewMode('list');
    expect(store.viewMode).toBe('list');

    // Create in All Lessons -> unassigned and opened
    const unassignedLesson = await store.createNewLesson();
    expect(unassignedLesson).not.toBeNull();
    expect(unassignedLesson?.themeIds).toEqual([]);
    expect(store.activeLesson?.id).toBe(unassignedLesson?.id);

    // Switch to The Senses -> closes activeLesson, create pre-links to The Senses
    await store.selectNav({ kind: 'theme', themeId: 't-senses' });
    expect(store.activeLesson).toBeNull();
    expect(store.lessons).toEqual([]);

    const sensesLesson = await store.createNewLesson();
    expect(sensesLesson?.themeIds).toEqual(['t-senses']);
    expect(store.activeLesson?.id).toBe(sensesLesson?.id);
    expect(store.lessons.map((l) => l.id)).toEqual([sensesLesson!.id]);

    // Filter Unassigned -> only unassignedLesson
    await store.selectNav({ kind: 'unassigned' });
    expect(store.lessons.map((l) => l.id)).toEqual([unassignedLesson!.id]);

    // Filter All -> both lessons
    await store.selectNav({ kind: 'all' });
    expect(store.lessons.length).toBe(2);
    expect(store.activeVault?.lessonCount).toBe(2);
  });

  it('updates Lesson title, manages M:N Themes, surfaces save errors, preserves Lessons on Theme delete, and deletes Lessons', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 2,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            lessonCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-music',
            name: 'Music',
            icon: 'music',
            color: 'violet',
            sortOrder: 1,
            lessonCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
    const store = createVaultStore(adapter);
    await store.initialize();

    const created = await store.createNewLesson();
    expect(created).not.toBeNull();

    // Update title
    const updated = await store.updateLesson({ id: created!.id, title: 'Listening Walk' });
    expect(updated?.title).toBe('Listening Walk');
    expect(store.activeLesson?.title).toBe('Listening Walk');
    expect(store.lessonSaveError).toBeNull();

    // Surface save error without wiping activeLesson
    adapter.setUpdateLessonError('Disk is read-only');
    const failed = await store.updateLesson({ id: created!.id, title: 'Will Fail' });
    expect(failed).toBeNull();
    expect(store.lessonSaveError).toBe('Disk is read-only');
    expect(store.activeLesson?.title).toBe('Listening Walk');
    adapter.setUpdateLessonError(null);

    // Assign to two Themes (M:N)
    const assigned = await store.setLessonThemes(created!.id, ['t-senses', 't-music']);
    expect(assigned?.themeIds).toEqual(['t-senses', 't-music']);

    // Narrow to only t-senses, then delete t-senses -> Lesson remains in All & Unassigned
    await store.setLessonThemes(created!.id, ['t-senses']);
    await store.deleteTheme('t-senses');
    expect(store.activeLesson?.themeIds).toEqual([]);

    await store.selectNav({ kind: 'unassigned' });
    expect(store.lessons.map((l) => l.id)).toEqual([created!.id]);

    // Delete Lesson
    await store.openLesson(created!.id);
    const deleted = await store.deleteLesson(created!.id);
    expect(deleted).toBe(true);
    expect(store.activeLesson).toBeNull();
    expect(store.lessons).toEqual([]);
    expect(store.activeVault?.lessonCount).toBe(0);
    expect(adapter.getTrashedLessonIds()).toEqual([created!.id]);
  });

  it('attaches and deduplicates Tags case-insensitively, prunes orphaned Tags, and composes Tag filtering with navSelection', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 1,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            lessonCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });
    const store = createVaultStore(adapter);
    await store.initialize();

    // Create one Lesson in The Senses and one Unassigned Lesson
    await store.selectNav({ kind: 'theme', themeId: 't-senses' });
    const sensesLesson = await store.createNewLesson();
    await store.selectNav({ kind: 'all' });
    const unassignedLesson = await store.createNewLesson();

    // Attach Tags with case-variant deduplication
    const afterFirst = await store.attachTagToLesson(sensesLesson!.id, 'Songs/Tambourins');
    expect(afterFirst?.tags.map((t) => t.name)).toEqual(['Songs/Tambourins']);
    const songsTagId = afterFirst!.tags[0].id;

    const afterSecond = await store.attachTagToLesson(unassignedLesson!.id, 'songs/tambourins');
    expect(afterSecond?.tags.map((t) => t.id)).toEqual([songsTagId]);
    expect(store.tags.map((t) => t.name)).toEqual(['Songs/Tambourins']);

    const afterCraft = await store.attachTagToLesson(sensesLesson!.id, 'Craft');
    const craftTagId = afterCraft!.tags.find((t) => t.name === 'Craft')!.id;
    expect(store.tags.map((t) => t.name)).toEqual(['Craft', 'Songs/Tambourins']);

    // Filter by Songs/Tambourins in All Lessons -> both Lessons
    await store.selectTagFilter(songsTagId);
    expect(store.activeTag?.name).toBe('Songs/Tambourins');
    expect(store.lessons.length).toBe(2);

    // Compose with Theme(The Senses) -> only sensesLesson
    await store.selectNav({ kind: 'theme', themeId: 't-senses' });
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

    await store.detachTagFromLesson(sensesLesson!.id, craftTagId);
    expect(store.tags.map((t) => t.name)).toEqual(['Songs/Tambourins']);
    expect(store.activeTag).toBeNull();
    expect(store.lessons.length).toBe(2);
  });

  it('adds, edits, reorders, deletes, and cascades stateless Props on a Lesson', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 0,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
    });
    const store = createVaultStore(adapter);
    await store.initialize();

    const lesson = await store.createNewLesson();
    expect(lesson).not.toBeNull();
    expect(store.activeLesson?.props).toEqual([]);

    // Add 3 Props in order
    const p1 = await store.addProp(lesson!.id, '  Tambourine  ');
    const p2 = await store.addProp(lesson!.id, 'Bongo Drums');
    const p3 = await store.addProp(lesson!.id, 'Blindfolds');
    expect(p1?.label).toBe('Tambourine');
    expect(store.activeLesson?.props.map((p) => p.label)).toEqual([
      'Tambourine',
      'Bongo Drums',
      'Blindfolds',
    ]);
    expect(store.activeLesson?.props.map((p) => p.sortOrder)).toEqual([0, 1, 2]);

    // Reject blank Prop label and surface error
    const blank = await store.addProp(lesson!.id, '   ');
    expect(blank).toBeNull();
    expect(store.lessonSaveError).toMatch(/empty/i);

    // Edit Prop inline
    const updated = await store.updateProp(p2!.id, 'Hand Bongo Drums');
    expect(updated?.label).toBe('Hand Bongo Drums');
    expect(store.activeLesson?.props.map((p) => p.label)).toEqual([
      'Tambourine',
      'Hand Bongo Drums',
      'Blindfolds',
    ]);
    expect(store.lessonSaveError).toBeNull();

    // Reorder Props and verify persistence across reload
    const reordered = await store.reorderProps(lesson!.id, [p3!.id, p1!.id, p2!.id]);
    expect(reordered).toBe(true);
    expect(store.activeLesson?.props.map((p) => p.label)).toEqual([
      'Blindfolds',
      'Tambourine',
      'Hand Bongo Drums',
    ]);

    const reloadedStore = createVaultStore(adapter);
    await reloadedStore.initialize();
    await reloadedStore.openLesson(lesson!.id);
    expect(reloadedStore.activeLesson?.props.map((p) => p.label)).toEqual([
      'Blindfolds',
      'Tambourine',
      'Hand Bongo Drums',
    ]);

    // Delete a single Prop
    const deletedProp = await store.deleteProp(p1!.id);
    expect(deletedProp).toBe(true);
    expect(store.activeLesson?.props.map((p) => p.label)).toEqual([
      'Blindfolds',
      'Hand Bongo Drums',
    ]);

    // Deleting the Lesson cascades and removes its Props
    const deletedLesson = await store.deleteLesson(lesson!.id);
    expect(deletedLesson).toBe(true);
    await expect(adapter.getLesson(lesson!.id)).rejects.toThrow(/not found/i);
  });

  it('imports Assets with collision renaming, stages Trash toast without auto-trashing, trashes only on explicit action, and deletes/opens/reveals Assets', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 0,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      fileResponses: [['/Users/teacher/Desktop/worksheet.pdf', '/Users/teacher/Desktop/song.mp3']],
      sourceFileSizes: {
        '/Users/teacher/Desktop/worksheet.pdf': 125000,
        '/Users/teacher/Desktop/song.mp3': 3400000,
      },
    });
    const store = createVaultStore(adapter);
    await store.initialize();

    const lesson = await store.createNewLesson();
    expect(lesson).not.toBeNull();

    // Pick and import two files
    const result = await store.pickAndImportAssets(lesson!.id);
    expect(result?.assets.map((a) => a.filename)).toEqual(['worksheet.pdf', 'song.mp3']);
    expect(store.activeLesson?.assets.length).toBe(2);
    expect(store.activeVault?.assetCount).toBe(2);

    // Trash toast is staged with verified original paths, and nothing has been trashed yet
    expect(store.pendingTrashOriginals).toEqual({
      lessonId: lesson!.id,
      importedCount: 2,
      originalPaths: ['/Users/teacher/Desktop/worksheet.pdf', '/Users/teacher/Desktop/song.mp3'],
    });
    expect(adapter.getTrashedOriginalPaths()).toEqual([]);

    // Explicit Trash toast action trashes only those verified originals and clears toast
    const trashed = await store.trashPendingOriginals();
    expect(trashed).toBe(true);
    expect(adapter.getTrashedOriginalPaths()).toEqual([
      '/Users/teacher/Desktop/worksheet.pdf',
      '/Users/teacher/Desktop/song.mp3',
    ]);
    expect(store.pendingTrashOriginals).toBeNull();

    // Re-importing same filename auto-renames to worksheet (2).pdf and stages toast
    await store.importAssets(lesson!.id, ['/Users/teacher/Desktop/worksheet.pdf']);
    expect(store.activeLesson?.assets.map((a) => a.filename)).toEqual([
      'worksheet.pdf',
      'song.mp3',
      'worksheet (2).pdf',
    ]);
    expect(store.pendingTrashOriginals?.importedCount).toBe(1);

    // Dismissing toast leaves originals untouched
    store.dismissTrashOriginalsToast();
    expect(store.pendingTrashOriginals).toBeNull();
    expect(adapter.getTrashedOriginalPaths()).toEqual([
      '/Users/teacher/Desktop/worksheet.pdf',
      '/Users/teacher/Desktop/song.mp3',
    ]);

    // Open in Default App & Reveal in Finder
    const firstAssetId = store.activeLesson!.assets[0].id;
    await store.openAssetInDefaultApp(firstAssetId);
    await store.revealAssetInFinder(firstAssetId);
    expect(adapter.getOpenedAssetIds()).toEqual([firstAssetId]);
    expect(adapter.getRevealedAssetIds()).toEqual([firstAssetId]);

    // Delete Asset moves Vault file to Trash and removes from activeLesson
    const deleted = await store.deleteAsset(firstAssetId);
    expect(deleted).toBe(true);
    expect(adapter.getTrashedAssetIds()).toEqual([firstAssetId]);
    expect(store.activeLesson?.assets.map((a) => a.filename)).toEqual([
      'song.mp3',
      'worksheet (2).pdf',
    ]);
    expect(store.activeVault?.assetCount).toBe(2);
  });

  it('searches across title, aims, Props, Tags, and Assets, composes filters, and broadens via searchAllLessons', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SearchVault',
          name: 'SearchVault',
          themeCount: 2,
          lessonCount: 3,
          assetCount: 2,
        },
      ],
      lastVaultPath: '/Users/teacher/SearchVault',
      themesByVault: {
        '/Users/teacher/SearchVault': [
          {
            id: 'theme-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 'theme-weather',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SearchVault': [
          {
            id: 'lesson-1',
            title: 'Listening Walk',
            aimsMarkdown: 'Explore **auditory** cues outdoors.',
            coverAssetId: null,
            themeIds: ['theme-senses'],
            tags: [{ id: 'tag-songs', name: 'Songs/Tambourins', createdAt: '2026-01-01T00:00:00Z' }],
            props: [
              {
                id: 'prop-1',
                lessonId: 'lesson-1',
                label: 'Wooden Tambourine',
                sortOrder: 0,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            assets: [
              {
                id: 'asset-1',
                lessonId: 'lesson-1',
                filename: 'forest_audio_clip.mp3',
                relativePath: 'assets/lesson-1/forest_audio_clip.mp3',
                mimeType: 'audio/mpeg',
                kind: 'audio',
                sizeBytes: 2048,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-03T00:00:00Z',
          },
          {
            id: 'lesson-2',
            title: 'Cloud Collage',
            aimsMarkdown: 'Glue fluffy cotton balls onto blue cardstock.',
            coverAssetId: null,
            themeIds: ['theme-weather'],
            tags: [{ id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' }],
            props: [
              {
                id: 'prop-2',
                lessonId: 'lesson-2',
                label: 'Safety Scissors',
                sortOrder: 0,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            assets: [
              {
                id: 'asset-2',
                lessonId: 'lesson-2',
                filename: 'cumulus_worksheet.pdf',
                relativePath: 'assets/lesson-2/cumulus_worksheet.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 4096,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'lesson-3',
            title: 'Unassigned Draft',
            aimsMarkdown: 'Quick circle warm-up.',
            coverAssetId: null,
            themeIds: [],
            tags: [],
            props: [
              {
                id: 'prop-3',
                lessonId: 'lesson-3',
                label: 'Silk Scarves',
                sortOrder: 0,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();
    expect(store.lessons).toHaveLength(3);

    // Search by title
    await store.setSearchQuery('listening');
    expect(store.searchQuery).toBe('listening');
    expect(store.lessons.map((l) => l.id)).toEqual(['lesson-1']);

    // Search by aimsMarkdown
    await store.setSearchQuery('CARDSTOCK');
    expect(store.lessons.map((l) => l.id)).toEqual(['lesson-2']);

    // Search by Prop label
    await store.setSearchQuery('silk scarves');
    expect(store.lessons.map((l) => l.id)).toEqual(['lesson-3']);

    // Search by Tag name
    await store.setSearchQuery('tambourins');
    expect(store.lessons.map((l) => l.id)).toEqual(['lesson-1']);

    // Search by Asset filename
    await store.setSearchQuery('cumulus_worksheet.pdf');
    expect(store.lessons.map((l) => l.id)).toEqual(['lesson-2']);

    // Scope to Weather + Craft tag while searching for "tambourine" -> 0 matches
    await store.selectNav({ kind: 'theme', themeId: 'theme-weather' });
    await store.selectTagFilter('tag-craft');
    await store.setSearchQuery('tambourine');
    expect(store.lessons).toHaveLength(0);

    // searchAllLessons keeps searchQuery, switches nav to 'all', and clears activeTagId
    await store.searchAllLessons();
    expect(store.navSelection).toEqual({ kind: 'all' });
    expect(store.activeTagId).toBeNull();
    expect(store.searchQuery).toBe('tambourine');
    expect(store.lessons.map((l) => l.id)).toEqual(['lesson-1']);

    // clearSearch resets query and restores all lessons
    await store.clearSearch();
    expect(store.searchQuery).toBe('');
    expect(store.lessons).toHaveLength(3);
  });

  it('auto-selects cover Asset, supports explicit Set as Cover, resolves asset URLs, and falls back on delete', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 0,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
    });
    const store = createVaultStore(adapter);
    await store.initialize();

    const lesson = await store.createNewLesson();
    expect(lesson).not.toBeNull();
    expect(store.activeLesson?.coverAsset).toBeNull();

    // Import audio first -> still no visual cover
    await store.importAssets(lesson!.id, ['/Users/teacher/Desktop/song.mp3']);
    expect(store.activeLesson?.coverAsset).toBeNull();
    expect(store.lessons[0]?.coverAsset).toBeNull();

    // Import PDF then PNG -> earliest visual (PDF) auto-selected as cover
    await store.importAssets(lesson!.id, [
      '/Users/teacher/Desktop/worksheet.pdf',
      '/Users/teacher/Desktop/flashcard.png',
    ]);
    const pdfAsset = store.activeLesson!.assets.find((a) => a.kind === 'pdf')!;
    const imgAsset = store.activeLesson!.assets.find((a) => a.kind === 'image')!;
    const audioAsset = store.activeLesson!.assets.find((a) => a.kind === 'audio')!;

    expect(store.activeLesson?.coverAsset?.id).toBe(pdfAsset.id);
    expect(store.lessons[0]?.coverAsset?.id).toBe(pdfAsset.id);

    // resolveAssetUrl builds an asset URL for relativePath under active Vault
    const imgUrl = store.resolveAssetUrl(imgAsset.relativePath!);
    expect(imgUrl).toContain('asset://');
    expect(imgUrl).toContain(encodeURIComponent(`/Users/teacher/SpringVault/${imgAsset.relativePath}`));

    // Explicitly Set as Cover to image -> updates activeLesson and lessons list immediately
    const updated = await store.setLessonCoverAsset(lesson!.id, imgAsset.id);
    expect(updated?.coverAssetId).toBe(imgAsset.id);
    expect(store.activeLesson?.coverAsset?.id).toBe(imgAsset.id);
    expect(store.lessons[0]?.coverAsset?.id).toBe(imgAsset.id);

    // Rejects setting non-visual audio asset as cover
    const rejected = await store.setLessonCoverAsset(lesson!.id, audioAsset.id);
    expect(rejected).toBeNull();
    expect(store.errorMessage).toMatch(/image and pdf/i);
    store.clearError();

    // Deleting current cover image falls back to PDF immediately in both detail & grid summary
    await store.deleteAsset(imgAsset.id);
    expect(store.activeLesson?.coverAssetId).toBeNull();
    expect(store.activeLesson?.coverAsset?.id).toBe(pdfAsset.id);
    expect(store.lessons[0]?.coverAsset?.id).toBe(pdfAsset.id);
  });

  it('queues Lessons across Themes into an ephemeral Bundle, reorders, tracks WeChat size tiers, exports with warnings, and clears on Vault switch', async () => {
    const MB = 1024 * 1024;
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SpringVault',
          name: 'SpringVault',
          themeCount: 2,
          lessonCount: 3,
          assetCount: 4,
        },
        {
          path: '/Users/teacher/FallVault',
          name: 'FallVault',
          themeCount: 0,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/SpringVault',
      themesByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 't-senses',
            name: 'The Senses',
            icon: 'ear',
            color: 'amber',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-weather',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SpringVault': [
          {
            id: 'l-small',
            title: 'Listening Walk',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-senses'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-small',
                lessonId: 'l-small',
                filename: 'small.pdf',
                relativePath: 'assets/l-small/small.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 20 * MB,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 'l-medium',
            title: 'Rainstorm Video Pack',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-weather'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-medium',
                lessonId: 'l-medium',
                filename: 'rain.mp3',
                relativePath: 'assets/l-medium/rain.mp3',
                mimeType: 'audio/mpeg',
                kind: 'audio',
                sizeBytes: 110 * MB,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 'l-huge',
            title: 'Full Term Pack',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-weather'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-huge',
                lessonId: 'l-huge',
                filename: 'huge.zip',
                relativePath: 'assets/l-huge/huge.zip',
                mimeType: 'application/octet-stream',
                kind: 'other',
                sizeBytes: 100 * MB,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
              {
                id: 'a-missing',
                lessonId: 'l-huge',
                filename: 'lost_cards.pdf',
                relativePath: 'assets/l-huge/lost_cards.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 5 * MB,
                isMissing: true,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();

    // Select first Theme and add l-small -> green (< 100 MB)
    await store.selectNav({ kind: 'theme', themeId: 't-senses' });
    await store.toggleLessonInBundle(store.lessons[0]);
    expect(store.bundleItems.map((l) => l.id)).toEqual(['l-small']);
    expect(store.bundleSizeTier).toBe('green');

    // Switch to second Theme and add l-medium -> amber (130 MB)
    await store.selectNav({ kind: 'theme', themeId: 't-weather' });
    const medium = store.lessons.find((l) => l.id === 'l-medium')!;
    const huge = store.lessons.find((l) => l.id === 'l-huge')!;
    await store.toggleLessonInBundle(medium);
    expect(store.bundleItems.map((l) => l.id)).toEqual(['l-small', 'l-medium']);
    expect(store.bundleSizeTier).toBe('amber');

    // Add l-huge -> red (> 200 MB) and reports missing asset
    await store.toggleLessonInBundle(huge);
    expect(store.bundleSizeTier).toBe('red');
    expect(store.bundleEstimate.missingAssets).toHaveLength(1);
    expect(store.bundleEstimate.missingAssets[0].filename).toBe('lost_cards.pdf');

    // Reorder queue
    store.reorderBundle(['l-huge', 'l-small', 'l-medium']);
    expect(store.bundleItems.map((l) => l.id)).toEqual(['l-huge', 'l-small', 'l-medium']);

    // Export still succeeds even when red (> 200 MB)
    const exported = await store.exportBundleZip();
    expect(exported).not.toBeNull();
    expect(exported?.zipFilename).toBe('Week_Prep_2026-11-30.zip');
    expect(exported?.missingAssets).toHaveLength(1);
    expect(adapter.getExportedBundleCalls()).toEqual([['l-huge', 'l-small', 'l-medium']]);

    // Switching Vault clears ephemeral Bundle state
    adapter.queueFolderResponse('/Users/teacher/FallVault');
    await store.openExistingVault();
    expect(store.bundleItems).toEqual([]);
    expect(store.bundleEstimate.totalBytes).toBe(0);
    expect(store.lastBundleExport).toBeNull();
  });

  it('updates queued Bundle item thumbnail when Lesson Cover Asset changes', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/CoverVault',
          name: 'CoverVault',
          themeCount: 0,
          lessonCount: 1,
          assetCount: 2,
        },
      ],
      lastVaultPath: '/Users/teacher/CoverVault',
      lessonsByVault: {
        '/Users/teacher/CoverVault': [
          {
            id: 'l-1',
            title: 'Autumn Leaves',
            aimsMarkdown: '',
            coverAssetId: 'a-1',
            themeIds: [],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-1',
                lessonId: 'l-1',
                filename: 'leaf1.png',
                relativePath: 'assets/l-1/leaf1.png',
                mimeType: 'image/png',
                kind: 'image',
                sizeBytes: 1024,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
              {
                id: 'a-2',
                lessonId: 'l-1',
                filename: 'leaf2.png',
                relativePath: 'assets/l-1/leaf2.png',
                mimeType: 'image/png',
                kind: 'image',
                sizeBytes: 2048,
                isMissing: false,
                createdAt: '2026-01-01T00:01:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();
    await store.toggleLessonInBundle(store.lessons[0]);
    expect(store.bundleItems[0].coverAsset?.id).toBe('a-1');

    await store.setLessonCoverAsset('l-1', 'a-2');

    expect(store.bundleItems[0].coverAssetId).toBe('a-2');
    expect(store.bundleItems[0].coverAsset?.id).toBe('a-2');
    expect(store.bundleItems[0].coverAsset?.filename).toBe('leaf2.png');
  });

  it('snapshots Lesson Themes on import, unlinks Assets with cover fallback, preserves Assets on Lesson/Theme deletion, and browses Assets across scopes', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/ReusableVault',
          name: 'ReusableVault',
          themeCount: 2,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/ReusableVault',
      themesByVault: {
        '/Users/teacher/ReusableVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            lessonCount: 0,
            assetCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-music',
            name: 'Music',
            icon: 'music',
            color: 'violet',
            sortOrder: 1,
            lessonCount: 0,
            assetCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();

    // Create a Lesson inside Christmas and import two visual files
    await store.selectNav({ kind: 'theme', themeId: 't-christmas' });
    const lesson = await store.createNewLesson();
    expect(lesson).not.toBeNull();

    const imported = await store.importAssets(lesson!.id, [
      '/Users/teacher/Desktop/tree.pdf',
      '/Users/teacher/Desktop/star.png',
    ]);
    expect(imported?.assets.length).toBe(2);
    const [pdfAsset, imgAsset] = imported!.assets;

    // Newly imported Assets snapshotted Christmas Theme
    expect(pdfAsset.themeIds).toEqual(['t-christmas']);
    expect(imgAsset.themeIds).toEqual(['t-christmas']);

    // Editing Lesson Themes later does NOT alter already-snapshotted Asset Themes
    await store.setLessonThemes(lesson!.id, ['t-music']);

    // Explicitly set star.png as cover, then unlink it -> falls back to tree.pdf without trashing
    await store.setLessonCoverAsset(lesson!.id, imgAsset.id);
    expect(store.activeLesson?.coverAsset?.id).toBe(imgAsset.id);

    const unlinked = await store.unlinkAssetFromLesson(lesson!.id, imgAsset.id);
    expect(unlinked).toBe(true);
    expect(store.activeLesson?.assets.map((a) => a.id)).toEqual([pdfAsset.id]);
    expect(store.activeLesson?.coverAssetId).toBeNull();
    expect(store.activeLesson?.coverAsset?.id).toBe(pdfAsset.id);
    expect(adapter.getTrashedAssetIds()).toEqual([]);

    // Switch to Assets tab under Christmas -> both snapshotted Assets are present
    await store.selectNav({ kind: 'theme', themeId: 't-christmas' });
    await store.setActiveTab('assets');
    expect(store.activeTab).toBe('assets');
    expect(store.assets.map((a) => a.id).sort()).toEqual([pdfAsset.id, imgAsset.id].sort());

    const christmasTheme = store.themes.find((t) => t.id === 't-christmas');
    expect(christmasTheme?.assetCount).toBe(2);

    // Deleting the Lesson keeps pdfAsset intact in the Vault (with 0 linked Lessons)
    await store.deleteLesson(lesson!.id);
    await store.setActiveTab('assets');
    expect(store.assets.length).toBe(2);
    expect(store.assets.every((a) => a.lessonIds.length === 0)).toBe(true);

    // Deleting Christmas Theme preserves both Assets and moves them to Unassigned
    await store.deleteTheme('t-christmas');
    await store.selectNav({ kind: 'unassigned' });
    expect(store.assets.length).toBe(2);
  });

  it('imports standalone file Assets inheriting active Theme and active Tag filters in both Copy and Move modes', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/ImportVault',
          name: 'ImportVault',
          themeCount: 1,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/ImportVault',
      themesByVault: {
        '/Users/teacher/ImportVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      tagsByVault: {
        '/Users/teacher/ImportVault': [
          { id: 'tag-worksheet', name: 'Worksheet', createdAt: '2026-01-01T00:00:00Z' },
          { id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();
    await store.selectNav({ kind: 'theme', themeId: 't-christmas' });
    await store.setActiveTab('assets');
    await store.setAssetFilterTagIds(['tag-worksheet']);

    // Copy mode: inherits Christmas + Worksheet, stages opt-in trash toast, does NOT trash yet
    const copyResult = await store.importFileAssets({
      lessonId: null,
      sourcePaths: ['/Users/teacher/Downloads/snowman.pdf'],
      moveOriginals: false,
    });
    expect(copyResult?.assets.length).toBe(1);
    expect(copyResult?.assets[0].themeIds).toEqual(['t-christmas']);
    expect(copyResult?.assets[0].tags.map((t) => t.name)).toEqual(['Worksheet']);
    expect(copyResult?.assets[0].lessonIds).toEqual([]);
    expect(store.pendingTrashOriginals).toEqual({
      lessonId: null,
      importedCount: 1,
      originalPaths: ['/Users/teacher/Downloads/snowman.pdf'],
    });
    expect(store.importMoveNotice).toBeNull();
    expect(adapter.getTrashedOriginalPaths()).toEqual([]);

    // Opt-in trash works for standalone imports too
    const trashed = await store.trashPendingOriginals();
    expect(trashed).toBe(true);
    expect(adapter.getTrashedOriginalPaths()).toEqual(['/Users/teacher/Downloads/snowman.pdf']);
    expect(store.pendingTrashOriginals).toBeNull();

    // Move mode: trashes immediately, suppresses opt-in toast, sets clean move confirmation notice
    const moveResult = await store.importFileAssets({
      lessonId: null,
      sourcePaths: ['/Users/teacher/Downloads/reindeer.png'],
      moveOriginals: true,
    });
    expect(moveResult?.assets.length).toBe(1);
    expect(moveResult?.trashedOriginalCount).toBe(1);
    expect(moveResult?.verifiedOriginalPaths).toEqual([]);
    expect(store.pendingTrashOriginals).toBeNull();
    expect(store.importMoveNotice).toEqual({ importedCount: 1, trashedCount: 1 });
    expect(adapter.getTrashedOriginalPaths()).toEqual([
      '/Users/teacher/Downloads/snowman.pdf',
      '/Users/teacher/Downloads/reindeer.png',
    ]);
  });

  it('filters Assets by scoped Tags (AND), kind, Unused, and synchronized search with Search All Assets', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/FilterVault',
          name: 'FilterVault',
          themeCount: 2,
          lessonCount: 1,
          assetCount: 4,
        },
      ],
      lastVaultPath: '/Users/teacher/FilterVault',
      themesByVault: {
        '/Users/teacher/FilterVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-weather',
            name: 'Weather',
            icon: 'sun',
            color: 'sky',
            sortOrder: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/FilterVault': [
          {
            id: 'l-holiday',
            title: 'Holiday Circle',
            aimsMarkdown: 'Warm-up songs.',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-lesson-only', name: 'LessonOnly', createdAt: '2026-01-01T00:00:00Z' }],
            props: [],
            assets: [
              {
                id: 'a-tree-pdf',
                title: 'Origami Paper Tree',
                notesMarkdown: 'Fold along the gold dotted line.',
                filename: 'scan_04.pdf',
                relativePath: 'assets/a-tree-pdf/scan_04.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 2048,
                themeIds: ['t-christmas'],
                tags: [
                  { id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' },
                  { id: 'tag-worksheet', name: 'Worksheet', createdAt: '2026-01-01T00:00:00Z' },
                ],
                createdAt: '2026-01-01T00:00:00Z',
                updatedAt: '2026-01-04T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-04T00:00:00Z',
          },
        ],
      },
      assetsByVault: {
        '/Users/teacher/FilterVault': [
          {
            id: 'a-freeze-game',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze when jingle bells stop.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            themeIds: ['t-christmas'],
            tags: [
              { id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' },
              { id: 'tag-game', name: 'Game', createdAt: '2026-01-01T00:00:00Z' },
            ],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-03T00:00:00Z',
          },
          {
            id: 'a-rain-song',
            title: 'Raindrop Song',
            notesMarkdown: 'Clap along slowly.',
            filename: 'raindrop.mp3',
            relativePath: 'assets/a-rain-song/raindrop.mp3',
            mimeType: 'audio/mpeg',
            kind: 'audio',
            sizeBytes: 4096,
            themeIds: ['t-weather'],
            tags: [{ id: 'tag-song', name: 'Song', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'a-loose-note',
            title: 'Quick Icebreaker',
            notesMarkdown: 'Stand in a circle and wave.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            themeIds: [],
            tags: [{ id: 'tag-draft', name: 'Draft', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();

    // Expanded Lesson search matches linked Asset display title and notes
    await store.setSearchQuery('Origami Paper Tree');
    expect(store.lessons.map((l) => l.id)).toEqual(['l-holiday']);
    await store.setSearchQuery('gold dotted line');
    expect(store.lessons.map((l) => l.id)).toEqual(['l-holiday']);
    await store.clearSearch();

    // Switch to Assets tab under Christmas -> scopedAssetTags lists only Christmas Asset tags
    await store.selectNav({ kind: 'theme', themeId: 't-christmas' });
    await store.setActiveTab('assets');
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual(['Craft', 'Game', 'Worksheet']);
    expect(store.assets.map((a) => a.id)).toEqual(['a-tree-pdf', 'a-freeze-game']);

    // Toggle #Craft -> matches both Christmas assets, and scopedAssetTags stays intact
    await store.toggleAssetFilterTag('tag-craft');
    expect(store.assetFilterTagIds).toEqual(['tag-craft']);
    expect(store.assets.map((a) => a.id)).toEqual(['a-tree-pdf', 'a-freeze-game']);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual(['Craft', 'Game', 'Worksheet']);

    // Add #Game -> AND matching narrows to only a-freeze-game, scopedAssetTags still shows all 3
    await store.toggleAssetFilterTag('tag-game');
    expect(store.assetFilterTagIds).toEqual(['tag-craft', 'tag-game']);
    expect(store.assets.map((a) => a.id)).toEqual(['a-freeze-game']);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual(['Craft', 'Game', 'Worksheet']);

    // Clear filters -> restores all Christmas assets
    await store.clearAssetFilters();
    expect(store.assetFilterTagIds).toEqual([]);
    expect(store.assetFilterKind).toBeNull();
    expect(store.assetUnusedOnly).toBe(false);
    expect(store.assets.map((a) => a.id)).toEqual(['a-tree-pdf', 'a-freeze-game']);

    // Kind filter: pdf -> only a-tree-pdf
    await store.setAssetFilterKind('pdf');
    expect(store.assets.map((a) => a.id)).toEqual(['a-tree-pdf']);

    // Combine with Unused -> 0 matches because a-tree-pdf is linked to l-holiday
    await store.toggleAssetUnusedOnly();
    expect(store.assetUnusedOnly).toBe(true);
    expect(store.assets).toEqual([]);

    // Switch kind to All (null) with Unused still active -> only a-freeze-game
    await store.setAssetFilterKind(null);
    expect(store.assets.map((a) => a.id)).toEqual(['a-freeze-game']);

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
    expect(store.assets.map((a) => a.id)).toEqual(['a-rain-song']);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual([
      'Craft',
      'Draft',
      'Game',
      'Song',
      'Worksheet',
    ]);
  });

  it('links existing Assets to a Lesson without duplicates, auto-selects cover thumbnail, refreshes Assets, and updates Bundle estimate', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/LinkVault',
          name: 'LinkVault',
          themeCount: 1,
          lessonCount: 1,
          assetCount: 2,
        },
      ],
      lastVaultPath: '/Users/teacher/LinkVault',
      themesByVault: {
        '/Users/teacher/LinkVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/LinkVault': [
          {
            id: 'l-holiday',
            title: 'Holiday Circle',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      assetsByVault: {
        '/Users/teacher/LinkVault': [
          {
            id: 'a-tree-pdf',
            title: 'Origami Tree',
            notesMarkdown: 'Fold carefully',
            filename: 'tree.pdf',
            relativePath: 'assets/a-tree-pdf/tree.pdf',
            mimeType: 'application/pdf',
            kind: 'pdf',
            sizeBytes: 1024 * 1024,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-02T00:00:00Z',
          },
          {
            id: 'a-freeze-game',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze when the bells stop.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-game', name: 'Game', createdAt: '2026-01-01T00:00:00Z' }],
            lessonIds: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();

    // Add lesson to Bundle and open it
    await store.toggleLessonInBundle(store.lessons[0]);
    const bytesBefore = store.bundleEstimate.totalBytes;
    expect(store.bundleEstimate.assetCount).toBe(0);

    await store.openLesson('l-holiday');
    expect(store.activeLesson?.assets).toEqual([]);
    expect(store.activeLesson?.coverAsset).toBeNull();

    // Link both existing Assets (passing a duplicate ID to verify deduplication)
    const updated = await store.linkAssetsToLesson('l-holiday', [
      'a-tree-pdf',
      'a-freeze-game',
      'a-tree-pdf',
    ]);
    expect(updated).not.toBeNull();
    expect(store.activeLesson?.assets.map((a) => a.id)).toEqual(['a-tree-pdf', 'a-freeze-game']);
    expect(store.activeLesson?.coverAsset?.id).toBe('a-tree-pdf');
    expect(store.lessons[0]?.coverAsset?.id).toBe('a-tree-pdf');
    expect(store.bundleItems[0]?.coverAsset?.id).toBe('a-tree-pdf');

    // Bundle estimate updated with the newly linked 1 MB PDF
    expect(store.bundleEstimate.assetCount).toBe(1);
    expect(store.bundleEstimate.totalBytes).toBeGreaterThan(bytesBefore);

    // Assets list refreshed with updated lessonIds
    const refreshedPdf = store.assets.find((a) => a.id === 'a-tree-pdf');
    expect(refreshedPdf?.lessonIds).toEqual(['l-holiday']);
  });

  it('estimates Bundle size with nominal text overhead for text Assets without flagging them as missing', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/TextBundleVault',
          name: 'TextBundleVault',
          themeCount: 0,
          lessonCount: 2,
          assetCount: 3,
        },
      ],
      lastVaultPath: '/Users/teacher/TextBundleVault',
      lessonsByVault: {
        '/Users/teacher/TextBundleVault': [
          {
            id: 'l-empty',
            title: 'Baseline Lesson',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: [],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 'l-with-text',
            title: 'Text & File Lesson',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: [],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-text',
                title: 'Christmas Freeze Dance',
                notesMarkdown: 'Play holiday music and freeze when paused.',
                filename: null,
                relativePath: null,
                mimeType: 'text/markdown',
                kind: 'text',
                sizeBytes: 0,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
              {
                id: 'a-pdf',
                title: 'Craft Template',
                notesMarkdown: 'Print on A4 cardstock.',
                filename: 'craft.pdf',
                relativePath: 'assets/a-pdf/craft.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 4096,
                isMissing: false,
                createdAt: '2026-01-01T00:00:00Z',
              },
              {
                id: 'a-missing',
                title: 'Missing Audio',
                notesMarkdown: '',
                filename: 'missing.mp3',
                relativePath: 'assets/a-missing/missing.mp3',
                mimeType: 'audio/mpeg',
                kind: 'audio',
                sizeBytes: 2048,
                isMissing: true,
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();

    const baselineEstimate = await adapter.estimateBundleSize(['l-empty']);
    const withTextEstimate = await adapter.estimateBundleSize(['l-with-text']);

    expect(withTextEstimate.assetCount).toBe(1);
    expect(withTextEstimate.missingAssets).toHaveLength(1);
    expect(withTextEstimate.missingAssets[0].filename).toBe('missing.mp3');
    // Must exceed baseline + binary file size (4096) due to text Asset nominal overhead + file notes
    expect(withTextEstimate.totalBytes).toBeGreaterThan(baselineEstimate.totalBytes + 4096);
  });

  it('creates text Assets, inspects and live-syncs edits across Lessons, manages Themes/Tags, and deletes Assets with cleanup', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/InspectorVault',
          name: 'InspectorVault',
          themeCount: 2,
          lessonCount: 1,
          assetCount: 1,
        },
      ],
      lastVaultPath: '/Users/teacher/InspectorVault',
      themesByVault: {
        '/Users/teacher/InspectorVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            lessonCount: 1,
            assetCount: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-music',
            name: 'Music',
            icon: 'music',
            color: 'violet',
            sortOrder: 1,
            lessonCount: 0,
            assetCount: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/InspectorVault': [
          {
            id: 'l-holiday',
            title: 'Holiday Circle',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-pdf',
                lessonId: 'l-holiday',
                filename: 'scan_04.pdf',
                relativePath: 'assets/a-pdf/scan_04.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 2048,
                isMissing: false,
                themeIds: ['t-christmas'],
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();

    // 1. Create a standalone text Asset under Christmas with tags
    const standalone = await store.createTextAsset({
      title: 'Christmas Freeze Dance',
      notesMarkdown: 'Freeze when the music stops!',
      themeIds: ['t-christmas'],
      tagNames: ['Game', 'Movement'],
      lessonId: null,
    });
    expect(standalone).not.toBeNull();
    expect(standalone?.kind).toBe('text');
    expect(standalone?.themeIds).toEqual(['t-christmas']);
    expect(standalone?.tags.map((t) => t.name)).toEqual(['Game', 'Movement']);
    expect(store.assets.some((a) => a.id === standalone!.id)).toBe(true);
    expect(store.tags.map((t) => t.name)).toEqual(['Game', 'Movement']);

    // 2. Open Lesson and create a text Asset inside it -> snapshots Lesson's Themes when omitted
    await store.openLesson('l-holiday');
    const inLessonText = await store.createTextAsset({
      title: 'Sleigh Bell Echo',
      notesMarkdown: 'Shake bells in rhythm.',
      tagNames: ['game'],
      lessonId: 'l-holiday',
    });
    expect(inLessonText).not.toBeNull();
    expect(inLessonText?.themeIds).toEqual(['t-christmas']);
    expect(inLessonText?.lessonIds).toEqual(['l-holiday']);
    expect(store.activeLesson?.assets.some((a) => a.id === inLessonText!.id)).toBe(true);

    // 3. Inspect a-pdf while l-holiday is open -> edit title, notes, Themes, Tags -> live sync everywhere
    const pdfAsset = store.activeLesson!.assets.find((a) => a.id === 'a-pdf')!;
    await store.inspectAsset(pdfAsset);
    expect(store.inspectedAsset?.id).toBe('a-pdf');
    expect(store.inspectedAssetLessons.map((l) => l.id)).toEqual(['l-holiday']);

    await store.updateAsset({
      id: 'a-pdf',
      title: 'Paper Tree Template',
      notesMarkdown: 'Fold along **dotted** lines.',
    });
    expect(store.inspectedAsset?.title).toBe('Paper Tree Template');
    expect(store.inspectedAsset?.filename).toBe('scan_04.pdf');
    expect(store.activeLesson?.assets.find((a) => a.id === 'a-pdf')?.title).toBe('Paper Tree Template');
    expect(store.activeLesson?.assets.find((a) => a.id === 'a-pdf')?.notesMarkdown).toBe(
      'Fold along **dotted** lines.'
    );
    expect(store.assets.find((a) => a.id === 'a-pdf')?.title).toBe('Paper Tree Template');

    await store.setAssetThemes('a-pdf', ['t-christmas', 't-music']);
    expect(store.inspectedAsset?.themeIds).toEqual(['t-christmas', 't-music']);
    expect(store.activeLesson?.assets.find((a) => a.id === 'a-pdf')?.themeIds).toEqual([
      't-christmas',
      't-music',
    ]);

    const tagged = await store.attachTagToAsset('a-pdf', 'Craft');
    expect(tagged?.tags.map((t) => t.name)).toEqual(['Craft']);
    expect(store.tags.some((t) => t.name === 'Craft')).toBe(true);

    // 4. Jump to Lesson from Inspector closes Inspector and opens the Lesson
    await store.setActiveTab('assets');
    await store.inspectAsset(store.assets.find((a) => a.id === 'a-pdf')!);
    await store.jumpToLessonFromInspector('l-holiday');
    expect(store.inspectedAsset).toBeNull();
    expect(store.activeTab).toBe('lessons');
    expect(store.activeLesson?.id).toBe('l-holiday');

    // 5. Deleting a-pdf closes Inspector, unlinks from Lesson, and prunes orphaned Craft tag
    await store.inspectAsset(store.assets.find((a) => a.id === 'a-pdf')!);
    const deleted = await store.deleteAsset('a-pdf');
    expect(deleted).toBe(true);
    expect(store.inspectedAsset).toBeNull();
    expect(store.activeLesson?.assets.some((a) => a.id === 'a-pdf')).toBe(false);
    expect(store.tags.some((t) => t.name === 'Craft')).toBe(false);
    expect(adapter.getTrashedAssetIds()).toEqual(['a-pdf']);
  });

  it('persists Asset selection across filters, creates Lessons with inherited Themes & Tag union, links idempotently with Bundle refresh, and runs bulk Tag/Theme updates', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/BulkVault',
          name: 'BulkVault',
          themeCount: 2,
          lessonCount: 1,
          assetCount: 3,
        },
        {
          path: '/Users/teacher/OtherVault',
          name: 'OtherVault',
          themeCount: 0,
          lessonCount: 0,
          assetCount: 0,
        },
      ],
      lastVaultPath: '/Users/teacher/BulkVault',
      themesByVault: {
        '/Users/teacher/BulkVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-winter',
            name: 'Winter',
            icon: 'snowflake',
            color: 'sky',
            sortOrder: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/BulkVault': [
          {
            id: 'l-existing',
            title: 'Existing Holiday Plan',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [
              {
                id: 'a-sheet',
                title: 'Tree Worksheet',
                notesMarkdown: 'Print double sided',
                filename: 'tree.pdf',
                relativePath: 'assets/a-sheet/tree.pdf',
                mimeType: 'application/pdf',
                kind: 'pdf',
                sizeBytes: 50_000,
                themeIds: ['t-christmas', 't-winter'],
                tags: [
                  { id: 'tag-worksheet', name: 'Worksheet', createdAt: '2026-01-01T00:00:00Z' },
                ],
                createdAt: '2026-01-01T00:00:00Z',
              },
            ],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      assetsByVault: {
        '/Users/teacher/BulkVault': [
          {
            id: 'a-game',
            title: 'Christmas Freeze Dance',
            notesMarkdown: 'Freeze when bells stop.',
            filename: null,
            relativePath: null,
            mimeType: 'text/markdown',
            kind: 'text',
            sizeBytes: 0,
            themeIds: ['t-christmas', 't-winter'],
            tags: [{ id: 'tag-game', name: 'Game', createdAt: '2026-01-01T00:00:01Z' }],
            createdAt: '2026-01-01T00:01:00Z',
          },
          {
            id: 'a-craft',
            title: 'Star Template',
            notesMarkdown: 'Fold along dotted lines',
            filename: 'star.png',
            relativePath: 'assets/a-craft/star.png',
            mimeType: 'image/png',
            kind: 'image',
            sizeBytes: 80_000,
            themeIds: ['t-christmas'],
            tags: [{ id: 'tag-craft', name: 'Craft', createdAt: '2026-01-01T00:00:02Z' }],
            createdAt: '2026-01-01T00:02:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();

    // Queue l-existing into Bundle so we can verify Bundle estimate refresh on linkSelectedAssetsToLesson
    await store.toggleLessonInBundle(store.lessons[0]);
    const initialBundleBytes = store.bundleEstimate.totalBytes;

    // Browse Christmas Assets and select across multiple filter switches
    await store.selectNav({ kind: 'theme', themeId: 't-christmas' });
    await store.setActiveTab('assets');

    await store.toggleAssetFilterTag('tag-worksheet');
    store.toggleAssetSelection('a-sheet');
    expect(store.selectedAssetIds).toEqual(['a-sheet']);

    // Switch Tag filter to #Game -> a-sheet disappears from view, but remains selected
    await store.toggleAssetFilterTag('tag-worksheet');
    await store.toggleAssetFilterTag('tag-game');
    expect(store.assets.map((a) => a.id)).toEqual(['a-game']);
    expect(store.selectedAssetIds).toEqual(['a-sheet']);
    store.toggleAssetSelection('a-game');
    expect(store.selectedAssetIds).toEqual(['a-sheet', 'a-game']);

    // Switch kind & Unused & search filters -> selection still persists
    await store.clearAssetFilters();
    await store.setAssetFilterKind('image');
    await store.toggleAssetUnusedOnly();
    await store.setSearchQuery('star');
    expect(store.assets.map((a) => a.id)).toEqual(['a-craft']);
    store.toggleAssetSelection('a-craft');
    expect(store.selectedAssetIds).toEqual(['a-sheet', 'a-game', 'a-craft']);

    // Bulk add Tags & Themes -> updates all 3 selected Assets and preserves selection
    const bulkOk = await store.bulkAddAssetMetadata(['Preschool'], ['t-winter']);
    expect(bulkOk).toBe(true);
    expect(store.selectedAssetIds).toEqual(['a-sheet', 'a-game', 'a-craft']);
    await store.clearSearch();
    await store.clearAssetFilters();
    for (const asset of store.assets) {
      expect(asset.tags.some((t) => t.name === 'Preschool')).toBe(true);
      expect(asset.themeIds).toContain('t-winter');
    }

    // Create Lesson from selected Assets inside Christmas Theme
    const created = await store.createLessonFromSelectedAssets();
    expect(created).not.toBeNull();
    expect(created?.themeIds).toEqual(['t-christmas']);
    expect(created?.assets.map((a) => a.id)).toEqual(['a-sheet', 'a-game', 'a-craft']);
    expect(created?.coverAsset?.id).toBe('a-sheet');
    expect(created?.tags.map((t) => t.name)).toEqual(['Craft', 'Game', 'Preschool', 'Worksheet']);
    expect(store.selectedAssetIds).toEqual([]);
    expect(store.activeLesson?.id).toBe(created?.id);
    expect(store.activeVault?.lessonCount).toBe(2);

    // Now test Create Lesson from All scope (shared Themes across selected Assets)
    store.closeLesson();
    await store.selectNav({ kind: 'all' });
    await store.setActiveTab('assets');
    store.toggleAssetSelection('a-game');
    store.toggleAssetSelection('a-craft');
    const sharedLesson = await store.createLessonFromSelectedAssets();
    expect(sharedLesson?.themeIds).toEqual(['t-christmas', 't-winter']);
    expect(store.selectedAssetIds).toEqual([]);

    // Link selected Assets idempotently to l-existing (already has a-sheet, adds a-craft 80KB)
    store.closeLesson();
    await store.setActiveTab('assets');
    store.toggleAssetSelection('a-sheet');
    store.toggleAssetSelection('a-craft');
    const linked = await store.linkSelectedAssetsToLesson('l-existing');
    expect(linked).not.toBeNull();
    expect(linked?.assets.map((a) => a.id)).toEqual(['a-sheet', 'a-craft']);
    expect(store.selectedAssetIds).toEqual([]);
    expect(store.bundleEstimate.totalBytes).toBeGreaterThan(initialBundleBytes);

    // Explicit clear & Vault switch clear selection
    store.toggleAssetSelection('a-game');
    expect(store.selectedAssetIds).toEqual(['a-game']);
    store.clearSelectedAssets();
    expect(store.selectedAssetIds).toEqual([]);

    store.toggleAssetSelection('a-game');
    adapter.queueFolderResponse('/Users/teacher/OtherVault');
    await store.openExistingVault();
    expect(store.selectedAssetIds).toEqual([]);
  });

  it('refreshes scopedAssetTags on setAssetThemes and refreshes bundleEstimate on updateAsset', async () => {
    const adapter = new InMemoryVaultAdapter({
      existingVaults: [
        {
          path: '/Users/teacher/SyncVault',
          name: 'SyncVault',
          themeCount: 2,
          lessonCount: 1,
          assetCount: 1,
        },
      ],
      lastVaultPath: '/Users/teacher/SyncVault',
      themesByVault: {
        '/Users/teacher/SyncVault': [
          {
            id: 't-christmas',
            name: 'Christmas',
            icon: 'sparkles',
            color: 'rose',
            sortOrder: 0,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
          {
            id: 't-music',
            name: 'Music',
            icon: 'music',
            color: 'amber',
            sortOrder: 1,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      lessonsByVault: {
        '/Users/teacher/SyncVault': [
          {
            id: 'l-holiday',
            title: 'Holiday Fun',
            aimsMarkdown: '',
            coverAssetId: null,
            themeIds: ['t-christmas'],
            tags: [],
            props: [],
            assets: [],
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
      assetsByVault: {
        '/Users/teacher/SyncVault': [
          {
            id: 'a-song',
            title: 'Jingle Bells',
            filename: null,
            relativePath: null,
            kind: 'text',
            mimeType: 'text/markdown',
            sizeBytes: 0,
            notesMarkdown: 'Short notes.',
            tags: [{ id: 'tag-choir', name: 'Choir', createdAt: '2026-01-01T00:00:00Z' }],
            themeIds: ['t-christmas'],
            lessonIds: ['l-holiday'],
            isMissing: false,
            createdAt: '2026-01-01T00:00:00Z',
            updatedAt: '2026-01-01T00:00:00Z',
          },
        ],
      },
    });

    const store = createVaultStore(adapter);
    await store.initialize();

    // Scope Assets tab to Music theme -> Choir tag is not in Music yet
    await store.selectNav({ kind: 'theme', themeId: 't-music' });
    await store.setActiveTab('assets');
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual([]);

    // Moving a-song into Music refreshes scopedAssetTags
    await store.setAssetThemes('a-song', ['t-christmas', 't-music']);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual(['Choir']);

    // Removing a-song from Music refreshes scopedAssetTags again
    await store.setAssetThemes('a-song', ['t-christmas']);
    expect(store.scopedAssetTags.map((t) => t.name)).toEqual([]);

    // Add l-holiday to Bundle and edit a-song's notesMarkdown -> bundleEstimate refreshes immediately
    await store.linkAssetsToLesson('l-holiday', ['a-song']);
    await store.selectNav({ kind: 'all' });
    await store.toggleLessonInBundle(store.lessons[0]);
    const beforeBytes = store.bundleEstimate.totalBytes;

    await store.updateAsset({
      id: 'a-song',
      title: 'Jingle Bells Extended',
      notesMarkdown: 'Verse '.repeat(400),
    });
    expect(store.bundleEstimate.totalBytes).toBeGreaterThan(beforeBytes);
  });
});
