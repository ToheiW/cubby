import fs from 'node:fs';
import path from 'node:path';
import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { createVaultStore } from '$lib/store/vaultStore.svelte';
import { getCurrentWeekStartDate, shiftWeekStartDate } from '$lib/utils/timetableDate';
import { createTestVault, renderLibraryApp } from './test/testVaultHarness';

describe('Replace an Asset file (real Rust stdio bridge + Desktop UI)', () => {
  it('replaces a file via externalPath (same filename and cross-format), preserves metadata/links, resets current/future prep while preserving past weeks, and honors opt-out', async () => {
    const ctx = await createTestVault({
      seed: {
        themes: [{ key: 'weather', name: 'Weather', icon: 'cloud', color: 'sky' }],
        lessons: [{ key: 'rain', title: 'Raindrop Counting', themeKeys: ['weather'] }],
        fileAssets: [
          {
            key: 'sheet',
            filename: 'worksheet.pdf',
            content: '%PDF-1.4 original-worksheet-v1',
            title: 'Weather Counting Sheet',
            notesMarkdown: 'Laminate one set per table.',
            themeKeys: ['weather'],
            tagNames: ['Worksheet'],
            lessonKey: 'rain',
          },
        ],
      },
    });

    const asset = ctx.assets.sheet;
    const lesson = ctx.lessons.rain;

    // Set Already Made + schedule on past, current, and future Timetable Weeks with completed Prep Steps
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: {
        assetId: asset.id,
        prepSteps: ['Print', 'Laminate'],
        alreadyMade: true,
      },
    });

    const currentMonday = getCurrentWeekStartDate();
    const pastMonday = shiftWeekStartDate(currentMonday, -2);
    const futureMonday = shiftWeekStartDate(currentMonday, 1);

    for (const weekStartDate of [pastMonday, currentMonday, futureMonday]) {
      await ctx.vault.mutate({
        op: 'addTimetableUnscheduledItem',
        input: {
          weekStartDate,
          itemKind: 'asset',
          itemId: asset.id,
        },
      });
      await ctx.vault.mutate({
        op: 'toggleWeekAssetPrepStep',
        input: {
          weekStartDate,
          assetId: asset.id,
          step: 'Print',
          completed: true,
        },
      });
    }

    // 1. Preflight with same filename, different content
    const v2File = await ctx.createFixtureFile(path.join('v2', 'worksheet.pdf'), {
      content: '%PDF-1.4 revised-worksheet-v2-with-more-content',
    });

    const preflight = await ctx.vault.query({
      op: 'inspectAssetReplacement',
      input: {
        assetId: asset.id,
        source: { kind: 'externalPath', path: v2File },
      },
    });

    expect(preflight.isIdenticalToCurrent).toBe(false);
    expect(preflight.currentFilename).toBe('worksheet.pdf');
    expect(preflight.proposed.filename).toBe('worksheet.pdf');
    expect(preflight.alreadyMade).toBe(true);
    expect(preflight.affectedLessons).toHaveLength(1);
    expect(preflight.affectedLessons[0].lessonId).toBe(lesson.id);
    expect(preflight.activeTimetableWeekStarts).toEqual(
      expect.arrayContaining([currentMonday, futureMonday])
    );
    expect(preflight.activeTimetableWeekStarts).not.toContain(pastMonday);
    expect(preflight.completedPrepWeekStarts).toEqual(
      expect.arrayContaining([currentMonday, futureMonday])
    );
    expect(preflight.completedPrepWeekStarts).not.toContain(pastMonday);

    // 2. Replace with resetPrepProgress: false (opt-out) -> preserves alreadyMade and completed steps
    const optOutResult = await ctx.vault.mutate({
      op: 'replaceAssetFile',
      input: {
        assetId: asset.id,
        source: { kind: 'externalPath', path: v2File },
        resetPrepProgress: false,
      },
    });

    expect(optOutResult.unchanged).toBe(false);
    expect(optOutResult.asset.id).toBe(asset.id);
    expect(optOutResult.asset.title).toBe('Weather Counting Sheet');
    expect(optOutResult.asset.notesMarkdown).toBe('Laminate one set per table.');
    expect(optOutResult.asset.themeIds).toEqual([ctx.themes.weather.id]);
    expect(optOutResult.asset.tags.map((t) => t.name)).toEqual(['Worksheet']);
    expect(optOutResult.asset.lessonIds).toEqual([lesson.id]);
    expect(optOutResult.asset.alreadyMade).toBe(true);
    expect(optOutResult.clearedAlreadyMade).toBe(false);
    expect(optOutResult.resetPrepWeekStarts).toEqual([]);
    expect(optOutResult.asset.filename).toBe('worksheet.pdf');
    expect(fs.readFileSync(path.join(ctx.vaultInfo!.path, optOutResult.asset.relativePath!), 'utf8')).toBe(
      '%PDF-1.4 revised-worksheet-v2-with-more-content'
    );
    // Original file on disk outside Vault was copied (not deleted), old Vault file moved to Trash
    expect(fs.existsSync(v2File)).toBe(true);
    expect((await ctx.trashedPaths()).length).toBeGreaterThanOrEqual(1);

    // 3. Replace with changed extension/kind (pdf -> image) and default resetPrepProgress: true
    const v3Png = await ctx.createFixtureFile(path.join('v3', 'worksheet-visual.png'), {
      content: 'PNG-REVISED-VISUAL-CONTENT',
    });

    const resetResult = await ctx.vault.mutate({
      op: 'replaceAssetFile',
      input: {
        assetId: asset.id,
        source: { kind: 'externalPath', path: v3Png },
        resetPrepProgress: true,
      },
    });

    expect(resetResult.unchanged).toBe(false);
    expect(resetResult.asset.kind).toBe('image');
    expect(resetResult.asset.filename).toBe('worksheet-visual.png');
    expect(resetResult.asset.alreadyMade).toBe(false);
    expect(resetResult.clearedAlreadyMade).toBe(true);
    expect(resetResult.resetPrepWeekStarts).toEqual(
      expect.arrayContaining([currentMonday, futureMonday])
    );
    expect(resetResult.resetPrepWeekStarts).not.toContain(pastMonday);

    // Past week prep completion MUST be preserved; current & future cleared
    const pastChecklist = await ctx.vault.query({
      op: 'getTimetableWeekPrepChecklist',
      weekStartDate: pastMonday,
    });
    const pastItem = pastChecklist.items.find((i) => i.assetId === asset.id);
    expect(pastItem?.steps.find((s) => s.label === 'Print')?.isCompleted).toBe(true);

    const currentChecklist = await ctx.vault.query({
      op: 'getTimetableWeekPrepChecklist',
      weekStartDate: currentMonday,
    });
    const currentItem = currentChecklist.items.find((i) => i.assetId === asset.id);
    expect(currentItem?.steps.find((s) => s.label === 'Print')?.isCompleted).toBe(false);
  });

  it('detects multi-Lesson direct + Asset Group impact, self-identical no-op, and other-Asset duplicate matches', async () => {
    const ctx = await createTestVault({
      seed: {
        lessons: [
          { key: 'l1', title: 'Morning Circle' },
          { key: 'l2', title: 'Afternoon Craft' },
        ],
        fileAssets: [
          {
            key: 'primary',
            filename: 'cards.pdf',
            content: '%PDF-1.4 cards-original',
            title: 'Weather Flashcards',
            lessonKey: 'l1',
          },
          {
            key: 'other',
            filename: 'duplicate-target.pdf',
            content: '%PDF-1.4 shared-revision-bytes',
            title: 'Backup Flashcards',
          },
        ],
      },
    });

    // Put primary in an Asset Group linked to l2
    const group = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Weather Kit',
        assetIds: [ctx.assets.primary.id],
      },
    });
    await ctx.vault.mutate({
      op: 'linkAssetGroupsToLesson',
      lessonId: ctx.lessons.l2.id,
      groupIds: [group.id],
    });

    // Self-identical file check
    const sameFile = await ctx.createFixtureFile('same-cards.pdf', {
      content: '%PDF-1.4 cards-original',
    });
    const identicalPreflight = await ctx.vault.query({
      op: 'inspectAssetReplacement',
      input: {
        assetId: ctx.assets.primary.id,
        source: { kind: 'externalPath', path: sameFile },
      },
    });
    expect(identicalPreflight.isIdenticalToCurrent).toBe(true);
    expect(identicalPreflight.groupTitle).toBe('Weather Kit');
    expect(identicalPreflight.affectedLessons).toHaveLength(2);
    expect(identicalPreflight.affectedLessons.map((l) => l.title).sort()).toEqual([
      'Afternoon Craft',
      'Morning Circle',
    ]);
    const indirectLesson = identicalPreflight.affectedLessons.find(
      (l) => l.lessonId === ctx.lessons.l2.id
    );
    expect(indirectLesson?.linkedViaGroup).toBe(true);
    expect(indirectLesson?.linkedDirectly).toBe(false);

    // Committing self-identical replacement is a clean no-op
    const noopResult = await ctx.vault.mutate({
      op: 'replaceAssetFile',
      input: {
        assetId: ctx.assets.primary.id,
        source: { kind: 'externalPath', path: sameFile },
      },
    });
    expect(noopResult.unchanged).toBe(true);
    expect(await ctx.trashedPaths()).toEqual([]);

    // Other-Asset duplicate match heads-up (non-blocking)
    const dupFile = await ctx.createFixtureFile('dup-revision.pdf', {
      content: '%PDF-1.4 shared-revision-bytes',
    });
    const dupPreflight = await ctx.vault.query({
      op: 'inspectAssetReplacement',
      input: {
        assetId: ctx.assets.primary.id,
        source: { kind: 'externalPath', path: dupFile },
      },
    });
    expect(dupPreflight.isIdenticalToCurrent).toBe(false);
    expect(dupPreflight.matchingOtherAssets.map((m) => m.title)).toEqual(['Backup Flashcards']);
  });

  it('replaces an Asset file from the Asset Inspector UI with multi-Lesson warning, kind badge, prep checkbox, Escape cancel, and PDF cache invalidation', async () => {
    const ctx = await renderLibraryApp(App, {
      seed: {
        lessons: [
          { key: 'l1', title: 'Senses Exploration' },
          { key: 'l2', title: 'Friday Review' },
        ],
        textAssets: [{ key: 'note', title: 'Teacher Song Idea', notesMarkdown: 'Sing twice.' }],
        fileAssets: [
          {
            key: 'doc',
            filename: 'handout.docx',
            content: 'PK-original-docx-bytes',
            title: 'Senses Handout',
            lessonKeys: ['l1', 'l2'],
          },
          {
            key: 'other',
            filename: 'already-here.pdf',
            content: '%PDF-1.4 new-revised-pdf-bytes',
            title: 'Existing Revised Copy',
          },
        ],
      },
    });

    // Mark Already Made on the handout so the prep-reset checkbox appears
    await ctx.vault.mutate({
      op: 'updateAssetPrepConfig',
      input: {
        assetId: ctx.assets.doc.id,
        alreadyMade: true,
      },
    });

    // 1. Verify text-only Asset does NOT show Replace File…
    await fireEvent.click(await screen.findByText('Teacher Song Idea'));
    const textDrawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(textDrawer).queryByTestId('replace-asset-file-btn')).not.toBeInTheDocument();
    await fireEvent.click(within(textDrawer).getByRole('button', { name: 'Done' }));

    // 2. Open file-backed Asset in inspector
    await fireEvent.click(await screen.findByText('Senses Handout'));
    const drawer = await screen.findByTestId('asset-inspector-drawer');
    const replaceBtn = within(drawer).getByTestId('replace-asset-file-btn');

    // First test identical file -> disabled primary submit & friendly info notice
    const identicalCopy = await ctx.createFixtureFile('handout-same.docx', {
      content: 'PK-original-docx-bytes',
    });
    ctx.shell.queueFileResponse([identicalCopy]);
    replaceBtn.focus();
    expect(document.activeElement).toBe(replaceBtn);
    await fireEvent.click(replaceBtn);

    const identicalModal = await screen.findByTestId('replace-asset-file-modal');
    expect(identicalModal.contains(document.activeElement)).toBe(true);
    expect(within(identicalModal).getByTestId('replace-identical-notice')).toHaveTextContent(
      /identical to the current Asset file/i
    );
    expect(within(identicalModal).getByTestId('confirm-replace-asset-file-btn')).toBeDisabled();

    // Pressing Escape closes the modal WITHOUT closing the inspector drawer and restores focus to Replace File…
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('replace-asset-file-modal')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('asset-inspector-drawer')).toBeInTheDocument();
    expect(document.activeElement).toBe(replaceBtn);

    // 3. Now pick a revised PDF matching another Asset -> kind change badge, multi-Lesson warning, duplicate note, prep checkbox
    const revisedPdf = await ctx.createFixtureFile('handout-revised.pdf', {
      content: '%PDF-1.4 new-revised-pdf-bytes',
    });
    ctx.shell.queueFileResponse([revisedPdf]);
    await fireEvent.click(replaceBtn);

    const modal = await screen.findByTestId('replace-asset-file-modal');
    expect(within(modal).getByTestId('replace-file-comparison')).toHaveTextContent('handout.docx');
    expect(within(modal).getByTestId('replace-file-comparison')).toHaveTextContent(
      'handout-revised.pdf'
    );
    expect(within(modal).getByTestId('replace-kind-change-badge')).toHaveTextContent(/Office.*PDF/i);

    const multiWarning = within(modal).getByTestId('replace-multi-lesson-warning');
    expect(multiWarning).toHaveTextContent('Senses Exploration');
    expect(multiWarning).toHaveTextContent('Friday Review');

    expect(within(modal).getByTestId('replace-duplicate-match-note')).toHaveTextContent(
      'Existing Revised Copy'
    );

    const prepCheckbox = within(modal).getByTestId('replace-reset-prep-checkbox') as HTMLInputElement;
    expect(prepCheckbox.checked).toBe(true);

    // Confirm replacement
    ctx.pdf.invalidateAsset.mockClear();
    await fireEvent.click(within(modal).getByTestId('confirm-replace-asset-file-btn'));

    await waitFor(() => {
      expect(screen.queryByTestId('replace-asset-file-modal')).not.toBeInTheDocument();
    });

    // Inspector updates immediately to the new filename and PDF preview, cache invalidated, toast shown
    await waitFor(() => {
      expect(screen.getByTestId('asset-inspector-drawer')).toHaveTextContent('handout-revised.pdf');
    });
    expect(ctx.pdf.invalidateAsset).toHaveBeenCalledWith(ctx.assets.doc.id);
    expect(ctx.pdf.getPageCount).toHaveBeenCalledWith(
      expect.stringContaining('handout-revised.pdf?v='),
      expect.objectContaining({ cacheKey: expect.stringContaining('r1') })
    );
    expect(await screen.findByTestId('replace-asset-feedback-toast')).toHaveTextContent(
      /Replaced file for “Senses Handout”/i
    );
  });

  it('supports Update existing Asset… from Inbox Triage, filtering out text-only Assets and consuming the Inbox file', async () => {
    const ctx = await renderLibraryApp(App, {
      seed: {
        textAssets: [{ key: 'textOnly', title: 'Plain Text Prompt' }],
        fileAssets: [
          {
            key: 'poster',
            filename: 'seasons-v1.pdf',
            content: '%PDF-1.4 seasons-v1',
            title: 'Seasons Poster',
          },
        ],
      },
    });

    // Add a revised file into Inbox
    const inboxFile = await ctx.createFixtureFile('seasons-v2.pdf', {
      content: '%PDF-1.4 seasons-v2-updated',
    });
    await ctx.vault.mutate({
      op: 'addToInbox',
      input: { sourcePaths: [inboxFile] },
    });

    // Navigate to Inbox
    await fireEvent.click(screen.getByRole('button', { name: /^Inbox/i }));
    await waitFor(() => {
      expect(screen.getByTestId('inbox-queue')).toHaveTextContent('seasons-v2.pdf');
    });

    // Click "Update existing Asset…" -> Escape closes picker and restores focus
    const replaceExistingBtn = screen.getByTestId('inbox-replace-existing-btn');
    replaceExistingBtn.focus();
    await fireEvent.click(replaceExistingBtn);

    const initialPicker = await screen.findByTestId('replace-existing-asset-picker-modal');
    expect(initialPicker.contains(document.activeElement)).toBe(true);
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('replace-existing-asset-picker-modal')).not.toBeInTheDocument();
    });
    expect(document.activeElement).toBe(replaceExistingBtn);

    // Re-open picker and complete replacement
    await fireEvent.click(replaceExistingBtn);

    const picker = await screen.findByTestId('replace-existing-asset-picker-modal');
    await waitFor(() => {
      expect(within(picker).getByText('Seasons Poster')).toBeInTheDocument();
    });
    // Text-only Assets must be excluded
    expect(within(picker).queryByText('Plain Text Prompt')).not.toBeInTheDocument();

    // Search narrows down to Seasons Poster and selecting opens confirmation modal
    await fireEvent.input(within(picker).getByTestId('replace-asset-picker-search'), {
      target: { value: 'Seasons' },
    });
    await fireEvent.click(within(picker).getByText('Seasons Poster'));

    const confirmModal = await screen.findByTestId('replace-asset-file-modal');
    expect(within(confirmModal).getByTestId('replace-file-comparison')).toHaveTextContent(
      'seasons-v1.pdf'
    );
    expect(within(confirmModal).getByTestId('replace-file-comparison')).toHaveTextContent(
      'seasons-v2.pdf'
    );
    // No prep state set -> checkbox should NOT appear
    expect(within(confirmModal).queryByTestId('replace-reset-prep-checkbox')).not.toBeInTheDocument();

    await fireEvent.click(within(confirmModal).getByTestId('confirm-replace-asset-file-btn'));

    // Modal closes, Inbox item is consumed (Inbox now empty), toast shown, and Asset points to seasons-v2.pdf
    await waitFor(() => {
      expect(screen.queryByTestId('replace-asset-file-modal')).not.toBeInTheDocument();
      expect(screen.getByText('Your Inbox is empty')).toBeInTheDocument();
    });

    expect(await screen.findByTestId('replace-asset-feedback-toast')).toHaveTextContent(
      /Moved from Inbox/i
    );

    const snap = await ctx.vault.query({ op: 'getVaultSnapshot' });
    const updatedPoster = snap.assets.find((a) => a.id === ctx.assets.poster.id);
    expect(updatedPoster?.filename).toBe('seasons-v2.pdf');
    expect(snap.inboxItems).toHaveLength(0);
    expect(
      fs.existsSync(path.join(ctx.vaultInfo!.path, 'inbox', 'seasons-v2.pdf'))
    ).toBe(false);
  });

  it('guards pickAndInspectForAsset and beginReplacement against Vault switches while native picker or preflight is in flight', async () => {
    const ctx = await createTestVault({
      seed: {
        fileAssets: [
          {
            key: 'sheet',
            filename: 'sheet-v1.pdf',
            content: '%PDF-1.4 sheet-v1',
            title: 'Counting Sheet',
          },
        ],
      },
    });

    const replacementFile = await ctx.createFixtureFile('sheet-v2.pdf', {
      content: '%PDF-1.4 sheet-v2',
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    expect(store.status).toBe('ready');

    // 1. Vault switches while native file picker is open -> pickAndInspectForAsset aborts without querying preflight or opening modal
    let resolvePicker!: (paths: string[]) => void;
    const pickSpy = vi.spyOn(ctx.shell, 'pickFiles').mockImplementationOnce(
      () =>
        new Promise<string[]>((resolve) => {
          resolvePicker = resolve;
        })
    );
    const querySpy = vi.spyOn(ctx.vault, 'query');

    const pickPromise = store.replacement.pickAndInspectForAsset(ctx.assets.sheet.id);

    // Switch to a second Vault while picker is still open
    const secondVaultPath = path.join(ctx.paths.vaultsDir, 'SecondVault');
    ctx.shell.queueFolderResponse(secondVaultPath);
    expect(await store.createNewVault()).toBe(true);

    resolvePicker([replacementFile]);
    expect(await pickPromise).toBeNull();
    expect(store.replacement.pending).toBeNull();
    expect(
      querySpy.mock.calls.some(([q]) => q.op === 'inspectAssetReplacement')
    ).toBe(false);
    pickSpy.mockRestore();

    // Switch back to the first Vault and verify late-inspect race guard in beginReplacement
    ctx.shell.queueFolderResponse(ctx.vaultInfo!.path);
    expect(await store.openExistingVault()).toBe(true);

    const realQuery = ctx.vault.query.bind(ctx.vault);
    let releasePreflight!: () => void;
    const preflightGate = new Promise<void>((resolve) => {
      releasePreflight = resolve;
    });
    const inspectSpy = vi.spyOn(ctx.vault, 'query').mockImplementation(async (q) => {
      if (q.op === 'inspectAssetReplacement') {
        const res = await realQuery(q);
        await preflightGate;
        return res;
      }
      return realQuery(q);
    });

    const beginPromise = store.replacement.beginReplacement({
      assetId: ctx.assets.sheet.id,
      source: { kind: 'externalPath', path: replacementFile },
    });

    // Switch Vaults while inspectAssetReplacement is in flight
    ctx.shell.queueFolderResponse(secondVaultPath);
    expect(await store.openExistingVault()).toBe(true);

    releasePreflight();
    expect(await beginPromise).toBeNull();
    expect(store.replacement.pending).toBeNull();
    expect(store.replacement.isInspecting).toBe(false);
    inspectSpy.mockRestore();
  });

  it('bumps assetFileRevisions for Assets hydrated in Timetable and LessonEditor on external replacement refresh', async () => {
    const ctx = await createTestVault({
      seed: {
        lessons: [{ key: 'l1', title: 'Weather Lesson' }],
        fileAssets: [
          {
            key: 'audio',
            filename: 'rain.mp3',
            content: 'ID3-v1-rain-audio',
            title: 'Rain Sound',
            lessonKey: 'l1',
          },
        ],
      },
    });

    const currentMonday = getCurrentWeekStartDate();
    await ctx.vault.mutate({
      op: 'addTimetableUnscheduledItem',
      input: {
        weekStartDate: currentMonday,
        itemKind: 'asset',
        itemId: ctx.assets.audio.id,
      },
    });

    const store = createVaultStore({ vault: ctx.vault, shell: ctx.shell });
    await store.initialize();
    // Stay on Timetable view (where Asset is hydrated inside timetable.week.unscheduledItems)
    expect(store.navSelection.kind).toBe('timetable');
    expect(store.getAssetFileRevision(ctx.assets.audio.id)).toBe(0);

    // Simulate external/MCP/sync replacement of the same filename directly against Rust bridge
    const revisedAudio = await ctx.createFixtureFile(path.join('ext', 'rain.mp3'), {
      content: 'ID3-v2-rain-audio-updated-longer',
    });
    await ctx.vault.mutate({
      op: 'replaceAssetFile',
      input: {
        assetId: ctx.assets.audio.id,
        source: { kind: 'externalPath', path: revisedAudio },
      },
    });

    await store.refreshSnapshot();
    expect(store.getAssetFileRevision(ctx.assets.audio.id)).toBeGreaterThan(0);
    expect(store.consumeInvalidatedAssetIds()).toContain(ctx.assets.audio.id);
  });
});
