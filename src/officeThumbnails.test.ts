import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
import App from './App.svelte';
import { openLibraryAll, renderLibraryApp as renderApp } from './test/testVaultHarness';

describe('Office Quick Look Thumbnails — All Views, Inspector Preview, Missing State & Vault Switch', () => {
  it('renders Office thumbnails across all 9 surfaces, shares the thumbnail bucket via in-memory deduplication, and falls back cleanly on null or error', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'OfficeThumbnailsAllViewsVault',
      seed: {
        themes: [{ key: 'science', name: 'Science', icon: 'flask', color: 'sky' }],
        lessons: [{ key: 'weather', title: 'Weather Unit', themeKeys: ['science'] }],
        fileAssets: [
          {
            key: 'pptx',
            filename: 'weather.pptx',
            title: 'Weather Deck',
            themeKeys: ['science'],
            lessonKey: 'weather',
          },
          {
            key: 'docx',
            filename: 'clouds.docx',
            title: 'Clouds Worksheet',
            themeKeys: ['science'],
          },
          {
            key: 'xlsx',
            filename: 'rain.xlsx',
            title: 'Rain Tracker',
            themeKeys: ['science'],
          },
          {
            key: 'standaloneDocx',
            filename: 'guide.docx',
            title: 'Field Guide',
            themeKeys: ['science'],
          },
          {
            key: 'lockedDoc',
            filename: 'locked.doc',
            title: 'Locked Handout',
            themeKeys: ['science'],
          },
          {
            key: 'brokenXls',
            filename: 'broken.xls',
            title: 'Broken Sheet',
            themeKeys: ['science'],
          },
        ],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId, bucket) => {
          return `asset://localhost/cache/${assetId}__${bucket}.png`;
        },
      },
    });

    // Override specific assets: lockedDoc returns null (content unavailable), brokenXls throws an error
    ctx.shell.setOfficeThumbnailUrl(ctx.assets.lockedDoc.id, null);
    ctx.shell.setOfficeThumbnailError(ctx.assets.brokenXls.id, 'Quick Look failed');

    const pptxThumbUrl = `asset://localhost/cache/${ctx.assets.pptx.id}__thumbnail.png`;
    const docxThumbUrl = `asset://localhost/cache/${ctx.assets.docx.id}__thumbnail.png`;
    const xlsxThumbUrl = `asset://localhost/cache/${ctx.assets.xlsx.id}__thumbnail.png`;

    // 1. Lessons Grid cover renders Office thumbnail with top-cropped white styling
    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    const lessonGrid = await screen.findByTestId('lesson-grid');
    await waitFor(() => {
      const img = within(lessonGrid).getByRole('img', { name: /weather deck/i });
      expect(img).toHaveAttribute('src', pptxThumbUrl);
      expect(img.className).toContain('object-cover');
      expect(img.className).toContain('object-top');
      expect(img.className).toContain('bg-white');
    });

    // 2. Bundle Drawer queued Lesson cover renders the same Office thumbnail
    await user.click(within(lessonGrid).getByRole('button', { name: /add weather unit to bundle/i }));
    await user.click(screen.getByRole('button', { name: /toggle bundle drawer/i }));
    const bundleDrawer = await screen.findByTestId('bundle-drawer');
    await waitFor(() => {
      const bundleImg = within(bundleDrawer).getByRole('img', { name: /weather deck/i });
      expect(bundleImg).toHaveAttribute('src', pptxThumbUrl);
    });
    await user.click(within(bundleDrawer).getByRole('button', { name: /close bundle drawer/i }));

    // Create an Asset Group containing Clouds Worksheet (.docx) + Rain Tracker (.xlsx) via Vault client
    const group = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Weather Pack',
        assetIds: [ctx.assets.docx.id, ctx.assets.xlsx.id],
        themeIds: [ctx.themes.science.id],
        tagNames: [],
      },
    });

    // 3. Assets Grid: standalone card, 2x2 collage for Asset Group, and fallback badges for null/error
    await user.click(screen.getByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');

    const pptxCard = within(grid).getByTestId(`asset-card-${ctx.assets.pptx.id}`);
    await waitFor(() => {
      expect(within(pptxCard).getByRole('img', { name: /weather deck/i })).toHaveAttribute(
        'src',
        pptxThumbUrl
      );
    });

    const groupCard = within(grid).getByTestId(`asset-group-card-${group.id}`);
    await waitFor(() => {
      expect(within(groupCard).getByRole('img', { name: /clouds worksheet/i })).toHaveAttribute(
        'src',
        docxThumbUrl
      );
      expect(within(groupCard).getByRole('img', { name: /rain tracker/i })).toHaveAttribute(
        'src',
        xlsxThumbUrl
      );
    });

    // Null & errored Office assets fall back cleanly to their format-colored Word/Excel badges
    const lockedCard = within(grid).getByTestId(`asset-card-${ctx.assets.lockedDoc.id}`);
    expect(lockedCard.querySelector('[data-office-format="word"]')).not.toBeNull();
    expect(within(lockedCard).queryByRole('img')).not.toBeInTheDocument();

    const brokenCard = within(grid).getByTestId(`asset-card-${ctx.assets.brokenXls.id}`);
    expect(brokenCard.querySelector('[data-office-format="excel"]')).not.toBeNull();
    expect(within(brokenCard).queryByRole('img')).not.toBeInTheDocument();

    // 4. Asset Group Inspector member rows render Office thumbnails
    await user.click(within(groupCard).getByRole('button', { name: /inspect weather pack/i }));
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    const docxMember = within(groupDrawer).getByTestId(`group-member-item-${ctx.assets.docx.id}`);
    const xlsxMember = within(groupDrawer).getByTestId(`group-member-item-${ctx.assets.xlsx.id}`);
    await waitFor(() => {
      expect(within(docxMember).getByRole('img', { name: /clouds worksheet/i })).toHaveAttribute(
        'src',
        docxThumbUrl
      );
      expect(within(xlsxMember).getByRole('img', { name: /rain tracker/i })).toHaveAttribute(
        'src',
        xlsxThumbUrl
      );
    });
    await user.click(
      within(groupDrawer).getByRole('button', { name: /close asset group inspector/i })
    );

    // 5. Assets List: standalone row, Asset Group cover, and expanded member rows
    await user.click(screen.getByRole('button', { name: /list view/i }));
    const list = await screen.findByTestId('asset-list');
    const pptxRow = within(list).getByTestId(`asset-row-${ctx.assets.pptx.id}`);
    await waitFor(() => {
      expect(within(pptxRow).getByRole('img', { name: /weather deck/i })).toHaveAttribute(
        'src',
        pptxThumbUrl
      );
    });

    const groupRow = within(list).getByTestId(`asset-group-row-${group.id}`);
    await waitFor(() => {
      expect(within(groupRow).getByRole('img', { name: /clouds worksheet/i })).toHaveAttribute(
        'src',
        docxThumbUrl
      );
    });
    await user.click(within(groupRow).getByRole('button', { name: /expand weather pack/i }));
    const expandedXlsxRow = await within(list).findByTestId(
      `asset-group-member-row-${ctx.assets.xlsx.id}`
    );
    await waitFor(() => {
      expect(within(expandedXlsxRow).getByRole('img', { name: /rain tracker/i })).toHaveAttribute(
        'src',
        xlsxThumbUrl
      );
    });

    // 6. Link Existing Asset modal rows (standalone + Asset Group) and Lesson Detail (direct tile + linked group)
    await user.click(screen.getByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Weather Unit'));

    // Lesson Detail direct Office tile
    const lessonPptxTile = await screen.findByTestId(`asset-tile-${ctx.assets.pptx.id}`);
    await waitFor(() => {
      expect(within(lessonPptxTile).getByRole('img', { name: /weather deck/i })).toHaveAttribute(
        'src',
        pptxThumbUrl
      );
    });

    // Open Link Existing Asset modal -> verify standalone Office row and Asset Group row render thumbnails
    await user.click(await screen.findByRole('button', { name: /link existing asset/i }));
    const linkDialog = await screen.findByRole('dialog', { name: /link existing assets/i });
    const modalAssetRow = await within(linkDialog).findByTestId(
      `link-asset-row-${ctx.assets.standaloneDocx.id}`
    );
    await waitFor(() => {
      expect(within(modalAssetRow).getByRole('img', { name: /field guide/i })).toHaveAttribute(
        'src',
        `asset://localhost/cache/${ctx.assets.standaloneDocx.id}__thumbnail.png`
      );
    });
    const modalGroupRow = await within(linkDialog).findByTestId(`link-asset-group-row-${group.id}`);
    await waitFor(() => {
      expect(within(modalGroupRow).getByRole('img', { name: /clouds worksheet/i })).toHaveAttribute(
        'src',
        docxThumbUrl
      );
    });
    // Link Weather Pack group to Weather Unit lesson
    await user.click(within(modalGroupRow).getByRole('checkbox'));
    await user.click(within(linkDialog).getByRole('button', { name: /link 1/i }));

    // Lesson Detail linked Asset Group card + expanded member rows render Office thumbnails
    const linkedGroupCard = await screen.findByTestId(`lesson-asset-group-${group.id}`);
    await waitFor(() => {
      expect(
        within(linkedGroupCard).getByRole('img', { name: /clouds worksheet/i })
      ).toHaveAttribute('src', docxThumbUrl);
    });
    await user.click(
      within(linkedGroupCard).getByRole('button', { name: /expand weather pack/i })
    );
    await waitFor(() => {
      expect(within(linkedGroupCard).getByRole('img', { name: /rain tracker/i })).toHaveAttribute(
        'src',
        xlsxThumbUrl
      );
    });

    // Deduplication check: Weather Deck rendered on 5+ surfaces, yet shell was called ONLY ONCE for ('pptx', 'thumbnail')
    const pptxThumbCalls = ctx.shell
      .getOfficeThumbnailCalls()
      .filter((c) => c.assetId === ctx.assets.pptx.id && c.bucket === 'thumbnail');
    expect(pptxThumbCalls).toHaveLength(1);
  });

  it('renders high-res inspector bucket preview in Asset Inspector with calm loading state and fallback card on null or error', async () => {
    const user = userEvent.setup();

    let resolveInspector!: (value: string | null) => void;
    const inspectorPromise = new Promise<string | null>((resolve) => {
      resolveInspector = resolve;
    });

    const ctx = await renderApp(App, {
      vaultName: 'OfficeInspectorPreviewVault',
      seed: {
        fileAssets: [
          { key: 'pptx', filename: 'deck.pptx', title: 'Slide Deck' },
          { key: 'lockedDocx', filename: 'locked.docx', title: 'Locked Worksheet' },
          { key: 'errorXlsx', filename: 'corrupt.xlsx', title: 'Corrupt Tracker' },
        ],
      },
      shellOptions: {
        officeThumbnailResolver: (assetId: string, bucket: ThumbnailBucket) => {
          if (bucket === 'inspector') {
            return inspectorPromise;
          }
          return `asset://localhost/cache/${assetId}__thumbnail.png`;
        },
      },
    });

    ctx.shell.setOfficeThumbnailUrl(ctx.assets.lockedDocx.id, null, 'inspector');
    ctx.shell.setOfficeThumbnailError(
      ctx.assets.errorXlsx.id,
      'Quick Look generation failed',
      'inspector'
    );

    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');

    // Open Slide Deck in Asset Inspector -> shows calm loading state while inspector promise is pending
    const pptxCard = within(grid).getByTestId(`asset-card-${ctx.assets.pptx.id}`);
    await user.click(within(pptxCard).getByRole('button', { name: /inspect slide deck/i }));

    const drawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(drawer).getByText(/loading preview/i)).toBeInTheDocument();

    // Resolve inspector-bucket thumbnail -> high-res preview image renders
    const inspectorUrl = `asset://localhost/cache/${ctx.assets.pptx.id}__inspector.png`;
    resolveInspector(inspectorUrl);

    await waitFor(() => {
      const previewImg = within(drawer).getByRole('img', { name: /slide deck/i });
      expect(previewImg).toHaveAttribute('src', inspectorUrl);
    });
    expect(
      ctx.shell
        .getOfficeThumbnailCalls()
        .some((c) => c.assetId === ctx.assets.pptx.id && c.bucket === 'inspector')
    ).toBe(true);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // Inspect lockedDocx (inspector returns null) -> clean format-badged fallback card with actions enabled
    const lockedCard = within(grid).getByTestId(`asset-card-${ctx.assets.lockedDocx.id}`);
    await user.click(within(lockedCard).getByRole('button', { name: /inspect locked worksheet/i }));
    const lockedDrawer = await screen.findByTestId('asset-inspector-drawer');

    await waitFor(() => {
      expect(lockedDrawer.querySelector('[data-office-format="word"]')).not.toBeNull();
    });
    expect(within(lockedDrawer).queryByRole('img')).not.toBeInTheDocument();
    const openBtn = within(lockedDrawer).getByRole('button', { name: /open in default app/i });
    const revealBtn = within(lockedDrawer).getByRole('button', { name: /reveal in finder/i });
    expect(openBtn).toBeEnabled();
    expect(revealBtn).toBeEnabled();
    await user.click(openBtn);
    expect(ctx.shell.getOpenedAssetIds()).toEqual([ctx.assets.lockedDocx.id]);
    await user.click(within(lockedDrawer).getByRole('button', { name: /close asset inspector/i }));

    // Inspect errorXlsx (inspector rejects) -> clean Excel fallback card with actions still enabled
    const errorCard = within(grid).getByTestId(`asset-card-${ctx.assets.errorXlsx.id}`);
    await user.click(within(errorCard).getByRole('button', { name: /inspect corrupt tracker/i }));
    const errorDrawer = await screen.findByTestId('asset-inspector-drawer');

    await waitFor(() => {
      expect(errorDrawer.querySelector('[data-office-format="excel"]')).not.toBeNull();
    });
    expect(within(errorDrawer).queryByRole('img')).not.toBeInTheDocument();
    expect(
      within(errorDrawer).getByRole('button', { name: /open in default app/i })
    ).toBeEnabled();
    expect(within(errorDrawer).getByRole('button', { name: /reveal in finder/i })).toBeEnabled();
  });

  it('shows amber missing-file state for missing Office Assets and skips thumbnail generation', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'OfficeMissingVault',
      seed: {
        lessons: [{ key: 'reading', title: 'Reading Lesson' }],
        fileAssets: [
          {
            key: 'missingDocx',
            filename: 'gone.docx',
            title: 'Missing Worksheet',
            lessonKey: 'reading',
            missingOnDisk: true,
          },
        ],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId, bucket) =>
          `asset://localhost/cache/${assetId}__${bucket}.png`,
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Reading Lesson'));
    const tile = await screen.findByTestId(`asset-tile-${ctx.assets.missingDocx.id}`);
    expect(within(tile).getByText(/^missing file$/i)).toBeInTheDocument();
    expect(within(tile).queryByRole('img')).not.toBeInTheDocument();

    // Open in Asset Inspector -> Missing file card, Set as Cover hidden, actions disabled
    await user.click(within(tile).getByRole('button', { name: /preview missing worksheet/i }));
    const drawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(drawer).getByText(/^missing file$/i)).toBeInTheDocument();
    expect(within(drawer).queryByRole('button', { name: /set as cover/i })).not.toBeInTheDocument();
    expect(within(drawer).getByRole('button', { name: /open in default app/i })).toBeDisabled();
    expect(within(drawer).getByRole('button', { name: /reveal in finder/i })).toBeDisabled();

    // Never invoked Quick Look thumbnail generation for a missing file
    expect(ctx.shell.getOfficeThumbnailCalls()).toEqual([]);
  });

  it('clears the in-memory Office thumbnail cache when switching Vaults', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'VaultAlpha',
      seed: {
        fileAssets: [{ key: 'doc', filename: 'alpha.docx', title: 'Alpha Worksheet' }],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId, bucket) =>
          `asset://localhost/cache/${assetId}__${bucket}.png`,
      },
    });

    // Render Alpha Worksheet in Assets Grid -> 1 shell call
    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const alphaCard = await screen.findByTestId(`asset-card-${ctx.assets.doc.id}`);
    await waitFor(() => {
      expect(within(alphaCard).getByRole('img', { name: /alpha worksheet/i })).toHaveAttribute(
        'src',
        `asset://localhost/cache/${ctx.assets.doc.id}__thumbnail.png`
      );
    });
    expect(ctx.shell.getOfficeThumbnailCalls()).toHaveLength(1);

    // Create a second Vault, switch to it, then switch back to VaultAlpha
    const vaultBetaPath = `${ctx.paths.vaultsDir}/VaultBeta`;
    ctx.shell.queueFolderResponse(vaultBetaPath, ctx.vaultInfo!.path);

    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(await screen.findByRole('menuitem', { name: /create new vault/i }));
    await waitFor(() => {
      expect(
        within(screen.getByRole('button', { name: /switch vault/i })).getByText('VaultBeta')
      ).toBeInTheDocument();
    });

    // Switch back to VaultAlpha -> cache was cleared, so shell is called a 2nd time for Alpha Worksheet
    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(await screen.findByRole('menuitem', { name: /open existing vault/i }));
    await waitFor(() => {
      expect(
        within(screen.getByRole('button', { name: /switch vault/i })).getByText('VaultAlpha')
      ).toBeInTheDocument();
    });

    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const reopenedAlphaCard = await screen.findByTestId(`asset-card-${ctx.assets.doc.id}`);
    await waitFor(() => {
      expect(within(reopenedAlphaCard).getByRole('img', { name: /alpha worksheet/i })).toBeVisible();
    });

    const alphaCalls = ctx.shell
      .getOfficeThumbnailCalls()
      .filter((c) => c.assetId === ctx.assets.doc.id && c.bucket === 'thumbnail');
    expect(alphaCalls).toHaveLength(2);
  });
});
