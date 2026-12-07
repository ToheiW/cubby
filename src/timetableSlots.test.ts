import { screen, waitFor, within } from '@testing-library/svelte';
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

describe('Timetable — Slot scheduling, freeform notes, in-place inspection & cascade cleanup', () => {
  it('places mixed Lessons, standalone Assets, Asset Groups, and freeform notes via inline + picker, allows no-plan-needed and reuse, renders Theme accents/icons/counts, and removes non-destructively', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    // Wednesday Mar 11, 2026 -> current week Mar 9 – 15, 2026
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'SlotSchedulingVault',
      seed: {
        themes: [
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          {
            key: 'rain',
            title: 'Rainstorm Song',
            themeKeys: ['weather'],
            props: ['Rainstick', 'Blue scarf'],
          },
        ],
        fileAssets: [
          {
            key: 'audio',
            filename: 'hello-song.mp3',
            title: 'Hello Song',
            themeKeys: ['music'],
          },
          {
            key: 'office',
            filename: 'circle-guide.docx',
            title: 'Circle Guide',
            themeKeys: ['weather'],
          },
          { key: 'craft1', filename: 'cloud-1.pdf', title: 'Cloud Step 1' },
          { key: 'craft2', filename: 'cloud-2.png', title: 'Cloud Step 2' },
        ],
        textAssets: [
          {
            key: 'chant',
            title: 'Freeze Dance',
            notesMarkdown: 'Pause when drum stops',
          },
        ],
      },
    });

    await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Rain Craft Kit',
        assetIds: [ctx.assets.craft1.id, ctx.assets.craft2.id],
        themeIds: [ctx.themes.music.id],
        tagNames: [],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));

    const grid = await screen.findByTestId('timetable-grid');
    const getMondayCircleSlot = () =>
      within(within(grid).getAllByTestId('timetable-row')[0]).getAllByTestId('timetable-slot')[0];
    const getTuesdayPeSlot = () =>
      within(within(grid).getAllByTestId('timetable-row')[1]).getAllByTestId('timetable-slot')[1];

    // 1. Place a Lesson via inline + picker (lazily materializes untouched week)
    await user.click(within(getMondayCircleSlot()).getByRole('button', { name: /add item/i }));
    let popover = await screen.findByTestId('slot-picker-popover');
    await user.type(
      within(popover).getByLabelText(/search lessons, assets, and asset groups/i),
      'Rainstorm'
    );
    await user.click(await within(popover).findByRole('button', { name: /rainstorm song/i }));

    await waitFor(() => {
      expect(within(getMondayCircleSlot()).getAllByTestId('timetable-item-chip')).toHaveLength(1);
    });

    // 2. Append standalone Audio Asset and Asset Group into the same Slot (preserved order)
    await user.click(within(getMondayCircleSlot()).getByRole('button', { name: /add item/i }));
    popover = await screen.findByTestId('slot-picker-popover');
    await user.type(
      within(popover).getByLabelText(/search lessons, assets, and asset groups/i),
      'Hello Song'
    );
    await user.click(await within(popover).findByRole('button', { name: /hello song/i }));

    await waitFor(() => {
      expect(within(getMondayCircleSlot()).getAllByTestId('timetable-item-chip')).toHaveLength(2);
    });

    await user.click(within(getMondayCircleSlot()).getByRole('button', { name: /add item/i }));
    popover = await screen.findByTestId('slot-picker-popover');
    await user.type(
      within(popover).getByLabelText(/search lessons, assets, and asset groups/i),
      'Rain Craft Kit'
    );
    await user.click(await within(popover).findByRole('button', { name: /rain craft kit/i }));

    await waitFor(() => {
      expect(within(getMondayCircleSlot()).getAllByTestId('timetable-item-chip')).toHaveLength(3);
    });

    // Verify exact order, Theme color accents, item/asset kind icons, and Prop / member Asset counts
    const chips = within(getMondayCircleSlot()).getAllByTestId('timetable-item-chip');
    expect(chips[0]).toHaveTextContent('Rainstorm Song');
    expect(chips[0]).toHaveTextContent('2 Props');
    expect(chips[0]).toHaveAttribute('data-item-kind', 'lesson');
    expect(chips[0]).toHaveAttribute('data-theme-color', 'sky');

    expect(chips[1]).toHaveTextContent('Hello Song');
    expect(chips[1]).toHaveAttribute('data-item-kind', 'asset');
    expect(chips[1]).toHaveAttribute('data-asset-kind', 'audio');
    expect(chips[1]).toHaveAttribute('data-theme-color', 'violet');

    expect(chips[2]).toHaveTextContent('Rain Craft Kit');
    expect(chips[2]).toHaveTextContent('2 Assets');
    expect(chips[2]).toHaveAttribute('data-item-kind', 'assetGroup');
    expect(chips[2]).toHaveAttribute('data-theme-color', 'violet');

    // 3. Add, edit, and clear a freeform note on Monday Circle Time
    await user.click(within(getMondayCircleSlot()).getByRole('button', { name: /add note/i }));
    const monNoteInput = within(getMondayCircleSlot()).getByLabelText(/slot note/i);
    await user.type(monNoteInput, 'Bring raincoats{Enter}');

    await waitFor(() => {
      expect(within(getMondayCircleSlot()).getByTestId('slot-freeform-note')).toHaveTextContent(
        'Bring raincoats'
      );
    });

    // Click existing freeform note to edit it in-place
    await user.click(within(getMondayCircleSlot()).getByTestId('slot-freeform-note'));
    const editNoteInput = within(getMondayCircleSlot()).getByLabelText(/slot note/i);
    await user.clear(editNoteInput);
    await user.type(editNoteInput, 'Bring raincoats & boots{Enter}');
    await waitFor(() => {
      expect(within(getMondayCircleSlot()).getByTestId('slot-freeform-note')).toHaveTextContent(
        'Bring raincoats & boots'
      );
    });

    // 4. Place into a "no plan needed" Slot (Tuesday P.E.): both a freeform note and reused Lesson succeed
    expect(getTuesdayPeSlot()).toHaveAttribute('data-no-plan-needed', 'true');
    await user.click(within(getTuesdayPeSlot()).getByRole('button', { name: /add note/i }));
    await user.type(
      within(getTuesdayPeSlot()).getByLabelText(/slot note/i),
      "Leo's Birthday{Enter}"
    );
    await waitFor(() => {
      expect(within(getTuesdayPeSlot()).getByTestId('slot-freeform-note')).toHaveTextContent(
        "Leo's Birthday"
      );
    });

    await user.click(within(getTuesdayPeSlot()).getByRole('button', { name: /add item/i }));
    popover = await screen.findByTestId('slot-picker-popover');
    await user.click(await within(popover).findByRole('button', { name: /rainstorm song/i }));
    await waitFor(() => {
      expect(within(getTuesdayPeSlot()).getAllByTestId('timetable-item-chip')).toHaveLength(1);
    });

    // 5. Reuse the same Lesson in Next Week (Mar 16 – 22) and navigate back
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });
    await user.click(within(getMondayCircleSlot()).getByRole('button', { name: /add item/i }));
    popover = await screen.findByTestId('slot-picker-popover');
    await user.click(await within(popover).findByRole('button', { name: /rainstorm song/i }));
    await waitFor(() => {
      expect(within(getMondayCircleSlot()).getAllByTestId('timetable-item-chip')).toHaveLength(1);
    });

    await user.click(screen.getByRole('button', { name: /^previous week$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
      expect(within(getMondayCircleSlot()).getAllByTestId('timetable-item-chip')).toHaveLength(3);
    });

    // 6. Quick-remove Hello Song from Slot without deleting it from the Vault
    await user.click(
      within(getMondayCircleSlot()).getByRole('button', { name: /remove hello song/i })
    );
    await waitFor(() => {
      const remaining = within(getMondayCircleSlot()).getAllByTestId('timetable-item-chip');
      expect(remaining).toHaveLength(2);
      expect(remaining[0]).toHaveTextContent('Rainstorm Song');
      expect(remaining[1]).toHaveTextContent('Rain Craft Kit');
    });

    // Verify Hello Song still exists in the Vault library (non-destructive removal)
    const lib = await ctx.bridge.query({
      op: 'getTimetableLibraryItems',
      input: { searchQuery: 'Hello Song' },
    });
    expect(lib.items).toHaveLength(1);
  });

  it('opens Asset and Asset Group inspectors in-place over Timetable (with Quick Look) and opens Lesson detail with Back returning to the exact week', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableInspectionVault',
      seed: {
        themes: [{ key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' }],
        lessons: [
          {
            key: 'story',
            title: 'Weather Story',
            themeKeys: ['weather'],
            props: ['Storybook'],
          },
        ],
        fileAssets: [
          {
            key: 'pdf',
            filename: 'weather-book.pdf',
            title: 'Weather Book PDF',
            themeKeys: ['weather'],
          },
          { key: 'card1', filename: 'sun-card.png', title: 'Sun Card' },
          { key: 'card2', filename: 'rain-card.png', title: 'Rain Card' },
        ],
      },
    });

    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Song Cards',
        assetIds: [ctx.assets.card1.id, ctx.assets.card2.id],
        themeIds: [ctx.themes.weather.id],
        tagNames: [],
      },
    });
    const template = await seedTwoRowTemplate(ctx);

    // Seed items directly into NEXT week (2026-03-16) via real Rust bridge
    const rowId = template.rows[0].id;
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-16',
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.story.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-16',
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.pdf.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-16',
        weekRowId: rowId,
        weekday: 1,
        itemKind: 'assetGroup',
        itemId: group.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Navigate to Next Week (Mar 16 – 22, 2026)
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });

    const mondaySlot = within(
      within(screen.getByTestId('timetable-grid')).getAllByTestId('timetable-row')[0]
    ).getAllByTestId('timetable-slot')[0];

    // 1. Click placed PDF Asset -> AssetInspectorDrawer opens over Timetable with Quick Look
    await user.click(within(mondaySlot).getByRole('button', { name: /^weather book pdf/i }));
    const assetDrawer = await screen.findByRole('dialog', { name: /weather book pdf/i });
    expect(screen.getByTestId('timetable-grid')).toBeInTheDocument();
    expect(within(assetDrawer).getByDisplayValue('Weather Book PDF')).toBeInTheDocument();

    await user.click(within(assetDrawer).getByRole('button', { name: /quick look/i }));
    await waitFor(() => {
      expect(ctx.shell.getQuickLookCalls()).toContainEqual({
        assetId: ctx.assets.pdf.id,
        mode: 'open',
      });
    });

    await user.click(within(assetDrawer).getByRole('button', { name: /close asset inspector/i }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /weather book pdf/i })).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');

    // 2. Click placed Asset Group -> AssetGroupInspectorDrawer opens over Timetable
    await user.click(within(mondaySlot).getByRole('button', { name: /^song cards/i }));
    const groupDrawer = await screen.findByRole('dialog', { name: /song cards/i });
    expect(screen.getByTestId('timetable-grid')).toBeInTheDocument();
    expect(within(groupDrawer).getByDisplayValue('Song Cards')).toBeInTheDocument();
    expect(within(groupDrawer).getByText('Sun Card')).toBeInTheDocument();

    await user.click(within(groupDrawer).getByRole('button', { name: /close asset group inspector/i }));
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: /song cards/i })
      ).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');

    // 3. Click placed Lesson -> LessonDetail opens with Back to Timetable returning to Mar 16 – 22
    await user.click(within(mondaySlot).getByRole('button', { name: /^weather story/i }));
    const backBtn = await screen.findByRole('button', { name: /back to timetable/i });
    expect(screen.getByDisplayValue('Weather Story')).toBeInTheDocument();

    await user.click(backBtn);
    await waitFor(() => {
      expect(screen.getByTestId('timetable-grid')).toBeInTheDocument();
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });
  });

  it('cascades deletion and ungrouping cleanly with zero ghost chips and keeps standalone Asset placements valid when moved into a Group', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableCascadeUiVault',
      seed: {
        lessons: [{ key: 'doomed', title: 'Doomed Lesson' }],
        textAssets: [
          { key: 'keep', title: 'Keep Song', notesMarkdown: 'Sing together' },
          { key: 'drop', title: 'Drop Song', notesMarkdown: 'Will be deleted' },
        ],
      },
    });

    const ungroupTarget = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: { title: 'Ungroup Me Kit', assetIds: [], themeIds: [], tagNames: [] },
    });
    const homeGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: { title: 'Destination Kit', assetIds: [], themeIds: [], tagNames: [] },
    });
    const template = await seedTwoRowTemplate(ctx);
    const rowId = template.rows[0].id;

    for (const [itemKind, itemId] of [
      ['lesson', ctx.lessons.doomed.id],
      ['asset', ctx.assets.keep.id],
      ['asset', ctx.assets.drop.id],
      ['assetGroup', ungroupTarget.id],
    ] as const) {
      await ctx.bridge.mutate({
        op: 'addTimetableSlotItem',
        input: {
          weekStartDate: '2026-03-09',
          weekRowId: rowId,
          weekday: 1,
          itemKind,
          itemId,
        },
      });
    }

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    const grid = await screen.findByTestId('timetable-grid');
    const getMondaySlot = () =>
      within(within(grid).getAllByTestId('timetable-row')[0]).getAllByTestId('timetable-slot')[0];

    await waitFor(() => {
      expect(within(getMondaySlot()).getAllByTestId('timetable-item-chip')).toHaveLength(4);
    });

    // Delete Lesson, delete Drop Song, ungroup Ungroup Me Kit, and move Keep Song into Destination Kit
    await ctx.bridge.mutate({ op: 'deleteLesson', id: ctx.lessons.doomed.id });
    await ctx.bridge.mutate({ op: 'deleteAsset', assetId: ctx.assets.drop.id });
    await ctx.bridge.mutate({ op: 'ungroupAssetGroup', groupId: ungroupTarget.id });
    await ctx.bridge.mutate({
      op: 'addAssetsToGroup',
      groupId: homeGroup.id,
      assetIds: [ctx.assets.keep.id],
    });

    // Reconcile snapshot via week navigation roundtrip (Next -> Previous)
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await user.click(screen.getByRole('button', { name: /^previous week$/i }));

    await waitFor(() => {
      const chips = within(getMondaySlot()).getAllByTestId('timetable-item-chip');
      expect(chips).toHaveLength(1);
      expect(chips[0]).toHaveTextContent('Keep Song');
    });

    // Clicking Keep Song (now inside Destination Kit) still opens its Asset Inspector cleanly
    await user.click(within(getMondaySlot()).getByRole('button', { name: /^keep song/i }));
    const drawer = await screen.findByRole('dialog', { name: /keep song/i });
    expect(within(drawer).getByDisplayValue('Keep Song')).toBeInTheDocument();
  });

  it('hides inapplicable library VaultTopBar controls and manual Bundle drawer when inspecting a Lesson from Timetable while preserving Back to Timetable', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableLessonTopBarVault',
      seed: {
        lessons: [{ key: 'weatherStory', title: 'Weather Story' }],
      },
    });
    const template = await seedTwoRowTemplate(ctx);
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-16',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.weatherStory.id,
      },
    });

    // Open manual Bundle drawer on library view first to confirm it stays hidden on Timetable LessonDetail
    await user.click(await screen.findByRole('button', { name: /toggle bundle drawer/i }));
    expect(screen.getByRole('heading', { name: /^weekly bundle$/i })).toBeInTheDocument();

    const nav = screen.getByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });

    // Open placed Lesson from Timetable
    const grid = screen.getByTestId('timetable-grid');
    const mondaySlot = within(within(grid).getAllByTestId('timetable-row')[0]).getAllByTestId(
      'timetable-slot'
    )[0];
    await user.click(within(mondaySlot).getByRole('button', { name: /^weather story/i }));

    const backBtn = await screen.findByRole('button', { name: /back to timetable/i });
    expect(screen.getByDisplayValue('Weather Story')).toBeInTheDocument();

    // Library tabs, (0 Lessons) count, scoped search, New Lesson CTA, and manual Bundle toggle/drawer must be hidden
    expect(screen.getByTestId('timetable-lesson-detail-context')).toHaveTextContent(
      'Timetable · Mar 16 – 20, 2026'
    );
    expect(screen.queryByRole('button', { name: /new lesson/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('tablist', { name: /vault view/i })).not.toBeInTheDocument();
    expect(screen.queryByText(/\(0 lessons\)/i)).not.toBeInTheDocument();
    expect(screen.queryByRole('searchbox', { name: /search lessons|search assets/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /toggle bundle drawer/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: /^weekly bundle$/i })).not.toBeInTheDocument();

    // Back to Timetable returns straight to Mar 16 – 22, 2026
    await user.click(backBtn);
    await waitFor(() => {
      expect(screen.getByTestId('timetable-grid')).toBeInTheDocument();
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });

    // Switching back to All restores library controls and manual Bundle drawer
    await user.click(within(nav).getByRole('button', { name: /^all$/i }));
    await waitFor(() => {
      expect(screen.getByRole('tablist', { name: /vault view/i })).toBeInTheDocument();
    });
    expect(screen.getByRole('button', { name: /toggle bundle drawer/i })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: /^weekly bundle$/i })).toBeInTheDocument();
  });

  it('compresses empty all-no-plan-needed routine rows (Lunch, Nap) into compact dividers and expands them once a note or item is added', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    await renderApp(App, {
      vaultName: 'CompactRoutineRowsVault',
      seed: {
        lessons: [{ key: 'lullaby', title: 'Quiet Lullaby' }],
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));

    const setup = await screen.findByTestId('timetable-empty-setup');
    await user.click(
      within(setup).getByRole('button', { name: /use kindergarten starter schedule/i })
    );

    const grid = await screen.findByTestId('timetable-grid');
    const findRowByRailText = (text: string) => {
      const row = within(grid)
        .getAllByTestId('timetable-row')
        .find((el) =>
          (within(el).getByTestId('timetable-row-rail').textContent ?? '').includes(text)
        );
      if (!row) {
        throw new Error(`Expected Timetable row with rail text "${text}"`);
      }
      return row;
    };

    // Teaching rows and mixed rows stay full-height; empty all-no-plan-needed rows compress
    expect(findRowByRailText('Circle Time')).toHaveAttribute('data-compact-row', 'false');
    expect(findRowByRailText('10:30–11:15')).toHaveAttribute('data-compact-row', 'false');
    expect(findRowByRailText('Lunch')).toHaveAttribute('data-compact-row', 'true');
    expect(findRowByRailText('Nap')).toHaveAttribute('data-compact-row', 'true');

    // Adding a freeform note to Monday Lunch expands the Lunch row
    const mondayLunchSlot = within(findRowByRailText('Lunch')).getAllByTestId('timetable-slot')[0];
    await user.click(within(mondayLunchSlot).getByRole('button', { name: /add note/i }));
    await user.type(
      within(mondayLunchSlot).getByLabelText(/slot note/i),
      'Picnic outside{Enter}'
    );

    await waitFor(() => {
      expect(findRowByRailText('Lunch')).toHaveAttribute('data-compact-row', 'false');
    });
    expect(findRowByRailText('Nap')).toHaveAttribute('data-compact-row', 'true');

    // Adding an item to Tuesday Nap expands the Nap row
    const tuesdayNapSlot = within(findRowByRailText('Nap')).getAllByTestId('timetable-slot')[1];
    await user.click(within(tuesdayNapSlot).getByRole('button', { name: /add item/i }));
    const popover = await screen.findByTestId('slot-picker-popover');
    expect(findRowByRailText('Nap')).toHaveAttribute('data-compact-row', 'false');
    await user.click(await within(popover).findByRole('button', { name: /quiet lullaby/i }));

    await waitFor(() => {
      const napSlot = within(findRowByRailText('Nap')).getAllByTestId('timetable-slot')[1];
      expect(within(napSlot).getAllByTestId('timetable-item-chip')).toHaveLength(1);
    });
    expect(findRowByRailText('Nap')).toHaveAttribute('data-compact-row', 'false');

    // Removing the item collapses Nap back into a compact row
    await user.click(
      within(within(findRowByRailText('Nap')).getAllByTestId('timetable-slot')[1]).getByRole(
        'button',
        { name: /remove quiet lullaby/i }
      )
    );
    await waitFor(() => {
      expect(findRowByRailText('Nap')).toHaveAttribute('data-compact-row', 'true');
    });
  });

  it('supports Theme filter, search clear ×, and Keep open multi-add mode in Slot Picker (F16)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'SlotPickerThemeMultiAddVault',
      seed: {
        themes: [
          { key: 'weather', name: 'Weather', icon: 'sun', color: 'sky' },
          { key: 'music', name: 'Music', icon: 'music', color: 'violet' },
        ],
        lessons: [
          { key: 'rain', title: 'Rainstorm Song', themeKeys: ['weather'] },
          { key: 'cloud', title: 'Cloud Parade', themeKeys: ['weather'] },
          { key: 'drum', title: 'Drum Beat Game', themeKeys: ['music'] },
        ],
      },
    });
    await seedTwoRowTemplate(ctx);

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    const grid = await screen.findByTestId('timetable-grid');

    const getMondaySlot = () =>
      within(within(grid).getAllByTestId('timetable-row')[0]).getAllByTestId('timetable-slot')[0];

    await user.click(within(getMondaySlot()).getByRole('button', { name: /add item/i }));
    const picker = await screen.findByTestId('slot-picker-popover');

    // Filter by Theme using the Theme select
    const themeSelect = within(picker).getByLabelText(/filter by theme/i);
    await user.selectOptions(themeSelect, ctx.themes.weather.id);
    await waitFor(() => {
      expect(within(picker).getByRole('button', { name: /rainstorm song/i })).toBeInTheDocument();
      expect(within(picker).getByRole('button', { name: /cloud parade/i })).toBeInTheDocument();
      expect(
        within(picker).queryByRole('button', { name: /drum beat game/i })
      ).not.toBeInTheDocument();
    });

    // Search clear × button clears search query
    const searchInput = within(picker).getByLabelText(/search lessons, assets, and asset groups/i);
    await user.type(searchInput, 'Cloud');
    await waitFor(() => {
      expect(
        within(picker).queryByRole('button', { name: /rainstorm song/i })
      ).not.toBeInTheDocument();
      expect(within(picker).getByRole('button', { name: /cloud parade/i })).toBeInTheDocument();
    });
    await user.click(within(picker).getByRole('button', { name: /clear search/i }));
    await waitFor(() => {
      expect(searchInput).toHaveValue('');
      expect(within(picker).getByRole('button', { name: /rainstorm song/i })).toBeInTheDocument();
    });

    // Enable Keep open multi-add mode and add two items in one pass
    const keepOpenCheckbox = within(picker).getByLabelText(/keep picker open after adding/i);
    await user.click(keepOpenCheckbox);

    await user.click(within(picker).getByRole('button', { name: /rainstorm song/i }));
    await waitFor(() => {
      expect(screen.getByTestId('slot-picker-popover')).toBeInTheDocument();
      expect(within(picker).getAllByTestId('slot-picker-added-pill')).toHaveLength(1);
      expect(within(getMondaySlot()).getAllByTestId('timetable-item-chip')).toHaveLength(1);
    });

    await user.click(within(picker).getByRole('button', { name: /cloud parade/i }));
    await waitFor(() => {
      expect(screen.getByTestId('slot-picker-popover')).toBeInTheDocument();
      expect(within(picker).getAllByTestId('slot-picker-added-pill')).toHaveLength(2);
      expect(within(getMondaySlot()).getAllByTestId('timetable-item-chip')).toHaveLength(2);
    });
  });
});
