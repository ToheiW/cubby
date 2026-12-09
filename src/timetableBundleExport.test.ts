import path from 'node:path';
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { createTestVault, renderApp } from './test/testVaultHarness';
import { readZipEntryNames, readZipTextEntry } from './test/zipUtils';
import App from './App.svelte';

afterEach(() => {
  vi.useRealTimers();
});

async function seedStandardTemplate(ctx: Awaited<ReturnType<typeof renderApp>>) {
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
          slots: [],
        },
      ],
    },
  });
}

describe('Timetable — Weekly Bundle export & live WeChat size estimate', () => {
  it('updates live WeChat size tiers (green/amber/red), missing-file warnings, and skipped Day-off / hidden-row notices', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableSizeTierVault',
      seed: {
        lessons: [{ key: 'circle', title: 'Morning Circle', props: ['Tambourine'] }],
        fileAssets: [
          {
            key: 'mediumVideo',
            filename: 'circle_video.mp4',
            sizeBytes: 110 * 1024 * 1024,
          },
          {
            key: 'secondVideo',
            filename: 'craft_demo.mp4',
            sizeBytes: 105 * 1024 * 1024,
          },
          {
            key: 'missingAudio',
            filename: 'lost_song.mp3',
            content: 'ID3 lost',
            missingOnDisk: true,
          },
        ],
      },
    });
    const template = await seedStandardTemplate(ctx);
    const row0 = template.rows[0].id;

    // Schedule small Lesson on Monday -> green tier
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });
    // Schedule 110 MB video on Tuesday -> pushes estimate to amber (>= 100 MB)
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 2,
        itemKind: 'asset',
        itemId: ctx.assets.mediumVideo.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Amber tier initially (110 MB)
    const sizeIndicator = await screen.findByTestId('timetable-bundle-size-indicator');
    expect(sizeIndicator).toHaveAttribute('data-tier', 'amber');
    expect(sizeIndicator).toHaveTextContent(/approaching wechat limit/i);
    expect(screen.queryByTestId('timetable-excluded-items-notice')).not.toBeInTheDocument();

    // Mark Tuesday as Day Off via UI -> 110 MB video becomes excluded -> tier drops to green & skipped notice appears
    const tueHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '2')!;
    await user.click(within(tueHeader).getByRole('button', { name: /day off.*tuesday/i }));
    const popover = await screen.findByTestId('day-off-popover');
    await user.click(within(popover).getByRole('checkbox', { name: /mark as day off/i }));
    await user.type(within(popover).getByLabelText(/day off reason/i), 'Staff Prep');
    await user.click(within(popover).getByRole('button', { name: /^save$/i }));

    await waitFor(() => {
      expect(screen.getByTestId('timetable-bundle-size-indicator')).toHaveAttribute(
        'data-tier',
        'green'
      );
      expect(screen.getByTestId('timetable-bundle-size-indicator')).toHaveTextContent(
        /wechat ready/i
      );
      expect(screen.getByTestId('timetable-excluded-items-notice')).toHaveTextContent(
        /1 item.*skipped/i
      );
    });

    // Place both large videos (215 MB total) + missing audio into active Slots & Tray -> red tier + missing warning, Export stays enabled
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 3,
        itemKind: 'asset',
        itemId: ctx.assets.mediumVideo.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-03-09',
        itemKind: 'asset',
        itemId: ctx.assets.secondVideo.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-03-09',
        itemKind: 'asset',
        itemId: ctx.assets.missingAudio.id,
      },
    });

    // Navigate Next -> Previous (or Today) to refresh snapshot
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await user.click(screen.getByRole('button', { name: /^today$/i }));

    await waitFor(() => {
      const redIndicator = screen.getByTestId('timetable-bundle-size-indicator');
      expect(redIndicator).toHaveAttribute('data-tier', 'red');
      expect(redIndicator).toHaveTextContent(/over 200 mb wechat limit/i);
      const missingAlert = screen.getByTestId('timetable-bundle-missing-warnings');
      expect(missingAlert).toHaveTextContent(/1 missing asset skipped on export/i);
      expect(missingAlert).toHaveTextContent('lost_song.mp3');
    });

    // Clicking a standalone missing-Asset warning opens its Asset Inspector drawer
    const missingAlert = screen.getByTestId('timetable-bundle-missing-warnings');
    await user.click(within(missingAlert).getByRole('button', { name: /lost_song\.mp3/i }));
    const inspectorDialog = await screen.findByRole('dialog', { name: /lost_song/i });
    expect(inspectorDialog).toBeInTheDocument();
    await user.click(within(inspectorDialog).getByRole('button', { name: /close asset inspector/i }));

    const exportBtn = screen.getByRole('button', { name: /export week as bundle/i });
    expect(exportBtn).toBeEnabled();

    // Navigate to empty next week -> Export button is disabled with explanatory tooltip
    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      const disabledBtn = screen.getByRole('button', { name: /export week as bundle/i });
      expect(disabledBtn).toBeDisabled();
      expect(disabledBtn).toHaveAttribute(
        'title',
        'Schedule a Lesson, Asset, or Asset Group (or add one to the Unscheduled Tray) to export'
      );
    });
  });

  it('exports a deduplicated Monday-named weekly Bundle ZIP, verifies real archive contents, auto-suffixes collisions, and reveals in Finder', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableRealExportVault',
      exportDate: '2026-11-30',
      seed: {
        lessons: [
          {
            key: 'helloLesson',
            title: 'Hello Circle',
            aimsMarkdown: 'Greet everyone warmly.',
            props: ['Tambourine'],
          },
          {
            key: 'backupLesson',
            title: 'Indoor Backup',
            props: ['Paper cups'],
          },
          {
            key: 'holidayLesson',
            title: 'Skipped Holiday Lesson',
            props: ['Skipped Prop'],
          },
        ],
        textAssets: [
          {
            key: 'freezeText',
            title: 'Freeze Dance',
            notesMarkdown: 'Pause music every 10 seconds.',
          },
          {
            key: 'trayText',
            title: 'Transition Rhyme',
            notesMarkdown: 'Quiet footsteps in the hall.',
          },
        ],
        fileAssets: [
          {
            key: 'circlePdf',
            filename: 'circle_cards.pdf',
            content: '%PDF-1.4 circle cards',
            lessonKey: 'helloLesson',
          },
          {
            key: 'helloMp3',
            filename: 'hello_song.mp3',
            title: 'Hello Song',
            notesMarkdown: 'Wave hands during chorus.',
            content: 'ID3 hello audio',
          },
          {
            key: 'craftPdf',
            filename: 'leaf_cutout.pdf',
            content: '%PDF-1.4 leaf cutout',
          },
          {
            key: 'trayPdf',
            filename: 'coloring_sheet.pdf',
            content: '%PDF-1.4 coloring sheet',
          },
        ],
      },
    });
    const template = await seedStandardTemplate(ctx);
    const row0 = template.rows[0].id;

    const craftGroup = await ctx.bridge.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Leaf Craft Pack',
        assetIds: [ctx.assets.craftPdf.id],
        themeIds: [],
        tagNames: [],
      },
    });

    // Set week note
    await ctx.bridge.mutate({
      op: 'setTimetableWeekNote',
      input: {
        weekStartDate: '2026-03-09',
        note: 'Spring Theme Week',
      },
    });

    // Mon: Hello Circle + Hello Song + Freeze Dance + note
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.helloLesson.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.helloMp3.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 1,
        itemKind: 'asset',
        itemId: ctx.assets.freezeText.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'updateTimetableSlot',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 1,
        freeformNote: "Leo's Birthday",
      },
    });

    // Tue (Day Off): Skipped Holiday Lesson
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 2,
        itemKind: 'lesson',
        itemId: ctx.lessons.holidayLesson.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'setTimetableDayOff',
      input: {
        weekStartDate: '2026-03-09',
        weekday: 2,
        isDayOff: true,
        reason: 'National Day',
      },
    });

    // Wed: Repeat Hello Circle + Repeat Hello Song + Leaf Craft Pack
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 3,
        itemKind: 'lesson',
        itemId: ctx.lessons.helloLesson.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 3,
        itemKind: 'asset',
        itemId: ctx.assets.helloMp3.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 3,
        itemKind: 'assetGroup',
        itemId: craftGroup.id,
      },
    });

    // Unscheduled Tray: duplicate Hello Song + backupLesson + trayPdf + trayText
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-03-09',
        itemKind: 'asset',
        itemId: ctx.assets.helloMp3.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-03-09',
        itemKind: 'lesson',
        itemId: ctx.lessons.backupLesson.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-03-09',
        itemKind: 'asset',
        itemId: ctx.assets.trayPdf.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-03-09',
        itemKind: 'asset',
        itemId: ctx.assets.trayText.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Click Export Week as Bundle
    await user.click(screen.getByRole('button', { name: /export week as bundle/i }));

    await waitFor(() => {
      const successBanner = screen.getByTestId('timetable-bundle-export-success');
      expect(successBanner).toHaveTextContent('Exported Week_Prep_2026-03-09.zip');
    });

    const revealed = ctx.shell.getRevealedPaths();
    expect(revealed).toHaveLength(1);
    const zipPath = revealed[0];
    expect(path.basename(zipPath)).toBe('Week_Prep_2026-03-09.zip');

    // Inspect real ZIP archive structure and text contents
    const entryNames = readZipEntryNames(zipPath);
    expect(entryNames).toContain('00_Weekly_Timetable.txt');
    expect(entryNames).toContain('00_Weekly_Prop_Checklist.txt');
    expect(entryNames).toContain('01_Hello_Circle/00_Lesson_Notes.txt');
    expect(entryNames).toContain('01_Hello_Circle/circle_cards.pdf');
    expect(entryNames).toContain('Timetable_Assets/00_Asset_Notes.txt');
    expect(entryNames).toContain('Timetable_Assets/hello_song.mp3');
    expect(entryNames).toContain('Timetable_Assets/Leaf_Craft_Pack/leaf_cutout.pdf');
    expect(entryNames).toContain('Unscheduled_Assets/01_Indoor_Backup/00_Lesson_Notes.txt');
    expect(entryNames).toContain('Unscheduled_Assets/00_Asset_Notes.txt');
    expect(entryNames).toContain('Unscheduled_Assets/coloring_sheet.pdf');
    // Deduplicated & Day-off excluded
    expect(entryNames).not.toContain('Unscheduled_Assets/hello_song.mp3');
    expect(entryNames.some((n) => n.includes('Skipped_Holiday_Lesson'))).toBe(false);

    const timetableTxt = readZipTextEntry(zipPath, '00_Weekly_Timetable.txt');
    expect(timetableTxt).toContain('\r\n');
    expect(timetableTxt.replace(/\r\n/g, '')).not.toContain('\n');
    expect(timetableTxt).toContain('Spring Theme Week');
    expect(timetableTxt).toContain("Leo's Birthday");
    expect(timetableTxt).toContain('National Day');
    expect(timetableTxt).not.toContain('Skipped Holiday Lesson');
    expect(timetableTxt.match(/Hello Circle/g)?.length).toBe(2); // Mon + Wed
    expect(timetableTxt.match(/Hello Song/g)?.length).toBe(3); // Mon + Wed + Unscheduled

    const checklistTxt = readZipTextEntry(zipPath, '00_Weekly_Prop_Checklist.txt');
    expect(checklistTxt).toContain('[ ] Tambourine');
    expect(checklistTxt).toContain('Unscheduled');
    expect(checklistTxt).toContain('[ ] Paper cups');
    expect(checklistTxt).not.toContain('Skipped Prop');

    const timetableNotes = readZipTextEntry(zipPath, 'Timetable_Assets/00_Asset_Notes.txt');
    expect(timetableNotes).toContain('Hello Song (hello_song.mp3)');
    expect(timetableNotes).toContain('Freeze Dance');

    const unscheduledNotes = readZipTextEntry(zipPath, 'Unscheduled_Assets/00_Asset_Notes.txt');
    expect(unscheduledNotes).toContain('Transition Rhyme');

    // Second export auto-suffixes -2
    await user.click(screen.getByRole('button', { name: /export week as bundle/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-bundle-export-success')).toHaveTextContent(
        'Exported Week_Prep_2026-03-09-2.zip'
      );
    });
    expect(ctx.shell.getRevealedPaths()).toHaveLength(2);
    expect(path.basename(ctx.shell.getRevealedPaths()[1])).toBe('Week_Prep_2026-03-09-2.zip');
  });

  it('keeps the existing ad-hoc manual Bundle drawer completely intact in library views while hiding it on Timetable', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'ManualBundleCoexistVault',
      exportDate: '2026-11-30',
      seed: {
        lessons: [{ key: 'rain', title: 'Rainstorm Song', props: ['Rainstick'] }],
      },
    });
    await seedStandardTemplate(ctx);

    // Queue Rainstorm Song into the manual Bundle drawer from All Lessons
    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    const addBundleBtn = await screen.findByRole('button', {
      name: /add rainstorm song to bundle/i,
    });
    await user.click(addBundleBtn);
    await user.click(screen.getByRole('button', { name: /toggle bundle drawer/i }));

    const drawer = await screen.findByTestId('bundle-drawer');
    expect(within(drawer).getByText('Rainstorm Song')).toBeInTheDocument();

    // Switch to Timetable -> manual Bundle drawer hides cleanly
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');
    expect(screen.queryByTestId('bundle-drawer')).not.toBeInTheDocument();

    // Switch back to All -> manual Bundle drawer & queued Lesson remain intact and exportable
    await user.click(within(nav).getByRole('button', { name: /^all$/i }));
    const restoredDrawer = await screen.findByTestId('bundle-drawer');
    expect(within(restoredDrawer).getByText('Rainstorm Song')).toBeInTheDocument();

    await user.click(within(restoredDrawer).getByRole('button', { name: /export \.zip for wechat/i }));
    await waitFor(() => {
      expect(within(restoredDrawer).getByTestId('bundle-export-success')).toHaveTextContent(
        'Exported Week_Prep_2026-11-30.zip'
      );
    });
    expect(path.basename(ctx.shell.getRevealedPaths()[0])).toBe('Week_Prep_2026-11-30.zip');
  });

  it('tracks hidden-row skipped items cleanly and handles Finder reveal errors with retry', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'HiddenRowAndRevealVault',
      seed: {
        lessons: [{ key: 'onlyLesson', title: 'Morning Story' }],
      },
    });
    const template = await seedStandardTemplate(ctx);
    const row0 = template.rows[0].id;

    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.onlyLesson.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    expect(screen.getByRole('button', { name: /export week as bundle/i })).toBeEnabled();

    // Hide row 0 -> 1 item skipped, export disabled
    await user.click(
      screen.getByRole('button', { name: /row actions for 08:30–09:00 circle time/i })
    );
    const rowMenu = await screen.findByTestId('row-actions-menu');
    await user.click(
      within(rowMenu).getByRole('menuitem', { name: /hide row 08:30–09:00 circle time/i })
    );
    await waitFor(() => {
      expect(screen.getByTestId('timetable-excluded-items-notice')).toHaveTextContent(
        /1 item on day off \/ hidden rows skipped/i
      );
      expect(screen.getByRole('button', { name: /export week as bundle/i })).toBeDisabled();
    });

    // Restore row 0 -> skipped notice disappears, export re-enabled
    await user.click(screen.getByRole('button', { name: /restore row 08:30–09:00/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-excluded-items-notice')).not.toBeInTheDocument();
      expect(screen.getByRole('button', { name: /export week as bundle/i })).toBeEnabled();
    });

    // Simulate Finder reveal failure -> zip still created & success banner + retry button shown
    ctx.shell.setRevealPathError('Finder unavailable');
    await user.click(screen.getByRole('button', { name: /export week as bundle/i }));

    await waitFor(() => {
      expect(screen.getByTestId('timetable-bundle-export-success')).toHaveTextContent(
        'Exported Week_Prep_2026-03-09.zip'
      );
      expect(screen.getByTestId('timetable-bundle-export-error')).toHaveTextContent(
        /finder unavailable/i
      );
    });

    // Clear error and retry Reveal in Finder
    ctx.shell.setRevealPathError(null);
    await user.click(
      within(screen.getByTestId('timetable-bundle-export-success')).getByRole('button', {
        name: /reveal in finder/i,
      })
    );
    await waitFor(() => {
      expect(screen.queryByTestId('timetable-bundle-export-error')).not.toBeInTheDocument();
      expect(screen.getByTestId('timetable-bundle-export-success')).toHaveTextContent(
        /saved to downloads & revealed in finder/i
      );
    });
    expect(ctx.shell.getRevealedPaths()).toHaveLength(1);
  });

  it('does not leak an in-flight export success banner or error onto a newly navigated week', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'ExportWeekRaceVault',
      seed: {
        lessons: [{ key: 'onlyLesson', title: 'Monday Circle' }],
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
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: template.rows[0].id,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.onlyLesson.id,
      },
    });

    const createDeferred = () => {
      let resolve!: () => void;
      const promise = new Promise<void>((res) => {
        resolve = res;
      });
      return { promise, resolve };
    };

    let exportGate = createDeferred();
    let exportStarted = createDeferred();
    let failExport = false;

    const gatedVault: VaultClient = {
      session: (cmd) => ctx.vault.session(cmd),
      query: (q) => ctx.vault.query(q),
      async mutate(m) {
        if (m.op === 'exportTimetableWeekBundle') {
          exportStarted.resolve();
          await exportGate.promise;
          if (failExport) {
            throw new Error('Disk write error during export');
          }
        }
        return ctx.vault.mutate(m);
      },
    };

    render(App, { props: { vault: gatedVault, shell: ctx.shell, pdf: ctx.pdf } });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // 1. Start export on Mar 9 – 15, navigate to Mar 16 – 22 before export resolves
    await user.click(screen.getByRole('button', { name: /export week as bundle/i }));
    await exportStarted.promise;

    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });

    // Release the in-flight export -> success banner must NOT appear on Mar 16 – 22
    exportGate.resolve();
    await waitFor(() => {
      expect(ctx.shell.getRevealedPaths()).toHaveLength(1);
    });
    expect(screen.queryByTestId('timetable-bundle-export-success')).not.toBeInTheDocument();
    expect(screen.queryByTestId('timetable-bundle-export-error')).not.toBeInTheDocument();

    // 2. Navigate back to Mar 9 – 15, start a failing export, navigate away -> error must NOT leak onto Mar 16 – 22
    await user.click(screen.getByRole('button', { name: /^previous week$/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 9 – 13, 2026');
    });

    failExport = true;
    exportGate = createDeferred();
    exportStarted = createDeferred();

    await user.click(screen.getByRole('button', { name: /export week as bundle/i }));
    await exportStarted.promise;

    await user.click(screen.getByRole('button', { name: /next week/i }));
    await waitFor(() => {
      expect(screen.getByTestId('timetable-week-range')).toHaveTextContent('Mar 16 – 20, 2026');
    });

    exportGate.resolve();
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId('timetable-bundle-export-error')).not.toBeInTheDocument();
  });

  it('shows weekly teaching Slot readiness, portaled Props checklist preview excluding Days Off and hidden rows, and rich export summary', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableReadinessAndPropsVault',
      seed: {
        lessons: [
          {
            key: 'circle',
            title: 'Morning Circle',
            props: ['Tambourine', 'Scarves'],
          },
          {
            key: 'trayLesson',
            title: 'Rainy Day Backup',
            props: ['Paper cups'],
          },
          {
            key: 'dayOffLesson',
            title: 'Holiday Craft',
            props: ['Glitter glue'],
          },
          {
            key: 'hiddenRowLesson',
            title: 'Hidden Row Story',
            props: ['Story wand'],
          },
        ],
        fileAssets: [
          {
            key: 'circlePdf',
            filename: 'circle_plan.pdf',
            content: '%PDF-1.4 circle plan',
            lessonKey: 'circle',
          },
        ],
      },
    });

    // 5 weekdays x 3 rows: Circle Time (active), Snack (noPlanNeeded on all days), IB (active)
    const template = await ctx.bridge.mutate({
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
            startTime: '09:45',
            endTime: '10:00',
            defaultLabel: 'Snack',
            slots: [1, 2, 3, 4, 5].map((weekday) => ({
              weekday,
              labelOverride: null,
              noPlanNeeded: true,
            })),
          },
          {
            startTime: '10:30',
            endTime: '11:15',
            defaultLabel: 'IB',
            slots: [],
          },
        ],
      },
    });

    const circleRowId = template.rows[0].id;
    const ibRowId = template.rows[2].id;

    // Mon Circle Time: Morning Circle (2 Props)
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: circleRowId,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.circle.id,
      },
    });
    // Wed Circle Time: freeform note only -> counts as planned teaching Slot
    await ctx.bridge.mutate({
      op: 'updateTimetableSlot',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: circleRowId,
        weekday: 3,
        freeformNote: 'Guest reader visits',
      },
    });
    // Tue Circle Time (will become Day Off): Holiday Craft (Glitter glue)
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: circleRowId,
        weekday: 2,
        itemKind: 'lesson',
        itemId: ctx.lessons.dayOffLesson.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'setTimetableDayOff',
      input: {
        weekStartDate: '2026-03-09',
        weekday: 2,
        isDayOff: true,
        reason: 'Field Trip',
      },
    });
    // Mon IB (row will be hidden): Hidden Row Story (Story wand)
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: ibRowId,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.hiddenRowLesson.id,
      },
    });
    await ctx.bridge.mutate({
      op: 'hideTimetableWeekRow',
      input: {
        weekStartDate: '2026-03-09',
        rowId: ibRowId,
      },
    });
    // Unscheduled Tray: Rainy Day Backup (Paper cups)
    await ctx.bridge.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: '2026-03-09',
        itemKind: 'lesson',
        itemId: ctx.lessons.trayLesson.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Active teaching Slots: Circle Time row only (IB hidden, Snack noPlanNeeded), 4 non-Day-Off weekdays (Mon, Wed, Thu, Fri).
    // Planned: Mon (Lesson) + Wed (freeform note) => 2/4 Slots planned.
    const readiness = await screen.findByTestId('timetable-slot-readiness');
    expect(readiness).toHaveTextContent('2/4 Slots planned');

    // Props pill shows 3 Props (Tambourine, Scarves, Paper cups) — excluding Glitter glue (Day Off) and Story wand (hidden row)
    const propsTrigger = screen.getByTestId('timetable-props-preview-trigger');
    expect(propsTrigger).toHaveTextContent('3 Props');
    expect(propsTrigger).toHaveAttribute('aria-expanded', 'false');

    await user.click(propsTrigger);
    expect(propsTrigger).toHaveAttribute('aria-expanded', 'true');

    const propsPopover = await screen.findByTestId('timetable-props-popover');
    expect(propsPopover).toHaveAttribute('role', 'dialog');
    expect(propsPopover).toHaveTextContent('Morning Circle');
    expect(propsPopover).toHaveTextContent('Tambourine');
    expect(propsPopover).toHaveTextContent('Scarves');
    expect(propsPopover).toHaveTextContent('Rainy Day Backup');
    expect(propsPopover).toHaveTextContent('Unscheduled Tray');
    expect(propsPopover).toHaveTextContent('Paper cups');
    expect(propsPopover).not.toHaveTextContent('Holiday Craft');
    expect(propsPopover).not.toHaveTextContent('Glitter glue');
    expect(propsPopover).not.toHaveTextContent('Hidden Row Story');
    expect(propsPopover).not.toHaveTextContent('Story wand');
    expect(propsPopover).toHaveTextContent(/printable prop checklist/i);

    // Close Props preview popover and export Bundle -> verify rich export summary alongside Reveal in Finder
    await user.click(within(propsPopover).getByRole('button', { name: /close weekly props preview/i }));
    expect(screen.queryByTestId('timetable-props-popover')).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /export week as bundle/i }));

    await waitFor(() => {
      const successBanner = screen.getByTestId('timetable-bundle-export-success');
      expect(successBanner).toHaveTextContent('Exported Week_Prep_2026-03-09.zip');
      const summary = within(successBanner).getByTestId('timetable-bundle-export-summary');
      expect(summary).toHaveTextContent(/2 Lessons/i);
      expect(summary).toHaveTextContent(/1 Asset/i);
      expect(summary).toHaveTextContent(/3 Props/i);
      expect(summary).toHaveTextContent(/Prop checklist & weekly overview included/i);
      expect(successBanner).toHaveTextContent(/Saved to Downloads & revealed in Finder/i);
      expect(within(successBanner).getByRole('button', { name: /reveal in finder/i })).toBeInTheDocument();
    });
  });

  it('navigates to affected Lesson when clicking a missing-Asset warning and explains disabled Export when all placed items are on Days Off', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-03-11T10:00:00'));

    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'TimetableMissingWarningNavVault',
      seed: {
        lessons: [{ key: 'music', title: 'Music Circle' }],
        fileAssets: [
          {
            key: 'missingTrack',
            filename: 'missing_track.mp3',
            content: 'ID3 missing',
            lessonKey: 'music',
            missingOnDisk: true,
          },
        ],
      },
    });
    const template = await seedStandardTemplate(ctx);
    const row0 = template.rows[0].id;

    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: '2026-03-09',
        weekRowId: row0,
        weekday: 1,
        itemKind: 'lesson',
        itemId: ctx.lessons.music.id,
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /^timetable$/i }));
    await screen.findByTestId('timetable-grid');

    // Missing Asset warning links directly to the owning Lesson
    const missingAlert = await screen.findByTestId('timetable-bundle-missing-warnings');
    expect(missingAlert).toHaveTextContent(/1 missing asset skipped on export/i);
    await user.click(within(missingAlert).getByRole('button', { name: /missing_track\.mp3/i }));

    const backBtn = await screen.findByRole('button', { name: /back to timetable/i });
    expect(screen.getByDisplayValue('Music Circle')).toBeInTheDocument();
    await user.click(backBtn);
    await screen.findByTestId('timetable-grid');

    // Mark Monday as Day Off -> only placed item is now inactive, so Export is disabled with specific tooltip
    const monHeader = screen
      .getAllByTestId('timetable-day-header')
      .find((el) => el.getAttribute('data-weekday') === '1')!;
    await user.click(within(monHeader).getByRole('button', { name: /day off.*monday/i }));
    const popover = await screen.findByTestId('day-off-popover');
    await user.click(within(popover).getByRole('checkbox', { name: /mark as day off/i }));
    await user.click(within(popover).getByRole('button', { name: /^save$/i }));

    await waitFor(() => {
      const exportBtn = screen.getByRole('button', { name: /export week as bundle/i });
      expect(exportBtn).toBeDisabled();
      expect(exportBtn).toHaveAttribute(
        'title',
        'All placed items are currently on Days Off or hidden rows — restore a row or clear a Day Off to export'
      );
    });
  });
});
