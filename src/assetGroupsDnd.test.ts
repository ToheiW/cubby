import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetPdfRenderer, setPdfRenderer, type PdfRenderer } from '$lib/pdf/pdfRenderer';
import App from './App.svelte';
import { renderApp } from './test/testVaultHarness';

function createMockDataTransfer() {
  const data: Record<string, string> = {};
  return {
    effectAllowed: 'move',
    dropEffect: 'move',
    setData(type: string, value: string) {
      data[type] = value;
    },
    getData(type: string) {
      return data[type] ?? '';
    },
  };
}

beforeEach(() => {
  const renderer: PdfRenderer = {
    renderThumbnail: vi.fn(
      async (url: string) => `data:image/png;base64,pdf-thumb-${encodeURIComponent(url)}`
    ),
    getPageCount: vi.fn(async () => 2),
    renderPageToCanvas: vi.fn(async (_url: string, pageNumber: number, canvas: HTMLCanvasElement) => {
      canvas.dataset.renderedPage = String(pageNumber);
      return { width: 640, height: 820 };
    }),
    clearCache: vi.fn(),
  };
  setPdfRenderer(renderer);
});

afterEach(() => {
  resetPdfRenderer();
});

describe('Asset Groups — In-App Drag-and-Drop Grouping', () => {
  it('drags a standalone Asset card onto an existing Asset Group card in Grid view, highlights target, and moves the Asset into the group', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'DndGridToGroupVault',
      seed: {
        themes: [{ key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' }],
        fileAssets: [
          {
            key: 'base',
            filename: 'base.pdf',
            title: 'Snowman Base',
            themeKeys: ['winter'],
          },
          {
            key: 'hat',
            filename: 'hat.pdf',
            title: 'Snowman Hat',
            themeKeys: ['winter'],
          },
        ],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.base.id],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');
    const hatCard = within(grid).getByTestId(`asset-card-${ctx.assets.hat.id}`);
    const groupCard = within(grid).getByTestId(`asset-group-card-${group.id}`);

    expect(hatCard).toHaveAttribute('draggable', 'true');
    expect(groupCard).not.toHaveAttribute('data-drop-target');

    const dataTransfer = createMockDataTransfer();
    fireEvent.dragStart(hatCard, { dataTransfer });
    fireEvent.dragOver(groupCard, { dataTransfer });

    expect(groupCard).toHaveAttribute('data-drop-target', 'true');

    fireEvent.drop(groupCard, { dataTransfer });
    fireEvent.dragEnd(hatCard, { dataTransfer });

    // Standalone Asset collapses out of top-level Grid and group count updates to 2
    await waitFor(() => {
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.hat.id}`)).not.toBeInTheDocument();
      expect(within(groupCard).getByText(/GROUP · 2/)).toBeInTheDocument();
    });
    expect(groupCard).not.toHaveAttribute('data-drop-target');

    // Verify persisted in Rust Vault
    const { inspectedAssetGroup: persisted } = await ctx.bridge.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetGroupId: group.id },
    });
    expect(persisted?.assets.map((a) => a.id)).toEqual([ctx.assets.base.id, ctx.assets.hat.id]);
  });

  it('drags a standalone Asset card onto another standalone Asset card in Grid view, creates a new Asset Group inheriting union of Themes and Tags, and opens Inspector with title focused', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'DndGridAssetToAssetVault',
      seed: {
        themes: [
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
          { key: 'art', name: 'Art', icon: 'palette', color: 'rose' },
        ],
        fileAssets: [
          {
            key: 'template',
            filename: 'template.pdf',
            title: 'Snowman Template',
            themeKeys: ['winter'],
            tagNames: ['Craft'],
          },
          {
            key: 'photo',
            filename: 'photo.png',
            title: 'Example Photo',
            themeKeys: ['art'],
            tagNames: ['Printable'],
          },
        ],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');
    const templateCard = within(grid).getByTestId(`asset-card-${ctx.assets.template.id}`);
    const photoCard = within(grid).getByTestId(`asset-card-${ctx.assets.photo.id}`);

    const dataTransfer = createMockDataTransfer();
    fireEvent.dragStart(photoCard, { dataTransfer });
    expect(photoCard).toHaveAttribute('data-dragging', 'true');

    fireEvent.dragOver(templateCard, { dataTransfer });
    expect(templateCard).toHaveAttribute('data-drop-target', 'true');

    fireEvent.drop(templateCard, { dataTransfer });
    fireEvent.dragEnd(photoCard, { dataTransfer });

    // Asset Group Inspector opens with title focused
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    const titleInput = within(groupDrawer).getByLabelText(/asset group title/i);
    await waitFor(() => {
      expect(titleInput).toHaveFocus();
    });

    // Union of member Themes and Tags inherited
    expect(within(groupDrawer).getByText('Winter')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Art')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Craft')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Printable')).toBeInTheDocument();

    // Standalone cards collapsed into 1 group card in top-level Grid
    await waitFor(() => {
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.template.id}`)).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.photo.id}`)).not.toBeInTheDocument();
      expect(within(grid).getByText(/GROUP · 2/)).toBeInTheDocument();
    });

    // Verify persisted in Rust Vault
    const { assetLibraryItems: items } = await ctx.bridge.query({ op: 'getVaultSnapshot' });
    expect(items).toHaveLength(1);
    expect(items[0].itemKind).toBe('group');
    if (items[0].itemKind === 'group') {
      expect(items[0].group.assets.map((a) => a.id)).toEqual([
        ctx.assets.template.id,
        ctx.assets.photo.id,
      ]);
      expect(items[0].group.themeIds.sort()).toEqual(
        [ctx.themes.winter.id, ctx.themes.art.id].sort()
      );
      expect(items[0].group.tags.map((t) => t.name).sort()).toEqual(['Craft', 'Printable']);
    }
  });

  it('supports Asset-to-Group and Asset-to-Asset drag-and-drop grouping in Assets List view', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'DndListViewVault',
      seed: {
        themes: [
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        fileAssets: [
          {
            key: 'base',
            filename: 'base.pdf',
            title: 'Snowman Base',
            themeKeys: ['winter'],
          },
          {
            key: 'hat',
            filename: 'hat.pdf',
            title: 'Snowman Hat',
            themeKeys: ['winter'],
          },
          {
            key: 'song',
            filename: 'song.mp3',
            title: 'Winter Song',
            themeKeys: ['music'],
            tagNames: ['Singalong'],
          },
        ],
        textAssets: [
          {
            key: 'lyrics',
            title: 'Song Lyrics',
            notesMarkdown: 'Jingle bells',
            themeKeys: ['winter'],
            tagNames: ['Lyrics'],
          },
        ],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.base.id],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(screen.getByRole('button', { name: /list view/i }));

    const list = await screen.findByTestId('asset-list');
    const hatRow = within(list).getByTestId(`asset-row-${ctx.assets.hat.id}`);
    const groupRow = within(list).getByTestId(`asset-group-row-${group.id}`);

    // 1. Drag standalone Asset row onto existing Asset Group row
    expect(hatRow).toHaveAttribute('draggable', 'true');
    const dt1 = createMockDataTransfer();
    fireEvent.dragStart(hatRow, { dataTransfer: dt1 });
    fireEvent.dragOver(groupRow, { dataTransfer: dt1 });
    expect(groupRow).toHaveAttribute('data-drop-target', 'true');

    fireEvent.drop(groupRow, { dataTransfer: dt1 });
    fireEvent.dragEnd(hatRow, { dataTransfer: dt1 });

    await waitFor(() => {
      expect(within(list).queryByTestId(`asset-row-${ctx.assets.hat.id}`)).not.toBeInTheDocument();
      expect(within(groupRow).getByText('2 items')).toBeInTheDocument();
    });
    expect(groupRow).not.toHaveAttribute('data-drop-target');

    // 2. Drag standalone Asset row onto another standalone Asset row
    const songRow = within(list).getByTestId(`asset-row-${ctx.assets.song.id}`);
    const lyricsRow = within(list).getByTestId(`asset-row-${ctx.assets.lyrics.id}`);

    const dt2 = createMockDataTransfer();
    fireEvent.dragStart(lyricsRow, { dataTransfer: dt2 });
    fireEvent.dragOver(songRow, { dataTransfer: dt2 });
    expect(songRow).toHaveAttribute('data-drop-target', 'true');

    fireEvent.drop(songRow, { dataTransfer: dt2 });
    fireEvent.dragEnd(lyricsRow, { dataTransfer: dt2 });

    // Asset Group Inspector opens with title focused and union of Themes/Tags
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    const titleInput = within(groupDrawer).getByLabelText(/asset group title/i);
    await waitFor(() => {
      expect(titleInput).toHaveFocus();
    });
    expect(within(groupDrawer).getByText('Music')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Winter')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Singalong')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Lyrics')).toBeInTheDocument();

    // Both rows collapsed out of top-level List
    await waitFor(() => {
      expect(within(list).queryByTestId(`asset-row-${ctx.assets.song.id}`)).not.toBeInTheDocument();
      expect(within(list).queryByTestId(`asset-row-${ctx.assets.lyrics.id}`)).not.toBeInTheDocument();
    });
  });

  it('ignores self-drops, group-to-card/group drops, and canceled drags while clearing all drop-target highlights in both Grid and List views', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'DndGuardrailsVault',
      seed: {
        fileAssets: [
          { key: 'a', filename: 'a.pdf', title: 'Alpha PDF' },
          { key: 'b', filename: 'b.pdf', title: 'Beta PDF' },
          { key: 'g1', filename: 'g1.pdf', title: 'Group One Item' },
          { key: 'g2', filename: 'g2.pdf', title: 'Group Two Item' },
        ],
      },
    });

    const group1 = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: { title: 'Group One', assetIds: [ctx.assets.g1.id] },
    });
    const group2 = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: { title: 'Group Two', assetIds: [ctx.assets.g2.id] },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));

    async function verifyGuardrailsInView(view: 'grid' | 'list') {
      const container =
        view === 'grid'
          ? await screen.findByTestId('asset-grid')
          : await screen.findByTestId('asset-list');
      const assetPrefix = view === 'grid' ? 'asset-card' : 'asset-row';
      const groupPrefix = view === 'grid' ? 'asset-group-card' : 'asset-group-row';

      const alphaEl = within(container).getByTestId(`${assetPrefix}-${ctx.assets.a.id}`);
      const betaEl = within(container).getByTestId(`${assetPrefix}-${ctx.assets.b.id}`);
      const group1El = within(container).getByTestId(`${groupPrefix}-${group1.id}`);
      const group2El = within(container).getByTestId(`${groupPrefix}-${group2.id}`);

      // Asset Group cards/rows are not draggable (flat 1-level rule)
      expect(group1El).not.toHaveAttribute('draggable', 'true');
      expect(group2El).not.toHaveAttribute('draggable', 'true');

      // 1. Self-drop produces no highlight and no mutation
      const dtSelf = createMockDataTransfer();
      fireEvent.dragStart(alphaEl, { dataTransfer: dtSelf });
      fireEvent.dragOver(alphaEl, { dataTransfer: dtSelf });
      expect(alphaEl).not.toHaveAttribute('data-drop-target');
      fireEvent.drop(alphaEl, { dataTransfer: dtSelf });
      fireEvent.dragEnd(alphaEl, { dataTransfer: dtSelf });

      // 2. Attempting to drag a Group onto another Group or onto a standalone Asset is a no-op
      const dtGroup = createMockDataTransfer();
      fireEvent.dragStart(group1El, { dataTransfer: dtGroup });
      fireEvent.dragOver(group2El, { dataTransfer: dtGroup });
      expect(group2El).not.toHaveAttribute('data-drop-target');
      fireEvent.drop(group2El, { dataTransfer: dtGroup });
      fireEvent.dragOver(alphaEl, { dataTransfer: dtGroup });
      expect(alphaEl).not.toHaveAttribute('data-drop-target');
      fireEvent.drop(alphaEl, { dataTransfer: dtGroup });
      fireEvent.dragEnd(group1El, { dataTransfer: dtGroup });

      // 3. Dragging over then dragLeave clears highlight cleanly
      const dtLeave = createMockDataTransfer();
      fireEvent.dragStart(alphaEl, { dataTransfer: dtLeave });
      fireEvent.dragOver(group1El, { dataTransfer: dtLeave });
      expect(group1El).toHaveAttribute('data-drop-target', 'true');
      fireEvent.dragLeave(group1El, { dataTransfer: dtLeave, relatedTarget: container });
      expect(group1El).not.toHaveAttribute('data-drop-target');
      fireEvent.dragEnd(alphaEl, { dataTransfer: dtLeave });

      // 4. Canceling a drag (dragend without drop) clears highlights and produces no mutation
      const dtCancel = createMockDataTransfer();
      fireEvent.dragStart(alphaEl, { dataTransfer: dtCancel });
      fireEvent.dragOver(betaEl, { dataTransfer: dtCancel });
      expect(betaEl).toHaveAttribute('data-drop-target', 'true');
      fireEvent.dragEnd(alphaEl, { dataTransfer: dtCancel });
      expect(betaEl).not.toHaveAttribute('data-drop-target');
      expect(alphaEl).not.toHaveAttribute('data-dragging');

      // Verify Vault state is completely unchanged: 2 standalone Assets + 2 Groups with 1 member each
      const { assetLibraryItems: items } = await ctx.bridge.query({ op: 'getVaultSnapshot' });
      expect(items).toHaveLength(4);
      const { inspectedAssetGroup: persistedGroup1 } = await ctx.bridge.query({
        op: 'getVaultSnapshot',
        input: { inspectedAssetGroupId: group1.id },
      });
      const { inspectedAssetGroup: persistedGroup2 } = await ctx.bridge.query({
        op: 'getVaultSnapshot',
        input: { inspectedAssetGroupId: group2.id },
      });
      expect(persistedGroup1?.assets.map((a) => a.id)).toEqual([ctx.assets.g1.id]);
      expect(persistedGroup2?.assets.map((a) => a.id)).toEqual([ctx.assets.g2.id]);
      expect(screen.queryByTestId('asset-group-inspector-drawer')).not.toBeInTheDocument();
    }

    await verifyGuardrailsInView('grid');
    await user.click(screen.getByRole('button', { name: /list view/i }));
    await verifyGuardrailsInView('list');
  });

  it('never triggers accidental drag-and-drop grouping on normal inspect clicks, checkbox toggles, delete button hovers/clicks, or drags started on checkboxes/delete buttons', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'DndNoAccidentalVault',
      seed: {
        fileAssets: [
          { key: 'a', filename: 'a.pdf', title: 'Alpha PDF' },
          { key: 'b', filename: 'b.pdf', title: 'Beta PDF' },
        ],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');
    const alphaCard = within(grid).getByTestId(`asset-card-${ctx.assets.a.id}`);
    const betaCard = within(grid).getByTestId(`asset-card-${ctx.assets.b.id}`);

    // Toggle checkbox -> selects asset, no grouping
    const checkbox = within(alphaCard).getByRole('checkbox', { name: /select alpha pdf/i });
    await user.click(checkbox);
    expect(checkbox).toBeChecked();

    // Drag initiated on checkbox is ignored
    const dtCheckbox = createMockDataTransfer();
    fireEvent.dragStart(checkbox, { dataTransfer: dtCheckbox });
    fireEvent.dragOver(betaCard, { dataTransfer: dtCheckbox });
    expect(betaCard).not.toHaveAttribute('data-drop-target');
    fireEvent.drop(betaCard, { dataTransfer: dtCheckbox });

    // Hovering and starting a drag on the delete button is ignored
    const deleteBtn = within(alphaCard).getByRole('button', { name: /delete alpha pdf/i });
    await user.hover(deleteBtn);
    const dtDelete = createMockDataTransfer();
    fireEvent.dragStart(deleteBtn, { dataTransfer: dtDelete });
    fireEvent.dragOver(betaCard, { dataTransfer: dtDelete });
    expect(betaCard).not.toHaveAttribute('data-drop-target');
    fireEvent.drop(betaCard, { dataTransfer: dtDelete });

    // Normal click opens Asset Inspector (not Asset Group Inspector)
    await user.click(within(alphaCard).getByRole('button', { name: /inspect alpha pdf/i }));
    expect(await screen.findByTestId('asset-inspector-drawer')).toBeInTheDocument();
    expect(screen.queryByTestId('asset-group-inspector-drawer')).not.toBeInTheDocument();

    // Verify both assets remain standalone
    const { assetLibraryItems: items } = await ctx.bridge.query({ op: 'getVaultSnapshot' });
    expect(items).toHaveLength(2);
    expect(items.every((item) => item.itemKind === 'asset')).toBe(true);
  });
});
