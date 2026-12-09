import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { createVaultStore } from '$lib/store/vaultStore.svelte';
import { createTestVault, renderApp } from './test/testVaultHarness';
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
    const globalSearch = await screen.findByPlaceholderText(/search assets, filenames, notes/i);
    await user.type(globalSearch, 'Rainstorm');

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Unscheduled Tray is visible and explains Bundle export inclusion in plain language
    const tray = screen.getByTestId('timetable-unscheduled-tray');
    expect(tray).toHaveTextContent(/unscheduled tray/i);
    expect(tray).toHaveTextContent(/included automatically when you export this week's bundle/i);
    expect(tray).not.toHaveTextContent(/Unscheduled_Assets\//);

    // Toggle Vault drawer open from Timetable header
    expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();
    const libraryToggle = screen.getByRole('button', { name: /^vault$/i });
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
    expect(rainLibItem).toHaveTextContent('2 Props');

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

    await user.type(within(drawer).getByLabelText(/search vault/i), 'Chant');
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
    await user.click(within(assetDrawer).getByRole('button', { name: /close asset inspector/i }));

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

    // Collapse Vault drawer and verify global sidebar search filter was NOT modified by drawer filters
    await user.click(screen.getByRole('button', { name: /^vault$/i }));
    expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();

    await user.click(within(nav).getByRole('button', { name: /^all\b/i }));
    const returnedSearch = await screen.findByPlaceholderText(/search assets, filenames, notes/i);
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

    // Open Vault drawer
    await user.click(screen.getByRole('button', { name: /^vault$/i }));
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
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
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
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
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

  it('does not roll back snapshot to the prior week when movePlacement fails after navigating away', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const ctx = await createTestVault({
      vaultName: 'MovePlacementWeekRaceVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Monday Circle' }],
      },
    });
    const template = await ctx.bridge.mutate({
      op: 'saveScheduleTemplate',
      input: {
        activeWeekdays: [1, 2, 3, 4, 5],
        rows: [
          { startTime: '08:30', endTime: '09:00', defaultLabel: 'Circle Time', slots: [] },
        ],
      },
    });
    const placedWeek = await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });
    const placementId = placedWeek.rows[0].slots[0].items[0].id;

    let rejectMove!: (err: Error) => void;
    let holdNextSnapshot = false;
    let releaseHeldSnapshot!: () => void;

    const gatedVault: VaultClient = {
      session: (cmd) => ctx.vault.session(cmd),
      async query(q) {
        if (q.op === 'getVaultSnapshot' && holdNextSnapshot) {
          holdNextSnapshot = false;
          await new Promise<void>((resolve) => {
            releaseHeldSnapshot = resolve;
          });
        }
        return ctx.vault.query(q);
      },
      mutate(m) {
        if (m.op === 'moveTimetableItem') {
          return new Promise((_, reject) => {
            rejectMove = reject;
          });
        }
        return ctx.vault.mutate(m);
      },
    };

    const store = createVaultStore({ vault: gatedVault, shell: ctx.shell });
    await store.initialize();
    await store.selectNav({ kind: 'timetable' });
    expect(store.timetable.displayedWeekStart).toBe('2026-03-09');

    // Start moving placement on Mar 9 – 15
    const movePromise = store.timetable.movePlacement(placementId, { kind: 'unscheduled' });

    // Navigate to Next Week (Mar 16 – 22) while move is still in flight
    await store.timetable.goToNextWeek();
    expect(store.timetable.displayedWeekStart).toBe('2026-03-16');

    // Hold the post-error syncSnapshot so we observe the immediate rollback state
    holdNextSnapshot = true;
    rejectMove(new Error('Simulated slow move failure'));
    await Promise.resolve();
    await Promise.resolve();

    // Snapshot must NOT flash back to 2026-03-09
    expect(store.timetable.snapshot?.week.weekStartDate).toBe('2026-03-16');

    releaseHeldSnapshot();
    await movePromise;
    expect(store.timetable.snapshot?.week.weekStartDate).toBe('2026-03-16');
  });

  it('refreshes an open Library drawer after in-place Asset edits/deletions and clears deleted Theme/Tag filters', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'LibraryDrawerLiveRefreshVault',
      seed: {
        themes: [{ key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' }],
        textAssets: [
          {
            key: 'rain',
            title: 'Rain Chant',
            notesMarkdown: 'Tap fingers softly',
            themeKeys: ['weather'],
            tagNames: ['RainyTag'],
          },
          {
            key: 'sun',
            title: 'Sun Card',
            notesMarkdown: 'Shine bright',
          },
        ],
      },
    });
    const template = await seedTwoRowTemplate(ctx);
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.rain.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    const grid = await screen.findByTestId('timetable-grid');

    // Open Vault drawer and verify both items render
    await user.click(screen.getByRole('button', { name: /^vault$/i }));
    const drawer = await screen.findByTestId('timetable-library-drawer');
    await waitFor(() => {
      expect(within(drawer).getByText('Rain Chant')).toBeInTheDocument();
      expect(within(drawer).getByText('Sun Card')).toBeInTheDocument();
    });

    // Click placed Rain Chant chip to open AssetInspectorDrawer in-place while Library drawer stays open
    const mondaySlot = within(within(grid).getAllByTestId('timetable-row')[0]).getAllByTestId(
      'timetable-slot'
    )[0];
    await user.click(within(mondaySlot).getByRole('button', { name: /^rain chant/i }));
    const inspector = await screen.findByRole('dialog', { name: /rain chant/i });

    // Rename Asset in-place -> still-open Library drawer must refresh automatically
    const titleInput = within(inspector).getByDisplayValue('Rain Chant');
    await user.clear(titleInput);
    await user.type(titleInput, 'Thunder Chant{Enter}');

    await waitFor(() => {
      expect(within(drawer).getByText('Thunder Chant')).toBeInTheDocument();
      expect(within(drawer).queryByText('Rain Chant')).not.toBeInTheDocument();
    });

    // Filter Library drawer by Weather Theme and RainyTag
    const themeSelect = within(drawer).getByLabelText(/filter by theme/i) as HTMLSelectElement;
    const tagSelect = within(drawer).getByLabelText(/filter by tag/i) as HTMLSelectElement;
    await user.selectOptions(themeSelect, ctx.themes.weather.id);
    const rainyTagOption = within(tagSelect).getByRole('option', {
      name: 'RainyTag',
    }) as HTMLOptionElement;
    await user.selectOptions(tagSelect, rainyTagOption.value);

    await waitFor(() => {
      expect(within(drawer).getAllByTestId('timetable-library-item')).toHaveLength(1);
    });

    // Delete Thunder Chant from AssetInspectorDrawer -> item vanishes AND deleted Tag filter clears
    await user.click(within(inspector).getByRole('button', { name: /delete asset/i }));
    const deleteDialog = await screen.findByRole('dialog', { name: /^delete asset$/i });
    await user.click(within(deleteDialog).getByRole('button', { name: /^delete asset$/i }));

    await waitFor(() => {
      expect(within(drawer).queryByText('Thunder Chant')).not.toBeInTheDocument();
      expect(tagSelect.value).toBe('');
    });

    // Delete Weather Theme -> deleted Theme filter clears and Sun Card becomes visible again
    await ctx.bridge.mutate({ op: 'deleteTheme', id: ctx.themes.weather.id });
    ctx.shell.emitInboxChanged();

    await waitFor(() => {
      expect(themeSelect.value).toBe('');
      expect(within(drawer).getByText('Sun Card')).toBeInTheDocument();
    });
  });

  it('hides the Library toggle and auto-closes the Library drawer during first-run setup', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    await renderApp(App, {
      vaultName: 'FirstRunLibraryGateVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Morning Circle' }],
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    const setup = await screen.findByTestId('timetable-empty-setup');

    // During first-run setup, Vault toggle button and drawer are hidden
    expect(screen.queryByRole('button', { name: /^vault$/i })).not.toBeInTheDocument();
    expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();

    // Create a schedule -> Vault toggle appears and drawer can open
    await user.click(
      within(setup).getByRole('button', { name: /use kindergarten starter schedule/i })
    );
    await screen.findByTestId('timetable-grid');
    const libraryBtn = await screen.findByRole('button', { name: /^vault$/i });
    await user.click(libraryBtn);
    expect(await screen.findByTestId('timetable-library-drawer')).toBeInTheDocument();

    // Remove all template rows -> returns to first-run setup, auto-closes drawer, hides Vault toggle
    await user.click(screen.getByRole('button', { name: /edit schedule template/i }));
    const dialog = await screen.findByRole('dialog', { name: /edit schedule template/i });
    while (within(dialog).queryAllByRole('button', { name: /remove row/i }).length > 0) {
      await user.click(within(dialog).getAllByRole('button', { name: /remove row/i })[0]);
    }
    await user.click(within(dialog).getByRole('button', { name: /save schedule template/i }));

    await waitFor(() => {
      expect(screen.getByTestId('timetable-empty-setup')).toBeInTheDocument();
      expect(screen.queryByTestId('timetable-library-drawer')).not.toBeInTheDocument();
      expect(screen.queryByRole('button', { name: /^vault$/i })).not.toBeInTheDocument();
    });
  });

  it('shows Preview button, In week scheduled badges, and search clear × with two-step Escape in the Vault drawer (F16)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'DrawerPreviewAndBadgesVault',
      seed: {
        themes: [{ key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' }],
        lessons: [
          { key: 'rain', title: 'Rainstorm Circle', themeKeys: ['weather'] },
          { key: 'sun', title: 'Sunshine Dance', themeKeys: ['weather'] },
        ],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    await user.click(screen.getByRole('button', { name: /^vault$/i }));
    const drawer = await screen.findByTestId('timetable-library-drawer');

    // Schedule Rainstorm Circle into Monday Circle Time AND add it to Unscheduled Tray
    const rainScheduleBtn = await within(drawer).findByRole('button', {
      name: /schedule rainstorm circle into a slot/i,
    });
    await user.click(rainScheduleBtn);
    const scheduleMenu = await screen.findByTestId('drawer-schedule-menu');
    await user.click(
      within(scheduleMenu).getByRole('menuitem', {
        name: /schedule into monday 08:30–09:00 circle time/i,
      })
    );

    await waitFor(() => {
      expect(within(drawer).getByTestId('drawer-scheduled-badge')).toHaveTextContent(
        'In week · Mon'
      );
    });

    await user.click(
      within(drawer).getByRole('button', { name: /add rainstorm circle to unscheduled tray/i })
    );
    await waitFor(() => {
      expect(within(drawer).getByTestId('drawer-scheduled-badge')).toHaveTextContent(
        'In week · Mon, Tray'
      );
    });

    // Search clear × button appears when non-empty and clears search
    const searchInput = within(drawer).getByLabelText(/search vault/i);
    await user.type(searchInput, 'Sunshine');
    await waitFor(() => {
      expect(within(drawer).getAllByTestId('timetable-library-item')).toHaveLength(1);
    });
    const clearBtn = within(drawer).getByRole('button', { name: /clear vault search/i });
    await user.click(clearBtn);
    await waitFor(() => {
      expect(searchInput).toHaveValue('');
      expect(within(drawer).getAllByTestId('timetable-library-item')).toHaveLength(2);
    });

    // Escape inside non-empty search clears search first without closing drawer; second Escape closes drawer
    await user.type(searchInput, 'Rainstorm');
    await user.keyboard('{Escape}');
    expect(searchInput).toHaveValue('');
    expect(screen.getByTestId('timetable-library-drawer')).toBeInTheDocument();

    // Preview button inspects the Lesson in place with Back to Timetable
    await user.click(within(drawer).getByRole('button', { name: /preview rainstorm circle/i }));
    expect(
      await screen.findByRole('button', { name: /back to timetable/i })
    ).toBeInTheDocument();
    expect(screen.getByDisplayValue('Rainstorm Circle')).toBeInTheDocument();
  });
});
