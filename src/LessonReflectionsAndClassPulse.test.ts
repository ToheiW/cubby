import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { createTestVault } from './test/testVaultHarness';

describe('Lesson Reflections, Class Pulse & Learning Domain planning toggles (real Rust stdio bridge)', () => {
  it('supports Lesson Reflection CRUD, validation, count badges, and Escape cancel in Lesson Detail', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'LessonReflectionsDetailVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const lesson = await ctx.bridge.mutate({
      op: 'createLesson',
      input: { title: 'Garden Bug Hunt', themeIds: [] },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Garden Bug Hunt'));
    const section = await screen.findByTestId('lesson-reflections-section');
    expect(within(section).queryByTestId('lesson-reflections-count-badge')).not.toBeInTheDocument();

    // Open composer -> Save button disabled until at least 1 signal OR non-empty notes
    await user.click(within(section).getByTestId('add-reflection-btn'));
    const composer = await within(section).findByTestId('lesson-reflection-add-composer');
    const saveBtn = within(composer).getByRole('button', { name: /save reflection/i });
    expect(saveBtn).toBeDisabled();

    // Active Class is prefilled once Classroom workspace loads
    await waitFor(() => {
      expect(within(composer).getByLabelText(/^class$/i)).toHaveValue(cls.id);
    });

    // Escape cancels composer cleanly
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(within(section).queryByTestId('lesson-reflection-add-composer')).not.toBeInTheDocument();
    });

    // Reopen and add a reflection with signal chips + note
    await user.click(within(section).getByTestId('add-reflection-btn'));
    const composer2 = await within(section).findByTestId('lesson-reflection-add-composer');
    await user.click(within(composer2).getByRole('button', { name: /^worked well$/i }));
    await user.click(within(composer2).getByRole('button', { name: /^too long$/i }));
    const notesInput = within(composer2).getByLabelText(/reflection notes/i);
    await user.type(notesInput, 'Loved magnifying glasses; trim intro song.');
    const saveBtn2 = within(composer2).getByRole('button', { name: /save reflection/i });
    expect(saveBtn2).toBeEnabled();
    await user.click(saveBtn2);

    const item = await within(section).findByTestId('lesson-reflection-item');
    expect(item).toHaveTextContent('Worked well');
    expect(item).toHaveTextContent('Too long');
    expect(item).toHaveTextContent('K2 Bears');
    expect(item).toHaveTextContent('Loved magnifying glasses; trim intro song.');
    await waitFor(() => {
      expect(within(section).getByTestId('lesson-reflections-count-badge')).toHaveTextContent('1');
    });

    // Verify persisted in Rust Vault
    const persisted = await ctx.bridge.query({
      op: 'listLessonReflections',
      filter: { lessonId: lesson.id },
    });
    expect(persisted).toHaveLength(1);
    expect(persisted[0].signals).toEqual(['worked_well', 'too_long']);
    expect(persisted[0].classId).toBe(cls.id);

    // Edit reflection -> switch to Needs tweak + update notes
    await user.click(within(item).getByRole('button', { name: /edit reflection/i }));
    const editComposer = await within(section).findByTestId('lesson-reflection-edit-composer');
    await user.click(within(editComposer).getByRole('button', { name: /^too long$/i }));
    await user.click(within(editComposer).getByRole('button', { name: /^needs tweak$/i }));
    const editNotes = within(editComposer).getByLabelText(/reflection notes/i);
    await user.clear(editNotes);
    await user.type(editNotes, 'Keep intro to 3 minutes.');
    await user.click(within(editComposer).getByRole('button', { name: /save changes/i }));

    await waitFor(() => {
      const updatedItem = within(section).getByTestId('lesson-reflection-item');
      expect(updatedItem).toHaveTextContent('Worked well');
      expect(updatedItem).toHaveTextContent('Needs tweak');
      expect(updatedItem).not.toHaveTextContent('Too long');
      expect(updatedItem).toHaveTextContent('Keep intro to 3 minutes.');
    });

    // Confirm reflection count badge shows in Lesson Grid
    await user.click(screen.getByRole('button', { name: /back to/i }));
    const grid = await screen.findByTestId('lesson-grid');
    expect(within(grid).getByTestId('lesson-reflection-count')).toHaveTextContent('1');

    // Reopen and delete reflection (confirm step)
    await user.click(within(grid).getByRole('button', { name: /open garden bug hunt/i }));
    const sectionAfter = await screen.findByTestId('lesson-reflections-section');
    const itemAfter = await within(sectionAfter).findByTestId('lesson-reflection-item');
    await user.click(within(itemAfter).getByRole('button', { name: /delete reflection/i }));
    await user.click(within(itemAfter).getByRole('button', { name: /^delete$/i }));

    await waitFor(async () => {
      expect(within(sectionAfter).queryByTestId('lesson-reflection-item')).not.toBeInTheDocument();
      const remaining = await ctx.bridge.query({
        op: 'listLessonReflections',
        filter: { lessonId: lesson.id },
      });
      expect(remaining).toHaveLength(0);
    });
  });

  it('opens quick-reflect from a Timetable Slot prefilled with Lesson, Slot date, and active Class', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'TimetableQuickReflectVault' });

    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Owls', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const lesson = await ctx.bridge.mutate({
      op: 'createLesson',
      input: { title: 'Sound Jar Game', themeIds: [] },
    });

    await ctx.bridge.mutate({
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
        ],
      },
    });

    // Query active Timetable week via real Rust snapshot and place Lesson on Tuesday
    const snap = await ctx.bridge.query({
      op: 'getVaultSnapshot',
      input: { navSelection: { kind: 'timetable' } },
    });
    const activeWeek = snap.timetable!.week;
    const tuesday = activeWeek.days[1];
    await ctx.bridge.mutate({
      op: 'addTimetableSlotItem',
      input: {
        weekStartDate: activeWeek.weekStartDate,
        weekRowId: activeWeek.rows[0].id,
        weekday: tuesday.weekday,
        itemKind: 'lesson',
        itemId: lesson.id,
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // Navigate to Timetable
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /timetable/i }));
    await screen.findByTestId('timetable-grid');
    const chip = await screen.findByTestId('timetable-item-chip');

    // Click quiet Reflect button on the scheduled Lesson chip
    const reflectBtn = within(chip).getByTestId('chip-reflect-btn');
    await user.click(reflectBtn);

    const modal = await screen.findByTestId('lesson-reflection-modal');
    expect(modal).toHaveTextContent('Reflect on Sound Jar Game');

    const composer = within(modal).getByTestId('timetable-reflection-composer');
    const taughtOnInput = within(composer).getByLabelText(/taught on/i) as HTMLInputElement;
    expect(taughtOnInput.value).toBe(tuesday.date);
    await waitFor(() => {
      expect(within(composer).getByLabelText(/^class$/i)).toHaveValue(cls.id);
    });

    await user.click(within(composer).getByRole('button', { name: /^too easy$/i }));
    await user.type(within(composer).getByLabelText(/reflection notes/i), 'Add mystery rattles.');
    await user.click(within(composer).getByRole('button', { name: /save reflection/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('lesson-reflection-modal')).not.toBeInTheDocument();
    });

    // Persisted with the Slot date and active Class
    const saved = await ctx.bridge.query({
      op: 'listLessonReflections',
      filter: { lessonId: lesson.id },
    });
    expect(saved).toHaveLength(1);
    expect(saved[0].taughtOn).toBe(taughtOnInput.value);
    expect(saved[0].classId).toBe(cls.id);
    expect(saved[0].signals).toEqual(['too_easy']);

    // Chip now displays subtle reflection count
    await waitFor(() => {
      expect(screen.getByTestId('chip-reflection-count')).toHaveTextContent('1 note');
    });
  });

  it('edits Class Pulse with pinned Active Theme, shows age & stale nudge, and toggles Learning Domain AI planning', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'ClassPulseAndDomainsVault' });

    const theme = await ctx.bridge.mutate({
      op: 'createTheme',
      input: { name: 'Insects & Gardens', icon: 'leaf', color: 'emerald' },
    });
    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });

    // Enter Classroom workspace
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));

    const header = await screen.findByTestId('classroom-header');
    expect(within(header).queryByText(/K2 Bears/i)).not.toBeInTheDocument();

    // Open Class Pulse drawer
    const pulseBtn = await within(header).findByTestId('class-pulse-btn');
    await user.click(pulseBtn);

    const drawer = await screen.findByTestId('class-pulse-drawer');
    expect(within(drawer).getByTestId('class-pulse-mcp-tip')).toHaveTextContent(
      'refresh-class-pulse'
    );

    // Pin Active Theme + focus note + Markdown pulse
    await user.selectOptions(within(drawer).getByLabelText(/active theme/i), theme.id);
    await user.type(
      within(drawer).getByLabelText(/theme focus note/i),
      'Week 3 of 8 — ladybugs and habitats'
    );
    await user.type(
      within(drawer).getByLabelText(/class pulse markdown/i),
      '- Loves movement songs\n- 10 min seated focus sweet spot'
    );
    await user.click(within(drawer).getByRole('button', { name: /save class pulse/i }));

    await waitFor(() => {
      expect(within(drawer).getByTestId('class-pulse-age-badge')).toHaveTextContent(
        'Updated today'
      );
      expect(within(drawer).getByTestId('class-pulse-source-badge')).toHaveTextContent(
        'Teacher edited'
      );
      expect(within(drawer).getByRole('button', { name: /save class pulse/i })).toBeEnabled();
    });

    // Verify persisted in Rust Vault
    const savedPulse = await ctx.bridge.query({
      op: 'getClassPulse',
      classId: cls.id,
    });
    expect(savedPulse?.currentThemeId).toBe(theme.id);
    expect(savedPulse?.themeFocusNote).toBe('Week 3 of 8 — ladybugs and habitats');
    expect(savedPulse?.teacherEdited).toBe(true);
    expect(savedPulse?.bodyMarkdown).toContain('Loves movement songs');

    // Escape closes drawer and restores focus to button
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('class-pulse-drawer')).not.toBeInTheDocument();
    });
    expect(pulseBtn).toHaveFocus();

    // Simulate a 25-day stale pulse returned on workspace refresh to verify stale badge & nudge
    const origQuery = ctx.vault.query;
    ctx.vault.query = async (req) => {
      const res = await origQuery(req);
      if (req.op === 'getClassroomWorkspace') {
        const ws = res as Awaited<ReturnType<typeof origQuery>>;
        return {
          ...(ws as object),
          classPulse: savedPulse
            ? { ...savedPulse, ageDays: 25, isStale: true }
            : null,
        } as typeof res;
      }
      return res;
    };
    try {
      await user.click(await within(header).findByRole('tab', { name: /students/i }));
      await user.click(await screen.findByTestId('manage-class-button'));
      const modal = await screen.findByTestId('manage-class-modal');
      await user.click(within(modal).getByRole('tab', { name: /learning domains/i }));

      const domainsList = within(modal).getByTestId('learning-domains-list');
      const selfHelpToggle = within(domainsList).getByRole('switch', {
        name: /include self-help in ai planning/i,
      });
      const socialToggle = within(domainsList).getByRole('switch', {
        name: /include social in ai planning/i,
      });
      expect(selfHelpToggle).not.toBeChecked();
      expect(socialToggle).toBeChecked();

      // Toggle Self-Help ON -> persists to Rust and refreshes workspace
      await user.click(selfHelpToggle);
      await waitFor(async () => {
        const ws = await ctx.bridge.query({ op: 'getClassroomWorkspace', input: {} });
        const selfHelp = ws.learningDomains.find((d) => d.name.toLowerCase() === 'self-help');
        expect(selfHelp?.includeInPlanning).toBe(true);
      });

      await user.keyboard('{Escape}');
      await waitFor(() => {
        expect(screen.queryByTestId('manage-class-modal')).not.toBeInTheDocument();
      });

      // Stale indicator dot appears on Class Pulse button and nudge inside drawer
      await waitFor(() => {
        expect(screen.getByTestId('class-pulse-stale-dot')).toBeInTheDocument();
      });
      await user.click(screen.getByTestId('class-pulse-btn'));
      const staleDrawer = await screen.findByTestId('class-pulse-drawer');
      expect(within(staleDrawer).getByTestId('class-pulse-stale-nudge')).toHaveTextContent(
        /over 3 weeks old/i
      );
      expect(within(staleDrawer).getByTestId('class-pulse-age-badge')).toHaveTextContent(
        'Updated 25 days ago'
      );
    } finally {
      ctx.vault.query = origQuery;
    }

    // Close drawer and verify Settings -> Classroom also exposes Learning Domain toggles
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: /settings/i }));
    const settingsModal = await screen.findByRole('dialog');
    await user.click(within(settingsModal).getByRole('tab', { name: /^classroom$/i }));
    const settingsDomains = await within(settingsModal).findByTestId(
      'settings-learning-domains-list'
    );
    const settingsSelfHelp = within(settingsDomains).getByRole('switch', {
      name: /include self-help in ai planning/i,
    });
    expect(settingsSelfHelp).toBeChecked();
    await user.click(settingsSelfHelp);
    await waitFor(async () => {
      const ws = await ctx.bridge.query({ op: 'getClassroomWorkspace', input: {} });
      const selfHelp = ws.learningDomains.find((d) => d.name.toLowerCase() === 'self-help');
      expect(selfHelp?.includeInPlanning).toBe(false);
    });
  });
});
