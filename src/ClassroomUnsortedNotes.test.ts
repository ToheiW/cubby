import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { StdioVaultClient } from './test/stdioVaultClient';
import { renderApp } from './test/testVaultHarness';

describe('Classroom Unsorted Notes Inline Triage & Atomic Split', () => {
  it('supports sidebar badge, ⌘J Unsorted dump, Paste Raw Note, collapsible amber drawer, Convert with Rust guardrails, atomic Split, Dismiss, and live vault_db_watcher sync', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'ClassroomUnsortedUiVault' });
    const vaultRoot = ctx.vaultInfo!.path;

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

    // Initially no waiting unsorted notes -> badge is hidden
    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    expect(within(nav).queryByTestId('classroom-unsorted-badge')).not.toBeInTheDocument();

    // 1. ⌘J Quick Capture modal in Unsorted mode saves raw note directly (even with @Leo ambiguity)
    await fireEvent.keyDown(window, { key: 'j', metaKey: true });
    const modal = await screen.findByTestId('quick-capture-modal');
    await user.click(within(modal).getByTestId('quick-capture-mode-unsorted'));
    await user.type(
      within(modal).getByTestId('quick-capture-modal-input'),
      '@Leo shared puzzle pieces #Social'
    );
    await user.click(within(modal).getByTestId('quick-capture-modal-submit'));

    await waitFor(() => {
      expect(screen.queryByTestId('quick-capture-modal')).not.toBeInTheDocument();
      expect(within(nav).getByTestId('classroom-unsorted-badge')).toHaveTextContent('1');
    });

    // Navigate to Classroom -> Daily Log
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));
    await screen.findByTestId('classroom-daily-log-view');

    // Amber Unsorted Notes drawer shows the waiting note with source and timestamp
    const drawer = await screen.findByTestId('unsorted-notes-drawer');
    expect(drawer).toHaveAttribute('data-expanded', 'false');
    await user.click(within(drawer).getByRole('button', { name: /Review/ }));
    expect(drawer).toHaveAttribute('data-expanded', 'true');
    expect(drawer).toHaveTextContent('@Leo shared puzzle pieces #Social');
    expect(drawer).toHaveTextContent('Quick Capture');

    // Collapsible toggle collapses and re-expands the drawer
    await user.click(within(drawer).getByTestId('unsorted-drawer-toggle'));
    expect(drawer).toHaveAttribute('data-expanded', 'false');
    await user.click(within(drawer).getByTestId('unsorted-drawer-toggle'));
    expect(drawer).toHaveAttribute('data-expanded', 'true');

    // 2. Paste Raw Note inside Daily Log saves with manual_paste source
    await user.click(screen.getByTestId('paste-raw-note-button'));
    const pasteForm = await screen.findByTestId('paste-raw-note-form');
    await user.type(
      within(pasteForm).getByTestId('paste-raw-note-input'),
      '@Maya built a marble run #Motor\n@"Leo C." read picture book #Language'
    );
    await user.click(within(pasteForm).getByTestId('paste-raw-note-submit'));

    await waitFor(() => {
      expect(within(nav).getByTestId('classroom-unsorted-badge')).toHaveTextContent('2');
      expect(screen.getByTestId('unsorted-notes-drawer')).toHaveTextContent('Pasted Note');
    });

    // Fetch note IDs from Rust bridge to target specific cards cleanly
    const notesAfterPaste = await ctx.bridge.query({
      op: 'listUnsortedNotes',
      classId: createdClass.id,
    });
    expect(notesAfterPaste).toHaveLength(2);
    const convertNote = notesAfterPaste.find((n) => n.source === 'quick_capture')!;
    const splitNote = notesAfterPaste.find((n) => n.source === 'manual_paste')!;
    expect(convertNote).toBeDefined();
    expect(splitNote).toBeDefined();

    // 3. Convert workflow with Rust @Leo ambiguity guardrail
    const convertCard = within(screen.getByTestId('unsorted-notes-drawer')).getByTestId(
      `unsorted-note-card-${convertNote.id}`
    );
    await user.click(within(convertCard).getByTestId(`unsorted-convert-btn-${convertNote.id}`));

    const convertEditor = await within(convertCard).findByTestId('unsorted-convert-editor');
    const ambigBox = await within(convertEditor).findByTestId('quick-capture-ambiguous');
    expect(within(convertEditor).getByTestId('unsorted-convert-submit')).toBeDisabled();

    // Resolve @Leo -> Leo C. with 1 click
    await user.click(within(ambigBox).getByTestId(`disambiguate-candidate-${leoC.id}`));
    await waitFor(() => {
      expect(within(convertEditor).queryByTestId('quick-capture-ambiguous')).not.toBeInTheDocument();
      expect(within(convertEditor).getByTestId('quick-capture-clean-prose')).toHaveTextContent(
        'shared puzzle pieces'
      );
      expect(within(convertEditor).getByTestId('unsorted-convert-submit')).not.toBeDisabled();
    });

    // Also mark Quote and commit Convert
    await user.click(within(convertEditor).getByTestId('triage-toggle-quote-0'));
    await user.click(within(convertEditor).getByTestId('unsorted-convert-submit'));

    await waitFor(() => {
      expect(
        within(screen.getByTestId('unsorted-notes-drawer')).queryByTestId(
          `unsorted-note-card-${convertNote.id}`
        )
      ).not.toBeInTheDocument();
      expect(within(nav).getByTestId('classroom-unsorted-badge')).toHaveTextContent('1');
      expect(screen.getByTestId('daily-log-feed')).toHaveTextContent('shared puzzle pieces');
    });

    // 4. Atomic Split workflow on splitNote (with dirty preservation during external sync!)
    const splitCard = within(screen.getByTestId('unsorted-notes-drawer')).getByTestId(
      `unsorted-note-card-${splitNote.id}`
    );
    await user.click(within(splitCard).getByTestId(`unsorted-split-btn-${splitNote.id}`));

    const splitEditor = await within(splitCard).findByTestId('unsorted-split-editor');
    const draft0Input = within(splitEditor).getByTestId('triage-draft-input-0');
    const draft1Input = within(splitEditor).getByTestId('triage-draft-input-1');

    // Multiline paste auto-split into 2 drafts
    expect(draft0Input).toHaveValue('@Maya built a marble run #Motor');
    expect(draft1Input).toHaveValue('@"Leo C." read picture book #Language');

    // Wait for Rust analysis of both drafts
    await waitFor(() => {
      expect(within(splitEditor).getByTestId('unsorted-split-submit')).not.toBeDisabled();
    });

    // Add a 3rd draft, make it empty to verify split validation blocks invalid commit
    await user.click(within(splitEditor).getByTestId('unsorted-split-add-draft'));
    const draft2Input = await within(splitEditor).findByTestId('triage-draft-input-2');
    expect(within(splitEditor).getByTestId('unsorted-split-submit')).toBeDisabled();

    // Fill draft 2 for Leo M. (dirty draft before external sync!)
    await user.type(draft2Input, '@"Leo M." sorted counting bears');

    // Simulate external vault_db_watcher write (e.g., iPhone LAN sync or MCP captures an Unsorted Note)
    const externalClient = new StdioVaultClient();
    let syncedNoteId = '';
    try {
      await externalClient.resetSession();
      await externalClient.session({ op: 'openVault', path: vaultRoot });
      const synced = await externalClient.mutate({
        op: 'createUnsortedNote',
        input: {
          classId: createdClass.id,
          rawText: 'Voice note synced from iPhone',
          source: 'mcp',
        },
      });
      syncedNoteId = synced.id;
    } finally {
      await externalClient.close();
    }

    ctx.shell.emitVaultChanged();

    // Live refresh surfaces the new MCP/synced note AND bumps badge to 2, while preserving dirty Split editor!
    await waitFor(() => {
      expect(within(nav).getByTestId('classroom-unsorted-badge')).toHaveTextContent('2');
      expect(screen.getByTestId('unsorted-notes-drawer')).toHaveTextContent(
        'Voice note synced from iPhone'
      );
      expect(screen.getByTestId('unsorted-notes-drawer')).toHaveTextContent('MCP');
    });
    expect(within(splitEditor).getByTestId('triage-draft-input-2')).toHaveValue(
      '@"Leo M." sorted counting bears'
    );

    // Commit atomic 3-way split
    await waitFor(() => {
      expect(within(splitEditor).getByTestId('unsorted-split-submit')).not.toBeDisabled();
    });

    await user.click(within(splitEditor).getByTestId('unsorted-split-submit'));

    await waitFor(() => {
      expect(
        within(screen.getByTestId('unsorted-notes-drawer')).queryByTestId(
          `unsorted-note-card-${splitNote.id}`
        )
      ).not.toBeInTheDocument();
      expect(within(nav).getByTestId('classroom-unsorted-badge')).toHaveTextContent('1');
      const feed = screen.getByTestId('daily-log-feed');
      expect(feed).toHaveTextContent('built a marble run');
      expect(feed).toHaveTextContent('read picture book');
      expect(feed).toHaveTextContent('sorted counting bears');
    });

    // Coverage Radar updated for Maya, Leo C., and Leo M.
    expect(screen.getByTestId(`radar-student-pill-${maya.id}`)).toHaveTextContent('1/3');
    expect(screen.getByTestId(`radar-student-pill-${leoC.id}`)).toHaveTextContent('2/3');
    expect(screen.getByTestId(`radar-student-pill-${leoM.id}`)).toHaveTextContent('1/3');

    // 5. Dismiss removes the remaining Unsorted Note without creating an Observation
    const syncedCard = within(screen.getByTestId('unsorted-notes-drawer')).getByTestId(
      `unsorted-note-card-${syncedNoteId}`
    );
    const deleteNote = within(syncedCard).getByRole('button', { name: 'Delete note' });
    await user.click(deleteNote);
    expect(within(syncedCard).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    await user.keyboard('{Escape}');
    expect(deleteNote).toHaveFocus();
    await user.click(deleteNote);
    await user.click(within(syncedCard).getByRole('button', { name: 'Delete permanently' }));

    await waitFor(() => {
      expect(screen.queryByTestId('unsorted-notes-drawer')).not.toBeInTheDocument();
      expect(within(nav).queryByTestId('classroom-unsorted-badge')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('daily-log-feed')).not.toHaveTextContent(
      'Voice note synced from iPhone'
    );
  });

  it('fixes S8 re-analyzing sibling Split drafts when creating an unknown #domain in Draft 1', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, { vaultName: 'SplitDomainReviewFixesVault' });
    const cls = await ctx.bridge.mutate({
      op: 'createClass',
      input: { name: 'K2 Bears', academicYear: '2026-27', coverageRadarTarget: 3 },
    });
    await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Maya Chen', shortName: 'Maya' },
    });
    await ctx.bridge.mutate({
      op: 'createStudent',
      input: { classId: cls.id, fullName: 'Leo Park', shortName: 'Leo' },
    });
    const note = await ctx.bridge.mutate({
      op: 'createUnsortedNote',
      input: {
        classId: cls.id,
        rawText: '@Maya built a robot #Robotics\n@Leo coded the robot #Robotics',
        source: 'manual_paste',
      },
    });

    const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
    await user.click(within(nav).getByRole('button', { name: /classroom/i }));

    await user.click(await screen.findByTestId('unsorted-drawer-toggle'));
    await user.click(await screen.findByTestId(`unsorted-split-btn-${note.id}`));
    const splitEditor = await screen.findByTestId('unsorted-split-editor');
    const commitBtn = within(splitEditor).getByTestId('unsorted-split-submit');
    await waitFor(() => {
      expect(commitBtn).toBeDisabled();
    });

    // Click "+ Create #Robotics" in Draft 1 -> Draft 2 must re-analyze automatically and unblock Commit!
    const draft0 = within(splitEditor).getByTestId('triage-draft-card-0');
    await user.click(await within(draft0).findByTestId('create-unknown-domain-Robotics'));

    await waitFor(() => {
      expect(commitBtn).toBeEnabled();
    });
  });
});
