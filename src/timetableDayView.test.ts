import { cleanup, render, fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { createTestVault, type TestVaultContext } from './test/testVaultHarness';
import { readZipEntryNames, readZipTextEntry } from './test/zipUtils';

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function stubMediaPlayback() {
  const playSpy = vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
  const pauseSpy = vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => {});
  return { playSpy, pauseSpy };
}

function mountApp(ctx: TestVaultContext) {
  return render(App, {
    props: {
      vault: ctx.vault,
      shell: ctx.shell,
      pdf: ctx.pdf,
    },
  });
}

async function seedScheduleTemplate(ctx: TestVaultContext) {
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
          startTime: '09:30',
          endTime: '10:15',
          defaultLabel: 'Morning Lesson',
          slots: [],
        },
        {
          startTime: '12:00',
          endTime: '13:00',
          defaultLabel: 'Lunch',
          slots: [1, 2, 3, 4, 5].map((weekday) => ({
            weekday,
            labelOverride: 'Lunch',
            noPlanNeeded: true,
          })),
        },
      ],
    },
  });
}

describe('Timetable Day View — default launch, navigation, Lesson details, Prep sync & ADR-0013 isolation', () => {
  it('opens directly to Timetable Day View on Today by default and collapses empty No plan needed Slots', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    // Wednesday Dec 9, 2026
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));
    stubMediaPlayback();

    const ctx = await createTestVault({ vaultName: 'DayViewDefaultLaunchVault' });
    await seedScheduleTemplate(ctx);
    mountApp(ctx);

    const dayView = await screen.findByTestId('timetable-day-view');
    expect(dayView).toBeInTheDocument();
    expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Wed.*Dec 9, 2026/);

    const viewSwitch = screen.getByTestId('timetable-view-mode-switch');
    expect(within(viewSwitch).getByRole('tab', { name: /^day$/i })).toHaveAttribute(
      'aria-selected',
      'true'
    );
    expect(within(viewSwitch).getByRole('tab', { name: /^week$/i })).toHaveAttribute(
      'aria-selected',
      'false'
    );

    const activeTab = screen
      .getAllByTestId('day-strip-tab')
      .find((el) => el.getAttribute('aria-selected') === 'true');
    expect(activeTab).toHaveAttribute('data-date', '2026-12-09');
    expect(activeTab).toHaveAttribute('data-weekday', '3');

    // Empty "No plan needed" Lunch Slot collapses by default
    const lunchRow = screen
      .getAllByTestId('day-slot-row')
      .find((el) => el.getAttribute('aria-label')?.includes('Lunch'));
    expect(lunchRow).toHaveAttribute('data-compact', 'true');
  });

  it('still routes cold macOS Dock-drops directly to Inbox instead of Timetable Day View', async () => {
    stubMediaPlayback();

    const ctx = await createTestVault({ vaultName: 'DayViewDockDropVault' });
    const dropFile = await ctx.createFixtureFile('dropped-worksheet.pdf', {
      content: '%PDF-1.4 dropped',
    });
    ctx.shell.queuePendingDockDrops(dropFile);
    mountApp(ctx);

    await waitFor(() => {
      expect(screen.getByTestId('inbox-count-badge')).toHaveTextContent('1');
      expect(screen.getByTestId('inbox-queue')).toHaveTextContent('dropped-worksheet.pdf');
    });
    expect(screen.queryByTestId('timetable-day-view')).not.toBeInTheDocument();
  });

  it('switches Week | Day via tabs and D/W shortcuts, zooms from Week day header, and steps prev/next across week boundaries', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    // Friday Dec 11, 2026 (end of Mon Dec 7 – Fri Dec 11 week)
    vi.setSystemTime(new Date('2026-12-11T10:00:00'));
    stubMediaPlayback();

    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'DayViewNavigationVault' });
    await seedScheduleTemplate(ctx);
    mountApp(ctx);

    await screen.findByTestId('timetable-day-view');
    expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Fri.*Dec 11, 2026/);

    // Next Day crosses week boundary: Fri Dec 11 -> Mon Dec 14
    await user.click(screen.getByRole('button', { name: /next day/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Mon.*Dec 14, 2026/);
    });

    // Previous Day crosses back: Mon Dec 14 -> Fri Dec 11
    await user.click(screen.getByRole('button', { name: /previous day/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Fri.*Dec 11, 2026/);
    });

    // Toggle to Week View via header tab
    const viewSwitch = screen.getByTestId('timetable-view-mode-switch');
    await user.click(within(viewSwitch).getByRole('tab', { name: /^week$/i }));
    const grid = await screen.findByTestId('timetable-grid');
    expect(screen.queryByTestId('timetable-day-view')).not.toBeInTheDocument();

    // Clicking Tuesday header in Week View zooms directly into Tuesday Dec 8
    const tueHeader = within(grid)
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '2')!;
    await user.click(within(tueHeader).getByTestId('timetable-day-header-zoom'));

    await screen.findByTestId('timetable-day-view');
    expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Tue.*Dec 8, 2026/);

    // W and D keyboard shortcuts toggle between Week and Day views
    await fireEvent.keyDown(window, { key: 'w' });
    await screen.findByTestId('timetable-grid');
    await fireEvent.keyDown(window, { key: 'd' });
    await screen.findByTestId('timetable-day-view');
    // Returning to Day View in the same week picks Today (Fri Dec 11)
    expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Fri.*Dec 11, 2026/);
  });

  it('keeps Weekend date on Saturday showing Calendar Events and Todos Due with Preview Monday button', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    // Saturday Dec 12, 2026 (inactive weekend day in Mon–Fri template)
    vi.setSystemTime(new Date('2026-12-12T10:00:00'));
    stubMediaPlayback();

    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'DayViewWeekendVault' });
    await seedScheduleTemplate(ctx);
    await ctx.bridge.mutate({
      op: 'createCalendarEvent',
      input: {
        title: 'Winter Open House',
        startDate: '2026-12-12',
        startTime: '10:00',
        endTime: '12:00',
        color: 'sky',
      },
    });
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Pack display boards',
        dueDate: '2026-12-12',
      },
    });
    mountApp(ctx);

    await screen.findByTestId('timetable-day-view');
    expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Sat.*Dec 12, 2026/);
    expect(screen.getByTestId('day-view-weekend-banner')).toHaveTextContent(/weekend/i);
    await waitFor(() => {
      expect(screen.getByTestId('day-rail-events')).toHaveTextContent('Winter Open House');
      expect(screen.getByTestId('day-rail-todos')).toHaveTextContent('Pack display boards');
    });

    // Preview Monday jumps to Monday Dec 14, 2026
    await user.click(screen.getByTestId('preview-monday-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Mon.*Dec 14, 2026/);
    });
    expect(screen.queryByTestId('day-view-weekend-banner')).not.toBeInTheDocument();
  });

  it('renders expanded Lesson cards with aims, latest Lesson Reflection, inline Props, linked Asset Group, and ALL linked Assets including non-prep audio and text', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));
    stubMediaPlayback();

    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'DayViewLessonDetailsVault',
      seed: {
        themes: [{ key: 'winter', name: 'Winter', color: 'sky' }],
        lessons: [
          {
            key: 'snow',
            title: 'Snowflake Science',
            themeKeys: ['winter'],
            tags: ['Science'],
            props: ['Magnifying glasses', 'Black paper'],
            aimsMarkdown: '**Observe** six-sided crystal shapes and compare textures.',
          },
        ],
        fileAssets: [
          {
            key: 'sheet',
            filename: 'snowflake_sheet.pdf',
            title: 'Snowflake Sheet',
            content: '%PDF-1.4 sheet',
            lessonKey: 'snow',
          },
          {
            key: 'song',
            filename: 'winter_chimes.mp3',
            title: 'Winter Chimes',
            content: 'fake-mp3-audio-bytes',
            lessonKey: 'snow',
          },
          {
            key: 'groupPhoto',
            filename: 'crystal_example.png',
            title: 'Crystal Example Photo',
            content: 'fake-png-bytes',
          },
        ],
        textAssets: [
          {
            key: 'note',
            title: 'Teacher Talking Points',
            notesMarkdown: 'Ask how snow feels on mittens before going inside.',
            lessonKey: 'snow',
          },
        ],
      },
    });
    const template = await seedScheduleTemplate(ctx);

    // Link an Asset Group to the Lesson
    const group = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: { title: 'Crystal Visuals' },
    });
    await ctx.bridge.mutate({
      op: 'addAssetsToGroup',
      groupId: group.id,
      assetIds: [ctx.assets.groupPhoto.id],
    });
    await ctx.bridge.mutate({
      op: 'linkAssetGroupsToLesson',
      lessonId: ctx.lessons.snow.id,
      groupIds: [group.id],
    });

    // Seed two Lesson Reflections so we verify latest one displays
    await ctx.bridge.mutate({
      op: 'createLessonReflection',
      input: {
        lessonId: ctx.lessons.snow.id,
        taughtOn: '2026-12-01',
        signals: ['worked_well'],
        notes: 'Older reflection note.',
      },
    });
    await ctx.bridge.mutate({
      op: 'createLessonReflection',
      input: {
        lessonId: ctx.lessons.snow.id,
        taughtOn: '2026-12-08',
        signals: ['needs_tweak'],
        notes: 'Use warmer trays next time.',
      },
    });

    // Place Lesson on Wednesday Dec 9 Row 0
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-12-07',
        weekRowId: template.rows[0].id,
        weekday: 3,
        itemKind: 'lesson',
        itemId: ctx.lessons.snow.id,
      },
    });

    mountApp(ctx);

    await screen.findByTestId('timetable-day-view');
    const card = await screen.findByTestId('day-lesson-card');
    expect(within(card).getByText('Snowflake Science')).toBeInTheDocument();
    expect(within(card).getByText('Winter')).toBeInTheDocument();
    expect(within(card).getByText('Science')).toBeInTheDocument();

    await waitFor(() => {
      expect(within(card).getByTestId('day-lesson-aims')).toHaveTextContent(
        'Observe six-sided crystal shapes and compare textures.'
      );
      expect(within(card).getByTestId('day-lesson-aims').querySelector('strong')).toHaveTextContent(
        'Observe'
      );
      expect(within(card).getByTestId('day-lesson-latest-reflection')).toHaveTextContent(
        'Use warmer trays next time.'
      );
      expect(within(card).queryByText('Older reflection note.')).not.toBeInTheDocument();
      expect(within(card).getByTestId('day-lesson-props')).toHaveTextContent('Magnifying glasses');
      expect(within(card).getByTestId('day-lesson-props')).toHaveTextContent('Black paper');

      const assetsSection = within(card).getByTestId('day-lesson-assets');
      expect(within(assetsSection).getByText('Snowflake Sheet')).toBeInTheDocument();
      expect(within(assetsSection).getByText('Winter Chimes')).toBeInTheDocument();
      expect(within(assetsSection).getByText('Teacher Talking Points')).toBeInTheDocument();
      expect(within(assetsSection).getByText(/Ask how snow feels on mittens/)).toBeInTheDocument();
      expect(within(assetsSection).getByText('Crystal Visuals')).toBeInTheDocument();
      expect(within(assetsSection).getByText('Crystal Example Photo')).toBeInTheDocument();
    });

    // Right rail aggregates Day Props
    const propsRail = screen.getByTestId('day-rail-props');
    expect(propsRail).toHaveTextContent('Magnifying glasses');
    expect(propsRail).toHaveTextContent('Black paper');

    // Per-card collapse and expand
    await user.click(within(card).getByTestId('day-lesson-toggle-expand'));
    expect(within(card).queryByTestId('day-lesson-assets')).not.toBeInTheDocument();
    expect(card).toHaveTextContent('2 Props');
    expect(card).toHaveTextContent('4 Assets');
  });

  it('syncs inline and right-rail Day Prep Step toggles live with the weekday readiness strip', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));
    stubMediaPlayback();

    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'DayViewPrepSyncVault',
      seed: {
        lessons: [{ key: 'art', title: 'Snowflake Craft' }],
        fileAssets: [
          {
            key: 'template',
            filename: 'snowflake_template.pdf',
            title: 'Snowflake Template',
            content: '%PDF-1.4 template',
            lessonKey: 'art',
          },
        ],
      },
    });
    const template = await seedScheduleTemplate(ctx);
    await ctx.bridge.mutate({
      op: 'updateAssetPrepConfig',
      input: {
        assetId: ctx.assets.template.id,
        prepSteps: ['print', 'cut'],
        prepNoPrepNeeded: false,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-12-07',
        weekRowId: template.rows[0].id,
        weekday: 3,
        itemKind: 'lesson',
        itemId: ctx.lessons.art.id,
      },
    });
    mountApp(ctx);

    await screen.findByTestId('timetable-day-view');
    const wedTab = () =>
      screen
        .getAllByTestId('day-strip-tab')
        .find((el) => el.getAttribute('data-weekday') === '3')!;

    await waitFor(() => {
      expect(within(wedTab()).getByTestId('day-strip-readiness')).toHaveTextContent('2');
      expect(wedTab()).toHaveAttribute('data-prep-ready', 'false');
    });

    // Toggle "print" step inline on the Asset row
    const inlinePrintBtn = (await screen.findAllByTestId('day-asset-prep-step')).find(
      (btn) => btn.getAttribute('data-step') === 'print'
    )!;
    await user.click(inlinePrintBtn);

    await waitFor(() => {
      expect(within(wedTab()).getByTestId('day-strip-readiness')).toHaveTextContent('1');
      const railPrintBtn = screen
        .getAllByTestId('rail-prep-step')
        .find((btn) => btn.getAttribute('data-step') === 'print')!;
      expect(railPrintBtn).toHaveAttribute('aria-pressed', 'true');
    });

    // Toggle "cut" step from the right rail -> Wednesday becomes Ready
    const railCutBtn = screen
      .getAllByTestId('rail-prep-step')
      .find((btn) => btn.getAttribute('data-step') === 'cut')!;
    await user.click(railCutBtn);

    await waitFor(() => {
      expect(wedTab()).toHaveAttribute('data-prep-ready', 'true');
      expect(screen.getByTestId('day-rail-prep')).toHaveTextContent('Ready');
      expect(screen.getByTestId('day-rail-prep')).toHaveTextContent('2/2');
    });
  });

  it('hides Todos Due when empty, toggles checkable Todos when present, and never leaks Todos into Prep Checklists or Bundles (ADR-0013)', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));
    stubMediaPlayback();

    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'DayViewTodosIsolationVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Morning Circle' }],
        fileAssets: [
          {
            key: 'cards',
            filename: 'circle_cards.pdf',
            title: 'Circle Cards',
            content: '%PDF-1.4 cards',
            lessonKey: 'circle',
          },
        ],
      },
    });
    const template = await seedScheduleTemplate(ctx);
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-12-07',
        weekRowId: template.rows[0].id,
        weekday: 3,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });
    // Todo due on Thursday Dec 10 (NOT Wednesday Dec 9)
    await ctx.bridge.mutate({
      op: 'createCalendarTodo',
      input: {
        title: 'Order extra mittens',
        dueDate: '2026-12-10',
      },
    });
    mountApp(ctx);

    await screen.findByTestId('timetable-day-view');
    // Wednesday has 0 Todos -> card is completely hidden
    expect(screen.queryByTestId('day-rail-todos')).not.toBeInTheDocument();

    // Navigate to Thursday Dec 10 -> Todos Due Thu appears and is checkable
    await user.click(
      screen.getAllByTestId('day-strip-tab').find((el) => el.getAttribute('data-weekday') === '4')!
    );
    const todosCard = await screen.findByTestId('day-rail-todos');
    expect(todosCard).toHaveTextContent('Todos Due Thu');
    expect(todosCard).toHaveTextContent('1 open');
    const checkbox = within(todosCard).getByRole('checkbox', { name: /order extra mittens/i });
    expect(checkbox).not.toBeChecked();

    await user.click(checkbox);
    await waitFor(() => {
      expect(checkbox).toBeChecked();
      expect(screen.getByTestId('day-rail-todos')).toHaveTextContent('0 open');
    });

    // Verify Todo persists as completed in real Vault and never appears in Prep Checklist or Bundle
    const todos = await ctx.vault.query({ op: 'listCalendarTodos' });
    expect(todos.find((t) => t.title === 'Order extra mittens')?.completedAt).toBeTruthy();

    await user.click(screen.getByTestId('timetable-prep-drawer-toggle'));
    const prepDrawer = await screen.findByTestId('timetable-prep-drawer');
    expect(within(prepDrawer).queryByText('Order extra mittens')).not.toBeInTheDocument();

    const exportResult = await ctx.bridge.mutate({
      op: 'exportTimetableWeekBundle',
      weekStartDate: '2026-12-07',
    });
    const entryNames = readZipEntryNames(exportResult.zipPath);
    expect(entryNames).toContain('Weekly Prep Guide (2026-12-07).pdf');
    expect(entryNames.some((n) => n.endsWith('.txt'))).toBe(false);
    const pdfText = readZipTextEntry(exportResult.zipPath, 'Weekly Prep Guide (2026-12-07).pdf');
    expect(pdfText).not.toContain('Order extra mittens');
  });

  it('supports Quick Look trigger, mutually exclusive inline audio playback (stopping on day change), and Asset title inspect', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));

    const { playSpy, pauseSpy } = stubMediaPlayback();

    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'DayViewAssetActionsVault',
      seed: {
        fileAssets: [
          {
            key: 'pdf',
            filename: 'story_cards.pdf',
            title: 'Story Cards',
            content: '%PDF-1.4 story',
          },
          {
            key: 'audio1',
            filename: 'rain_track.mp3',
            title: 'Rain Track',
            content: 'mp3-one',
          },
          {
            key: 'audio2',
            filename: 'wind_track.mp3',
            title: 'Wind Track',
            content: 'mp3-two',
          },
        ],
      },
    });
    const template = await seedScheduleTemplate(ctx);
    for (const key of ['pdf', 'audio1', 'audio2'] as const) {
      await ctx.bridge.mutate({
        op: 'addTimetableSlotItem',
        input: {
          weekStartDate: '2026-12-07',
          weekRowId: template.rows[0].id,
          weekday: 3,
          itemKind: 'asset',
          itemId: ctx.assets[key].id,
        },
      });
    }
    mountApp(ctx);

    await screen.findByTestId('timetable-day-view');

    // Quick Look trigger
    const pdfRow = (await screen.findAllByTestId('day-asset-row')).find(
      (el) => el.getAttribute('data-asset-id') === ctx.assets.pdf.id
    )!;
    await user.click(within(pdfRow).getByTestId('day-asset-quicklook-btn'));
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.pdf.id]);

    // Audio mutual exclusion: playing audio1 then audio2 switches active clip
    const audio1Row = screen
      .getAllByTestId('day-asset-row')
      .find((el) => el.getAttribute('data-asset-id') === ctx.assets.audio1.id)!;
    const audio2Row = screen
      .getAllByTestId('day-asset-row')
      .find((el) => el.getAttribute('data-asset-id') === ctx.assets.audio2.id)!;
    const audio1Btn = within(audio1Row).getByTestId('day-asset-audio-toggle');
    const audio2Btn = within(audio2Row).getByTestId('day-asset-audio-toggle');

    await user.click(audio1Btn);
    expect(audio1Btn).toHaveAttribute('aria-pressed', 'true');
    expect(audio2Btn).toHaveAttribute('aria-pressed', 'false');
    expect(playSpy).toHaveBeenCalledTimes(1);

    await user.click(audio2Btn);
    expect(audio1Btn).toHaveAttribute('aria-pressed', 'false');
    expect(audio2Btn).toHaveAttribute('aria-pressed', 'true');
    expect(playSpy).toHaveBeenCalledTimes(2);

    // Changing day stops active playback
    const pauseCallsBefore = pauseSpy.mock.calls.length;
    await user.click(screen.getByRole('button', { name: /next day/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Thu.*Dec 10, 2026/);
      expect(pauseSpy.mock.calls.length).toBeGreaterThan(pauseCallsBefore);
    });

    // Return to Wednesday and click Asset title to open AssetInspectorDrawer
    await user.click(screen.getByRole('button', { name: /previous day/i }));
    const pdfRowAgain = (await screen.findAllByTestId('day-asset-row')).find(
      (el) => el.getAttribute('data-asset-id') === ctx.assets.pdf.id
    )!;
    await user.click(within(pdfRowAgain).getByTestId('day-asset-inspect-btn'));
    expect(await screen.findByTestId('asset-inspector-drawer')).toBeInTheDocument();
  });

  it('supports Day View planning actions: inline Slot note, placing from Unscheduled Tray, removing with undo, Day Off toggle, and ⌘P scoped to focused day', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    // Wednesday Dec 9, 2026
    vi.setSystemTime(new Date('2026-12-09T10:00:00'));
    stubMediaPlayback();

    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'DayViewPlanningActionsVault',
      seed: {
        lessons: [{ key: 'music', title: 'Rhythm Sticks' }],
        fileAssets: [
          {
            key: 'thuSheet',
            filename: 'thursday_sheet.pdf',
            title: 'Thursday Sheet',
            content: '%PDF-1.4 thu',
          },
        ],
      },
    });
    const template = await seedScheduleTemplate(ctx);
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-12-07',
        itemKind: 'lesson',
        itemId: ctx.lessons.music.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-12-07',
        weekRowId: template.rows[0].id,
        weekday: 4,
        itemKind: 'asset',
        itemId: ctx.assets.thuSheet.id,
      },
    });
    mountApp(ctx);

    await screen.findByTestId('timetable-day-view');

    // Inline Slot note on Circle Time (Row 0)
    const firstSlot = screen.getAllByTestId('day-slot-row')[0];
    await user.click(within(firstSlot).getByTestId('day-slot-note-btn'));
    const noteInput = within(firstSlot).getByTestId('day-slot-note-input');
    await user.type(noteInput, 'Bring floor cushions{Enter}');
    await waitFor(() => {
      expect(within(firstSlot).getByTestId('day-slot-freeform-note')).toHaveTextContent(
        'Bring floor cushions'
      );
    });

    // Place from Unscheduled Tray into open Slot
    const tray = screen.getByTestId('day-rail-unscheduled');
    expect(tray).toHaveTextContent('Rhythm Sticks');
    await user.click(within(tray).getByTestId('day-rail-place-unscheduled-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('day-lesson-card')).toHaveTextContent('Rhythm Sticks');
      expect(screen.getByTestId('day-rail-unscheduled')).toHaveTextContent('0 this week');
    });

    // Remove placed Lesson with undo toast
    await user.click(screen.getByRole('button', { name: /remove rhythm sticks from slot/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('day-lesson-card')).not.toBeInTheDocument();
    });
    await user.click(await screen.findByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('day-lesson-card')).toHaveTextContent('Rhythm Sticks');
    });

    // Add a Lesson to the second Slot via the inline + Add picker popover
    const secondSlot = screen.getAllByTestId('day-slot-row')[1];
    await user.click(within(secondSlot).getByTestId('day-slot-add-btn'));
    const picker = await screen.findByRole('dialog');
    await user.click(await within(picker).findByText('Rhythm Sticks'));
    await waitFor(() => {
      expect(screen.getAllByTestId('day-lesson-card')).toHaveLength(2);
    });

    // Navigate to Thursday Dec 10 and press ⌘P -> Print Batch modal scoped to Thursday
    await user.click(screen.getByRole('button', { name: /next day/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-day-date')).toHaveTextContent(/Thu.*Dec 10, 2026/);
    });
    await fireEvent.keyDown(window, { key: 'p', metaKey: true });
    const printModal = await screen.findByTestId('print-batch-modal');
    await waitFor(() => {
      expect(printModal).toHaveTextContent(/Thursday/i);
      expect(printModal).toHaveTextContent('Thursday Sheet');
    });
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('print-batch-modal')).not.toBeInTheDocument();
    });

    // Toggle Day Off on Thursday from header and clear from banner
    await user.click(screen.getByTestId('timetable-header-day-off-btn'));
    const popover = await screen.findByTestId('day-off-popover');
    await user.click(within(popover).getByRole('checkbox', { name: /mark as day off/i }));
    await user.type(within(popover).getByLabelText(/day off reason/i), 'Staff Training');
    await user.click(within(popover).getByRole('button', { name: /^save$/i }));

    const dayOffBanner = await screen.findByTestId('day-view-day-off-banner');
    expect(dayOffBanner).toHaveTextContent('Thursday is marked Day Off');
    expect(dayOffBanner).toHaveTextContent('Staff Training');

    await user.click(within(dayOffBanner).getByRole('button', { name: /clear day off/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('day-view-day-off-banner')).not.toBeInTheDocument();
    });
  });
});
