import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';

async function openClassroomReports(user: ReturnType<typeof userEvent.setup>) {
  const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
  await user.click(within(nav).getByRole('button', { name: /classroom/i }));
  const header = await screen.findByTestId('classroom-header');
  const reportsTab = await within(header).findByRole('tab', { name: /^reports$/i });
  await user.click(reportsTab);
  return screen.findByTestId('classroom-report-studio-view');
}

describe('Classroom Report Studio (real Rust stdio bridge)', () => {
  it('supports Start Report Cycle auto-chaining + overrides, Class Stepper, Section View <-> Full Markdown sync, export, Collation Groups, Unfold, Cite, Quote reuse warnings, and teacher_edited/Done lifecycle', async () => {
    const user = userEvent.setup();
    const clipboardSpy = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: clipboardSpy },
    });

    const ctx = await renderApp(App, { vaultName: 'ReportStudioFlowVault' });

    // Seed Class + starter domains/sections + two active Students
    const createdClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const workspace = await ctx.bridge.query({
      op: 'getClassroomWorkspace',
      input: { preferredClassId: createdClass.id },
    });
    const socialDomain = workspace.learningDomains.find((d) => d.name === 'Social')!;
    const motorDomain = workspace.learningDomains.find((d) => d.name === 'Motor')!;
    const socialSection = workspace.reportSections.find((s) => s.name === 'Social & Self-Help')!;
    const motorSection = workspace.reportSections.find((s) => s.name === 'Motor Skills')!;

    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Maya Chen',
        shortName: 'Maya',
        pronouns: 'she/her',
      },
    });
    await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Leo Park',
        shortName: 'Leo',
        pronouns: 'he/him',
      },
    });

    // Seed observations for Maya:
    // - oldQuote in September (cited in September report)
    // - social1 & social2 in October (for Progression grouping + Unfold)
    // - motorQuote in October (unused Quote)
    // - untaggedObs in October (Unmapped / General bucket)
    const oldQuote = await ctx.bridge.mutate({
      op: 'createObservation',
      input: {
        classId: createdClass.id,
        rawText: '"We can build a tall bridge together!"',
        studentIds: [maya.id],
        domainIds: [socialDomain.id],
        isQuote: true,
        observedAt: '2026-09-20T09:15:00Z',
      },
    });
    const social1 = await ctx.bridge.mutate({
      op: 'createObservation',
      input: {
        classId: createdClass.id,
        rawText: 'Invited a new classmate into block play.',
        studentIds: [maya.id],
        domainIds: [socialDomain.id],
        observedAt: '2026-10-05T10:00:00Z',
      },
    });
    const social2 = await ctx.bridge.mutate({
      op: 'createObservation',
      input: {
        classId: createdClass.id,
        rawText: 'Led cleanup turn-taking calmly without reminders.',
        studentIds: [maya.id],
        domainIds: [socialDomain.id],
        observedAt: '2026-10-18T11:30:00Z',
      },
    });
    const motorQuote = await ctx.bridge.mutate({
      op: 'createObservation',
      input: {
        classId: createdClass.id,
        rawText: '"Look, I cut around the whole star myself!"',
        studentIds: [maya.id],
        domainIds: [motorDomain.id],
        isQuote: true,
        observedAt: '2026-10-22T14:00:00Z',
      },
    });
    await ctx.bridge.mutate({
      op: 'createObservation',
      input: {
        classId: createdClass.id,
        rawText: 'Greeted every teacher warmly at morning drop-off.',
        studentIds: [maya.id],
        domainIds: [],
        observedAt: '2026-10-24T08:30:00Z',
      },
    });

    // Seed prior September report for Maya citing oldQuote (Leo has no prior report)
    await ctx.bridge.mutate({
      op: 'createMonthlyReport',
      input: {
        classId: createdClass.id,
        studentId: maya.id,
        periodStart: '2026-09-01',
        periodEnd: '2026-09-29',
        periodLabel: 'September 2026',
        status: 'done',
        draftText: '### Overview\n\nWarm start to September.',
        teacherEdited: true,
        usedObservationIds: [oldQuote.id],
      },
    });

    await openClassroomReports(user);

    // 1. Open Start Report Cycle modal and verify auto-chaining + per-student override
    const settings = await screen.findByRole('button', { name: 'Cycle settings' });
    await user.click(settings);
    await user.keyboard('{Escape}');
    expect(settings).toHaveFocus();
    await user.keyboard('{Enter}');
    await user.click(screen.getByTestId('start-report-cycle-button'));
    const modal = await screen.findByTestId('start-report-cycle-modal');

    const cutoffInput = within(modal).getByLabelText(/cutoff date/i);
    await fireEvent.input(cutoffInput, { target: { value: '2026-10-31' } });
    const labelInput = within(modal).getByLabelText(/period label/i);
    expect(labelInput).toHaveValue('October 2026');
    expect(within(modal).getByLabelText(/first-report start date/i)).toHaveValue('2026-10-01');
    await user.clear(labelInput);
    await user.type(labelInput, 'October 2026');
    const firstStartInput = within(modal).getByLabelText(/first-report start date/i);
    await fireEvent.input(firstStartInput, { target: { value: '2026-10-01' } });

    // Maya auto-chains to 2026-09-30 (day after 2026-09-29); Leo uses default 2026-10-01
    expect(within(modal).getByLabelText(/maya chen period start/i)).toHaveValue('2026-09-30');
    expect(within(modal).getByLabelText(/leo park period start/i)).toHaveValue('2026-10-01');

    // Override Leo's start date to 2026-10-03
    await fireEvent.input(within(modal).getByLabelText(/leo park period start/i), {
      target: { value: '2026-10-03' },
    });

    await user.click(within(modal).getByRole('button', { name: /start cycle \(2\)/i }));

    await waitFor(() => {
      expect(screen.queryByTestId('start-report-cycle-modal')).not.toBeInTheDocument();
    });

    // 2. Class Stepper & Cycle selector: Leo (1 of 2) -> step to Maya (2 of 2) via dropdown
    const stepper = await screen.findByTestId('report-class-stepper');
    expect(stepper).toHaveTextContent('Leo Park');
    expect(stepper).toHaveTextContent('(1 of 2)');
    await user.click(screen.getByRole('button', { name: 'Report dates and observations' }));
    expect(screen.getByLabelText(/report period start/i)).toHaveValue('2026-10-03');

    await user.click(screen.getByTestId('report-student-stepper-trigger'));
    const menu = await screen.findByTestId('report-student-stepper-menu');
    expect(menu).toHaveTextContent('Leo Park');
    expect(menu).toHaveTextContent('Maya Chen');
    await user.click(within(menu).getByRole('option', { name: /maya chen/i }));

    await waitFor(() => {
      expect(screen.getByTestId('report-class-stepper')).toHaveTextContent('Maya Chen');
      expect(screen.getByTestId('report-class-stepper')).toHaveTextContent('(2 of 2)');
    });
    await user.click(screen.getByRole('button', { name: 'Report dates and observations' }));
    expect(screen.getByLabelText(/report period start/i)).toHaveValue('2026-09-30');

    // 3. Widen Maya's report window to 2026-09-15 so oldQuote enters the window and shows warning badge
    await fireEvent.change(screen.getByLabelText(/report period start/i), {
      target: {value:'2026-11-01'},
    });
    expect(screen.getByText(/end date must be on or after/i)).toBeInTheDocument();
    await fireEvent.change(screen.getByLabelText(/report period start/i), {
      target: { value: '2026-09-15' },
    });

    await user.keyboard('{Escape}');
    const quoteWarning = await screen.findByTestId(`quote-reuse-warning-${oldQuote.id}`);
    expect(quoteWarning).toHaveTextContent('Used in September 2026');
    expect(screen.queryByTestId(`quote-reuse-warning-${motorQuote.id}`)).not.toBeInTheDocument();

    // Verify Unmapped / General bucket shows untagged observation
    const unmappedRow = screen.getByTestId('report-unmapped-section-row');
    expect(unmappedRow).toHaveTextContent('Greeted every teacher warmly at morning drop-off.');

    // 4. Cite an observation & create a Progression group with editable growth summary, then Unfold one
    const citeBtn = screen.getByTestId(`cite-obs-btn-${motorQuote.id}`);
    expect(citeBtn).toHaveAttribute('aria-pressed', 'false');
    await user.click(citeBtn);
    await waitFor(() => {
      expect(screen.getByTestId(`cite-obs-btn-${motorQuote.id}`)).toHaveAttribute(
        'aria-pressed',
        'true'
      );
    });

    const socialRow = screen.getByTestId(`report-section-row-${socialSection.id}`);
    const social1Card = within(socialRow).getByTestId(`report-obs-card-${social1.id}`);
    const social2Card = within(socialRow).getByTestId(`report-obs-card-${social2.id}`);
    await user.click(within(social1Card).getByRole('button', {name: /pin observation/i}));
    await user.click(within(socialRow).getByRole('button', {name: 'Unpin'}));
    await user.click(within(social1Card).getByRole('checkbox'));
    expect(within(socialRow).getByText(/select one more/i)).toBeInTheDocument();
    await user.click(within(social2Card).getByRole('checkbox'));

    await user.click(within(socialRow).getByRole('button', { name: /group as progression/i }));
    await user.type(
      within(socialRow).getByLabelText(/progression growth summary/i),
      'From inviting one peer to leading group cleanup.'
    );
    await user.click(within(socialRow).getByRole('button', { name: /create progression/i }));

    await waitFor(() => {
      expect(socialRow).toHaveTextContent('Progression (2)');
      expect(socialRow).toHaveTextContent('From inviting one peer to leading group cleanup.');
    });

    // Edit Progression growth summary inline
    await user.click(within(socialRow).getByRole('button', { name: /edit progression summary/i }));
    const editSummaryInput = within(socialRow).getByLabelText(/edit progression growth summary/i);
    await user.clear(editSummaryInput);
    await user.type(editSummaryInput, 'Steady social leadership across October.');
    await user.click(within(socialRow).getByRole('button', { name: /^save$/i }));
    await waitFor(() => {
      expect(socialRow).toHaveTextContent('Steady social leadership across October.');
    });

    await user.click(within(socialRow).getByRole('button', { name: 'Ungroup' }));
    const undo = await within(socialRow).findByRole('button', { name: 'Undo' });
    expect(socialRow).not.toHaveTextContent('Progression (2)');
    await user.click(undo);
    await waitFor(() => expect(socialRow).toHaveTextContent('Steady social leadership across October.'));

    // Unfold social2 -> durable override persists across switching away and back
    await user.click(within(socialRow).getByTestId(`unfold-obs-btn-${social2.id}`));
    await waitFor(() => {
      expect(within(socialRow).getByTestId(`unfolded-badge-${social2.id}`)).toBeInTheDocument();
      expect(socialRow).toHaveTextContent('Progression (1)');
    });

    // Also verify Duplicate Cluster grouping (oldQuote + unfolded social2)
    const oldQuoteCard = within(socialRow).getByTestId(`report-obs-card-${oldQuote.id}`);
    const unfoldedSocial2Card = within(socialRow).getByTestId(`report-obs-card-${social2.id}`);
    await user.click(within(oldQuoteCard).getByRole('checkbox'));
    await user.click(within(unfoldedSocial2Card).getByRole('checkbox'));
    await user.click(within(socialRow).getByRole('button', { name: /duplicate cluster/i }));
    await waitFor(() => {
      expect(socialRow).toHaveTextContent('Duplicate Cluster');
    });

    // Switch to Leo and back via ← / → stepper buttons; verify unfolded override persisted in SQLite
    await user.click(screen.getByRole('button', { name: /previous student/i }));
    await waitFor(() => {
      expect(screen.getByTestId('report-class-stepper')).toHaveTextContent('Leo Park');
    });
    await user.click(screen.getByRole('button', { name: /next student/i }));
    await waitFor(() => {
      expect(screen.getByTestId('report-class-stepper')).toHaveTextContent('Maya Chen');
      expect(screen.getByTestId(`unfolded-badge-${social2.id}`)).toBeInTheDocument();
    });

    // 5. Write narrative in Section View -> toggle to Full Markdown -> Copy Markdown & Plain Text
    const socialEditor = screen.getByTestId(`section-editor-${socialSection.id}`);
    await user.type(socialEditor, 'Maya showed **steady** leadership during group cleanup.');
    const motorEditor = screen.getByTestId(`section-editor-${motorSection.id}`);
    await user.type(motorEditor, 'Her scissor control improved rapidly.');

    await user.click(screen.getByTestId('toggle-full-markdown-btn'));
    const fullMarkdownEditor = await screen.findByTestId('full-markdown-editor');
    expect(fullMarkdownEditor).toHaveValue(
      [
        '### Social & Self-Help',
        '',
        'Maya showed **steady** leadership during group cleanup.',
        '',
        '### Motor Skills',
        '',
        'Her scissor control improved rapidly.',
      ].join('\n')
    );

    // Copy Markdown & Copy Plain Text
    await user.click(screen.getByRole('button', { name: 'Copy' }));
    await user.click(screen.getByTestId('copy-markdown-btn'));
    expect(clipboardSpy).toHaveBeenLastCalledWith(
      expect.stringContaining('### Social & Self-Help')
    );
    await user.click(screen.getByRole('button', { name: 'Copy' }));
    await user.click(screen.getByTestId('copy-plain-text-btn'));
    const plainTextArg = clipboardSpy.mock.calls.at(-1)?.[0] as string;
    expect(plainTextArg).not.toContain('###');
    expect(plainTextArg).not.toContain('**');
    expect(plainTextArg).toContain('Social & Self-Help');
    expect(plainTextArg).toContain('Maya showed steady leadership during group cleanup.');

    clipboardSpy.mockRejectedValueOnce(new Error('blocked'));
    await user.click(screen.getByRole('button', { name: 'Copy' }));
    await user.click(screen.getByTestId('copy-plain-text-btn'));
    expect(await screen.findByLabelText('Report to copy manually')).toHaveValue(plainTextArg);
    expect(screen.queryByTestId('copy-feedback-pill')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Dismiss' }));

    // Save Draft -> sets teacher_edited = true and status = draft
    await user.click(screen.getByTestId('save-report-draft-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('report-teacher-edited-badge')).toBeInTheDocument();
      expect(screen.getByTestId('report-class-stepper')).toHaveTextContent('draft');
    });

    // Mark Done ✓ -> status = done; Reopen -> back to draft
    await waitFor(() => expect(screen.getByTestId('toggle-report-done-btn')).toBeEnabled());
    await user.click(screen.getByTestId('toggle-report-done-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('report-class-stepper')).toHaveTextContent('done');
    });
    await waitFor(() => expect(screen.getByTestId('toggle-report-done-btn')).toBeEnabled());
    await user.click(screen.getByTestId('toggle-report-done-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('report-class-stepper')).toHaveTextContent('draft');
    });

    // Cycle / History selector switches back to September 2026 and preserves history
    const cycleSelect = screen.getByLabelText(/report cycle/i);
    await user.selectOptions(cycleSelect, 'label:september 2026');
    await waitFor(() => {
      expect(screen.getByTestId('full-markdown-editor')).toHaveValue(
        '### Overview\n\nWarm start to September.'
      );
    });
  });

  it('auto-refreshes clean reports on external vault.db updates and preserves unsaved keystrokes with an External update available banner when dirty', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ReportStudioLiveSyncVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const createdClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Owls', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    const workspace = await ctx.bridge.query({
      op: 'getClassroomWorkspace',
      input: { preferredClassId: createdClass.id },
    });
    const overviewSection = workspace.reportSections.find((s) => s.name === 'Overview')!;
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Maya Chen',
        shortName: 'Maya',
      },
    });
    const report = await ctx.bridge.mutate({
      op: 'createMonthlyReport',
      input: {
        classId: createdClass.id,
        studentId: maya.id,
        periodStart: '2026-10-01',
        periodEnd: '2026-10-31',
        periodLabel: 'October 2026',
        status: 'draft',
        draftText: '### Overview\n\nInitial clean draft.',
      },
    });

    await openClassroomReports(user);

    const overviewEditor = await screen.findByTestId(`section-editor-${overviewSection.id}`);
    expect(overviewEditor).toHaveValue('Initial clean draft.');

    // 1. Clean editor: external process updates draft_text -> vault-changed auto-refreshes immediately!
    const external1 = new StdioVaultClient();
    try {
      await external1.resetSession();
      await external1.session({ op: 'openVault', path: vaultRoot });
      await external1.mutate({
        op: 'updateMonthlyReport',
        input: {
          id: report.id,
          draftText: '### Overview\n\nDraft refreshed from MCP.',
        },
      });
    } finally {
      await external1.close();
    }

    ctx.shell.emitVaultChanged();

    await waitFor(() => {
      expect(screen.getByTestId(`section-editor-${overviewSection.id}`)).toHaveValue(
        'Draft refreshed from MCP.'
      );
    });
    expect(screen.queryByTestId('report-external-update-banner')).not.toBeInTheDocument();

    // 2. Dirty editor: teacher types unsaved edits, external process writes another update ->
    //    unsaved keystrokes stay untouched AND "External update available — Reload" banner appears!
    await user.type(
      screen.getByTestId(`section-editor-${overviewSection.id}`),
      ' Plus local teacher note.'
    );
    expect(screen.getByTestId(`section-editor-${overviewSection.id}`)).toHaveValue(
      'Draft refreshed from MCP. Plus local teacher note.'
    );

    const external2 = new StdioVaultClient();
    try {
      await external2.resetSession();
      await external2.session({ op: 'openVault', path: vaultRoot });
      await external2.mutate({
        op: 'updateMonthlyReport',
        input: {
          id: report.id,
          draftText: '### Overview\n\nBrand new external revision from iPhone/MCP.',
        },
      });
    } finally {
      await external2.close();
    }

    ctx.shell.emitVaultChanged();

    const banner = await screen.findByTestId('report-external-update-banner');
    expect(banner).toHaveTextContent(/external update available/i);
    // Unsaved keystrokes MUST NOT be clobbered!
    expect(screen.getByTestId(`section-editor-${overviewSection.id}`)).toHaveValue(
      'Draft refreshed from MCP. Plus local teacher note.'
    );

    await user.click(within(banner).getByRole('button', { name: 'Compare' }));
    expect((screen.getByLabelText('Incoming draft') as HTMLTextAreaElement).value).toContain('Brand new external revision');
    // Clicking Reload loads the fresh external revision and clears the banner
    await user.click(within(banner).getByRole('button', { name: /^reload$/i }));
    await waitFor(() => {
      expect(screen.getByTestId(`section-editor-${overviewSection.id}`)).toHaveValue(
        'Brand new external revision from iPhone/MCP.'
      );
      expect(screen.queryByTestId('report-external-update-banner')).not.toBeInTheDocument();
    });
    await user.click(screen.getByRole('button', { name: 'Restore my draft' }));
    expect(screen.getByTestId(`section-editor-${overviewSection.id}`)).toHaveValue(
      'Draft refreshed from MCP. Plus local teacher note.'
    );
  });

  it('fixes S7 flushing dirty draft on tab switch and S2 moving deleted section prose to Unsectioned', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ReportStudioReviewFixesVault' });

    const created = await ctx.bridge.mutate({
      op: 'createClassWithStudents',
      input: {
        name: 'K2 Bears',
        academicYear: '2026-27',
        coverageRadarTarget: 3,
        initialStudents: [{ fullName: 'Maya Chen', shortName: 'Maya', pronouns: 'she/her' }],
      },
    });
    const maya = created.students[0];
    const motorSection = created.reportSections.find((s) => s.name === 'Motor Skills')!;

    const report = await ctx.bridge.mutate({
      op: 'createMonthlyReport',
      input: {
        classId: created.class.id,
        studentId: maya.id,
        periodStart: '2026-10-01',
        periodEnd: '2026-10-31',
        periodLabel: 'October 2026',
        status: 'draft',
        draftText: '### Motor Skills\n\nMaya holds scissors smoothly.',
      },
    });

    await openClassroomReports(user);
    const motorEditor = await screen.findByTestId(`section-editor-${motorSection.id}`);
    expect(motorEditor).toHaveValue('Maya holds scissors smoothly.');

    ctx.vault.setFault('updateMonthlyReport', 'Disk full');
    await user.type(motorEditor, ' Still editing.');
    await user.click(screen.getByRole('tab', {name: /daily log/i}));
    expect(await screen.findByRole('button', {name: 'Retry save'})).toBeInTheDocument();
    expect(motorEditor).toHaveValue('Maya holds scissors smoothly. Still editing.');
    ctx.vault.clearFaults();
    await user.click(screen.getByRole('button', { name: 'Retry save' }));
    await waitFor(() => expect(screen.getByTestId('save-report-draft-btn')).toHaveTextContent('Saved'));
    await user.clear(motorEditor);
    await user.type(motorEditor, 'Maya holds scissors smoothly.');

    // S7: Dirty edits are flushed automatically when switching to Daily Log tab
    await user.type(motorEditor, ' Cuts along curves.');
    await user.click(screen.getByRole('tab', { name: /daily log/i }));
    await screen.findByTestId('classroom-daily-log-view');

    await waitFor(async () => {
      const detail = await ctx.bridge.query({
        op: 'getMonthlyReportDetail',
        reportId: report.id,
      });
      expect(detail.report.draftText).toContain('Cuts along curves.');
    });

    // Return to Reports tab, then delete Motor Skills section -> S2 moves prose to Unsectioned
    await user.click(screen.getByRole('tab', { name: /reports/i }));
    await screen.findByTestId(`section-editor-${motorSection.id}`);

    await ctx.bridge.mutate({
      op: 'deleteReportSection',
      sectionId: motorSection.id,
    });
    ctx.shell.emitVaultChanged();

    const unsectioned = await screen.findByTestId('section-editor-unsectioned');
    await waitFor(() => {
      expect(unsectioned).toHaveValue('### Motor Skills\n\nMaya holds scissors smoothly. Cuts along curves.');
    });
  });

  it('keeps newer edits during a delayed save and blocks navigation until the latest text saves', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ReportSaveRace' });
    const created = await ctx.bridge.mutate({
      op: 'createClassWithStudents',
      input: {
        name: 'K2', academicYear: '2026-27', coverageRadarTarget: 3,
        initialStudents: [{ fullName: 'Amy Lee', shortName: 'Amy' }, { fullName: 'Ben Kim', shortName: 'Ben' }],
      },
    });
    await ctx.bridge.mutate({
      op: 'startReportCycle',
      input: { classId: created.class.id, periodEnd: '2026-10-31',
        defaultFirstPeriodStart: '2026-10-01', studentOverrides: [] },
    });
    await openClassroomReports(user);
    const editor = await screen.findByRole('textbox', { name: 'Overview narrative' });
    await waitFor(() => expect(screen.getByTestId('toggle-report-done-btn')).toBeEnabled());
    await user.click(screen.getByTestId('toggle-report-done-btn'));
    expect(screen.getByText(/this report is empty/i)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.type(editor, 'First');
    let release!: () => void;
    const gate = new Promise<void>(resolve => { release = resolve; });
    const mutate = ctx.vault.mutate;
    let writes = 0;
    ctx.vault.mutate = async request => {
      if (request.op === 'updateMonthlyReport') {
        writes++;
        await gate;
      }
      return mutate(request);
    };
    await user.click(screen.getByRole('tab', { name: /daily log/i }));
    await user.type(editor, ' and second');
    release();
    await waitFor(() => expect(screen.getByTestId('save-report-draft-btn')).toBeEnabled());
    expect(editor).toHaveValue('First and second');
    expect(writes).toBe(1);
    await user.click(screen.getByRole('button', {name: 'Next unfinished'}));
    await waitFor(() => expect(screen.getByTestId('report-class-stepper')).toHaveTextContent('Ben Kim'));
    expect(writes).toBe(2);
    await user.click(screen.getByRole('button', {name:'Previous student'}));
    await waitFor(() => expect(screen.getByRole('textbox', {name: 'Overview narrative'})).toHaveValue('First and second'));
  });

  it('maps AI-drafted reports using ## headings into their matching Report Sections instead of Unmapped / General', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ReportAiHeadingMappingVault' });
    const created = await ctx.bridge.mutate({
      op: 'createClassWithStudents',
      input: {
        name: 'K2 Bears',
        academicYear: '2026-27',
        coverageRadarTarget: 3,
        initialStudents: [{ fullName: 'Abby Lin', shortName: 'Abby', pronouns: 'she/her' }],
      },
    });
    const abby = created.students[0];
    const overviewSection = created.reportSections.find((s) => s.name === 'Overview')!;
    const languageSection = created.reportSections.find((s) => s.name === 'Language & Inquiry')!;

    await ctx.bridge.mutate({
      op: 'createMonthlyReport',
      input: {
        classId: created.class.id,
        studentId: abby.id,
        periodStart: '2026-12-01',
        periodEnd: '2026-12-18',
        periodLabel: 'December 2026',
        status: 'draft',
        draftText: [
          '## Overview',
          'Abby had a wonderful December.',
          '',
          '## Language & Inquiry',
          'Abby asks curious questions in English and Chinese.',
        ].join('\n'),
      },
    });

    await openClassroomReports(user);

    await waitFor(() => {
      expect(screen.getByTestId(`section-editor-${overviewSection.id}`)).toHaveValue(
        'Abby had a wonderful December.'
      );
      expect(screen.getByTestId(`section-editor-${languageSection.id}`)).toHaveValue(
        'Abby asks curious questions in English and Chinese.'
      );
    });
    expect(screen.queryByTestId('report-unmapped-section-row')).not.toBeInTheDocument();
  });
});
