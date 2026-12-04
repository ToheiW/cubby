import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { renderApp } from './test/testVaultHarness';
import App from './App.svelte';

afterEach(() => {
  vi.useRealTimers();
});

async function seedTwoRowTemplate(ctx: Awaited<ReturnType<typeof renderApp>>) {
  return ctx.bridge.mutate({
    op: 'saveScheduleTemplate',
    input: {
      activeWeekdays: [1, 2, 3, 4, 5],
      rows: [
        {
          startTime: '08:30',
          endTime: '09:00',
          defaultLabel: 'Circle Time',
          slots: [],
        },
        {
          startTime: '10:30',
          endTime: '11:15',
          defaultLabel: 'IB',
          slots: [
            {
              weekday: 2,
              labelOverride: 'P.E.',
              noPlanNeeded: true,
            },
          ],
        },
      ],
    },
  });
}

function dragAndDrop(source: Element, target: Element) {
  fireEvent.dragStart(source);
  fireEvent.dragOver(target);
  fireEvent.drop(target);
  fireEvent.dragEnd(source);
}

describe('Timetable — Collapsible Library drawer, Unscheduled Tray & drag-and-drop scheduling', () => {
  it('toggles collapsible Library drawer, filters by type/Theme/Tag/search without altering global sidebar filters, and supports one-click add & inline + in Unscheduled Tray with inspection and cascade cleanup', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'LibraryDrawerTrayVault',
      seed: {
        themes: [
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          {
            key: 'rain',
            title: 'Rainstorm Circle',
            themeKeys: ['weather'],
            tags: ['Songs'],
            props: ['Rainstick', 'Scarf'],
          },
          {
            key: 'drums',
            title: 'Drum Beat Game',
            themeKeys: ['music'],
            tags: ['Games'],
            props: ['Hand Drum'],
          },
        ],
        fileAssets: [
          {
            key: 'hello',
            filename: 'hello-song.mp3',
            title: 'Hello Song',
            themeKeys: ['music'],
            tagNames: ['Songs'],
          },
          {
            key: 'craft1',
            filename: 'cloud-1.pdf',
            title: 'Cloud Step 1',
          },
        ],
        textAssets: [
          {
            key: 'chant',
            title: 'Weather Chant',
            notesMarkdown: 'Clap for rain',
            themeKeys: ['weather'],
            tagNames: ['Songs'],
          },
        ],
      },
    });

    const craftGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Rain Craft Kit',
        assetIds: [ctx.assets.craft1.id],
        themeIds: [ctx.themes.weather.id],
        tagNames: ['Crafts'],
      },
    });
    await seedTwoRowTemplate(ctx);

    // Apply a global library search filter before switching to Timetable to verify isolation
    const globalSearch = await screen.findByPlaceholderText(/search lessons, notes, props/i);
    await user.type(globalSearch, 'Rainstorm');

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Unscheduled Tray is visible and clearly indicates Unscheduled_Assets/ export behavior
    const tray = screen.getByTestId('timetable-unscheduled-tray');
    expect(tray).toHaveTextContent(/unscheduled tray/i);
    expect(tray).toHaveTextContent(/Unscheduled_Assets\//);

    // Toggle Library drawer open from Timetable header
    expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();
    const libraryToggle = screen.getByRole('button', { name: /^library$/i });
    await user.click(libraryToggle);

    const drawer = await screen.findByTestId('timetable-library-drawer');
    // Shows all 5 top-level items (2 Lessons + 2 standalone Assets + 1 Asset Group; NOT grouped member Cloud Step 1)
    await waitFor(() => {
      expect(within(drawer).getAllByTestId('timetable-library-item')).toHaveLength(5);
    });
    expect(within(drawer).queryByText('Cloud Step 1')).not.toBeInTheDocument();

    // Verify Theme color accents & item-type badges in Library drawer
    const rainLibItem = within(drawer)
      .getAllByTestId('timetable-library-item')
      .find((el) => el.textContent?.includes('Rainstorm Circle'));
    expect(rainLibItem).toBeDefined();
    expect(rainLibItem).toHaveAttribute('data-item-kind', 'lesson');
    expect(rainLibItem).toHaveAttribute('data-theme-color', 'sky');
    expect(rainLibItem).toHaveTextContent('2 props');

    // Filter by item type: Asset Groups
    await user.click(within(drawer).getByRole('button', { name: /^asset groups$/i }));
    await waitFor(() => {
      const items = within(drawer).getAllByTestId('timetable-library-item');
      expect(items).toHaveLength(1);
      expect(items[0]).toHaveTextContent('Rain Craft Kit');
    });

    // Switch back to All, filter by Theme (Weather) + Tag (Songs) + Search ('Chant')
    await user.click(within(drawer).getByRole('button', { name: /^all$/i }));
    await user.selectOptions(within(drawer).getByLabelText(/filter by theme/i), ctx.themes.weather.id);
    await waitFor(() => {
      expect(within(drawer).getAllByTestId('timetable-library-item')).toHaveLength(3);
    });

    const songsTag = ctx.lessons.rain.tags[0];
    await user.selectOptions(within(drawer).getByLabelText(/filter by tag/i), songsTag.id);
    await waitFor(() => {
      expect(within(drawer).getAllByTestId('timetable-library-item')).toHaveLength(2);
    });

    await user.type(within(drawer).getByLabelText(/search library/i), 'Chant');
    await waitFor(() => {
      const items = within(drawer).getAllByTestId('timetable-library-item');
      expect(items).toHaveLength(1);
      expect(items[0]).toHaveTextContent('Weather Chant');
    });

    // One-click add from Library drawer to Unscheduled Tray (lazily materializes untouched week!)
    await user.click(
      within(drawer).getByRole('button', { name: /add weather chant to unscheduled tray/i })
    );
    await waitFor(() => {
      const trayChips = within(tray).getAllByTestId('timetable-item-chip');
      expect(trayChips).toHaveLength(1);
      expect(trayChips[0]).toHaveTextContent('Weather Chant');
    });

    // Inline + quick-pick inside Unscheduled Tray adds Lesson and Asset Group
    await user.click(within(tray).getByRole('button', { name: /add unscheduled item/i }));
    let popover = await screen.findByTestId('slot-picker-popover');
    await user.click(await within(popover).findByRole('button', { name: /rainstorm circle/i }));
    await waitFor(() => {
      expect(within(tray).getAllByTestId('timetable-item-chip')).toHaveLength(2);
    });

    await user.click(within(tray).getByRole('button', { name: /add unscheduled item/i }));
    popover = await screen.findByTestId('slot-picker-popover');
    await user.click(await within(popover).findByRole('button', { name: /rain craft kit/i }));
    await waitFor(() => {
      expect(within(tray).getAllByTestId('timetable-item-chip')).toHaveLength(3);
      expect(screen.queryByTestId('slot-picker-popover')).not.toBeInTheDocument();
    });

    // Click-to-inspect Asset in Unscheduled Tray -> AssetInspectorDrawer opens over Timetable
    await user.click(within(tray).getByRole('button', { name: /^weather chant/i }));
    const assetDrawer = await screen.findByRole('dialog', { name: /weather chant/i });
    expect(within(assetDrawer).getByDisplayValue('Weather Chant')).toBeInTheDocument();
    await user.click(within(assetDrawer).getByRole('button', { name: /close preview/i }));

    // Click-to-inspect Asset Group in Unscheduled Tray -> AssetGroupInspectorDrawer opens
    await user.click(within(tray).getByRole('button', { name: /^rain craft kit/i }));
    const groupDrawer = await screen.findByRole('dialog', { name: /rain craft kit/i });
    expect(within(groupDrawer).getByDisplayValue('Rain Craft Kit')).toBeInTheDocument();
    await user.click(within(groupDrawer).getByRole('button', { name: /close asset group inspector/i }));

    // Click-to-inspect Lesson in Unscheduled Tray -> LessonDetail opens with Back to Timetable
    await user.click(within(tray).getByRole('button', { name: /^rainstorm circle/i }));
    const backBtn = await screen.findByRole('button', { name: /back to timetable/i });
    await user.click(backBtn);
    await screen.findByTestId('timetable-grid');

    // Remove (×) Weather Chant from Unscheduled Tray without deleting it from the Vault
    const trayAfterReturn = screen.getByTestId('timetable-unscheduled-tray');
    await user.click(
      within(trayAfterReturn).getByRole('button', { name: /remove weather chant/i })
    );
    await waitFor(() => {
      expect(within(trayAfterReturn).getAllByTestId('timetable-item-chip')).toHaveLength(2);
    });

    // Cascade cleanup when referenced Lesson & Asset Group are deleted/ungrouped from Vault
    await ctx.bridge.mutate({ op: 'deleteLesson', id: ctx.lessons.rain.id });
    await ctx.bridge.mutate({ op: 'ungroupAssetGroup', groupId: craftGroup.id });
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await user.click(screen.getByRole('button', { name: /^previous week$/i }));
    await waitFor(() => {
      expect(
        within(screen.getByTestId('timetable-unscheduled-tray')).queryAllByTestId(
          'timetable-item-chip'
        )
      ).toHaveLength(0);
    });

    // Collapse Library drawer and verify global sidebar search filter was NOT modified by drawer filters
    await user.click(screen.getByRole('button', { name: /^library$/i }));
    expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();

    await user.click(within(nav).getByRole('button', { name: /^all\b/i }));
    const returnedSearch = await screen.findByPlaceholderText(/search lessons, notes, props/i);
    expect(returnedSearch).toHaveValue('Rainstorm');
  });

  it('supports drag-and-drop from Library onto untouched weeks (lazy materialization), optimistic reordering within Slots & Unscheduled Tray, and moves across Slots and Tray with persisted ordering', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableDndVault',
      seed: {
        themes: [{ key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' }],
        lessons: [
          { key: 'alpha', title: 'Alpha Circle', themeKeys: ['weather'] },
          { key: 'beta', title: 'Beta Story', themeKeys: ['weather'] },
        ],
        textAssets: [
          { key: 'gamma', title: 'Gamma Song', notesMarkdown: 'Sing loud', themeKeys: ['weather'] },
        ],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    const grid = await screen.findByTestId('timetable-grid');
    const getSlot = (rowIdx: number, dayIdx: number) =>
      within(within(grid).getAllByTestId('timetable-row')[rowIdx]).getAllByTestId(
        'timetable-slot'
      )[dayIdx];
    const getTray = () => screen.getByTestId('timetable-unscheduled-tray');

    // Open Library drawer
    await user.click(screen.getByRole('button', { name: /^library$/i }));
    const drawer = await screen.findByTestId('timetable-library-drawer');
    await waitFor(() => {
      expect(within(drawer).getAllByTestId('timetable-library-item')).toHaveLength(3);
    });
    const getLibItem = (title: string) => {
      const item = within(drawer)
        .getAllByTestId('timetable-library-item')
        .find((el) => el.textContent?.includes(title));
      if (!item) throw new Error(`Missing library item: ${title}`);
      return item;
    };

    // Verify week 2026-03-09 starts unmaterialized before drop
    const snapBefore = await ctx.bridge.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' }, timetableWeekStart: '2026-03-09' },
    });
    expect(snapBefore.timetable?.week.isMaterialized).toBe(false);

    // 1. Drag Alpha Circle from Library onto Monday Circle Time Slot -> lazily materializes week!
    dragAndDrop(getLibItem('Alpha Circle'), getSlot(0, 0));
    await waitFor(() => {
      expect(within(getSlot(0, 0)).getAllByTestId('timetable-item-chip')).toHaveLength(1);
    });
    const snapAfterSlotDrop = await ctx.bridge.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' }, timetableWeekStart: '2026-03-09' },
    });
    expect(snapAfterSlotDrop.timetable?.week.isMaterialized).toBe(true);

    // 2. Drag Beta Story & Gamma Song from Library into Monday Circle Time -> [Alpha, Beta, Gamma]
    dragAndDrop(getLibItem('Beta Story'), getSlot(0, 0));
    await waitFor(() => {
      expect(within(getSlot(0, 0)).getAllByTestId('timetable-item-chip')).toHaveLength(2);
    });
    dragAndDrop(getLibItem('Gamma Song'), getSlot(0, 0));
    await waitFor(() => {
      const chips = within(getSlot(0, 0)).getAllByTestId('timetable-item-chip');
      expect(chips.map((c) => c.textContent)).toEqual([
        expect.stringContaining('Alpha Circle'),
        expect.stringContaining('Beta Story'),
        expect.stringContaining('Gamma Song'),
      ]);
    });

    // 3. Reorder within Monday Circle Time Slot: drag Gamma onto Alpha -> [Gamma, Alpha, Beta]
    //    Check OPTIMISTIC synchronous update right after drop (before async IPC settles)!
    const monChipsBeforeReorder = within(getSlot(0, 0)).getAllByTestId('timetable-item-chip');
    dragAndDrop(monChipsBeforeReorder[2], monChipsBeforeReorder[0]);
    const monChipsOptimistic = within(getSlot(0, 0)).getAllByTestId('timetable-item-chip');
    expect(monChipsOptimistic[0]).toHaveTextContent('Gamma Song');
    expect(monChipsOptimistic[1]).toHaveTextContent('Alpha Circle');
    expect(monChipsOptimistic[2]).toHaveTextContent('Beta Story');

    // 4. Move Beta Story from Monday Circle Time -> Wednesday IB Slot (different day & different row)
    dragAndDrop(
      within(getSlot(0, 0)).getAllByTestId('timetable-item-chip')[2],
      getSlot(1, 2)
    );
    await waitFor(() => {
      expect(within(getSlot(0, 0)).getAllByTestId('timetable-item-chip')).toHaveLength(2);
      const wedChips = within(getSlot(1, 2)).getAllByTestId('timetable-item-chip');
      expect(wedChips).toHaveLength(1);
      expect(wedChips[0]).toHaveTextContent('Beta Story');
    });

    // 5. Move Gamma Song & Alpha Circle from Monday Circle Time -> Unscheduled Tray
    dragAndDrop(within(getSlot(0, 0)).getAllByTestId('timetable-item-chip')[0], getTray());
    await waitFor(() => {
      expect(within(getTray()).getAllByTestId('timetable-item-chip')).toHaveLength(1);
    });
    dragAndDrop(within(getSlot(0, 0)).getAllByTestId('timetable-item-chip')[0], getTray());
    await waitFor(() => {
      const trayChips = within(getTray()).getAllByTestId('timetable-item-chip');
      expect(trayChips).toHaveLength(2);
      expect(trayChips[0]).toHaveTextContent('Gamma Song');
      expect(trayChips[1]).toHaveTextContent('Alpha Circle');
    });

    // 6. Reorder within Unscheduled Tray: drag Alpha onto Gamma -> [Alpha, Gamma]
    const trayChipsBefore = within(getTray()).getAllByTestId('timetable-item-chip');
    dragAndDrop(trayChipsBefore[1], trayChipsBefore[0]);
    await waitFor(() => {
      const trayChips = within(getTray()).getAllByTestId('timetable-item-chip');
      expect(trayChips[0]).toHaveTextContent('Alpha Circle');
      expect(trayChips[1]).toHaveTextContent('Gamma Song');
    });

    // 7. Drag Alpha Circle from Unscheduled Tray -> Wednesday IB Slot before Beta Story -> [Alpha, Beta]
    const alphaInTray = within(getTray()).getAllByTestId('timetable-item-chip')[0];
    const betaInWed = within(getSlot(1, 2)).getAllByTestId('timetable-item-chip')[0];
    dragAndDrop(alphaInTray, betaInWed);
    await waitFor(() => {
      expect(within(getTray()).getAllByTestId('timetable-item-chip')).toHaveLength(1);
      const wedChips = within(getSlot(1, 2)).getAllByTestId('timetable-item-chip');
      expect(wedChips).toHaveLength(2);
      expect(wedChips[0]).toHaveTextContent('Alpha Circle');
      expect(wedChips[1]).toHaveTextContent('Beta Story');
    });

    // 8. Navigate to Next Week (untouched!) and drop Gamma Song from Library onto Unscheduled Tray -> lazily materializes next week!
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 22, 2026');
    });
    const nextSnapBefore = await ctx.bridge.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' }, timetableWeekStart: '2026-03-16' },
    });
    expect(nextSnapBefore.timetable?.week.isMaterialized).toBe(false);

    dragAndDrop(getLibItem('Gamma Song'), getTray());
    await waitFor(() => {
      const nextTrayChips = within(getTray()).getAllByTestId('timetable-item-chip');
      expect(nextTrayChips).toHaveLength(1);
      expect(nextTrayChips[0]).toHaveTextContent('Gamma Song');
    });
    const nextSnapAfter = await ctx.bridge.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' }, timetableWeekStart: '2026-03-16' },
    });
    expect(nextSnapAfter.timetable?.week.isMaterialized).toBe(true);

    // 9. Navigate back to Mar 9 – 15 and confirm exact persisted ordering survived roundtrip
    await user.click(screen.getByRole('button', { name: /^previous week$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 15, 2026');
      const wedChips = within(getSlot(1, 2)).getAllByTestId('timetable-item-chip');
      expect(wedChips).toHaveLength(2);
      expect(wedChips[0]).toHaveTextContent('Alpha Circle');
      expect(wedChips[1]).toHaveTextContent('Beta Story');
      const trayChips = within(getTray()).getAllByTestId('timetable-item-chip');
      expect(trayChips).toHaveLength(1);
      expect(trayChips[0]).toHaveTextContent('Gamma Song');
    });

    // 10. Failed moveTimetableItem rolls back optimistic state cleanly via GetVaultSnapshot
    ctx.vault.setFault('moveTimetableItem', 'Simulated move error');
    dragAndDrop(within(getTray()).getAllByTestId('timetable-item-chip')[0], getSlot(0, 0));
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent(/simulated move error/i);
      expect(within(getTray()).getAllByTestId('timetable-item-chip')).toHaveLength(1);
      expect(within(getSlot(0, 0)).queryAllByTestId('timetable-item-chip')).toHaveLength(0);
    });
    ctx.vault.clearFaults();
  });
});
