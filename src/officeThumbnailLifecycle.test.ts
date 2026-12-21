import fs from 'node:fs';
import path from 'node:path';
import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
import App from './App.svelte';
import { renderApp, renderLibraryApp } from './test/testVaultHarness';

describe('Office Thumbnail External-Edit Refresh & Focus Lifecycle', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('refreshes live file size and updates both Grid and Inspector Office thumbnails on window focus after external edits, without churning unchanged assets', async () => {
    const user = userEvent.setup();
    let nowMs = 10_000;
    vi.spyOn(Date, 'now').mockImplementation(() => nowMs);

    const diskPathsByAssetId = new Map<string, string>();
    const ctx = await renderLibraryApp(App, {
      vaultName: 'OfficeFocusRefreshVault',
      seed: {
        fileAssets: [
          {
            key: 'deck',
            filename: 'weather.pptx',
            title: 'Weather Deck',
            content: 'v1-slides-content',
          },
          {
            key: 'sheet',
            filename: 'tracker.xlsx',
            title: 'Weekly Tracker',
            content: 'v1-sheet-content',
          },
        ],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId: string, bucket: ThumbnailBucket) => {
          const filePath = diskPathsByAssetId.get(assetId);
          if (!filePath) {
            return null;
          }
          const stat = fs.statSync(filePath);
          return `asset://localhost/cache/${assetId}__${bucket}__${stat.size}_${Math.trunc(stat.mtimeMs)}.png`;
        },
      },
    });

    const deckDiskPath = path.join(ctx.vaultInfo!.path, ctx.assets.deck.relativePath!);
    const sheetDiskPath = path.join(ctx.vaultInfo!.path, ctx.assets.sheet.relativePath!);
    diskPathsByAssetId.set(ctx.assets.deck.id, deckDiskPath);
    diskPathsByAssetId.set(ctx.assets.sheet.id, sheetDiskPath);

    // Open Assets tab and wait for initial Grid thumbnails
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');
    const deckCard = within(grid).getByTestId(`asset-card-${ctx.assets.deck.id}`);
    const sheetCard = within(grid).getByTestId(`asset-card-${ctx.assets.sheet.id}`);

    let initialDeckThumbSrc = '';
    let initialSheetThumbSrc = '';
    await waitFor(() => {
      const deckImg = within(deckCard).getByRole('img', { name: /weather deck/i });
      const sheetImg = within(sheetCard).getByRole('img', { name: /weekly tracker/i });
      initialDeckThumbSrc = deckImg.getAttribute('src') ?? '';
      initialSheetThumbSrc = sheetImg.getAttribute('src') ?? '';
      expect(initialDeckThumbSrc).toContain(`${ctx.assets.deck.id}__thumbnail__17_`);
      expect(initialSheetThumbSrc).toContain(`${ctx.assets.sheet.id}__thumbnail__16_`);
    });

    // Open Weather Deck in Asset Inspector -> renders 960px inspector bucket & initial size (17 B)
    await user.click(within(deckCard).getByRole('button', { name: /inspect weather deck/i }));
    const drawer = await screen.findByTestId('asset-inspector-drawer');

    let initialDeckInspectorSrc = '';
    await waitFor(() => {
      const inspectorImg = within(drawer).getByRole('img', { name: /weather deck/i });
      initialDeckInspectorSrc = inspectorImg.getAttribute('src') ?? '';
      expect(initialDeckInspectorSrc).toContain(`${ctx.assets.deck.id}__inspector__17_`);
    });
    expect(within(drawer).getByText(/17 B/)).toBeInTheDocument();

    // 1. Simulate teacher editing weather.pptx externally (larger file on disk) and switching back
    const updatedBytes = 'v2-slides-'.repeat(205); // 2050 bytes -> 2.0 KB
    fs.writeFileSync(deckDiskPath, updatedBytes);

    window.dispatchEvent(new Event('focus'));

    // Both Grid thumbnail and Inspector preview update with new hash + ?v=1, and live size updates!
    await waitFor(() => {
      const nextGridSrc =
        within(deckCard).getByRole('img', { name: /weather deck/i }).getAttribute('src') ?? '';
      const nextInspectorSrc =
        within(drawer).getByRole('img', { name: /weather deck/i }).getAttribute('src') ?? '';
      expect(nextGridSrc).toContain(`${ctx.assets.deck.id}__thumbnail__2050_`);
      expect(nextGridSrc).toContain('?v=1');
      expect(nextGridSrc).not.toBe(initialDeckThumbSrc);

      expect(nextInspectorSrc).toContain(`${ctx.assets.deck.id}__inspector__2050_`);
      expect(nextInspectorSrc).toContain('?v=1');
      expect(nextInspectorSrc).not.toBe(initialDeckInspectorSrc);
    });
    expect(within(drawer).getByText(/2\.0 KB/)).toBeInTheDocument();

    // Unedited Weekly Tracker keeps its exact initial src (zero redundant ?v= churn)
    expect(within(sheetCard).getByRole('img', { name: /weekly tracker/i })).toHaveAttribute(
      'src',
      initialSheetThumbSrc
    );

    // 2. Rapid duplicate focus burst within cooldown is throttled (no extra thumbnail IPC calls)
    const callsAfterFirstFocus = ctx.shell.getOfficeThumbnailCalls().length;
    nowMs += 200; // Still inside cooldown
    window.dispatchEvent(new Event('focus'));
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(ctx.shell.getOfficeThumbnailCalls()).toHaveLength(callsAfterFirstFocus);

    // 3. After cooldown, same-byte-length edit with newer mtime refreshes cleanly to ?v=2
    nowMs += 2_000;
    const sameLengthBytes = 'v3-slides-'.repeat(205);
    expect(sameLengthBytes.length).toBe(updatedBytes.length);
    fs.writeFileSync(deckDiskPath, sameLengthBytes);
    const futureSeconds = Math.floor(Date.now() / 1000) + 120;
    fs.utimesSync(deckDiskPath, futureSeconds, futureSeconds);

    window.dispatchEvent(new Event('focus'));

    await waitFor(() => {
      const v2GridSrc =
        within(deckCard).getByRole('img', { name: /weather deck/i }).getAttribute('src') ?? '';
      const v2InspectorSrc =
        within(drawer).getByRole('img', { name: /weather deck/i }).getAttribute('src') ?? '';
      expect(v2GridSrc).toContain('?v=2');
      expect(v2InspectorSrc).toContain('?v=2');
    });

    // 4. External deletion of Weekly Tracker in Finder -> focus flips it to missing-file state without thumbnail request
    nowMs += 2_000;
    ctx.shell.clearRecordedActions();
    await ctx.unlinkAssetFile(ctx.assets.sheet);

    window.dispatchEvent(new Event('focus'));

    await waitFor(() => {
      expect(within(sheetCard).queryByRole('img')).not.toBeInTheDocument();
      expect(within(sheetCard).getByText(/missing file/i)).toBeInTheDocument();
    });
    const sheetCallsAfterDelete = ctx.shell
      .getOfficeThumbnailCalls()
      .filter((call) => call.assetId === ctx.assets.sheet.id);
    expect(sheetCallsAfterDelete).toEqual([]);
  });

  it('keeps the previous Office preview visible without flashing to loading or fallback during focus revalidation', async () => {
    const user = userEvent.setup();
    let nowMs = 20_000;
    vi.spyOn(Date, 'now').mockImplementation(() => nowMs);

    let resolveDeferredThumb: ((value: string | null) => void) | null = null;
    let resolveDeferredInspector: ((value: string | null) => void) | null = null;
    let deferNext = false;

    const ctx = await renderLibraryApp(App, {
      vaultName: 'OfficeNoFlickerVault',
      seed: {
        fileAssets: [
          {
            key: 'doc',
            filename: 'worksheet.docx',
            title: 'Reading Worksheet',
            content: 'v1',
          },
        ],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId: string, bucket: ThumbnailBucket) => {
          if (!deferNext) {
            return `asset://localhost/cache/${assetId}__${bucket}__v1.png`;
          }
          return new Promise<string | null>((resolve) => {
            if (bucket === 'inspector') {
              resolveDeferredInspector = resolve;
            } else {
              resolveDeferredThumb = resolve;
            }
          });
        },
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');
    const card = within(grid).getByTestId(`asset-card-${ctx.assets.doc.id}`);

    const v1Thumb = `asset://localhost/cache/${ctx.assets.doc.id}__thumbnail__v1.png`;
    const v1Inspector = `asset://localhost/cache/${ctx.assets.doc.id}__inspector__v1.png`;

    await waitFor(() => {
      expect(within(card).getByRole('img', { name: /reading worksheet/i })).toHaveAttribute(
        'src',
        v1Thumb
      );
    });

    await user.click(within(card).getByRole('button', { name: /inspect reading worksheet/i }));
    const drawer = await screen.findByTestId('asset-inspector-drawer');
    await waitFor(() => {
      expect(within(drawer).getByRole('img', { name: /reading worksheet/i })).toHaveAttribute(
        'src',
        v1Inspector
      );
    });

    // Trigger focus refresh while new thumbnail IPC calls are still pending
    deferNext = true;
    window.dispatchEvent(new Event('focus'));

    await waitFor(() => {
      expect(resolveDeferredThumb).not.toBeNull();
      expect(resolveDeferredInspector).not.toBeNull();
    });

    // Previous images remain mounted and visible (no flash to "Loading preview…" or icon badge)
    expect(within(card).getByRole('img', { name: /reading worksheet/i })).toHaveAttribute(
      'src',
      v1Thumb
    );
    expect(within(drawer).getByRole('img', { name: /reading worksheet/i })).toHaveAttribute(
      'src',
      v1Inspector
    );
    expect(within(drawer).queryByText(/loading preview/i)).not.toBeInTheDocument();

    // Once resolved, both swap cleanly to the updated cache-busted URLs
    resolveDeferredThumb!(`asset://localhost/cache/${ctx.assets.doc.id}__thumbnail__v2.png`);
    resolveDeferredInspector!(`asset://localhost/cache/${ctx.assets.doc.id}__inspector__v2.png`);

    await waitFor(() => {
      expect(within(card).getByRole('img', { name: /reading worksheet/i })).toHaveAttribute(
        'src',
        `asset://localhost/cache/${ctx.assets.doc.id}__thumbnail__v2.png?v=1`
      );
      expect(within(drawer).getByRole('img', { name: /reading worksheet/i })).toHaveAttribute(
        'src',
        `asset://localhost/cache/${ctx.assets.doc.id}__inspector__v2.png?v=1`
      );
    });
  });

  it('ignores window focus events when no Vault is open on the VaultPicker screen', async () => {
    const ctx = await renderApp(App, {
      createVault: false,
    });

    await screen.findByRole('button', { name: /create new vault/i });
    window.dispatchEvent(new Event('focus'));
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(ctx.shell.getOfficeThumbnailCalls()).toEqual([]);
  });
});
