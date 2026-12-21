import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { tick } from 'svelte';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderLibraryApp as renderApp } from './test/testVaultHarness';

function createPointerLikeEvent(
  type: 'pointerdown' | 'pointermove' | 'pointerup' | 'pointercancel',
  init: { button?: number; pointerId?: number; clientX: number; clientY: number }
): Event {
  const event = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    button: init.button ?? 0,
    clientX: init.clientX,
    clientY: init.clientY,
  });
  Object.defineProperty(event, 'pointerId', { value: init.pointerId ?? 1 });
  Object.defineProperty(event, 'isPrimary', { value: true });
  return event;
}

async function startPointerDrag(source: Element, pointerId = 1) {
  await fireEvent(
    source,
    createPointerLikeEvent('pointerdown', { button: 0, pointerId, clientX: 10, clientY: 10 })
  );
}

async function movePointerOver(target: Element, pointerId = 1, x = 80, y = 80) {
  await fireEvent(
    target,
    createPointerLikeEvent('pointermove', { pointerId, clientX: x, clientY: y })
  );
  await tick();
}

async function dropPointerOn(target: Element, pointerId = 1, x = 80, y = 80) {
  await fireEvent(
    target,
    createPointerLikeEvent('pointerup', { button: 0, pointerId, clientX: x, clientY: y })
  );
  await tick();
}

async function cancelPointerDrag(target: Element, pointerId = 1) {
  await fireEvent(
    target,
    createPointerLikeEvent('pointercancel', { pointerId, clientX: 80, clientY: 80 })
  );
  await tick();
}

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
    const groupCard = await within(grid).findByTestId(`asset-group-card-${group.id}`);
    const hatCard = within(grid).getByTestId(`asset-card-${ctx.assets.hat.id}`);

    // Pointer-based drag avoids HTML5 draggable="true" (which conflicts with Tauri native file drop on macOS)
    expect(hatCard).not.toHaveAttribute('draggable', 'true');
    expect(groupCard).not.toHaveAttribute('data-drop-target');

    await startPointerDrag(hatCard);
    await movePointerOver(groupCard);

    expect(hatCard).toHaveAttribute('data-dragging', 'true');
    expect(groupCard).toHaveAttribute('data-drop-target', 'true');
    expect(screen.getByTestId('asset-drag-preview')).toHaveTextContent('Snowman Hat');

    await dropPointerOn(groupCard);

    // Standalone Asset collapses out of top-level Grid and group count updates to 2
    await waitFor(() => {
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.hat.id}`)).not.toBeInTheDocument();
      expect(within(groupCard).getByText(/GROUP · 2/)).toBeInTheDocument();
    });
    expect(groupCard).not.toHaveAttribute('data-drop-target');
    expect(screen.queryByTestId('asset-drag-preview')).not.toBeInTheDocument();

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

    await startPointerDrag(photoCard);
    await movePointerOver(templateCard);
    expect(photoCard).toHaveAttribute('data-dragging', 'true');
    expect(templateCard).toHaveAttribute('data-drop-target', 'true');

    await dropPointerOn(templateCard);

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
    expect(hatRow).not.toHaveAttribute('draggable', 'true');
    await startPointerDrag(hatRow, 1);
    await movePointerOver(groupRow, 1);
    expect(groupRow).toHaveAttribute('data-drop-target', 'true');

    await dropPointerOn(groupRow, 1);

    await waitFor(() => {
      expect(within(list).queryByTestId(`asset-row-${ctx.assets.hat.id}`)).not.toBeInTheDocument();
      expect(within(groupRow).getByText('2 Assets')).toBeInTheDocument();
    });
    expect(groupRow).not.toHaveAttribute('data-drop-target');

    // 2. Drag standalone Asset row onto another standalone Asset row
    const songRow = within(list).getByTestId(`asset-row-${ctx.assets.song.id}`);
    const lyricsRow = within(list).getByTestId(`asset-row-${ctx.assets.lyrics.id}`);

    await startPointerDrag(lyricsRow, 2);
    await movePointerOver(songRow, 2);
    expect(songRow).toHaveAttribute('data-drop-target', 'true');

    await dropPointerOn(songRow, 2);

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

      const alphaEl = await within(container).findByTestId(`${assetPrefix}-${ctx.assets.a.id}`);
      const betaEl = await within(container).findByTestId(`${assetPrefix}-${ctx.assets.b.id}`);
      const group1El = await within(container).findByTestId(`${groupPrefix}-${group1.id}`);
      const group2El = await within(container).findByTestId(`${groupPrefix}-${group2.id}`);

      // Asset Group cards/rows are not draggable (flat 1-level rule)
      expect(group1El).not.toHaveAttribute('draggable', 'true');
      expect(group2El).not.toHaveAttribute('draggable', 'true');

      // 1. Self-drop produces no highlight and no mutation
      await startPointerDrag(alphaEl, 1);
      await movePointerOver(alphaEl, 1);
      expect(alphaEl).not.toHaveAttribute('data-drop-target');
      await dropPointerOn(alphaEl, 1);

      // 2. Attempting to drag a Group onto another Group or onto a standalone Asset is a no-op
      await startPointerDrag(group1El, 2);
      await movePointerOver(group2El, 2);
      expect(group2El).not.toHaveAttribute('data-drop-target');
      await dropPointerOn(group2El, 2);
      await startPointerDrag(group1El, 3);
      await movePointerOver(alphaEl, 3);
      expect(alphaEl).not.toHaveAttribute('data-drop-target');
      await dropPointerOn(alphaEl, 3);

      // 3. Dragging over a target then moving off onto container clears highlight cleanly
      await startPointerDrag(alphaEl, 4);
      await movePointerOver(group1El, 4);
      expect(group1El).toHaveAttribute('data-drop-target', 'true');
      await movePointerOver(container, 4, 200, 200);
      expect(group1El).not.toHaveAttribute('data-drop-target');
      await dropPointerOn(container, 4, 200, 200);

      // 4. Canceling a drag (pointercancel / Escape) clears highlights and produces no mutation
      await startPointerDrag(alphaEl, 5);
      await movePointerOver(betaEl, 5);
      expect(betaEl).toHaveAttribute('data-drop-target', 'true');
      await cancelPointerDrag(alphaEl, 5);
      expect(betaEl).not.toHaveAttribute('data-drop-target');
      expect(alphaEl).not.toHaveAttribute('data-dragging');

      await startPointerDrag(alphaEl, 6);
      await movePointerOver(betaEl, 6);
      expect(betaEl).toHaveAttribute('data-drop-target', 'true');
      await fireEvent.keyDown(window, { key: 'Escape' });
      await tick();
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
    await startPointerDrag(checkbox, 1);
    await movePointerOver(betaCard, 1);
    expect(betaCard).not.toHaveAttribute('data-drop-target');
    await dropPointerOn(betaCard, 1);

    // Hovering and starting a drag on the delete button is ignored
    const deleteBtn = within(alphaCard).getByRole('button', { name: /delete alpha pdf/i });
    await user.hover(deleteBtn);
    await startPointerDrag(deleteBtn, 2);
    await movePointerOver(betaCard, 2);
    expect(betaCard).not.toHaveAttribute('data-drop-target');
    await dropPointerOn(betaCard, 2);

    // Normal click opens Asset Inspector (not Asset Group Inspector)
    await user.click(within(alphaCard).getByRole('button', { name: /inspect alpha pdf/i }));
    expect(await screen.findByTestId('asset-inspector-drawer')).toBeInTheDocument();
    expect(screen.queryByTestId('asset-group-inspector-drawer')).not.toBeInTheDocument();

    // Verify both assets remain standalone
    const { assetLibraryItems: items } = await ctx.bridge.query({ op: 'getVaultSnapshot' });
    expect(items).toHaveLength(2);
    expect(items.every((item) => item.itemKind === 'asset')).toBe(true);
  });

  it('ignores empty-path native drag-enter/over events so in-app drags never show the Vault import overlay', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'DndNoImportOverlayVault',
      seed: {
        fileAssets: [
          { key: 'a', filename: 'a.pdf', title: 'Alpha PDF' },
          { key: 'b', filename: 'b.pdf', title: 'Beta PDF' },
        ],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await screen.findByTestId('asset-grid');

    // Tauri/wry emits enter with empty paths and over events on non-file drags
    ctx.shell.emitFileDrop({ type: 'enter', paths: [] });
    ctx.shell.emitFileDrop({ type: 'over', paths: [] });
    await tick();
    expect(screen.queryByTestId('file-drop-overlay')).not.toBeInTheDocument();

    // Real Finder file drop with non-empty paths still shows the overlay
    ctx.shell.emitFileDrop({ type: 'enter', paths: ['/tmp/external.pdf'] });
    expect(await screen.findByTestId('file-drop-overlay')).toBeInTheDocument();

    ctx.shell.emitFileDrop({ type: 'leave' });
    await waitFor(() => {
      expect(screen.queryByTestId('file-drop-overlay')).not.toBeInTheDocument();
    });
  });
});
