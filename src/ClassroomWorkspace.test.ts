import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { isSafeAvatarRelativePath } from './lib/types/classroomCatalog';
import { StdioVaultClient } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';

describe('Classroom workspace shell, Students roster, Learning Domains & Report Sections', () => {
  it('supports single Classroom sidebar entry, first-run setup, silent active-Class selection, starter Report Sections, and keyboard tab navigation', async () => {
    const user = userEvent.setup();
    await renderApp(App, { vaultName: 'ClassroomFirstRunVault' });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    const classroomButtons = within(nav).getAllByRole('button', { name: /classroom/i });
    expect(classroomButtons).toHaveLength(1);

    await user.click(classroomButtons[0]);

    // First-run setup card appears when Vault has zero Classes
    const setupCard = await screen.findByTestId('classroom-setup-card');
    expect(setupCard).toBeInTheDocument();

    // Fill Class + two initial Students in one step
    await user.type(within(setupCard).getByLabelText(/class name/i), 'K2 Bears');
    await user.type(within(setupCard).getByLabelText(/academic year/i), '2026-27');
    await user.type(within(setupCard).getByLabelText(/student 1 full name/i), 'Maya Chen');
    expect(within(setupCard).getByLabelText(/student 1 short name/i)).toHaveValue('Maya');
    await user.type(within(setupCard).getByLabelText(/student 1 pronouns/i), 'she/her');

    await user.click(within(setupCard).getByRole('button', { name: /add row/i }));
    await user.type(within(setupCard).getByLabelText(/student 2 full name/i), 'Leo Park');
    expect(within(setupCard).getByLabelText(/student 2 short name/i)).toHaveValue('Leo');
    await user.type(within(setupCard).getByLabelText(/student 2 pronouns/i), 'he/him');

    await user.click(within(setupCard).getByRole('button', { name: /^create class$/i }));

    // Students view loads with both initial Students and calm header (no Class name or switcher!)
    await screen.findByTestId('classroom-students-view');
    const header = screen.getByTestId('classroom-header');
    expect(within(header).getByRole('heading', { name: /^classroom$/i })).toBeInTheDocument();
    expect(within(header).queryByText(/K2 Bears/i)).not.toBeInTheDocument();
    expect(within(header).queryByRole('combobox')).not.toBeInTheDocument();

    // Top workspace tabs: Daily Log | Photo Activities | Students | Reports + keyboard Arrow navigation
    const studentsTab = within(header).getByRole('tab', { name: /students/i });
    const reportsTab = within(header).getByRole('tab', { name: /reports/i });
    const dailyLogTab = within(header).getByRole('tab', { name: /daily log/i });
    const photoActivitiesTab = within(header).getByRole('tab', { name: /photo activities/i });
    expect(studentsTab).toHaveAttribute('aria-selected', 'true');

    studentsTab.focus();
    await user.keyboard('{ArrowRight}');
    expect(reportsTab).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByTestId('classroom-report-studio-view')).toBeInTheDocument();

    await user.keyboard('{ArrowRight}');
    expect(dailyLogTab).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByTestId('classroom-daily-log-view')).toBeInTheDocument();

    await user.keyboard('{ArrowRight}');
    expect(photoActivitiesTab).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByTestId('classroom-photo-activities-view')).toBeInTheDocument();

    await user.click(reportsTab);
    // Reports placeholder exposes Configure Sections shortcut straight to Manage Class → Report Sections
    await user.click(screen.getByRole('button', { name: /configure sections/i }));
    const modal = await screen.findByTestId('manage-class-modal');
    const sectionsList = within(modal).getByTestId('report-sections-list');
    const sectionItems = within(sectionsList).getAllByRole('listitem');
    expect(sectionItems).toHaveLength(4);
    expect(sectionItems[0]).toHaveTextContent('Overview');
    expect(sectionItems[1]).toHaveTextContent('Social & Self-Help');
    expect(sectionItems[2]).toHaveTextContent('Motor Skills');
    expect(sectionItems[3]).toHaveTextContent('Language & Inquiry');

    // Verify starter domain mappings on Social & Self-Help
    expect(
      within(sectionItems[1]).getByRole('button', { name: /^social$/i })
    ).toHaveAttribute('aria-pressed', 'true');
    expect(
      within(sectionItems[1]).getByRole('button', { name: /^self-help$/i })
    ).toHaveAttribute('aria-pressed', 'true');
    expect(
      within(sectionItems[2]).getByRole('button', { name: /^motor$/i })
    ).toHaveAttribute('aria-pressed', 'true');
    expect(
      within(sectionItems[3]).getByRole('button', { name: /^language$/i })
    ).toHaveAttribute('aria-pressed', 'true');
    expect(
      within(sectionItems[3]).getByRole('button', { name: /^inquiry$/i })
    ).toHaveAttribute('aria-pressed', 'true');
    expect(
      within(sectionItems[3]).getByRole('button', { name: /^numeracy$/i })
    ).toHaveAttribute('aria-pressed', 'true');

    // Semesters tab is tucked quietly inside Manage Class; biometric UI remains out of this modal
    expect(within(modal).getByRole('tab', { name: /^semesters$/i })).toBeInTheDocument();
    expect(screen.queryByText(/face consent/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/face enrolment/i)).not.toBeInTheDocument();
  });

  it('manages Students roster, short_name uniqueness, slide-over Inspector, managed avatar upload/remove, archive/restore, and confirmed permanent delete', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ClassroomRosterUiVault' });

    const createdClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Owls', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Maya Chen',
        shortName: 'Maya',
        aliases: ['Mimi'],
        pronouns: 'she/her',
        avatarColor: 'rose',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));

    // Silent single-class auto-selection lands on Daily Log; switch to Students
    const header = await screen.findByTestId('classroom-header');
    const studentsTab = await within(header).findByRole('tab', { name: /students/i });
    expect(within(header).queryByText(/K2 Owls/i)).not.toBeInTheDocument();
    await user.click(studentsTab);

    const mayaRow = await screen.findByTestId(`student-row-${maya.id}`);
    expect(mayaRow).toHaveTextContent('Maya Chen');
    expect(mayaRow).toHaveTextContent('@Maya');
    expect(mayaRow).toHaveTextContent('Mimi');
    expect(mayaRow).toHaveTextContent('she/her');
    expect(screen.getByTestId(`student-window-count-${maya.id}`)).toHaveTextContent('0 / 3');

    // Add Student enforces case-insensitive short_name uniqueness via Rust
    await user.click(screen.getByTestId('add-student-button'));
    const addDialog = await screen.findByRole('dialog', { name: /add student/i });
    await user.type(within(addDialog).getByLabelText(/full name/i), 'Maya Lin');
    await user.clear(within(addDialog).getByLabelText(/@short name/i));
    await user.type(within(addDialog).getByLabelText(/@short name/i), 'maya');
    await user.click(within(addDialog).getByRole('button', { name: /^add student$/i }));

    expect(await within(addDialog).findByRole('alert')).toHaveTextContent(/already exists/i);

    // Fix short_name to unique value and save
    await user.clear(within(addDialog).getByLabelText(/@short name/i));
    await user.type(within(addDialog).getByLabelText(/@short name/i), 'MayaL');
    await user.type(within(addDialog).getByLabelText(/aliases/i), 'Linlin');
    await user.click(within(addDialog).getByRole('button', { name: /^add student$/i }));

    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /add student/i })).not.toBeInTheDocument();
      expect(screen.getByText('Maya Lin')).toBeInTheDocument();
    });

    // Click Maya Chen row -> open slide-over Student Inspector
    await user.click(within(mayaRow).getByRole('button', { name: /maya chen/i }));
    const inspector = await screen.findByTestId('student-inspector-drawer');
    expect(within(inspector).queryByText(/face consent/i)).not.toBeInTheDocument();

    // Edit details & save
    const aliasesInput = within(inspector).getByLabelText(/aliases/i);
    await user.clear(aliasesInput);
    await user.type(aliasesInput, 'Mimi, 小美');
    await user.click(within(inspector).getByRole('button', { name: /save changes/i }));

    await waitFor(() => {
      expect(screen.getByTestId(`student-row-${maya.id}`)).toHaveTextContent('小美');
    });

    // Upload managed avatar photo via native file picker & verify safe classroom_photos/avatars/ URL
    const avatarFile = await ctx.createFixtureFile('maya-portrait.png', {
      content: '\x89PNG\r\n\x1a\nportrait',
    });
    ctx.shell.queueImageFileResponse(avatarFile);
    await user.click(within(inspector).getByTestId('upload-student-avatar-button'));

    await waitFor(() => {
      const avatarImgs = within(inspector).getAllByAltText(/maya chen avatar/i);
      expect(avatarImgs.length).toBeGreaterThan(0);
      expect(avatarImgs[0].getAttribute('src')).toContain('classroom_photos%2Favatars%2F');
    });

    // Remove managed avatar photo -> routes removed file to Trash
    await user.click(within(inspector).getByTestId('remove-student-avatar-button'));
    await waitFor(() => {
      expect(within(inspector).queryByAltText(/maya chen avatar/i)).not.toBeInTheDocument();
    });
    expect((await ctx.trashedPaths()).length).toBe(1);

    // Primary removal action: Archive -> hidden by default, shown when toggled, then Restore
    await user.click(within(inspector).getByTestId('toggle-archive-student-button'));
    await waitFor(() => {
      expect(screen.queryByTestId(`student-row-${maya.id}`)).not.toBeInTheDocument();
    });

    const showArchivedToggle = screen.getByRole('checkbox', { name: /show archived/i });
    await user.click(showArchivedToggle);
    expect(await screen.findByTestId(`student-row-${maya.id}`)).toHaveTextContent('Archived');

    await user.click(within(inspector).getByTestId('toggle-archive-student-button'));
    await waitFor(() => {
      expect(within(inspector).getByTestId('toggle-archive-student-button')).toHaveTextContent(
        /archive student/i
      );
    });

    // Secondary removal action: Permanent Delete requires explicit confirmation dialog
    await user.click(within(inspector).getByTestId('delete-student-button'));
    const confirmDialog = await screen.findByRole('alertdialog');
    expect(confirmDialog).toBeInTheDocument();
    // Escape cancels confirmation without deleting
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId(`student-row-${maya.id}`)).toBeInTheDocument();

    // Confirm permanent deletion
    await user.click(within(inspector).getByTestId('delete-student-button'));
    const confirmDialog2 = await screen.findByRole('alertdialog');
    await user.click(within(confirmDialog2).getByTestId('confirm-delete-student-button'));

    await waitFor(() => {
      expect(screen.queryByTestId(`student-row-${maya.id}`)).not.toBeInTheDocument();
      expect(screen.queryByTestId('student-inspector-drawer')).not.toBeInTheDocument();
    });

    // Safe avatar path validator strictly blocks enrolments and traversal
    expect(isSafeAvatarRelativePath('classroom_photos/avatars/s1/tok/pic.png')).toBe(true);
    expect(isSafeAvatarRelativePath('classroom_photos/enrolments/f1/face.jpg')).toBe(false);
    expect(isSafeAvatarRelativePath('classroom_photos/avatars/../enrolments/f1/face.jpg')).toBe(
      false
    );
  });

  it('supports unobtrusive Manage Class administration (multi-class switch, sections reorder, domains CRUD) and live refresh preserving dirty inspector drafts', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ClassroomManageVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const classA = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const leo = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: classA.id,
        fullName: 'Leo Park',
        shortName: 'Leo',
        pronouns: 'he/him',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    await user.click(await screen.findByRole('tab', { name: /students/i }));

    // Open Manage Class ⋯ modal
    await user.click(screen.getByTestId('manage-class-button'));
    const modal = await screen.findByTestId('manage-class-modal');

    // Update radar target & Class name
    const classNameInput = within(modal).getByLabelText(/^class name$/i);
    await user.clear(classNameInput);
    await user.type(classNameInput, 'K2 Sunbears');
    const targetInput = within(modal).getByLabelText(/coverage radar target/i);
    await user.clear(targetInput);
    await user.type(targetInput, '5');
    await user.click(within(modal).getByRole('button', { name: /save class settings/i }));

    await waitFor(() => {
      expect(screen.getByTestId(`student-window-count-${leo.id}`)).toHaveTextContent('0 / 5');
    });

    // Create a second active Class -> Active Class switcher appears inside Manage Class (not header)
    await user.click(within(modal).getByRole('button', { name: /create new class/i }));
    await user.type(within(modal).getByLabelText(/new class name/i), 'K1 Foxes');
    await user.click(within(modal).getByRole('button', { name: /^create class$/i }));

    const switcher = await within(modal).findByLabelText(/active class/i);
    expect(switcher).toBeInTheDocument();
    expect(within(screen.getByTestId('classroom-header')).queryByRole('combobox')).not.toBeInTheDocument();

    // Switch back to K2 Sunbears
    await user.selectOptions(switcher, classA.id);
    await waitFor(() => {
      expect(screen.getByTestId(`student-row-${leo.id}`)).toBeInTheDocument();
    });

    // Report Sections tab: add custom section and move it up
    await user.click(within(modal).getByRole('tab', { name: /report sections/i }));
    await user.type(within(modal).getByLabelText(/new report section name/i), 'Phonics');
    await user.click(within(modal).getByRole('button', { name: /add section/i }));

    await waitFor(() => {
      const items = within(within(modal).getByTestId('report-sections-list')).getAllByRole(
        'listitem'
      );
      expect(items).toHaveLength(5);
      expect(items[4]).toHaveTextContent('Phonics');
    });

    await user.click(within(modal).getByRole('button', { name: /move phonics up/i }));
    await waitFor(() => {
      const items = within(within(modal).getByTestId('report-sections-list')).getAllByRole(
        'listitem'
      );
      expect(items[3]).toHaveTextContent('Phonics');
    });

    // Learning Domains tab: add, rename, and delete a domain
    await user.click(within(modal).getByRole('tab', { name: /learning domains/i }));
    await user.type(within(modal).getByLabelText(/new learning domain name/i), 'Music');
    await user.click(within(modal).getByRole('button', { name: /add domain/i }));

    const domainsList = within(modal).getByTestId('learning-domains-list');
    await waitFor(() => {
      expect(domainsList).toHaveTextContent('Music');
    });

    await user.click(within(modal).getByRole('button', { name: /delete domain music/i }));
    await waitFor(() => {
      expect(domainsList).not.toHaveTextContent('Music');
    });

    // Close Manage Class with Escape
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('manage-class-modal')).not.toBeInTheDocument();
    });

    // Open Leo Inspector and make an unsaved edit, then trigger an external SQLite write
    await user.click(within(screen.getByTestId(`student-row-${leo.id}`)).getByRole('button', { name: /leo park/i }));
    const inspector = await screen.findByTestId('student-inspector-drawer');
    const fullNameInput = within(inspector).getByLabelText(/full name/i);
    await user.type(fullNameInput, ' Jr.');
    expect(fullNameInput).toHaveValue('Leo Park Jr.');

    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });
      await externalClient.mutate({
        op: 'createStudent',
        input: {
          classId: classA.id,
          fullName: 'Hana Sato',
          shortName: 'Hana',
        },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();

    // New externally-added Student appears live, AND Leo's dirty unsaved input is preserved!
    await waitFor(() => {
      expect(screen.getByText('Hana Sato')).toBeInTheDocument();
    });
    expect(within(inspector).getByLabelText(/full name/i)).toHaveValue('Leo Park Jr.');
  });

  it('fixes S6 full-row Student click and Finding 13 Escape isolation between ManageClassModal and StudentInspectorDrawer', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'WorkspaceReviewFixesVault' });
    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: cls.id,
        fullName: 'Maya Chen',
        shortName: 'Maya',
        aliases: ['Mimi'],
        pronouns: 'she/her',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    await user.click(await screen.findByRole('tab', { name: /students/i }));

    // S6: Clicking the right-side Window Notes badge opens Student Inspector
    await user.click(await screen.findByTestId(`student-window-count-${maya.id}`));
    expect(await screen.findByTestId('student-inspector-drawer')).toBeInTheDocument();

    // Finding 13: Opening ManageClassModal over StudentInspectorDrawer -> Escape closes ONLY ManageClassModal
    await user.click(screen.getByTestId('manage-class-button'));
    expect(await screen.findByTestId('manage-class-modal')).toBeInTheDocument();

    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('manage-class-modal')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('student-inspector-drawer')).toBeInTheDocument();
  });
});
