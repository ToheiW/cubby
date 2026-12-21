import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderLibraryApp as renderApp } from './test/testVaultHarness';

describe('Asset Groups — Tracer Bullet (Create, Display & Inspect)', () => {
  it('groups 2+ selected standalone Assets, renders stacked Grid card, autosaves title/notes, drills into member with Back button, and reconciles counts', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'GroupsVault',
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
            key: 'example',
            filename: 'example.png',
            title: 'Example Photo',
            themeKeys: ['art'],
            tagNames: ['Printable'],
          },
        ],
        textAssets: [
          {
            key: 'song',
            title: 'Snow Song',
            notesMarkdown: 'Sing along together.',
            themeKeys: ['winter'],
            tagNames: ['Songs'],
          },
        ],
      },
    });

    // Switch to Assets tab
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await screen.findByText('Snowman Template');
    await screen.findByText('Example Photo');
    await screen.findByText('Snow Song');

    // Select 2 standalone Assets -> Group button appears in selection bar
    await user.click(screen.getByRole('checkbox', { name: /select snowman template/i }));
    await user.click(screen.getByRole('checkbox', { name: /select example photo/i }));

    const selectionBar = await screen.findByTestId('asset-selection-bar');
    const groupBtn = within(selectionBar).getByRole('button', { name: /^group$/i });
    await user.click(groupBtn);

    // Asset Group Inspector opens with title focused
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    const titleInput = within(groupDrawer).getByLabelText(/asset group title/i);
    await waitFor(() => {
      expect(titleInput).toHaveFocus();
    });
    expect(titleInput).toHaveValue('Untitled Group');

    // Union of member Themes and Tags inherited
    expect(within(groupDrawer).getByText('Winter')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Art')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Craft')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Printable')).toBeInTheDocument();

    // Edit title and Markdown notes with autosave
    await user.clear(titleInput);
    await user.type(titleInput, 'Snowman Craft');
    fireEvent.blur(titleInput);

    await waitFor(
      () => {
        expect(within(screen.getByTestId('asset-grid')).getByText('Snowman Craft')).toBeInTheDocument();
      },
      { timeout: 2500 }
    );

    const notesBox = within(groupDrawer).getByRole('textbox', { name: /asset group notes/i });
    fireEvent.focus(notesBox);
    notesBox.innerHTML = '<p>Print 2 copies on blue cardstock.</p>';
    fireEvent.input(notesBox);
    fireEvent.blur(notesBox);

    await waitFor(
      async () => {
        const { assetLibraryItems: items } = await ctx.vault.query({ op: 'getVaultSnapshot' });
        const groupItem = items.find((item) => item.itemKind === 'group');
        expect(groupItem?.itemKind).toBe('group');
        if (groupItem?.itemKind === 'group') {
          expect(groupItem.group.notesMarkdown).toContain('Print 2 copies on blue cardstock.');
        }
      },
      { timeout: 2500 }
    );

    // Drill into a member Asset and verify Back to <Group Title> navigation
    const membersList = within(groupDrawer).getByTestId('group-inspector-members');
    await user.click(within(membersList).getByRole('button', { name: /inspect snowman template/i }));

    const assetDrawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(assetDrawer).getByLabelText(/asset title/i)).toHaveValue('Snowman Template');
    expect(
      within(assetDrawer).getByText(/themes and tags are managed on this asset/i)
    ).toBeInTheDocument();

    const backBtn = within(assetDrawer).getByRole('button', { name: /back to snowman craft/i });
    await user.click(backBtn);

    // Back in Asset Group Inspector
    expect(await screen.findByTestId('asset-group-inspector-drawer')).toBeInTheDocument();

    // Close drawer and verify stacked Grid card + hidden members + top-level counts
    await user.click(screen.getByRole('button', { name: /close asset group inspector/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('asset-group-inspector-drawer')).not.toBeInTheDocument();
    });

    const grid = screen.getByTestId('asset-grid');
    // Grouped members are hidden from top-level Grid
    expect(within(grid).queryByTestId(`asset-card-${ctx.assets.template.id}`)).not.toBeInTheDocument();
    expect(within(grid).queryByTestId(`asset-card-${ctx.assets.example.id}`)).not.toBeInTheDocument();
    // Standalone Snow Song remains visible
    expect(within(grid).getByTestId(`asset-card-${ctx.assets.song.id}`)).toBeInTheDocument();

    // Stacked Asset Group card shows badge, title, Themes, Tags, Notes indicator, Unused, checkbox
    const { assetLibraryItems: items } = await ctx.vault.query({ op: 'getVaultSnapshot' });
    const groupItem = items.find((item) => item.itemKind === 'group');
    expect(groupItem?.itemKind).toBe('group');
    const groupId = groupItem!.itemKind === 'group' ? groupItem!.group.id : '';

    const groupCard = within(grid).getByTestId(`asset-group-card-${groupId}`);
    expect(within(groupCard).getByText(/group · 2/i)).toBeInTheDocument();
    expect(within(groupCard).getByText('Snowman Craft')).toBeInTheDocument();
    expect(within(groupCard).getByText('Winter')).toBeInTheDocument();
    expect(within(groupCard).getByText('Art')).toBeInTheDocument();
    expect(within(groupCard).getByText('Craft')).toBeInTheDocument();
    expect(within(groupCard).getByText('+1')).toBeInTheDocument();
    expect(within(groupCard).getByLabelText(/has notes/i)).toBeInTheDocument();
    expect(within(groupCard).getByText('Unused')).toBeInTheDocument();
    expect(within(groupCard).getByRole('checkbox', { name: /select snowman craft/i })).toBeInTheDocument();

    // Unlink a member file on disk -> Missing file warning appears on group card after refresh
    await ctx.unlinkAssetFile(ctx.assets.template);
    await user.click(screen.getByRole('tab', { name: /^lessons$/i }));
    await user.click(screen.getByRole('tab', { name: /^assets$/i }));
    const refreshedCard = await screen.findByTestId(`asset-group-card-${groupId}`);
    expect(within(refreshedCard).getByText(/missing file/i)).toBeInTheDocument();
  });

  it('creates an empty group via New Group inheriting active Theme and Tag filter and surfaces save errors', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'NewGroupVault',
      seed: {
        themes: [{ key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' }],
        textAssets: [
          {
            key: 'idea',
            title: 'Snow Idea',
            themeKeys: ['winter'],
            tagNames: ['Craft'],
          },
        ],
      },
    });

    // Navigate to Winter Theme, switch to Assets tab, activate Craft Tag filter
    await user.click(await screen.findByRole('button', { name: /^winter/i }));
    await user.click(screen.getByRole('tab', { name: /^assets$/i }));

    const filterBar = await screen.findByTestId('asset-filter-bar');
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /craft/i }
      )
    );
    await user.keyboard('{Escape}');

    // Click New Asset Group inside the consolidated Add Files split menu
    await user.click(screen.getByRole('button', { name: /more file import options/i }));
    await user.click(await screen.findByRole('menuitem', { name: /new asset group/i }));

    const drawer = await screen.findByTestId('asset-group-inspector-drawer');
    const titleInput = within(drawer).getByLabelText(/asset group title/i);
    await waitFor(() => {
      expect(titleInput).toHaveFocus();
    });
    expect(within(drawer).getByText(/asset group · 0 assets/i)).toBeInTheDocument();
    expect(within(drawer).getByText('Winter')).toBeInTheDocument();
    expect(within(drawer).getByText('Craft')).toBeInTheDocument();
    expect(within(drawer).getByText(/no assets in this asset group yet/i)).toBeInTheDocument();

    // Attach a new group-only Tag -> appears in scoped Asset Tags via snapshot reconciliation
    const tagInput = within(drawer).getByRole('combobox', { name: /add tag/i });
    await user.type(tagInput, 'Sensory{Enter}');
    await waitFor(() => {
      expect(within(drawer).getByText('Sensory')).toBeInTheDocument();
    });
    await user.click(within(screen.getByTestId('asset-filter-bar')).getByRole('button', { name: /^tags/i }));
    expect(
      within(
        within(screen.getByTestId('asset-filter-bar')).getByRole('menu', { name: /asset tags/i })
      ).getByRole('menuitemcheckbox', { name: /sensory/i })
    ).toBeInTheDocument();
    await user.keyboard('{Escape}');

    // Persistence failure surfaces visible save error alert
    ctx.vault.setFault('updateAssetGroup', 'Disk is read-only');
    await user.type(titleInput, ' Updated');

    const alert = await within(drawer).findByRole('alert', {}, { timeout: 2000 });
    expect(alert).toHaveTextContent(/disk is read-only/i);
  });

  it('renders Asset Groups collapsed by default in Assets List view with inline expand/collapse and member inspection', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'ListGroupVault',
      seed: {
        fileAssets: [
          { key: 'a1', filename: 'hat.pdf', title: 'Hat Template' },
          { key: 'a2', filename: 'scarf.png', title: 'Scarf Photo' },
        ],
      },
    });

    // Create a group via Rust IPC before switching to Assets List view
    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.a1.id, ctx.assets.a2.id],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(screen.getByRole('button', { name: /list view/i }));

    const list = await screen.findByTestId('asset-list');
    const groupRow = within(list).getByTestId(`asset-group-row-${group.id}`);
    expect(within(groupRow).getByText('Snowman Craft')).toBeInTheDocument();
    expect(within(groupRow).getByText('2 Assets')).toBeInTheDocument();

    // Collapsed by default -> members list not in DOM
    const expandBtn = within(groupRow).getByRole('button', { name: /expand snowman craft/i });
    expect(expandBtn).toHaveAttribute('aria-expanded', 'false');
    expect(within(groupRow).queryByTestId(`asset-group-members-${group.id}`)).not.toBeInTheDocument();

    // Expand inline -> ordered member rows appear
    await user.click(expandBtn);
    expect(
      within(groupRow).getByRole('button', { name: /collapse snowman craft/i })
    ).toHaveAttribute('aria-expanded', 'true');
    const membersList = within(groupRow).getByTestId(`asset-group-members-${group.id}`);
    const memberButtons = within(membersList).getAllByRole('button');
    expect(memberButtons.map((b) => b.getAttribute('aria-label'))).toEqual([
      'Inspect Hat Template',
      'Inspect Scarf Photo',
    ]);

    // Clicking an expanded member opens that member's preview drawer
    await user.click(memberButtons[0]);
    const assetDrawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(assetDrawer).getByLabelText(/asset title/i)).toHaveValue('Hat Template');
    await user.click(within(assetDrawer).getByRole('button', { name: /close asset inspector/i }));

    // Clicking the group row opens the Asset Group Inspector
    await user.click(within(groupRow).getByRole('button', { name: /inspect snowman craft/i }));
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    expect(within(groupDrawer).getByLabelText(/asset group title/i)).toHaveValue('Snowman Craft');
  });
});

describe('Asset Groups — Reorder, Cover, Remove, Ungroup & Delete', () => {
  it('drag-reorders members with persistence, picks and clears explicit visual cover, and removes members down to 0 keeping group alive', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'MaintenanceVault',
      seed: {
        themes: [{ key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' }],
        fileAssets: [
          { key: 'pdf', filename: 'template.pdf', title: 'Template PDF' },
          { key: 'png', filename: 'photo.png', title: 'Example Photo' },
        ],
        textAssets: [{ key: 'note', title: 'Prep Notes', notesMarkdown: 'Cut carefully.' }],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.pdf.id, ctx.assets.png.id, ctx.assets.note.id],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['Craft'],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');
    const groupCard = await within(grid).findByTestId(`asset-group-card-${group.id}`);
    await user.click(within(groupCard).getByRole('button', { name: /inspect snowman craft/i }));

    const drawer = await screen.findByTestId('asset-group-inspector-drawer');
    const membersList = within(drawer).getByTestId('group-inspector-members');

    // Initial order: Template PDF, Example Photo, Prep Notes
    const getMemberOrder = () =>
      within(membersList)
        .getAllByRole('button', { name: /^inspect /i })
        .map((btn) => btn.getAttribute('aria-label'));
    expect(getMemberOrder()).toEqual([
      'Inspect Template PDF',
      'Inspect Example Photo',
      'Inspect Prep Notes',
    ]);

    // Drag Prep Notes onto Template PDF -> new order [Prep Notes, Template PDF, Example Photo]
    const noteRow = within(membersList).getByTestId(`group-member-item-${ctx.assets.note.id}`);
    const pdfRow = within(membersList).getByTestId(`group-member-item-${ctx.assets.pdf.id}`);
    const dataTransfer = {
      effectAllowed: 'move',
      dropEffect: 'move',
      data: {} as Record<string, string>,
      setData(type: string, val: string) {
        this.data[type] = val;
      },
      getData(type: string) {
        return this.data[type] ?? '';
      },
    };
    fireEvent.dragStart(noteRow, { dataTransfer });
    fireEvent.dragOver(pdfRow, { dataTransfer });
    fireEvent.drop(pdfRow, { dataTransfer });
    fireEvent.dragEnd(noteRow);

    await waitFor(() => {
      expect(getMemberOrder()).toEqual([
        'Inspect Prep Notes',
        'Inspect Template PDF',
        'Inspect Example Photo',
      ]);
    });

    // Verify order persisted in Rust
    await waitFor(async () => {
      const { inspectedAssetGroup: persisted } = await ctx.bridge.query({
        op: 'getVaultSnapshot',
        input: { inspectedAssetGroupId: group.id },
      });
      expect(persisted?.assets.map((a) => a.id)).toEqual([
        ctx.assets.note.id,
        ctx.assets.pdf.id,
        ctx.assets.png.id,
      ]);
    });

    // Non-visual member (Prep Notes) has no Set cover button
    expect(
      within(noteRow).queryByRole('button', { name: /set prep notes as cover/i })
    ).not.toBeInTheDocument();

    // Pick Example Photo as explicit cover
    const pngRow = within(membersList).getByTestId(`group-member-item-${ctx.assets.png.id}`);
    await user.click(within(pngRow).getByRole('button', { name: /set example photo as cover/i }));
    expect(
      await within(membersList).findByRole('button', { name: /clear cover for example photo/i })
    ).toBeInTheDocument();
    const { inspectedAssetGroup: updatedCover } = await ctx.bridge.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetGroupId: group.id },
    });
    expect(updatedCover?.coverAssetId).toBe(ctx.assets.png.id);
    expect(updatedCover?.coverAsset?.id).toBe(ctx.assets.png.id);

    // Removing Example Photo releases it with Winter + Craft and falls back cover to Template PDF
    await user.click(
      within(membersList).getByRole('button', { name: /remove example photo from asset group/i })
    );
    await waitFor(() => {
      expect(getMemberOrder()).toEqual(['Inspect Prep Notes', 'Inspect Template PDF']);
    });
    const { inspectedAssetGroup: afterRemoveCover } = await ctx.bridge.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetGroupId: group.id },
    });
    expect(afterRemoveCover?.coverAssetId).toBeNull();
    expect(afterRemoveCover?.coverAsset?.id).toBe(ctx.assets.pdf.id);

    // Released Asset appears in top-level grid carrying Winter + Craft
    const releasedCard = within(grid).getByTestId(`asset-card-${ctx.assets.png.id}`);
    expect(within(releasedCard).getByText('Winter')).toBeInTheDocument();
    expect(within(releasedCard).getByText('Craft')).toBeInTheDocument();

    // Remove remaining 2 members down to 0 -> group stays alive with title, Themes, Tags
    await user.click(
      within(membersList).getByRole('button', { name: /remove prep notes from asset group/i })
    );
    await waitFor(() => {
      expect(getMemberOrder()).toEqual(['Inspect Template PDF']);
    });
    await user.click(
      within(membersList).getByRole('button', { name: /remove template pdf from asset group/i })
    );
    await within(drawer).findByText(/no assets in this asset group yet/i);
    expect(within(drawer).getByLabelText(/asset group title/i)).toHaveValue('Snowman Craft');
    expect(within(drawer).getByText('Winter')).toBeInTheDocument();
    expect(within(drawer).getByText('Craft')).toBeInTheDocument();
    expect(await ctx.bridge.trashedPaths()).toEqual([]);
  });

  it('ungroups from Inspector footer and deletes via card hover dialog in both Ungroup & keep files and Delete group & all N Assets modes', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'LifecycleVault',
      seed: {
        themes: [{ key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' }],
        fileAssets: [
          { key: 'u1', filename: 'u1.pdf', title: 'Ungroup One' },
          { key: 'u2', filename: 'u2.png', title: 'Ungroup Two' },
          { key: 'k1', filename: 'k1.pdf', title: 'Keep One' },
          { key: 'd1', filename: 'd1.pdf', title: 'Trash One' },
          { key: 'd2', filename: 'd2.png', title: 'Trash Two' },
        ],
      },
    });

    const ungroupGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Dissolve Me',
        assetIds: [ctx.assets.u1.id, ctx.assets.u2.id],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['SharedTag'],
      },
    });
    const keepGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Keep Files Group',
        assetIds: [ctx.assets.k1.id],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['KeepTag'],
      },
    });
    const trashGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Trash All Group',
        assetIds: [ctx.assets.d1.id, ctx.assets.d2.id],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['TrashOnlyTag'],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');

    // 1) Explicit Ungroup from Inspector footer (with inline confirmation)
    const ungroupCard = await within(grid).findByTestId(`asset-group-card-${ungroupGroup.id}`);
    await user.click(
      within(ungroupCard).getByRole('button', {
        name: /inspect dissolve me/i,
      })
    );
    const drawer = await screen.findByTestId('asset-group-inspector-drawer');
    await user.click(within(drawer).getByRole('button', { name: /^ungroup$/i }));
    const confirmBar = await within(drawer).findByTestId('ungroup-confirm-bar');
    expect(confirmBar).toHaveTextContent(/all 2 assets stay in your vault/i);
    await user.click(within(confirmBar).getByRole('button', { name: /confirm ungroup/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('asset-group-inspector-drawer')).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-group-card-${ungroupGroup.id}`)).not.toBeInTheDocument();
      expect(within(grid).getByTestId(`asset-card-${ctx.assets.u1.id}`)).toBeInTheDocument();
      expect(within(grid).getByTestId(`asset-card-${ctx.assets.u2.id}`)).toBeInTheDocument();
    });
    expect(await ctx.bridge.trashedPaths()).toEqual([]);

    // 2) Delete from card hover button -> choose "Ungroup & keep Assets"
    const keepCard = within(grid).getByTestId(`asset-group-card-${keepGroup.id}`);
    await user.click(within(keepCard).getByRole('button', { name: /delete keep files group/i }));
    const keepDialog = await screen.findByTestId('delete-asset-group-dialog');
    await user.click(within(keepDialog).getByRole('button', { name: /ungroup & keep assets/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('delete-asset-group-dialog')).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-group-card-${keepGroup.id}`)).not.toBeInTheDocument();
      expect(within(grid).getByTestId(`asset-card-${ctx.assets.k1.id}`)).toBeInTheDocument();
    });
    expect(await ctx.bridge.trashedPaths()).toEqual([]);

    // 3) Delete from Inspector footer -> choose "Delete Asset Group & all 2 Assets"
    const trashCard = within(grid).getByTestId(`asset-group-card-${trashGroup.id}`);
    await user.click(within(trashCard).getByRole('button', { name: /inspect trash all group/i }));
    const trashDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    await user.click(within(trashDrawer).getByRole('button', { name: /delete asset group/i }));

    const trashDialog = await screen.findByTestId('delete-asset-group-dialog');
    await user.click(
      within(trashDialog).getByRole('button', { name: /delete asset group & all 2 assets/i })
    );

    await waitFor(() => {
      expect(screen.queryByTestId('delete-asset-group-dialog')).not.toBeInTheDocument();
      expect(screen.queryByTestId('asset-group-inspector-drawer')).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-group-card-${trashGroup.id}`)).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.d1.id}`)).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.d2.id}`)).not.toBeInTheDocument();
    });

    // Both member files were trashed and TrashOnlyTag was pruned
    const trashed = await ctx.bridge.trashedPaths();
    expect(trashed).toHaveLength(2);
    const { tags: remainingTags } = await ctx.bridge.query({ op: 'getVaultSnapshot' });
    expect(remainingTags.map((t) => t.name)).not.toContain('TrashOnlyTag');
  });
});

describe('Asset Groups — Search, Filters & Mixed Bulk Metadata', () => {
  it('matches Asset Group fields and member fields during search, displaying subtle match hints only on member matches in both Grid and List views', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'SearchHintsVault',
      seed: {
        fileAssets: [
          {
            key: 'hatPdf',
            filename: 'hat.pdf',
            title: 'Topper Cutout',
            notesMarkdown: 'Cut on black paper',
          },
        ],
        textAssets: [
          {
            key: 'scarfText',
            title: 'Scarf Instructions',
            notesMarkdown: 'Tie red ribbon around neck',
          },
          {
            key: 'unrelated',
            title: 'Summer Song',
            notesMarkdown: 'Sunny day lyrics',
          },
        ],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.hatPdf.id, ctx.assets.scarfText.id],
        tagNames: ['WinterArt'],
      },
    });
    await ctx.bridge.mutate({
      op: 'updateAssetGroup',
      input: {
        id: group.id,
        notesMarkdown: 'Bring glue sticks to table',
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const searchInput = await screen.findByRole('searchbox', { name: /search assets/i });

    // 1. Search by group title -> group shown, no "Matches:" hint
    await user.type(searchInput, 'Snowman');
    await waitFor(() => {
      expect(screen.queryByTestId(`asset-card-${ctx.assets.unrelated.id}`)).not.toBeInTheDocument();
    });
    const cardByTitle = screen.getByTestId(`asset-group-card-${group.id}`);
    expect(within(cardByTitle).queryByText(/^Matches:/i)).not.toBeInTheDocument();

    // 2. Search by group notes -> group shown, no "Matches:" hint
    await user.clear(searchInput);
    await user.type(searchInput, 'glue sticks');
    const cardByNotes = await screen.findByTestId(`asset-group-card-${group.id}`);
    expect(within(cardByNotes).queryByText(/^Matches:/i)).not.toBeInTheDocument();

    // 3. Search by group Tag -> group shown, no "Matches:" hint
    await user.clear(searchInput);
    await user.type(searchInput, 'WinterArt');
    const cardByTag = await screen.findByTestId(`asset-group-card-${group.id}`);
    expect(within(cardByTag).queryByText(/^Matches:/i)).not.toBeInTheDocument();

    // 4. Search by member filename ("hat.pdf") -> shows "Matches: hat.pdf" in Grid AND List views
    await user.clear(searchInput);
    await user.type(searchInput, 'hat.pdf');
    const cardByMemberFile = await screen.findByTestId(`asset-group-card-${group.id}`);
    expect(await within(cardByMemberFile).findByText('Matches: hat.pdf')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /list view/i }));
    const rowByMemberFile = await screen.findByTestId(`asset-group-row-${group.id}`);
    expect(within(rowByMemberFile).getByText('Matches: hat.pdf')).toBeInTheDocument();

    // 5. Search by member notes ("red ribbon") -> shows "Matches: Scarf Instructions"
    await user.clear(searchInput);
    await user.type(searchInput, 'red ribbon');
    const rowByMemberNotes = await screen.findByTestId(`asset-group-row-${group.id}`);
    expect(
      await within(rowByMemberNotes).findByText('Matches: Scarf Instructions')
    ).toBeInTheDocument();
  });

  it('filters by Groups pill, specific kinds including matching groups, scoped multi-Tag AND matching, and Unused status across groups and members', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'FilterCombosVault',
      seed: {
        themes: [
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
          { key: 'spring', name: 'Spring', icon: 'flower', color: 'emerald' },
        ],
        lessons: [{ key: 'winterLesson', title: 'Winter Circle', themeKeys: ['winter'] }],
        fileAssets: [
          {
            key: 'standalonePdf',
            filename: 'standalone.pdf',
            title: 'Standalone Worksheet',
            themeKeys: ['winter'],
            tagNames: ['Craft', 'Preschool'],
          },
          {
            key: 'standaloneImg',
            filename: 'standalone.png',
            title: 'Standalone Photo',
            themeKeys: ['winter'],
            tagNames: ['Visual'],
          },
          {
            key: 'craftPdf',
            filename: 'body.pdf',
            title: 'Body Template',
            themeKeys: ['winter'],
            tagNames: ['Craft'],
          },
          {
            key: 'craftImg',
            filename: 'finished.png',
            title: 'Finished Craft',
            themeKeys: ['winter'],
            tagNames: ['Preschool'],
          },
        ],
        textAssets: [
          {
            key: 'linkedMember',
            title: 'Used Member Note',
            themeKeys: ['winter'],
            lessonKey: 'winterLesson',
          },
          {
            key: 'springNote',
            title: 'Spring Song',
            themeKeys: ['spring'],
            tagNames: ['SpringOnly'],
          },
        ],
      },
    });

    const craftGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.craftPdf.id, ctx.assets.craftImg.id],
        tagNames: ['GroupExclusive'],
      },
    });

    // Group containing a member already linked to a Lesson -> must be excluded by Unused filter
    const usedMemberGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Used Member Pack',
        assetIds: [ctx.assets.linkedMember.id],
      },
    });

    await user.click(await screen.findByRole('button', { name: /^winter/i }));
    await user.click(screen.getByRole('tab', { name: /^assets$/i }));

    const filterBar = await screen.findByTestId('asset-filter-bar');
    const kindTrigger = within(filterBar).getByRole('button', { name: /asset kind/i });
    await user.click(kindTrigger);
    const kindMenu = within(filterBar).getByRole('menu', { name: /asset kind/i });
    const kindButtons = within(kindMenu).getAllByRole('menuitemradio');
    expect(kindButtons.map((b) => b.textContent?.trim())).toEqual([
      'All',
      'Groups',
      'PDF',
      'Office',
      'Image',
      'Audio',
      'Text',
      'Other',
    ]);

    // 1. Groups option -> shows ONLY Asset Groups (craftGroup & usedMemberGroup), hides standalone Assets
    await user.click(within(kindMenu).getByRole('menuitemradio', { name: /^Groups$/i }));
    expect(kindTrigger).toHaveTextContent('Groups');
    await waitFor(() => {
      expect(screen.getByTestId(`asset-group-card-${craftGroup.id}`)).toBeInTheDocument();
      expect(screen.getByTestId(`asset-group-card-${usedMemberGroup.id}`)).toBeInTheDocument();
      expect(
        screen.queryByTestId(`asset-card-${ctx.assets.standalonePdf.id}`)
      ).not.toBeInTheDocument();
      expect(
        screen.queryByTestId(`asset-card-${ctx.assets.standaloneImg.id}`)
      ).not.toBeInTheDocument();
    });

    // 2. PDF option -> shows standalonePdf AND craftGroup (contains PDF member), hides standaloneImg & usedMemberGroup
    await user.click(kindTrigger);
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^PDF$/i }
      )
    );
    expect(kindTrigger).toHaveTextContent('PDF');
    await waitFor(() => {
      expect(screen.getByTestId(`asset-card-${ctx.assets.standalonePdf.id}`)).toBeInTheDocument();
      expect(screen.getByTestId(`asset-group-card-${craftGroup.id}`)).toBeInTheDocument();
      expect(
        screen.queryByTestId(`asset-card-${ctx.assets.standaloneImg.id}`)
      ).not.toBeInTheDocument();
      expect(
        screen.queryByTestId(`asset-group-card-${usedMemberGroup.id}`)
      ).not.toBeInTheDocument();
    });

    // 3. Image option -> shows standaloneImg AND craftGroup (contains Image member)
    await user.click(kindTrigger);
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^Image$/i }
      )
    );
    await waitFor(() => {
      expect(screen.getByTestId(`asset-card-${ctx.assets.standaloneImg.id}`)).toBeInTheDocument();
      expect(screen.getByTestId(`asset-group-card-${craftGroup.id}`)).toBeInTheDocument();
      expect(
        screen.queryByTestId(`asset-card-${ctx.assets.standalonePdf.id}`)
      ).not.toBeInTheDocument();
    });

    // Clear filters -> verify scoped Tags popover includes group-only tag in Winter and excludes SpringOnly
    await user.click(within(filterBar).getByRole('button', { name: /clear filters/i }));
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    const tagMenu = await within(filterBar).findByRole('menu', { name: /asset tags/i });
    expect(within(tagMenu).getByRole('menuitemcheckbox', { name: /Craft/i })).toBeInTheDocument();
    expect(within(tagMenu).getByRole('menuitemcheckbox', { name: /Preschool/i })).toBeInTheDocument();
    expect(
      within(tagMenu).getByRole('menuitemcheckbox', { name: /GroupExclusive/i })
    ).toBeInTheDocument();
    expect(
      within(tagMenu).queryByRole('menuitemcheckbox', { name: /SpringOnly/i })
    ).not.toBeInTheDocument();

    // 4. Multi-Tag AND matching (popover stays open): Craft + Preschool -> standalonePdf + craftGroup
    await user.click(within(tagMenu).getByRole('menuitemcheckbox', { name: /Craft/i }));
    await user.click(within(tagMenu).getByRole('menuitemcheckbox', { name: /Preschool/i }));
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.getByTestId(`asset-card-${ctx.assets.standalonePdf.id}`)).toBeInTheDocument();
      expect(screen.getByTestId(`asset-group-card-${craftGroup.id}`)).toBeInTheDocument();
      expect(
        screen.queryByTestId(`asset-card-${ctx.assets.standaloneImg.id}`)
      ).not.toBeInTheDocument();
      expect(
        screen.queryByTestId(`asset-group-card-${usedMemberGroup.id}`)
      ).not.toBeInTheDocument();
    });

    // 5. Unused filter: clear tags, toggle Unused -> usedMemberGroup excluded because its member is linked to winterLesson
    await user.click(within(filterBar).getByRole('button', { name: /clear filters/i }));
    await user.click(within(filterBar).getByRole('button', { name: /^Unused$/i }));
    await waitFor(() => {
      expect(screen.getByTestId(`asset-group-card-${craftGroup.id}`)).toBeInTheDocument();
      expect(screen.getByTestId(`asset-card-${ctx.assets.standalonePdf.id}`)).toBeInTheDocument();
      expect(
        screen.queryByTestId(`asset-group-card-${usedMemberGroup.id}`)
      ).not.toBeInTheDocument();
    });
  });

  it('persists mixed multi-select of Assets and Asset Groups across filter changes, hides Group when a group is selected, and applies Add Tags / Themes atomically', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'MixedBulkMetaAppVault',
      seed: {
        themes: [
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
          { key: 'holiday', name: 'Holiday', icon: 'sparkles', color: 'rose' },
        ],
        textAssets: [
          { key: 'standaloneA', title: 'Snow Song', themeKeys: ['winter'] },
          { key: 'standaloneB', title: 'Ice Game', themeKeys: ['winter'] },
          { key: 'member1', title: 'Hat Template', themeKeys: ['winter'] },
        ],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.member1.id],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const filterBar = await screen.findByTestId('asset-filter-bar');
    const kindTrigger = within(filterBar).getByRole('button', { name: /asset kind/i });

    // Select 2 standalone Assets -> Group button is visible
    await user.click(await screen.findByRole('checkbox', { name: /select snow song/i }));
    await user.click(screen.getByRole('checkbox', { name: /select ice game/i }));

    const selectionBar = await screen.findByTestId('asset-selection-bar');
    expect(within(selectionBar).getByText(/2 Assets selected/i)).toBeInTheDocument();
    expect(within(selectionBar).getByRole('button', { name: /^Group$/i })).toBeInTheDocument();

    // Switch filter to Groups -> standalone Assets hidden, selection persists, select Snowman Craft
    await user.click(kindTrigger);
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^Groups$/i }
      )
    );
    const groupCheckbox = await screen.findByRole('checkbox', { name: /select snowman craft/i });
    await user.click(groupCheckbox);
    expect(groupCheckbox).toBeChecked();

    // Combined count is 3 items selected, and Group button is now hidden (flat 1-level rule)
    expect(within(selectionBar).getByText(/3 items selected/i)).toBeInTheDocument();
    expect(within(selectionBar).queryByRole('button', { name: /^Group$/i })).not.toBeInTheDocument();

    // Clear filters -> all 3 checkboxes remain checked
    await user.click(within(filterBar).getByRole('button', { name: /clear filters/i }));
    await waitFor(() => {
      expect(screen.getByRole('checkbox', { name: /select snow song/i })).toBeChecked();
      expect(screen.getByRole('checkbox', { name: /select ice game/i })).toBeChecked();
      expect(screen.getByRole('checkbox', { name: /select snowman craft/i })).toBeChecked();
    });

    // Apply Tags & Themes atomically to both standalone Assets and the Asset Group
    const mutateSpy = vi.spyOn(ctx.vault, 'mutate');
    await user.click(within(selectionBar).getByRole('button', { name: /tags & themes/i }));
    const bulkModal = await screen.findByRole('dialog', { name: /add tags & themes/i });
    await user.type(within(bulkModal).getByLabelText(/add tags/i), 'Featured{Enter}');
    await user.click(within(bulkModal).getByRole('button', { name: /^Holiday$/i }));
    await user.click(within(bulkModal).getByRole('button', { name: /apply to 3 items/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /add tags & themes/i })).not.toBeInTheDocument();
    });

    expect(mutateSpy).toHaveBeenCalledTimes(1);
    expect(mutateSpy).toHaveBeenCalledWith({
      op: 'bulkUpdateAssetMetadata',
      input: {
        assetIds: [ctx.assets.standaloneA.id, ctx.assets.standaloneB.id],
        assetGroupIds: [group.id],
        tagNames: ['Featured'],
        themeIds: [ctx.themes.holiday.id],
      },
    });

    // Both standalone Asset cards and the Asset Group card display the new Tag and Theme
    const songCard = screen.getByTestId(`asset-card-${ctx.assets.standaloneA.id}`);
    expect(within(songCard).getByText('Featured')).toBeInTheDocument();
    expect(within(songCard).getByText('Holiday')).toBeInTheDocument();

    const groupCard = screen.getByTestId(`asset-group-card-${group.id}`);
    expect(within(groupCard).getByText('Featured')).toBeInTheDocument();
    expect(within(groupCard).getByText('Holiday')).toBeInTheDocument();
  });
});

describe('Asset Groups — Add, Import, Finder-Drop & Create Text Assets (Ticket 02)', () => {
  it('adds standalone Assets to an existing group via selection bar Add to Group… and Inspector Add Existing Assets… while preserving Lesson links', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'AddExistingVault',
      seed: {
        themes: [
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
          { key: 'art', name: 'Art', icon: 'palette', color: 'rose' },
        ],
        lessons: [{ key: 'older', title: 'Older Winter Lesson', themeKeys: ['winter'] }],
        fileAssets: [
          {
            key: 'base',
            filename: 'base.pdf',
            title: 'Base Template',
            themeKeys: ['winter'],
            tagNames: ['Craft'],
          },
          {
            key: 'hat',
            filename: 'hat.pdf',
            title: 'Hat Cutout',
            themeKeys: ['art'],
            tagNames: ['ExtraTag'],
            lessonKeys: ['older'],
          },
          {
            key: 'scarf',
            filename: 'scarf.png',
            title: 'Scarf Photo',
            themeKeys: ['winter'],
          },
        ],
      },
    });

    const snowmanGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.base.id],
      },
    });
    const reindeerGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Reindeer Craft',
        assetIds: [],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await screen.findByText('Hat Cutout');
    await screen.findByText('Scarf Photo');

    // Selecting 1 standalone Asset enables Add to Asset Group… inside Add to… menu (while Group requires 2+)
    await user.click(screen.getByRole('checkbox', { name: /select hat cutout/i }));
    const selectionBar = await screen.findByTestId('asset-selection-bar');
    expect(within(selectionBar).queryByRole('button', { name: /^group$/i })).not.toBeInTheDocument();
    await user.click(within(selectionBar).getByRole('button', { name: /add to…/i }));
    expect(screen.getByRole('menuitem', { name: /add to asset group/i })).toBeInTheDocument();
    await user.keyboard('{Escape}');

    // Selecting an Asset Group hides Add to Asset Group… inside Add to… menu
    await user.click(screen.getByRole('checkbox', { name: /select reindeer craft/i }));
    await user.click(within(selectionBar).getByRole('button', { name: /add to…/i }));
    expect(screen.queryByRole('menuitem', { name: /add to asset group/i })).not.toBeInTheDocument();
    await user.keyboard('{Escape}');

    // Unselect the group so only Hat Cutout is selected, then open Add to Asset Group…
    await user.click(screen.getByRole('checkbox', { name: /select reindeer craft/i }));
    await user.click(within(selectionBar).getByRole('button', { name: /add to…/i }));
    await user.click(screen.getByRole('menuitem', { name: /add to asset group/i }));

    // Searchable picker of existing Asset Groups opens
    const pickerDialog = await screen.findByRole('dialog', { name: /add to group/i });
    const searchInput = within(pickerDialog).getByRole('searchbox', { name: /search asset groups/i });
    await user.type(searchInput, 'Snowman');
    expect(within(pickerDialog).queryByText('Reindeer Craft')).not.toBeInTheDocument();
    await user.click(within(pickerDialog).getByRole('button', { name: /snowman craft/i }));

    // Hat Cutout disappears from top-level Grid and Snowman Craft updates to 2 items
    await waitFor(() => {
      expect(screen.queryByTestId(`asset-card-${ctx.assets.hat.id}`)).not.toBeInTheDocument();
    });
    const groupCard = await screen.findByTestId(`asset-group-card-${snowmanGroup.id}`);
    expect(within(groupCard).getByText(/group · 2/i)).toBeInTheDocument();

    // Verify pre-existing Lesson link is untouched
    const { activeLesson: olderLesson } = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { activeLessonId: ctx.lessons.older.id },
    });
    expect(olderLesson?.assets.map((a) => a.id)).toEqual([ctx.assets.hat.id]);

    // Open Snowman Craft Inspector and add Scarf Photo via Add Existing Assets…
    await user.click(within(groupCard).getByRole('button', { name: /inspect snowman craft/i }));
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');

    await user.click(within(groupDrawer).getByRole('button', { name: /add existing assets/i }));
    const existingPicker = await screen.findByRole('dialog', { name: /add existing assets/i });

    const assetSearch = within(existingPicker).getByRole('searchbox', { name: /search assets/i });
    await user.type(assetSearch, 'Scarf');
    await user.click(await within(existingPicker).findByRole('checkbox', { name: /select scarf photo/i }));
    await user.click(within(existingPicker).getByRole('button', { name: /add 1 asset/i }));

    // Scarf Photo is appended to the end of Snowman Craft's member list
    await waitFor(() => {
      const membersList = within(groupDrawer).getByTestId('group-inspector-members');
      const inspectLabels = within(membersList)
        .getAllByRole('button', { name: /^inspect /i })
        .map((btn) => btn.getAttribute('aria-label'));
      expect(inspectLabels).toEqual([
        'Inspect Base Template',
        'Inspect Hat Cutout',
        'Inspect Scarf Photo',
      ]);
    });
    expect(reindeerGroup.id).toBeTruthy();
  });

  it('imports files via Inspector Add Files split button (Copy + opt-in trash & ⌘ Move) and creates Text Assets inside the group', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'InspectorImportVault',
    });

    const copyFile = await ctx.createFixtureFile('cutout.pdf', { content: '%PDF-1.4 cutout' });
    const moveFile = await ctx.createFixtureFile('example.png', { content: 'png-bytes' });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: { title: 'Snowman Craft' },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const groupCard = await screen.findByTestId(`asset-group-card-${group.id}`);
    await user.click(within(groupCard).getByRole('button', { name: /inspect snowman craft/i }));

    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');

    // 1. Add Files in default Copy mode -> imports into group & shows opt-in trash toast
    ctx.shell.queueFileResponse([copyFile]);
    await user.click(within(groupDrawer).getByRole('button', { name: /^add files$/i }));

    await waitFor(() => {
      const members = within(groupDrawer).getByTestId('group-inspector-members');
      expect(within(members).getByText('cutout.pdf')).toBeInTheDocument();
    });

    const trashBtn = await screen.findByRole('button', { name: /move originals to trash/i });
    await user.click(trashBtn);
    await waitFor(async () => {
      expect((await ctx.trashedPaths()).length).toBe(1);
    });

    // 2. Add Files via split menu in Move mode (drawer split menu omits New Text Asset / New Group) -> imports & immediately trashes original
    ctx.shell.queueFileResponse([moveFile]);
    await user.click(within(groupDrawer).getByRole('button', { name: /more file import options/i }));
    expect(
      within(groupDrawer).queryByRole('menuitem', { name: /new text asset/i })
    ).not.toBeInTheDocument();
    expect(
      within(groupDrawer).queryByRole('menuitem', { name: /new group/i })
    ).not.toBeInTheDocument();
    await user.click(
      within(groupDrawer).getByRole('menuitem', { name: /move files into vault/i })
    );

    await waitFor(() => {
      const members = within(groupDrawer).getByTestId('group-inspector-members');
      expect(within(members).getByText('example.png')).toBeInTheDocument();
    });
    expect(await screen.findByTestId('import-move-toast')).toBeInTheDocument();
    expect((await ctx.trashedPaths()).length).toBe(2);

    const afterMoveSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetGroupId: group.id },
    });
    const updatedGroup = afterMoveSnap.inspectedAssetGroup!;
    expect(updatedGroup.assets.map((a) => a.filename)).toEqual(['cutout.pdf', 'example.png']);
    for (const member of updatedGroup.assets) {
      expect(member.relativePath).toBe(`assets/${member.id}/${member.filename}`);
    }
    expect(afterMoveSnap.assets).toEqual([]);

    // 3. New Text Asset -> Cancel leaves no placeholder record
    await user.click(within(groupDrawer).getByRole('button', { name: /new text asset/i }));
    const textDialog = await screen.findByRole('dialog', { name: /new text asset/i });
    expect(within(textDialog).getByText(/snowman craft/i)).toBeInTheDocument();
    await user.click(within(textDialog).getByRole('button', { name: /cancel/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /new text asset/i })).not.toBeInTheDocument();
    });
    expect(
      (
        await ctx.vault.query({
          op: 'getVaultSnapshot',
          input: { inspectedAssetGroupId: group.id },
        })
      ).inspectedAssetGroup?.assets.length
    ).toBe(2);

    // 4. New Text Asset -> Submit creates text-only Asset directly inside the group
    await user.click(within(groupDrawer).getByRole('button', { name: /new text asset/i }));
    const textDialog2 = await screen.findByRole('dialog', { name: /new text asset/i });
    await user.type(within(textDialog2).getByLabelText(/asset title/i), 'Cardstock Prep');
    await user.type(
      within(textDialog2).getByLabelText(/notes & instructions/i),
      'Cut 20 circles before class.'
    );
    await user.click(within(textDialog2).getByRole('button', { name: /create text asset/i }));

    await waitFor(() => {
      const members = within(groupDrawer).getByTestId('group-inspector-members');
      expect(within(members).getByText('Cardstock Prep')).toBeInTheDocument();
    });
    expect((await ctx.vault.query({ op: 'getVaultSnapshot' })).assets).toEqual([]);
  });

  it('routes Finder file drops into the open Asset Group Inspector with live Copy/⌘ Move overlay while pausing background canvas drops', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'FinderDropGroupVault',
    });

    const droppedFile = await ctx.createFixtureFile('snowflake.pdf', {
      content: '%PDF-1.4 snowflake',
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: { title: 'Winter Window Craft' },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const groupCard = await screen.findByTestId(`asset-group-card-${group.id}`);
    await user.click(within(groupCard).getByRole('button', { name: /inspect winter window craft/i }));
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');

    // Drag-enter from Finder -> exactly ONE overlay targeting the open Asset Group by title in Copy mode
    ctx.shell.setCommandKeyPressed(false);
    ctx.shell.emitFileDrop({ type: 'enter', paths: [droppedFile] });

    const overlays = await screen.findAllByTestId('file-drop-overlay');
    expect(overlays).toHaveLength(1);
    expect(overlays[0]).toHaveAttribute('data-mode', 'copy');
    expect(overlays[0]).toHaveTextContent(/winter window craft/i);

    // Holding ⌘ flips overlay live to Move mode
    ctx.shell.setCommandKeyPressed(true);
    await waitFor(() => {
      expect(screen.getByTestId('file-drop-overlay')).toHaveAttribute('data-mode', 'move');
    });

    // Drop with ⌘ held -> imports directly into the open Asset Group (and trashes original)
    ctx.shell.emitFileDrop({ type: 'drop', paths: [droppedFile] });

    await waitFor(() => {
      const members = within(groupDrawer).getByTestId('group-inspector-members');
      expect(within(members).getByText('snowflake.pdf')).toBeInTheDocument();
    });

    const afterDropSnap = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetGroupId: group.id },
    });
    expect(afterDropSnap.assets).toEqual([]);
    expect(afterDropSnap.inspectedAssetGroup?.assets).toHaveLength(1);
    expect((await ctx.trashedPaths()).length).toBe(1);
  });

  it('hides Groups kind pill and Unused toggle, excludes Asset Groups and Group-only Tags, and clears all filters in the Asset Group member picker', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'GroupMemberPickerVault',
      seed: {
        themes: [{ key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' }],
        fileAssets: [
          {
            key: 'base',
            filename: 'base.pdf',
            title: 'Base Template',
            themeKeys: ['winter'],
            tagNames: ['MemberOnly'],
          },
          {
            key: 'scarf',
            filename: 'scarf.png',
            title: 'Scarf Photo',
            themeKeys: ['winter'],
            tagNames: ['StandaloneOnly'],
          },
        ],
      },
    });

    const targetGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Target Craft Group',
        assetIds: [ctx.assets.base.id],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['GroupOnlyTag'],
      },
    });
    const otherGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Other Craft Group',
        assetIds: [],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['OtherGroupTag'],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const groupCard = await screen.findByTestId(`asset-group-card-${targetGroup.id}`);
    await user.click(within(groupCard).getByRole('button', { name: /inspect target craft group/i }));
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');

    await user.click(within(groupDrawer).getByRole('button', { name: /add existing assets/i }));
    const dialog = await screen.findByRole('dialog', { name: /add existing assets/i });

    // Standalone Scarf Photo is listed; Asset Groups are excluded
    await within(dialog).findByTestId(`link-asset-row-${ctx.assets.scarf.id}`);
    expect(
      within(dialog).queryByTestId(`link-asset-group-row-${targetGroup.id}`)
    ).not.toBeInTheDocument();
    expect(
      within(dialog).queryByTestId(`link-asset-group-row-${otherGroup.id}`)
    ).not.toBeInTheDocument();

    // Shared AssetFilterBar hides Groups kind option and hides Unused toggle
    const filterBar = within(dialog).getByTestId('asset-filter-bar');
    const kindTrigger = within(filterBar).getByRole('button', { name: /asset kind/i });
    await user.click(kindTrigger);
    const kindMenu = within(filterBar).getByRole('menu', { name: /asset kind/i });
    expect(
      within(kindMenu).queryByRole('menuitemradio', { name: /^Groups$/i })
    ).not.toBeInTheDocument();
    expect(within(kindMenu).getByRole('menuitemradio', { name: /^Image$/i })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(within(filterBar).queryByRole('button', { name: /unused/i })).not.toBeInTheDocument();

    // Scoped Tags popover includes StandaloneOnly and excludes Asset Group-only Tags
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    const tagMenu = within(filterBar).getByRole('menu', { name: /asset tags/i });
    expect(
      within(tagMenu).getByRole('menuitemcheckbox', { name: /standaloneonly/i })
    ).toBeInTheDocument();
    expect(
      within(tagMenu).queryByRole('menuitemcheckbox', { name: /grouponlytag/i })
    ).not.toBeInTheDocument();
    expect(
      within(tagMenu).queryByRole('menuitemcheckbox', { name: /othergrouptag/i })
    ).not.toBeInTheDocument();
    await user.keyboard('{Escape}');

    // Combine search text + kind + Tag filters, then click Clear filters to reset all three
    const modalSearch = within(dialog).getByRole('searchbox', { name: /search assets/i });
    await user.type(modalSearch, 'Scarf');
    await user.click(kindTrigger);
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^Image$/i }
      )
    );
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /standaloneonly/i }
      )
    );
    await user.keyboard('{Escape}');

    const clearBtn = await within(filterBar).findByRole('button', { name: /clear filters/i });
    await user.click(clearBtn);

    await waitFor(() => {
      expect(modalSearch).toHaveValue('');
      expect(kindTrigger).toHaveTextContent('Type');
      expect(
        within(filterBar).queryByRole('button', { name: /remove tag filter standaloneonly/i })
      ).not.toBeInTheDocument();
      expect(within(filterBar).queryByRole('button', { name: /clear filters/i })).not.toBeInTheDocument();
    });
  });
});
