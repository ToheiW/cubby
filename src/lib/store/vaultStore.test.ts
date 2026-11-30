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
});
