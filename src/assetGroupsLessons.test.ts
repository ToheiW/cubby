import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderLibraryApp as renderApp } from './test/testVaultHarness';

describe('Asset Groups — Lessons Integration, Covers & Lesson Search (Ticket 06)', () => {
  it('creates a Lesson and adds to an existing Lesson from mixed Asset + Asset Group selections, supports Used in Lessons jump, and searches Lessons by group & member fields', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'MixedSelectionVault',
      seed: {
        themes: [
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
          { key: 'art', name: 'Art', icon: 'palette', color: 'rose' },
        ],
        lessons: [
          {
            key: 'existing',
            title: 'Existing Circle Time',
            themeKeys: ['winter'],
          },
        ],
        fileAssets: [
          {
            key: 'hat',
            filename: 'carrot_hat.pdf',
            title: 'Hat Template',
            notesMarkdown: 'Print on orange cardstock.',
            themeKeys: ['winter', 'art'],
            tagNames: ['Craft'],
          },
          {
            key: 'photo',
            filename: 'example_craft.png',
            title: 'Example Photo',
            themeKeys: ['winter'],
            tagNames: ['Printable'],
          },
        ],
        textAssets: [
          {
            key: 'song',
            title: 'Frosty Song',
            notesMarkdown: 'Sing twice.',
            themeKeys: ['winter'],
            tagNames: ['Songs'],
          },
        ],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft Pack',
        assetIds: [ctx.assets.hat.id, ctx.assets.photo.id],
      },
    });
    await ctx.bridge.mutate({
      op: 'updateAssetGroup',
      input: {
        id: group.id,
        notesMarkdown: 'Pre-cut cotton balls before class.',
      },
    });

    // Switch to Assets tab and select both the Asset Group and standalone Frosty Song
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await screen.findByText('Snowman Craft Pack');

    await user.click(screen.getByRole('checkbox', { name: /select snowman craft pack/i }));
    await user.click(screen.getByRole('checkbox', { name: /select frosty song/i }));

    // Selection bar should NOT show Group button when a group is selected, but shows Create Lesson
    const bar = await screen.findByTestId('asset-selection-bar');
    expect(within(bar).queryByRole('button', { name: /^group$/i })).not.toBeInTheDocument();

    await user.click(within(bar).getByRole('button', { name: /create lesson/i }));

    // Opens the newly created Lesson with both linked group and standalone asset, shared Winter Theme, and union of Tags
    const titleInput = await screen.findByLabelText(/lesson title/i);
    expect(titleInput).toHaveValue('Untitled Lesson');
    expect(screen.getByTestId(`lesson-asset-group-${group.id}`)).toBeInTheDocument();
    expect(screen.getByTestId(`asset-tile-${ctx.assets.song.id}`)).toBeInTheDocument();
    expect(screen.getByText('Craft')).toBeInTheDocument();
    expect(screen.getByText('Printable')).toBeInTheDocument();
    expect(screen.getByText('Songs')).toBeInTheDocument();

    // Go back to library -> Assets tab and use Add to… -> Add to Existing Lesson… with ONLY the Asset Group selected
    await user.click(screen.getByRole('button', { name: /back to/i }));
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByRole('checkbox', { name: /select snowman craft pack/i }));
    const bar2 = await screen.findByTestId('asset-selection-bar');
    await user.click(within(bar2).getByRole('button', { name: /add to…/i }));
    await user.click(await screen.findByRole('menuitem', { name: /add to existing lesson/i }));

    const addDialog = await screen.findByRole('dialog', { name: /add to existing lesson/i });
    await user.click(within(addDialog).getByRole('button', { name: /existing circle time/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /add to existing lesson/i })).not.toBeInTheDocument();
    });

    // Inspect the Asset Group -> Used in Lessons lists both Lessons and clicking jumps straight to Existing Circle Time
    await user.click(screen.getByRole('button', { name: /inspect snowman craft pack/i }));
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    await waitFor(() => {
      expect(within(groupDrawer).getByRole('button', { name: /existing circle time/i })).toBeInTheDocument();
      expect(within(groupDrawer).getByRole('button', { name: /untitled lesson/i })).toBeInTheDocument();
    });

    await user.click(within(groupDrawer).getByRole('button', { name: /existing circle time/i }));
    expect(await screen.findByLabelText(/lesson title/i)).toHaveValue('Existing Circle Time');
    expect(screen.getByTestId(`lesson-asset-group-${group.id}`)).toBeInTheDocument();

    // Search in Lessons tab matches linked Asset Group title, group notes, and member filename/notes
    await user.click(screen.getByRole('button', { name: /back to/i }));
    const searchInput = await screen.findByRole('searchbox');

    await user.clear(searchInput);
    await user.type(searchInput, 'cotton balls');
    await waitFor(() => {
      expect(screen.getByText('Existing Circle Time')).toBeInTheDocument();
      expect(screen.getByText('Untitled Lesson')).toBeInTheDocument();
    });

    await user.clear(searchInput);
    await user.type(searchInput, 'carrot_hat.pdf');
    await waitFor(() => {
      expect(screen.getByText('Existing Circle Time')).toBeInTheDocument();
    });
  });

  it('links Asset Groups via Link Existing Asset modal with member search & deduplication, renders collapsed group with inline member actions, live-syncs edits, and unlinks cleanly with cover fallback', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'LessonGroupDetailVault',
      seed: {
        themes: [{ key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' }],
        lessons: [
          {
            key: 'craftLesson',
            title: 'Winter Craft Day',
            themeKeys: ['winter'],
          },
          {
            key: 'otherLesson',
            title: 'Backup Craft Day',
            themeKeys: ['winter'],
          },
        ],
        fileAssets: [
          {
            key: 'hat',
            filename: 'hat_pattern.pdf',
            title: 'Hat Pattern',
            themeKeys: ['winter'],
          },
          {
            key: 'photo',
            filename: 'snowman_example.png',
            title: 'Snowman Photo',
            themeKeys: ['winter'],
          },
          {
            key: 'banner',
            filename: 'winter_banner.png',
            title: 'Winter Banner',
            themeKeys: ['winter'],
          },
        ],
      },
    });

    // Link hat individually + banner to Winter Craft Day, and explicitly set hat as cover BEFORE grouping
    await ctx.bridge.mutate({
      op: 'linkAssetsToLesson',
      lessonId: ctx.lessons.craftLesson.id,
      assetIds: [ctx.assets.hat.id, ctx.assets.banner.id],
    });
    await ctx.bridge.mutate({
      op: 'setLessonCoverAsset',
      lessonId: ctx.lessons.craftLesson.id,
      assetId: ctx.assets.hat.id,
    });

    // Now group hat + photo into Snowman Craft, and also link group to Backup Craft Day
    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.hat.id, ctx.assets.photo.id],
      },
    });
    await ctx.bridge.mutate({
      op: 'linkAssetGroupsToLesson',
      lessonId: ctx.lessons.otherLesson.id,
      groupIds: [group.id],
    });

    // Open Winter Craft Day
    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Winter Craft Day'));
    await screen.findByLabelText(/lesson title/i);

    // Open Link Existing Asset… modal
    await user.click(screen.getByRole('button', { name: /link existing asset/i }));
    const linkDialog = await screen.findByRole('dialog', { name: /link existing assets/i });

    // Modal lists Snowman Craft group (and keeps grouped members tucked inside, not as top-level rows)
    const groupOptionRow = await within(linkDialog).findByTestId(`link-asset-group-row-${group.id}`);
    expect(within(groupOptionRow).getByText('Snowman Craft')).toBeInTheDocument();
    expect(within(linkDialog).queryByTestId(`link-asset-row-${ctx.assets.hat.id}`)).not.toBeInTheDocument();
    expect(within(linkDialog).queryByTestId(`link-asset-row-${ctx.assets.photo.id}`)).not.toBeInTheDocument();

    // Searching by member filename finds the group with a match hint
    const modalSearch = within(linkDialog).getByRole('searchbox', { name: /search assets/i });
    await user.type(modalSearch, 'hat_pattern.pdf');
    await waitFor(() => {
      const matchedRow = within(linkDialog).getByTestId(`link-asset-group-row-${group.id}`);
      expect(within(matchedRow).getByText(/matches: hat_pattern\.pdf/i)).toBeInTheDocument();
    });

    // Select and link the Asset Group
    await user.click(within(linkDialog).getByRole('checkbox', { name: /select snowman craft/i }));
    await user.click(within(linkDialog).getByRole('button', { name: /link 1/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /link existing assets/i })).not.toBeInTheDocument();
    });

    // Redundant individual Hat Pattern tile is gone, Banner remains, and Snowman Craft group is linked collapsed by default
    expect(screen.queryByTestId(`asset-tile-${ctx.assets.hat.id}`)).not.toBeInTheDocument();
    expect(screen.getByTestId(`asset-tile-${ctx.assets.banner.id}`)).toBeInTheDocument();

    const groupCard = screen.getByTestId(`lesson-asset-group-${group.id}`);
    expect(within(groupCard).getByText('Snowman Craft')).toBeInTheDocument();
    expect(within(groupCard).getByText(/2 assets/i)).toBeInTheDocument();
    const expandBtn = within(groupCard).getByRole('button', { name: /expand snowman craft/i });
    expect(expandBtn).toHaveAttribute('aria-expanded', 'false');
    expect(within(groupCard).queryByTestId(`lesson-asset-group-members-${group.id}`)).not.toBeInTheDocument();

    // Re-opening Link Existing Asset… marks Snowman Craft as Already linked
    await user.click(screen.getByRole('button', { name: /link existing asset/i }));
    const linkDialog2 = await screen.findByRole('dialog', { name: /link existing assets/i });
    const alreadyLinkedRow = await within(linkDialog2).findByTestId(`link-asset-group-row-${group.id}`);
    expect(within(alreadyLinkedRow).getByText(/already linked/i)).toBeInTheDocument();
    expect(
      within(alreadyLinkedRow).getByRole('checkbox', { name: /snowman craft \(already linked\)/i })
    ).toBeDisabled();
    await user.click(within(linkDialog2).getByRole('button', { name: /^cancel$/i }));

    // Expand the linked Asset Group inline
    await user.click(expandBtn);
    const membersList = within(groupCard).getByTestId(`lesson-asset-group-members-${group.id}`);
    const hatRow = within(membersList).getByTestId(`lesson-group-member-${ctx.assets.hat.id}`);
    const photoRow = within(membersList).getByTestId(`lesson-group-member-${ctx.assets.photo.id}`);

    // Explicit cover on Hat Pattern was preserved across deduplication
    expect(within(hatRow).getByText(/^cover$/i)).toBeInTheDocument();

    // Member actions: Open in Default App & Reveal in Finder
    await user.click(within(photoRow).getByRole('button', { name: /open snowman photo in default app/i }));
    expect(ctx.shell.getOpenedAssetIds()).toEqual([ctx.assets.photo.id]);

    await user.click(within(photoRow).getByRole('button', { name: /reveal snowman photo in finder/i }));
    expect(ctx.shell.getRevealedAssetIds()).toEqual([ctx.assets.photo.id]);

    // Click Set as Cover on Snowman Photo
    await user.click(within(photoRow).getByRole('button', { name: /set snowman photo as cover/i }));
    await waitFor(() => {
      expect(within(photoRow).getByText(/^cover$/i)).toBeInTheDocument();
    });

    // Click member to preview in Asset Inspector
    await user.click(within(photoRow).getByRole('button', { name: /preview snowman photo/i }));
    const assetDrawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(assetDrawer).getByLabelText(/asset title/i)).toHaveValue('Snowman Photo');
    expect(within(assetDrawer).getByText(/current cover/i)).toBeInTheDocument();
    await user.click(within(assetDrawer).getByRole('button', { name: /close asset inspector/i }));

    // Live sync: editing the Asset Group via inspector immediately updates the Lesson view
    await user.click(within(groupCard).getByRole('button', { name: /inspect snowman craft/i }));
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    const groupTitleInput = within(groupDrawer).getByLabelText(/asset group title/i);
    await user.clear(groupTitleInput);
    await user.type(groupTitleInput, 'Deluxe Snowman Craft');
    await user.tab();
    await waitFor(
      () => {
        expect(within(groupCard).getByText('Deluxe Snowman Craft')).toBeInTheDocument();
      },
      { timeout: 2500 }
    );
    await user.click(within(groupDrawer).getByRole('button', { name: /close asset group inspector/i }));

    // Unlink whole Asset Group from Winter Craft Day -> group disappears, cover falls back to Winter Banner
    await user.click(within(groupCard).getByRole('button', { name: /unlink deluxe snowman craft from lesson/i }));
    await waitFor(() => {
      expect(screen.queryByTestId(`lesson-asset-group-${group.id}`)).not.toBeInTheDocument();
    });

    const bannerTile = screen.getByTestId(`asset-tile-${ctx.assets.banner.id}`);
    expect(within(bannerTile).getByText(/^cover$/i)).toBeInTheDocument();

    // Backup Craft Day still has the live-synced Deluxe Snowman Craft intact
    await user.click(screen.getByRole('button', { name: /back to/i }));
    await user.click(await screen.findByText('Backup Craft Day'));
    const backupGroupCard = await screen.findByTestId(`lesson-asset-group-${group.id}`);
    expect(within(backupGroupCard).getByText('Deluxe Snowman Craft')).toBeInTheDocument();
  });

  it('counts and warns about Lessons that individually linked a member Asset before grouping', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'MemberLinkedUsageVault',
      seed: {
        lessons: [
          {
            key: 'older',
            title: 'Older Craft Lesson',
          },
        ],
        fileAssets: [
          { key: 'hat', filename: 'hat_template.pdf', title: 'Hat Template' },
          { key: 'photo', filename: 'snowman_photo.png', title: 'Snowman Photo' },
        ],
      },
    });

    // Link hat individually to Older Craft Lesson BEFORE grouping
    await ctx.bridge.mutate({
      op: 'linkAssetsToLesson',
      lessonId: ctx.lessons.older.id,
      assetIds: [ctx.assets.hat.id],
    });

    // Group hat + photo into Snowman Craft
    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft',
        assetIds: [ctx.assets.hat.id, ctx.assets.photo.id],
      },
    });
    expect(group.lessonIds).toEqual([ctx.lessons.older.id]);

    const groupLessons = await ctx.bridge.query({
      op: 'listAssetGroupLessons',
      groupId: group.id,
    });
    expect(groupLessons.map((l) => l.id)).toEqual([ctx.lessons.older.id]);

    // Switch to Assets tab: group card shows 1 Lesson and does NOT falsely show Unused
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');
    const groupCard = await within(grid).findByTestId(`asset-group-card-${group.id}`);
    expect(within(groupCard).getByText(/1 lesson/i)).toBeInTheDocument();
    expect(within(groupCard).queryByText(/^unused$/i)).not.toBeInTheDocument();

    // Opening DeleteAssetGroupDialog warns about Older Craft Lesson
    await user.click(within(groupCard).getByRole('button', { name: /delete snowman craft/i }));
    const deleteDialog = await screen.findByTestId('delete-asset-group-dialog');
    expect(await within(deleteDialog).findByText('Older Craft Lesson')).toBeInTheDocument();
    await user.click(within(deleteDialog).getByRole('button', { name: /^cancel$/i }));

    // Group Inspector Used in Lessons also lists Older Craft Lesson
    await user.click(within(groupCard).getByRole('button', { name: /inspect snowman craft/i }));
    const drawer = await screen.findByTestId('asset-group-inspector-drawer');
    expect(
      await within(drawer).findByRole('button', { name: /older craft lesson/i })
    ).toBeInTheDocument();
  });

  it('filters Lesson picker by Groups kind pill via shared AssetFilterBar, prunes stale Tags in one getAssetPickerItems round-trip on Theme switch, and resets all filters with Clear filters', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'UnifiedLessonPickerVault',
      seed: {
        themes: [
          { key: 'winter', name: 'Winter', icon: 'snowflake', color: 'sky' },
          { key: 'spring', name: 'Spring', icon: 'sun', color: 'emerald' },
        ],
        lessons: [
          {
            key: 'winterLesson',
            title: 'Winter Circle Time',
            themeKeys: ['winter'],
          },
        ],
        fileAssets: [
          {
            key: 'hat',
            filename: 'hat.pdf',
            title: 'Hat Template',
            themeKeys: ['winter'],
            tagNames: ['Craft'],
          },
          {
            key: 'banner',
            filename: 'banner.png',
            title: 'Winter Banner',
            themeKeys: ['winter'],
            tagNames: ['WinterOnly'],
          },
          {
            key: 'flower',
            filename: 'flower.pdf',
            title: 'Spring Flower Sheet',
            themeKeys: ['spring'],
            tagNames: ['SpringOnly'],
          },
        ],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Snowman Craft Pack',
        assetIds: [ctx.assets.hat.id],
        themeIds: [ctx.themes.winter.id],
        tagNames: ['WinterOnly'],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Winter Circle Time'));
    await screen.findByLabelText(/lesson title/i);

    const querySpy = vi.spyOn(ctx.vault, 'query');

    // Open Link Existing Asset… modal
    await user.click(screen.getByRole('button', { name: /link existing asset/i }));
    const dialog = await screen.findByRole('dialog', { name: /link existing assets/i });
    await within(dialog).findByTestId(`link-asset-group-row-${group.id}`);
    expect(within(dialog).getByTestId(`link-asset-row-${ctx.assets.banner.id}`)).toBeInTheDocument();

    // Shared AssetFilterBar is embedded: shows compact Type dropdown with Groups option and hides Unused toggle
    const filterBar = within(dialog).getByTestId('asset-filter-bar');
    const kindTrigger = within(filterBar).getByRole('button', { name: /asset kind/i });
    expect(kindTrigger).toHaveTextContent('Type');
    expect(within(filterBar).queryByRole('button', { name: /unused/i })).not.toBeInTheDocument();

    // Opening Type dropdown and pressing Escape closes only the dropdown, keeping LinkExistingAssetModal open
    await user.click(kindTrigger);
    expect(within(filterBar).getByRole('menu', { name: /asset kind/i })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(within(filterBar).queryByRole('menu', { name: /asset kind/i })).not.toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: /link existing assets/i })).toBeInTheDocument();

    // Selecting Groups from Type dropdown narrows list to Asset Groups only
    await user.click(kindTrigger);
    const kindMenu = within(filterBar).getByRole('menu', { name: /asset kind/i });
    await user.click(within(kindMenu).getByRole('menuitemradio', { name: /^Groups$/i }));
    expect(kindTrigger).toHaveTextContent('Groups');
    await waitFor(() => {
      expect(within(dialog).queryByTestId(`link-asset-row-${ctx.assets.banner.id}`)).not.toBeInTheDocument();
    });
    expect(within(dialog).getByTestId(`link-asset-group-row-${group.id}`)).toBeInTheDocument();

    // Reset kind to All and activate WinterOnly Tag filter via searchable Tags popover
    await user.click(kindTrigger);
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^All$/i }
      )
    );
    expect(kindTrigger).toHaveTextContent('Type');
    await within(dialog).findByTestId(`link-asset-row-${ctx.assets.banner.id}`);

    const tagsTrigger = within(filterBar).getByRole('button', { name: /^tags/i });
    await user.click(tagsTrigger);
    const tagMenu = within(filterBar).getByRole('menu', { name: /asset tags/i });
    const winterTagOption = within(tagMenu).getByRole('menuitemcheckbox', { name: /winteronly/i });
    await user.click(winterTagOption);
    await waitFor(() => {
      expect(winterTagOption).toHaveAttribute('aria-checked', 'true');
    });

    // Escape closes only the Tags popover and leaves LinkExistingAssetModal open
    await user.keyboard('{Escape}');
    expect(within(filterBar).queryByRole('menu', { name: /asset tags/i })).not.toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: /link existing assets/i })).toBeInTheDocument();
    expect(
      within(filterBar).getByRole('button', { name: /remove tag filter winteronly/i })
    ).toBeInTheDocument();

    // Switch Theme scope to Spring: stale WinterOnly tag must prune in EXACTLY 1 getAssetPickerItems round-trip
    querySpy.mockClear();
    const scopeSelect = within(dialog).getByRole('combobox', { name: /theme scope/i });
    await user.selectOptions(scopeSelect, `theme:${ctx.themes.spring.id}`);

    await within(dialog).findByTestId(`link-asset-row-${ctx.assets.flower.id}`);
    expect(
      within(filterBar).queryByRole('button', { name: /remove tag filter winteronly/i })
    ).not.toBeInTheDocument();

    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    const springTagMenu = within(filterBar).getByRole('menu', { name: /asset tags/i });
    expect(
      within(springTagMenu).getByRole('menuitemcheckbox', { name: /springonly/i })
    ).toBeInTheDocument();
    expect(
      within(springTagMenu).queryByRole('menuitemcheckbox', { name: /winteronly/i })
    ).not.toBeInTheDocument();
    await user.keyboard('{Escape}');

    // Wait a tick to ensure no redundant second IPC call fires after syncing effectiveTagIds
    await new Promise((resolve) => setTimeout(resolve, 25));
    const pickerCalls = querySpy.mock.calls.filter(([q]) => q.op === 'getAssetPickerItems');
    expect(pickerCalls).toHaveLength(1);
    expect(querySpy.mock.calls).toHaveLength(1);

    // Combine search text + kind + Tag filters, then click Clear filters to reset all three together
    const modalSearch = within(dialog).getByRole('searchbox', { name: /search assets/i });
    await user.type(modalSearch, 'Flower');
    await user.click(kindTrigger);
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^PDF$/i }
      )
    );
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /springonly/i }
      )
    );
    await user.keyboard('{Escape}');

    const clearBtn = await within(filterBar).findByRole('button', { name: /clear filters/i });
    await user.click(clearBtn);

    await waitFor(() => {
      expect(modalSearch).toHaveValue('');
      expect(kindTrigger).toHaveTextContent('Type');
      expect(
        within(filterBar).queryByRole('button', { name: /remove tag filter springonly/i })
      ).not.toBeInTheDocument();
      expect(within(filterBar).queryByRole('button', { name: /clear filters/i })).not.toBeInTheDocument();
    });

    // Pressing Escape when no filter popover is open closes LinkExistingAssetModal itself
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /link existing assets/i })).not.toBeInTheDocument();
    });
  });
});
