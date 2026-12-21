import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { openLibraryAll, renderApp } from './test/testVaultHarness';

describe('Classroom Daily Log, Triple-Entry Quick Capture, Coverage Radar & Student Peek', () => {
  it('retries a failed query, locks pending edits and reveals a filtered save', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'DailyLogRecovery' });
    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    for (const name of ['Maya', 'Max']) {
      await ctx.bridge.mutate({
        op: 'createStudent',
        input: { classId: cls.id, fullName: name + ' Lee', shortName: name },
      });
    }

    const query = ctx.vault.query;
    let failedQueries = 0;
    ctx.vault.query = (request) => {
      if (request.op === 'listObservations') {
        failedQueries++;
        return Promise.reject(new Error('Disk unavailable'));
      }
      return query(request);
    };
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    const retry = await screen.findByRole('button', { name: 'Retry' });
    expect(screen.queryByTestId('daily-log-empty')).not.toBeInTheDocument();
    expect(failedQueries).toBe(1);
    ctx.vault.query = query;
    await user.click(retry);
    await screen.findByTestId('daily-log-empty');

    const quotes = screen.getByTestId('daily-log-filter-quotes');
    await user.click(quotes);
    await user.click(screen.getByTestId('daily-log-composer-collapsed'));
    const input = screen.getByTestId('daily-log-composer-input');
    await user.type(input, '@Ma');
    const list = await screen.findByRole('listbox', { name: 'Quick capture suggestions' });
    expect(input).toHaveAttribute('aria-controls', list.id);
    await user.keyboard('{ArrowDown}');
    expect(input).toHaveAttribute('aria-activedescendant',
      within(list).getByRole('option', { selected: true }).id);
    await user.clear(input);
    await user.type(input, '@Maya built a bridge');
    const bar = screen.getByTestId('daily-log-quick-capture');
    await user.click(within(bar).getByRole('button', { name: 'Now' }));
    await fireEvent.input(screen.getByLabelText('Observation time'), { target: { value: '10:30' } });
    expect(bar).toHaveTextContent('Today · 10:30');
    await waitFor(() => expect(screen.getByTestId('daily-log-composer-submit')).toBeEnabled());

    const mutate = ctx.vault.mutate;
    let resume!: () => void;
    const gate = new Promise<void>(resolve => { resume = resolve; });
    ctx.vault.mutate = async (request) => {
      if (request.op === 'createObservation') await gate;
      return mutate(request);
    };
    await user.click(screen.getByTestId('daily-log-composer-submit'));
    expect(screen.getByTestId('inline-capture-context-input')).toBeDisabled();
    expect(screen.getByTestId('inline-capture-toggle-quote')).toBeDisabled();
    resume();
    await within(bar).findByText('Logged for Maya');
    expect(quotes).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('daily-log-feed')).not.toHaveTextContent('built a bridge');
    await user.click(within(bar).getByRole('button', { name: 'View' }));
    const card = (await screen.findByText('built a bridge')).closest('article');
    await waitFor(() => expect(card).toHaveFocus());
    await user.click(input);
    await user.keyboard('{Escape}');
    expect(screen.getByTestId('daily-log-composer-collapsed')).toHaveFocus();
  });

  it('supports triple-entry quick capture (⌘K leading @, global ⌘J modal, inline Daily Log bar), Vim g-chords, and ⌘K Student/Observation search', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ClassroomTripleCaptureVault' });

    const createdClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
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
    const leoC = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Leo Chen',
        shortName: 'Leo C.',
        avatarColor: 'blue',
      },
    });
    const leoM = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Leo Martinez',
        shortName: 'Leo M.',
        avatarColor: 'teal',
      },
    });

    // Wait for Library to mount (we stay on Library during ⌘K @ and ⌘J!)
    await openLibraryAll();
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    expect(within(nav).getByRole('button', { name: /^all$/i })).toHaveAttribute(
      'aria-current',
      'page'
    );

    // 1. Entry Point A: ⌘K -> leading '@' flips into Quick Observation Capture and logs without leaving Library
    await fireEvent.keyDown(window, { key: 'k', metaKey: true });
    const palette = await screen.findByTestId('command-palette-modal');
    const paletteInput = within(palette).getByTestId('command-palette-input');
    await user.type(paletteInput, '@Maya built a tall rainbow tower #Social');

    expect(palette).toHaveAttribute('data-palette-mode', 'quickCapture');
    await waitFor(() => {
      expect(within(palette).getByTestId('quick-capture-clean-prose')).toHaveTextContent(
        'built a tall rainbow tower'
      );
      expect(within(palette).getByTestId('preview-student-pill')).toHaveTextContent('Maya');
      expect(within(palette).getByTestId('preview-domain-pill')).toHaveTextContent('#Social');
    });

    // Press Enter (dismissing autocomplete first if any) -> logs without navigating away
    await user.keyboard('{Escape}');
    await user.keyboard('{Enter}');

    await waitFor(() => {
      expect(screen.queryByTestId('command-palette-modal')).not.toBeInTheDocument();
    });
    // Still on Library (All)!
    expect(within(nav).getByRole('button', { name: /^all$/i })).toHaveAttribute(
      'aria-current',
      'page'
    );

    // 2. Entry Point B: Global ⌘J modal from Library -> whole-Class note with flags, Context, and date
    await fireEvent.keyDown(window, { key: 'j', metaKey: true });
    const modal = await screen.findByTestId('quick-capture-modal');
    await user.type(
      within(modal).getByTestId('quick-capture-modal-input'),
      'Everyone sang the tidy-up song together'
    );
    await waitFor(() => {
      expect(within(modal).getByTestId('preview-whole-class-pill')).toHaveTextContent(
        /whole class/i
      );
    });
    await user.click(within(modal).getByTestId('quick-capture-toggle-milestone'));
    await user.click(within(modal).getByTestId('quick-capture-toggle-starred'));
    await user.type(within(modal).getByTestId('quick-capture-context-input'), 'Cleanup time');
    await user.click(within(modal).getByTestId('quick-capture-modal-submit'));

    await waitFor(() => {
      expect(screen.queryByTestId('quick-capture-modal')).not.toBeInTheDocument();
    });

    // ⌘J also supports Unsorted mode (ready for Ticket 03) and increments sidebar badge
    await fireEvent.keyDown(window, { key: 'j', metaKey: true });
    const modal2 = await screen.findByTestId('quick-capture-modal');
    await user.click(within(modal2).getByTestId('quick-capture-mode-unsorted'));
    await user.type(
      within(modal2).getByTestId('quick-capture-modal-input'),
      'Hallway note to triage later'
    );
    await user.click(within(modal2).getByTestId('quick-capture-modal-submit'));

    await waitFor(() => {
      expect(screen.queryByTestId('quick-capture-modal')).not.toBeInTheDocument();
      expect(screen.getByTestId('classroom-unsorted-badge')).toHaveTextContent('1');
    });

    // 3. ⌘K Search indexes active Students & Observations
    await fireEvent.keyDown(window, { key: 'k', metaKey: true });
    const paletteSearch = await screen.findByTestId('command-palette-modal');
    await user.type(within(paletteSearch).getByTestId('command-palette-input'), 'rainbow tower');
    await waitFor(() => {
      expect(paletteSearch).toHaveTextContent(/built a tall rainbow tower/i);
    });
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('command-palette-modal')).not.toBeInTheDocument();
    });

    // 4. Vim g-chords: `g s` -> Students, `g r` -> Reports, `g l` -> Daily Log
    await fireEvent.keyDown(window, { key: 'g' });
    await fireEvent.keyDown(window, { key: 's' });
    await screen.findByTestId('classroom-students-view');

    await fireEvent.keyDown(window, { key: 'g' });
    await fireEvent.keyDown(window, { key: 'r' });
    await screen.findByTestId('classroom-report-studio-view');

    await fireEvent.keyDown(window, { key: 'g' });
    await fireEvent.keyDown(window, { key: 'l' });
    await screen.findByTestId('classroom-daily-log-view');

    // Both previously logged observations appear in Daily Log
    const feed = await screen.findByTestId('daily-log-feed');
    await waitFor(() => {
      expect(feed).toHaveTextContent('built a tall rainbow tower');
      expect(feed).toHaveTextContent('Everyone sang the tidy-up song together');
    });

    // 5. Entry Point C: Compact inline Daily Log composer with Rust ambiguity guardrail & unknown # prompt
    await user.click(screen.getByTestId('daily-log-composer-collapsed'));
    const inlineInput = await screen.findByTestId('daily-log-composer-input');
    await user.type(inlineInput, '@Leo painted a dragon #Drama #Playday');

    // Ambiguous @Leo shows 1-click candidate pills and blocks saving
    const ambigBox = await screen.findByTestId('quick-capture-ambiguous');
    expect(within(ambigBox).getByTestId(`disambiguate-candidate-${leoC.id}`)).toBeInTheDocument();
    expect(within(ambigBox).getByTestId(`disambiguate-candidate-${leoM.id}`)).toBeInTheDocument();
    expect(screen.getByTestId('daily-log-composer-submit')).toBeDisabled();

    // Unknown #Drama and #Playday show explicit prompts
    expect(await screen.findByTestId('create-unknown-domain-Drama')).toBeInTheDocument();
    expect(await screen.findByTestId('plain-text-unknown-domain-Playday')).toBeInTheDocument();

    // Resolve @Leo -> Leo C. with 1 click
    await user.click(within(ambigBox).getByTestId(`disambiguate-candidate-${leoC.id}`));
    await waitFor(() => {
      expect(screen.queryByTestId('quick-capture-ambiguous')).not.toBeInTheDocument();
    });

    // Create #Drama as a new Learning Domain, keep #Playday as plain text
    await user.click(screen.getByTestId('create-unknown-domain-Drama'));
    await waitFor(() => {
      expect(screen.queryByTestId('create-unknown-domain-Drama')).not.toBeInTheDocument();
    });
    await user.click(screen.getByTestId('plain-text-unknown-domain-Playday'));

    await waitFor(() => {
      expect(screen.queryByTestId('quick-capture-unknown-domain')).not.toBeInTheDocument();
      expect(screen.getByTestId('quick-capture-clean-prose')).toHaveTextContent(
        'painted a dragon Playday'
      );
      expect(screen.getByTestId('daily-log-composer-submit')).not.toBeDisabled();
    });

    await user.click(screen.getByTestId('daily-log-composer-submit'));

    await waitFor(() => {
      expect(screen.getByTestId('daily-log-feed')).toHaveTextContent('painted a dragon Playday');
      expect(screen.getByTestId('daily-log-feed')).toHaveTextContent('#Drama');
    });

    expect(await screen.findByText('Logged for Leo C.')).toBeInTheDocument();

    // Verify Maya's observation is attributed and Leo C.'s observation is attributed
    expect(screen.getByTestId(`radar-student-pill-${maya.id}`)).toHaveTextContent('1/3');
    expect(screen.getByTestId(`radar-student-pill-${leoC.id}`)).toHaveTextContent('1/3');
    expect(screen.getByTestId(`radar-student-pill-${leoM.id}`)).toHaveTextContent('0/3');
  });

  it('supports open-window Coverage Radar filters, Daily Log filters, inline edit/delete, Student Peek drawer, and live vault_db_watcher refresh', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ClassroomRadarPeekVault' });
    const vaultRoot = ctx.vaultInfo!.path;

    const createdClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Owls', academicYear: '2026-27', coverageRadarTarget: 2 },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Maya Chen',
        shortName: 'Maya',
        pronouns: 'she/her',
        avatarColor: 'violet',
      },
    });
    const leo = await ctx.bridge.mutate({
      op: 'createStudent',
      input: {
        classId: createdClass.id,
        fullName: 'Leo Park',
        shortName: 'Leo',
        pronouns: 'he/him',
        avatarColor: 'emerald',
      },
    });

    const today = new Date().toISOString().slice(0, 10);
    const quoteObs = await ctx.bridge.mutate({
      op: 'createObservation',
      input: {
        classId: createdClass.id,
        rawText: 'The clouds look like fluffy sheep!',
        studentIds: [maya.id],
        isQuote: true,
        isMilestone: false,
        starred: true,
        observedAt: `${today}T09:15:00Z`,
      },
    });
    const regularObs = await ctx.bridge.mutate({
      op: 'createObservation',
      input: {
        classId: createdClass.id,
        rawText: 'Zipped jacket without help',
        studentIds: [maya.id],
        isQuote: false,
        isMilestone: true,
        starred: false,
        observedAt: `${today}T10:00:00Z`,
      },
    });

    // Open Classroom -> Daily Log
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    await screen.findByTestId('classroom-daily-log-view');

    // Coverage Radar: Maya has 2/2 (met target, 1 quote), Leo has 0/2 (needs notes, 0 quotes)
    await waitFor(() => {
      expect(screen.getByTestId(`radar-student-pill-${maya.id}`)).toHaveTextContent('2/2');
      expect(screen.getByTestId(`radar-student-pill-${leo.id}`)).toHaveTextContent('0/2');
    });

    // Radar filter: Needs Notes shows only Leo
    await user.click(screen.getByTestId('radar-filter-needs_notes'));
    expect(screen.getByTestId(`radar-student-pill-${leo.id}`)).toBeInTheDocument();
    expect(screen.queryByTestId(`radar-student-pill-${maya.id}`)).not.toBeInTheDocument();

    // Radar filter: No Quote Yet shows only Leo
    await user.click(screen.getByTestId('radar-filter-no_quote'));
    expect(screen.getByTestId(`radar-student-pill-${leo.id}`)).toBeInTheDocument();
    expect(screen.queryByTestId(`radar-student-pill-${maya.id}`)).not.toBeInTheDocument();

    // Radar filter: All + switch window selector
    await user.click(screen.getByTestId('radar-filter-all'));
    await user.selectOptions(screen.getByTestId('coverage-radar-window-select'), 'last_14_days');
    expect(screen.getByTestId('coverage-radar-window-select')).toHaveValue('last_14_days');

    // Daily Log filter: Quotes only narrows feed to quoteObs
    await user.click(screen.getByTestId('daily-log-filter-quotes'));
    expect(screen.getByTestId('daily-log-filter-quotes')).toHaveAttribute('aria-pressed', 'true');
    await waitFor(() => {
      expect(screen.queryByRole('alert')).not.toBeInTheDocument();
      expect(screen.getByTestId(`observation-card-${quoteObs.id}`)).toBeInTheDocument();
      expect(screen.queryByTestId(`observation-card-${regularObs.id}`)).not.toBeInTheDocument();
    });
    await user.click(screen.getByTestId('daily-log-clear-filters'));
    await waitFor(() => {
      expect(screen.getByTestId(`observation-card-${regularObs.id}`)).toBeInTheDocument();
    });

    // Click Maya pill in Coverage Radar -> opens live right-hand Student Peek drawer
    await user.click(screen.getByTestId(`radar-student-pill-${maya.id}`));
    const peek = await screen.findByTestId('student-peek-drawer');
    await waitFor(() => {
      expect(within(peek).getByTestId('student-peek-window-count')).toHaveTextContent('2 / 2');
      expect(within(peek).getByTestId(`quote-unused-badge-${quoteObs.id}`)).toHaveTextContent(
        'Unused'
      );
    });

    // "+ Log for Maya" prefills and expands Daily Log inline composer without navigating away
    await user.click(within(peek).getByTestId('student-peek-log-button'));
    const inlineInput = await screen.findByTestId('daily-log-composer-input');
    expect(inlineInput).toHaveValue('@Maya ');
    await user.type(inlineInput, 'played outside');
    await user.type(screen.getByTestId('inline-capture-context-input'), 'Garden');
    await user.click(screen.getByTestId('inline-capture-toggle-quote'));
    await user.click(within(peek).getByTestId('student-peek-log-button'));
    await user.click(await screen.findByRole('button', { name: 'Start separate observation' }));
    expect(await screen.findByTestId('quick-capture-modal-input')).toHaveValue('@Maya ');
    expect(screen.getByTestId('quick-capture-context-input')).toHaveValue('');
    await user.keyboard('{Escape}');
    expect(inlineInput).toHaveValue('@Maya played outside');
    expect(screen.getByTestId('inline-capture-context-input')).toHaveValue('Garden');
    expect(screen.getByTestId('inline-capture-toggle-quote')).toHaveAttribute('aria-pressed', 'true');
    await user.clear(inlineInput);
    await user.type(inlineInput, 'played outside');
    await user.click(within(peek).getByTestId('student-peek-log-button'));
    await user.click(await screen.findByRole('button', { name: /Add @Maya to this note/ }));
    expect(inlineInput).toHaveValue('@Maya played outside');
    expect(inlineInput).toHaveFocus();

    // Inline Edit on regularObs, then simulate external vault_db_watcher write (e.g. iPhone sync / MCP)
    const feed = screen.getByTestId('daily-log-feed');
    const feedCard = within(feed).getByTestId(`observation-card-${regularObs.id}`);
    await user.click(within(feedCard).getByTestId(`edit-observation-button-${regularObs.id}`));
    const editTextarea = await within(feedCard).findByTestId(
      `edit-observation-text-${regularObs.id}`
    );
    await user.type(editTextarea, ' — proud smile!');
    expect(editTextarea).toHaveValue('Zipped jacket without help — proud smile!');

    // External process writes a new Observation for Leo
    const externalClient = new StdioVaultClient();
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });
      await externalClient.mutate({
        op: 'createObservation',
        input: {
          classId: createdClass.id,
          rawText: 'Synced note from iPhone about Leo reading quietly',
          studentIds: [leo.id],
          observedAt: `${today}T11:30:00Z`,
        },
      });
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();

    // Live refresh updates feed and Coverage Radar for Leo, AND preserves dirty inline edit on regularObs!
    await waitFor(() => {
      expect(feed).toHaveTextContent('Synced note from iPhone about Leo reading quietly');
      expect(screen.getByTestId(`radar-student-pill-${leo.id}`)).toHaveTextContent('1/2');
    });
    expect(
      within(within(feed).getByTestId(`observation-card-${regularObs.id}`)).getByTestId(
        `edit-observation-text-${regularObs.id}`
      )
    ).toHaveValue('Zipped jacket without help — proud smile!');

    // Save the edited observation
    await user.click(within(feed).getByTestId(`save-observation-${regularObs.id}`));
    await waitFor(() => {
      expect(within(feed).getByTestId(`observation-card-${regularObs.id}`)).toHaveTextContent(
        'Zipped jacket without help — proud smile!'
      );
    });

    // Confirmed delete on quoteObs
    const quoteCard = within(feed).getByTestId(`observation-card-${quoteObs.id}`);
    await user.click(within(quoteCard).getByTestId(`delete-observation-button-${quoteObs.id}`));
    await user.click(within(quoteCard).getByTestId(`confirm-delete-observation-yes-${quoteObs.id}`));
    await waitFor(() => {
      expect(within(feed).queryByTestId(`observation-card-${quoteObs.id}`)).not.toBeInTheDocument();
    });

    // "Open Monthly Report →" switches cleanly to Reports tab
    await user.click(within(peek).getByTestId('student-peek-open-report-button'));
    await screen.findByTestId('classroom-report-studio-view');
  });

  it('fixes S1 time-only observedAt, Finding 11 consumable prefill, S3 sticky Cmd+K quick capture, and Finding 17 Escape in ObservationCard', async () => {
    const { buildObservedAtValue, extractIsoDate, formatObservationTime, getLocalTodayIsoDate } =
      await import('./lib/utils/dailyLogFormat');

    // S1: time-only buildObservedAtValue defaults date to local today
    const timeOnly = buildObservedAtValue('', '14:30');
    expect(timeOnly).not.toBeNull();
    expect(timeOnly!.startsWith(`${getLocalTodayIsoDate()}T14:30:00`)).toBe(true);
    // S1: UTC timestamp converts to local date/time rather than slicing raw UTC
    const utcSample = '2026-04-15T23:45:00Z';
    const localSample = new Date(utcSample);
    expect(extractIsoDate(utcSample)).toBe(getLocalTodayIsoDate(localSample));
    expect(formatObservationTime(utcSample)).not.toBe('');

    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'DailyLogReviewFixesVault' });
    const createdClass = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 2 },
    });
    const maya = await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: createdClass.id, fullName: 'Maya Chen', shortName: 'Maya' },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    await screen.findByTestId('classroom-daily-log-view');

    // S3: Clicking "Keep as plain text" on leading unknown @mention inside Cmd+K keeps Quick Capture mode
    await user.keyboard('{Meta>}k{/Meta}');
    const palette = await screen.findByTestId('command-palette-modal');
    const paletteInput = within(palette).getByTestId('command-palette-input');
    await user.type(paletteInput, '@Ghost arrived early');
    const keepPlainBtn = await within(palette).findByTestId('unmatched-mention-plain-text');
    await user.click(keepPlainBtn);
    await waitFor(() => {
      expect(palette).toHaveAttribute('data-palette-mode', 'quickCapture');
      expect(paletteInput).toHaveValue('Ghost arrived early');
    });
    await user.keyboard('{Escape}');

    // Finding 11: Student Peek prefill is consumed once and does NOT re-expand after leaving & returning to Daily Log
    await user.click(await screen.findByTestId(`radar-student-pill-${maya.id}`));
    const peek = await screen.findByTestId('student-peek-drawer');
    await user.click(within(peek).getByTestId('student-peek-log-button'));
    const bar = screen.getByTestId('daily-log-quick-capture');
    await waitFor(() => {
      expect(bar).toHaveAttribute('data-expanded', 'true');
    });
    await user.click(within(bar).getByRole('button', { name: /^cancel$/i }));
    expect(bar).toHaveAttribute('data-expanded', 'false');
    expect(screen.getByTestId('daily-log-composer-collapsed')).toHaveFocus();

    // Switch to Students tab and back to Daily Log -> bar stays collapsed!
    await user.click(screen.getByRole('tab', { name: /students/i }));
    await screen.findByTestId('classroom-students-view');
    await user.click(screen.getByRole('tab', { name: /daily log/i }));
    const barReturned = await screen.findByTestId('daily-log-quick-capture');
    expect(barReturned).toHaveAttribute('data-expanded', 'false');
  });
});
