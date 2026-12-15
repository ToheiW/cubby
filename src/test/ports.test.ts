import { describe, expect, it, vi } from 'vitest';
import type { Result, VaultReply, VaultRequest } from '$lib/bindings';
import { createTauriVaultClient } from '$lib/adapter/tauriVaultClient';
import { createTauriDesktopShellAdapter } from '$lib/adapter/tauriDesktopShell';
import { MockDesktopShellAdapter } from './mockDesktopShell';
import { withVaultFaults } from './vaultFaults';

describe('TauriVaultClient', () => {
  it('unwraps tauri-specta ok envelopes across session, query, and mutate channels', async () => {
    const calls: VaultRequest[] = [];
    const client = createTauriVaultClient(async (request): Promise<Result<VaultReply, string>> => {
      calls.push(request);
      if (request.channel === 'session' && request.payload.op === 'startup') {
        return {
          status: 'ok',
          data: {
            channel: 'session',
            payload: { op: 'startup', data: { status: 'none' } },
          },
        };
      }
      if (request.channel === 'query' && request.payload.op === 'listLessons') {
        return {
          status: 'ok',
          data: {
            channel: 'query',
            payload: { op: 'listLessons', data: [] },
          },
        };
      }
      if (request.channel === 'mutate' && request.payload.op === 'deleteTheme') {
        return {
          status: 'ok',
          data: {
            channel: 'mutate',
            payload: { op: 'deleteTheme', data: null },
          },
        };
      }
      return { status: 'error', error: 'Unexpected request' };
    });

    const startup = await client.session({ op: 'startup' });
    const lessons = await client.query({ op: 'listLessons' });
    const deleted = await client.mutate({ op: 'deleteTheme', id: 'theme-1' });

    expect(startup).toEqual({ status: 'none' });
    expect(lessons).toEqual([]);
    expect(deleted).toBeNull();
    expect(calls).toEqual([
      { channel: 'session', payload: { op: 'startup' } },
      { channel: 'query', payload: { op: 'listLessons' } },
      { channel: 'mutate', payload: { op: 'deleteTheme', id: 'theme-1' } },
    ]);
  });

  it('rejects with a standard Error when tauri-specta returns an error envelope', async () => {
    const client = createTauriVaultClient(async () => ({
      status: 'error',
      error: 'No active Vault is currently open.',
    }));

    await expect(client.query({ op: 'listLessons' })).rejects.toThrow(
      'No active Vault is currently open.'
    );
  });

  it('rejects when reply channel or op does not match the request', async () => {
    const wrongChannel = createTauriVaultClient(async () => ({
      status: 'ok',
      data: {
        channel: 'session',
        payload: { op: 'startup', data: { status: 'none' } },
      },
    }));
    await expect(wrongChannel.query({ op: 'listLessons' })).rejects.toThrow(/channel mismatch/i);

    const wrongOp = createTauriVaultClient(async () => ({
      status: 'ok',
      data: {
        channel: 'query',
        payload: { op: 'listAssetGroups', data: [] },
      },
    }));
    await expect(wrongOp.query({ op: 'listLessons' })).rejects.toThrow(/op mismatch/i);
  });
});

describe('TauriDesktopShellAdapter', () => {
  it('resolves Asset URLs statelessly from explicit vaultRoot and unwraps opener errors', async () => {
    const revealedPaths: string[] = [];
    const shell = createTauriDesktopShellAdapter({
      convertFileSrc: (filePath) => `asset://localhost/${encodeURIComponent(filePath)}`,
      isCommandKeyPressed: async () => true,
      openAssetInDefaultApp: async () => ({ status: 'ok', data: null }),
      revealAssetInFinder: async () => ({
        status: 'error',
        error: 'Asset file is missing from disk',
      }),
      revealItemInDir: async (filePath) => {
        if (filePath.includes('missing')) {
          throw new Error('Finder could not locate path');
        }
        revealedPaths.push(filePath);
      },
    });

    expect(shell.resolveAssetUrl('/VaultA/', '/assets/a1/card.pdf')).toBe(
      `asset://localhost/${encodeURIComponent('/VaultA/assets/a1/card.pdf')}`
    );
    expect(shell.resolveAssetUrl('/VaultB', 'assets/a1/card.pdf')).toBe(
      `asset://localhost/${encodeURIComponent('/VaultB/assets/a1/card.pdf')}`
    );
    expect(shell.resolveAssetUrl('', 'assets/a1/card.pdf')).toBe('');
    expect(shell.resolveAssetUrl('/VaultB', '')).toBe('');

    expect(await shell.isCommandKeyPressed()).toBe(true);
    await expect(shell.openAssetInDefaultApp('a1')).resolves.toBeUndefined();
    await expect(shell.revealAssetInFinder('a1')).rejects.toThrow(
      'Asset file is missing from disk'
    );
    await expect(
      shell.revealPathInFinder('/Users/me/Downloads/Week_Prep_2026-11-30.zip')
    ).resolves.toBeUndefined();
    expect(revealedPaths).toEqual(['/Users/me/Downloads/Week_Prep_2026-11-30.zip']);
    await expect(shell.revealPathInFinder('/Users/me/Downloads/missing.zip')).rejects.toThrow(
      'Finder could not locate path'
    );
  });

  it('forwards Copy and Share commands for Assets and Asset Groups with anchor rects and unwraps errors', async () => {
    const shareCalls: Array<{ target: string; id: string; anchor: { x: number; y: number; width: number; height: number } }> = [];
    const shell = createTauriDesktopShellAdapter({
      copyAssetToClipboard: async (assetId) =>
        assetId === 'a-ok'
          ? {
              status: 'ok',
              data: {
                kind: 'files',
                itemCount: 1,
                skippedTextCount: 0,
                skippedMissingCount: 0,
              },
            }
          : { status: 'error', error: 'Asset file is missing' },
      shareAsset: async (assetId, anchor) => {
        shareCalls.push({ target: 'asset', id: assetId, anchor });
        return {
          status: 'ok',
          data: {
            kind: 'text',
            itemCount: 1,
            skippedTextCount: 0,
            skippedMissingCount: 0,
          },
        };
      },
      copyAssetGroupToClipboard: async (groupId) =>
        groupId === 'g-ok'
          ? {
              status: 'ok',
              data: {
                kind: 'files',
                itemCount: 2,
                skippedTextCount: 1,
                skippedMissingCount: 0,
              },
            }
          : { status: 'error', error: 'Group is empty' },
      shareAssetGroup: async (groupId, anchor) => {
        shareCalls.push({ target: 'group', id: groupId, anchor });
        return { status: 'error', error: 'Failed to open macOS Share Sheet' };
      },
    });

    await expect(shell.copyAssetToClipboard('a-ok')).resolves.toEqual({
      kind: 'files',
      itemCount: 1,
      skippedTextCount: 0,
      skippedMissingCount: 0,
    });
    await expect(shell.copyAssetToClipboard('a-missing')).rejects.toThrow('Asset file is missing');

    const anchor = { x: 120, y: 240, width: 32, height: 28 };
    await expect(shell.shareAsset('a-text', anchor)).resolves.toEqual({
      kind: 'text',
      itemCount: 1,
      skippedTextCount: 0,
      skippedMissingCount: 0,
    });

    await expect(shell.copyAssetGroupToClipboard('g-ok')).resolves.toEqual({
      kind: 'files',
      itemCount: 2,
      skippedTextCount: 1,
      skippedMissingCount: 0,
    });
    await expect(shell.copyAssetGroupToClipboard('g-empty')).rejects.toThrow('Group is empty');
    await expect(shell.shareAssetGroup('g-err', anchor)).rejects.toThrow(
      'Failed to open macOS Share Sheet'
    );

    expect(shareCalls).toEqual([
      { target: 'asset', id: 'a-text', anchor },
      { target: 'group', id: 'g-err', anchor },
    ]);
  });

  it('converts cached Office thumbnail paths via convertFileSrc, returns null when unavailable, and unwraps errors', async () => {
    const requests: Array<{ assetId: string; bucket: string }> = [];
    const shell = createTauriDesktopShellAdapter({
      convertFileSrc: (filePath) => `asset://localhost/${encodeURIComponent(filePath)}`,
      getOfficeThumbnail: async (assetId, bucket) => {
        requests.push({ assetId, bucket });
        if (assetId === 'office-ok') {
          return {
            status: 'ok',
            data: `/Users/me/Library/Caches/app/thumbnails/${assetId}__${bucket}__abc.png`,
          };
        }
        if (assetId === 'office-unavailable') {
          return { status: 'ok', data: null };
        }
        return { status: 'error', error: 'Asset file is missing from disk' };
      },
    });

    const thumbUrl = await shell.getOfficeThumbnailUrl('office-ok', 'thumbnail');
    expect(thumbUrl).toBe(
      `asset://localhost/${encodeURIComponent('/Users/me/Library/Caches/app/thumbnails/office-ok__thumbnail__abc.png')}`
    );

    const inspectorUrl = await shell.getOfficeThumbnailUrl('office-ok', 'inspector');
    expect(inspectorUrl).toBe(
      `asset://localhost/${encodeURIComponent('/Users/me/Library/Caches/app/thumbnails/office-ok__inspector__abc.png')}`
    );

    expect(await shell.getOfficeThumbnailUrl('office-unavailable', 'thumbnail')).toBeNull();
    await expect(shell.getOfficeThumbnailUrl('office-missing', 'thumbnail')).rejects.toThrow(
      'Asset file is missing from disk'
    );
    expect(requests).toEqual([
      { assetId: 'office-ok', bucket: 'thumbnail' },
      { assetId: 'office-ok', bucket: 'inspector' },
      { assetId: 'office-unavailable', bucket: 'thumbnail' },
      { assetId: 'office-missing', bucket: 'thumbnail' },
    ]);
  });

  it('forwards Quick Look open/toggle/sync and close commands and unwraps tauri-specta errors', async () => {
    const opened: Array<{ assetId: string; mode: string }> = [];
    let closedCount = 0;
    let shouldFailClose = false;

    const shell = createTauriDesktopShellAdapter({
      openAssetQuickLook: async (assetId, mode) => {
        if (assetId === 'missing-asset') {
          return { status: 'error', error: 'Asset file is missing from disk' };
        }
        opened.push({ assetId, mode });
        return { status: 'ok', data: null };
      },
      closeAssetQuickLook: async () => {
        if (shouldFailClose) {
          return { status: 'error', error: 'Failed to close Quick Look panel' };
        }
        closedCount += 1;
        return { status: 'ok', data: null };
      },
    });

    await expect(shell.openAssetQuickLook('asset-pptx')).resolves.toBeUndefined();
    await expect(shell.openAssetQuickLook('asset-pptx', 'toggle')).resolves.toBeUndefined();
    await expect(shell.openAssetQuickLook('asset-pdf', 'sync')).resolves.toBeUndefined();
    await expect(shell.openAssetQuickLook('missing-asset')).rejects.toThrow(
      'Asset file is missing from disk'
    );
    await expect(shell.closeAssetQuickLook()).resolves.toBeUndefined();

    shouldFailClose = true;
    await expect(shell.closeAssetQuickLook()).rejects.toThrow('Failed to close Quick Look panel');

    expect(opened).toEqual([
      { assetId: 'asset-pptx', mode: 'open' },
      { assetId: 'asset-pptx', mode: 'toggle' },
      { assetId: 'asset-pdf', mode: 'sync' },
    ]);
    expect(closedCount).toBe(1);
  });

  it('forwards Inbox folder/file opener and reveal commands and unwraps tauri-specta errors', async () => {
    let openedFolder = 0;
    const openedFiles: string[] = [];
    const revealedFiles: string[] = [];

    const shell = createTauriDesktopShellAdapter({
      openInboxFolderInFinder: async () => {
        openedFolder += 1;
        return { status: 'ok', data: null };
      },
      openInboxFileInDefaultApp: async (relativePath) => {
        if (relativePath.includes('..')) {
          return { status: 'error', error: 'Inbox file path must stay inside vault/inbox/' };
        }
        openedFiles.push(relativePath);
        return { status: 'ok', data: null };
      },
      revealInboxFileInFinder: async (relativePath) => {
        revealedFiles.push(relativePath);
        return { status: 'ok', data: null };
      },
    });

    await expect(shell.openInboxFolderInFinder()).resolves.toBeUndefined();
    await expect(shell.openInboxFileInDefaultApp('Winter/card.pdf')).resolves.toBeUndefined();
    await expect(shell.openInboxFileInDefaultApp('../vault.db')).rejects.toThrow(/vault\/inbox/i);
    await expect(shell.revealInboxFileInFinder('Winter/card.pdf')).resolves.toBeUndefined();

    expect(openedFolder).toBe(1);
    expect(openedFiles).toEqual(['Winter/card.pdf']);
    expect(revealedFiles).toEqual(['Winter/card.pdf']);
  });

  it('subscribes to and unsubscribes from inbox-changed events via onInboxChanged', async () => {
    const registeredHandlers = new Set<() => void>();
    const shell = createTauriDesktopShellAdapter({
      listenInboxChanged: async (handler) => {
        registeredHandlers.add(handler);
        return () => {
          registeredHandlers.delete(handler);
        };
      },
    });

    let count = 0;
    const unlisten = await shell.onInboxChanged(() => {
      count += 1;
    });

    expect(registeredHandlers.size).toBe(1);
    for (const h of registeredHandlers) {
      h();
    }
    expect(count).toBe(1);

    unlisten();
    expect(registeredHandlers.size).toBe(0);
  });

  it('subscribes to and unsubscribes from vault-changed events via onVaultChanged', async () => {
    const registeredHandlers = new Set<() => void>();
    const shell = createTauriDesktopShellAdapter({
      listenVaultChanged: async (handler) => {
        registeredHandlers.add(handler);
        return () => {
          registeredHandlers.delete(handler);
        };
      },
    });

    let count = 0;
    const unlisten = await shell.onVaultChanged(() => {
      count += 1;
    });

    expect(registeredHandlers.size).toBe(1);
    for (const h of registeredHandlers) {
      h();
    }
    expect(count).toBe(1);

    unlisten();
    expect(registeredHandlers.size).toBe(0);
  });

  it('forwards Inbox Office thumbnail and Inbox Quick Look commands, converts paths, and unwraps errors', async () => {
    const thumbRequests: Array<{ relativePath: string; bucket: string }> = [];
    const qlCalls: Array<{ relativePath: string; mode: string }> = [];

    const shell = createTauriDesktopShellAdapter({
      convertFileSrc: (filePath) => `asset://localhost/${encodeURIComponent(filePath)}`,
      getInboxOfficeThumbnail: async (relativePath, bucket) => {
        thumbRequests.push({ relativePath, bucket });
        if (relativePath === 'Winter/slides.pptx') {
          return {
            status: 'ok',
            data: '/Users/me/Library/Caches/app/thumbnails/inbox__inspector__abc.png',
          };
        }
        if (relativePath === 'locked.docx') {
          return { status: 'ok', data: null };
        }
        return { status: 'error', error: 'Inbox file path must stay inside vault/inbox/' };
      },
      openInboxQuickLook: async (relativePath, mode) => {
        if (relativePath.includes('..')) {
          return { status: 'error', error: 'Inbox file path must stay inside vault/inbox/' };
        }
        qlCalls.push({ relativePath, mode });
        return { status: 'ok', data: null };
      },
    });

    expect(await shell.getInboxOfficeThumbnailUrl('Winter/slides.pptx', 'inspector')).toBe(
      `asset://localhost/${encodeURIComponent('/Users/me/Library/Caches/app/thumbnails/inbox__inspector__abc.png')}`
    );
    expect(await shell.getInboxOfficeThumbnailUrl('locked.docx', 'inspector')).toBeNull();
    await expect(shell.getInboxOfficeThumbnailUrl('../vault.db', 'inspector')).rejects.toThrow(
      /vault\/inbox/i
    );

    await expect(shell.openInboxQuickLook('Winter/slides.pptx')).resolves.toBeUndefined();
    await expect(shell.openInboxQuickLook('Winter/slides.pptx', 'toggle')).resolves.toBeUndefined();
    await expect(shell.openInboxQuickLook('Winter/cards.pdf', 'sync')).resolves.toBeUndefined();
    await expect(shell.openInboxQuickLook('../vault.db')).rejects.toThrow(/vault\/inbox/i);

    expect(thumbRequests).toEqual([
      { relativePath: 'Winter/slides.pptx', bucket: 'inspector' },
      { relativePath: 'locked.docx', bucket: 'inspector' },
      { relativePath: '../vault.db', bucket: 'inspector' },
    ]);
    expect(qlCalls).toEqual([
      { relativePath: 'Winter/slides.pptx', mode: 'open' },
      { relativePath: 'Winter/slides.pptx', mode: 'toggle' },
      { relativePath: 'Winter/cards.pdf', mode: 'sync' },
    ]);
  });

  it('forwards takePendingDockDrops and onDockFilesDropped through TauriDesktopShellAdapter', async () => {
    const listeners = new Set<(event: { paths: string[]; coldLaunch: boolean }) => void>();
    const shell = createTauriDesktopShellAdapter({
      takePendingDockDrops: async () => ({
        status: 'ok',
        data: ['/tmp/cold-a.pdf', '/tmp/Teachers'],
      }),
      listenDockFilesDropped: async (handler) => {
        listeners.add(handler);
        return () => {
          listeners.delete(handler);
        };
      },
    });

    await expect(shell.takePendingDockDrops()).resolves.toEqual([
      '/tmp/cold-a.pdf',
      '/tmp/Teachers',
    ]);

    const received: Array<{ paths: string[]; coldLaunch: boolean }> = [];
    const unlisten = await shell.onDockFilesDropped((event) => received.push(event));
    for (const listener of listeners) {
      listener({ paths: ['/tmp/warm.png'], coldLaunch: false });
    }
    unlisten();
    for (const listener of listeners) {
      listener({ paths: ['/tmp/after-unlisten.png'], coldLaunch: false });
    }
    expect(received).toEqual([{ paths: ['/tmp/warm.png'], coldLaunch: false }]);
  });
});

describe('MockDesktopShellAdapter', () => {
  it('mocks only stateless OS side effects with zero domain state', async () => {
    const shell = new MockDesktopShellAdapter({
      folderResponses: ['/VaultOne'],
      fileResponses: [['/tmp/a.pdf', '/tmp/b.png']],
    });

    expect(await shell.pickFolder()).toBe('/VaultOne');
    expect(await shell.pickFolder()).toBeNull();

    shell.queueFolderResponse('/VaultTwo', null);
    expect(await shell.pickFolder()).toBe('/VaultTwo');
    expect(await shell.pickFolder()).toBeNull();

    expect(await shell.pickFiles()).toEqual(['/tmp/a.pdf', '/tmp/b.png']);
    expect(await shell.pickFiles()).toEqual([]);

    shell.queueFileResponse(['/tmp/c.mp3']);
    expect(await shell.pickFiles()).toEqual(['/tmp/c.mp3']);

    expect(await shell.pickLegacyDatabaseFile()).toBeNull();
    shell.queueLegacyDatabaseFileResponse('/tmp/fieldnotes.db', null);
    expect(await shell.pickLegacyDatabaseFile()).toBe('/tmp/fieldnotes.db');
    expect(await shell.pickLegacyDatabaseFile()).toBeNull();

    expect(await shell.isCommandKeyPressed()).toBe(false);
    shell.setCommandKeyPressed(true);
    expect(await shell.isCommandKeyPressed()).toBe(true);

    const events: string[] = [];
    const unsubscribe = await shell.onFileDrop((ev) => events.push(ev.type));
    shell.emitFileDrop({ type: 'enter', paths: ['/tmp/x.pdf'] });
    shell.emitFileDrop({ type: 'drop', paths: ['/tmp/x.pdf'] });
    unsubscribe();
    shell.emitFileDrop({ type: 'leave' });
    expect(events).toEqual(['enter', 'drop']);

    expect(shell.resolveAssetUrl('/VaultOne', 'assets/1/a.png')).toContain(
      encodeURIComponent('/VaultOne/assets/1/a.png')
    );
    expect(shell.resolveAssetUrl('/VaultTwo', 'assets/1/a.png')).toContain(
      encodeURIComponent('/VaultTwo/assets/1/a.png')
    );
    expect(shell.resolveAssetUrl('', 'assets/1/a.png')).toBe('');

    await shell.openAssetInDefaultApp('asset-1');
    await shell.revealAssetInFinder('asset-2');
    await shell.revealPathInFinder('/tmp/Week_Prep_2026-11-30.zip');
    expect(shell.getOpenedAssetIds()).toEqual(['asset-1']);
    expect(shell.getRevealedAssetIds()).toEqual(['asset-2']);
    expect(shell.getRevealedPaths()).toEqual(['/tmp/Week_Prep_2026-11-30.zip']);

    shell.setRevealPathError('Finder unavailable');
    await expect(shell.revealPathInFinder('/tmp/fail.zip')).rejects.toThrow('Finder unavailable');
    expect(shell.getRevealedPaths()).toEqual(['/tmp/Week_Prep_2026-11-30.zip']);

    shell.setRevealPathError(null);
    shell.clearRecordedActions();
    expect(shell.getRevealedPaths()).toEqual([]);

    // Office thumbnail mock supports default null, per-bucket URLs, errors, resolvers, and call recording
    expect(await shell.getOfficeThumbnailUrl('unconfigured', 'thumbnail')).toBeNull();
    shell.setOfficeThumbnailUrl('doc-1', 'asset://localhost/thumb-480.png', 'thumbnail');
    shell.setOfficeThumbnailUrl('doc-1', 'asset://localhost/inspector-960.png', 'inspector');
    expect(await shell.getOfficeThumbnailUrl('doc-1', 'thumbnail')).toBe(
      'asset://localhost/thumb-480.png'
    );
    expect(await shell.getOfficeThumbnailUrl('doc-1', 'inspector')).toBe(
      'asset://localhost/inspector-960.png'
    );

    shell.setOfficeThumbnailError('doc-err', 'Quick Look failed');
    await expect(shell.getOfficeThumbnailUrl('doc-err', 'thumbnail')).rejects.toThrow(
      'Quick Look failed'
    );

    shell.setOfficeThumbnailResolver(async (assetId, bucket) => `asset://dynamic/${assetId}/${bucket}`);
    expect(await shell.getOfficeThumbnailUrl('doc-2', 'inspector')).toBe(
      'asset://dynamic/doc-2/inspector'
    );
    expect(shell.getOfficeThumbnailCalls()).toEqual([
      { assetId: 'unconfigured', bucket: 'thumbnail' },
      { assetId: 'doc-1', bucket: 'thumbnail' },
      { assetId: 'doc-1', bucket: 'inspector' },
      { assetId: 'doc-err', bucket: 'thumbnail' },
      { assetId: 'doc-2', bucket: 'inspector' },
    ]);

    shell.clearRecordedActions();
    expect(shell.getOfficeThumbnailCalls()).toEqual([]);

    // Quick Look open/toggle/sync/close call recording & reset
    await shell.openAssetQuickLook('asset-office-1');
    await shell.openAssetQuickLook('asset-office-1', 'toggle');
    await shell.openAssetQuickLook('asset-pdf-2', 'sync');
    await shell.closeAssetQuickLook();
    expect(shell.getQuickLookCalls()).toEqual([
      { assetId: 'asset-office-1', mode: 'open' },
      { assetId: 'asset-office-1', mode: 'toggle' },
      { assetId: 'asset-pdf-2', mode: 'sync' },
    ]);
    expect(shell.getQuickLookOpenedAssetIds()).toEqual([
      'asset-office-1',
      'asset-office-1',
      'asset-pdf-2',
    ]);
    expect(shell.getQuickLookCloseCount()).toBe(1);

    shell.clearRecordedActions();
    expect(shell.getQuickLookCalls()).toEqual([]);
    expect(shell.getQuickLookOpenedAssetIds()).toEqual([]);
    expect(shell.getQuickLookCloseCount()).toBe(0);

    // Inbox changed emitter and unsubscribe
    let inboxEvents = 0;
    const unlistenInbox = await shell.onInboxChanged(() => {
      inboxEvents += 1;
    });
    shell.emitInboxChanged();
    shell.emitInboxChanged();
    expect(inboxEvents).toBe(2);
    unlistenInbox();
    shell.emitInboxChanged();
    expect(inboxEvents).toBe(2);

    // Vault changed emitter and unsubscribe
    let vaultEvents = 0;
    const unlistenVault = await shell.onVaultChanged(() => {
      vaultEvents += 1;
    });
    shell.emitVaultChanged();
    shell.emitVaultChanged();
    expect(vaultEvents).toBe(2);
    unlistenVault();
    shell.emitVaultChanged();
    expect(vaultEvents).toBe(2);

    // Inbox Office thumbnail & Inbox Quick Look mocking/recording
    expect(await shell.getInboxOfficeThumbnailUrl('unconfigured.docx', 'inspector')).toBeNull();
    shell.setInboxOfficeThumbnailUrl(
      'Winter/slides.pptx',
      'asset://localhost/inbox-inspector-960.png',
      'inspector'
    );
    expect(await shell.getInboxOfficeThumbnailUrl('Winter/slides.pptx', 'inspector')).toBe(
      'asset://localhost/inbox-inspector-960.png'
    );
    shell.setInboxOfficeThumbnailError('corrupt.docx', 'Quick Look failed');
    await expect(shell.getInboxOfficeThumbnailUrl('corrupt.docx', 'inspector')).rejects.toThrow(
      'Quick Look failed'
    );
    shell.setInboxOfficeThumbnailResolver(
      async (relativePath, bucket) => `asset://inbox-dynamic/${relativePath}/${bucket}`
    );
    expect(await shell.getInboxOfficeThumbnailUrl('sheet.xlsx', 'inspector')).toBe(
      'asset://inbox-dynamic/sheet.xlsx/inspector'
    );
    expect(shell.getInboxOfficeThumbnailCalls()).toEqual([
      { relativePath: 'unconfigured.docx', bucket: 'inspector' },
      { relativePath: 'Winter/slides.pptx', bucket: 'inspector' },
      { relativePath: 'corrupt.docx', bucket: 'inspector' },
      { relativePath: 'sheet.xlsx', bucket: 'inspector' },
    ]);

    await shell.openInboxQuickLook('Winter/slides.pptx');
    await shell.openInboxQuickLook('Winter/slides.pptx', 'toggle');
    await shell.openInboxQuickLook('cards.pdf', 'sync');
    expect(shell.getInboxQuickLookCalls()).toEqual([
      { relativePath: 'Winter/slides.pptx', mode: 'open' },
      { relativePath: 'Winter/slides.pptx', mode: 'toggle' },
      { relativePath: 'cards.pdf', mode: 'sync' },
    ]);
    expect(shell.getInboxQuickLookOpenedPaths()).toEqual([
      'Winter/slides.pptx',
      'Winter/slides.pptx',
      'cards.pdf',
    ]);

    shell.clearRecordedActions();
    expect(shell.getInboxOfficeThumbnailCalls()).toEqual([]);
    expect(shell.getInboxQuickLookCalls()).toEqual([]);
    expect(shell.getInboxQuickLookOpenedPaths()).toEqual([]);
  });
});

describe('withVaultFaults', () => {
  it('intercepts configured mutate ops without invoking the underlying client and forwards all others', async () => {
    const baseMutate = vi.fn(async () => null);
    const baseQuery = vi.fn(async () => []);
    const baseSession = vi.fn(async () => ({ status: 'none' as const }));

    const baseClient = {
      session: baseSession,
      query: baseQuery,
      mutate: baseMutate,
    } as unknown as ReturnType<typeof createTauriVaultClient>;

    const faulty = withVaultFaults(baseClient, {
      updateLesson: 'Disk is read-only',
    });

    await expect(
      faulty.mutate({ op: 'updateLesson', input: { id: 'l-1', title: 'Updated' } })
    ).rejects.toThrow('Disk is read-only');
    expect(baseMutate).not.toHaveBeenCalled();

    // Non-faulted ops pass straight through
    await expect(faulty.session({ op: 'startup' })).resolves.toEqual({ status: 'none' });
    await expect(faulty.query({ op: 'listLessons' })).resolves.toEqual([]);
    await expect(faulty.mutate({ op: 'deleteTheme', id: 't-1' })).resolves.toBeNull();
    expect(baseMutate).toHaveBeenCalledTimes(1);

    // Clearing fault restores normal forwarding
    faulty.setFault('updateLesson', null);
    await expect(
      faulty.mutate({ op: 'updateLesson', input: { id: 'l-1', title: 'Updated' } })
    ).resolves.toBeNull();
    expect(baseMutate).toHaveBeenCalledTimes(2);
  });
});
