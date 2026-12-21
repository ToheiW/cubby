import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { createTestVault, openLibraryAll } from './test/testVaultHarness';

describe('Asset & Asset Group Copy / Share', () => {
  it('copies and shares Assets and Asset Groups from Grid cards and List rows without opening the Inspector', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'ShareCardsVault',
      seed: {
        fileAssets: [
          { key: 'sheet', filename: 'weather-sheet.pdf', title: 'Weather Sheet' },
          { key: 'missing', filename: 'lost.pdf', title: 'Missing Sheet', missingOnDisk: true },
          { key: 'template', filename: 'craft.pdf', title: 'Craft Template' },
          { key: 'photo', filename: 'craft.png', title: 'Craft Photo' },
        ],
        textAssets: [
          { key: 'chant', title: 'Rain Chant', notesMarkdown: 'Tap knees on beat 1.' },
        ],
      },
    });

    const kit = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Craft Kit',
        assetIds: [ctx.assets.template.id, ctx.assets.photo.id],
      },
    });
    await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Empty Kit',
        assetIds: [],
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();

    const sheetId = ctx.assets.sheet.id;
    const chantId = ctx.assets.chant.id;
    const kitId = kit.id;

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await screen.findByText('Weather Sheet');
    await screen.findByText('Craft Kit');

    // Copy file-backed Asset from Grid card -> does not open Inspector, shows toast
    const copySheet = screen.getByRole('button', { name: /^copy weather sheet$/i });
    await user.click(copySheet);
    expect(copySheet).toHaveAttribute('title', 'Copied to clipboard');
    expect(ctx.shell.getCopiedAssetIds()).toEqual([sheetId]);
    expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();
    const toast = await screen.findByTestId('share-feedback-toast');
    expect(toast).toHaveTextContent(/copied file to clipboard/i);

    // Share text-only Asset from Grid card
    await user.click(screen.getByRole('button', { name: /^share rain chant$/i }));
    expect(ctx.shell.getSharedAssetCalls().map((c) => c.assetId)).toEqual([chantId]);
    expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();

    // Missing file Asset and empty Asset Group buttons are disabled
    expect(screen.getByRole('button', { name: /^copy missing sheet$/i })).toBeDisabled();
    expect(screen.getByRole('button', { name: /^share missing sheet$/i })).toBeDisabled();
    expect(screen.getByRole('button', { name: /^copy empty kit$/i })).toBeDisabled();
    expect(screen.getByRole('button', { name: /^share empty kit$/i })).toBeDisabled();

    // Copy Asset Group from Grid card with mixed-group skipped outcome
    ctx.shell.setShareOutcome(kitId, {
      kind: 'files',
      itemCount: 2,
      skippedTextCount: 1,
      skippedMissingCount: 0,
    });
    const copyKit = screen.getByRole('button', { name: /^copy craft kit$/i });
    await user.click(copyKit);
    expect(copyKit).toHaveAttribute('title', 'Copied to clipboard');
    expect(copySheet).not.toHaveAttribute('title', 'Copied to clipboard');
    expect(ctx.shell.getCopiedAssetGroupIds()).toEqual([kitId]);
    expect(await screen.findByTestId('share-feedback-toast')).toHaveTextContent(
      /copied 2 files to clipboard.*1 text asset skipped/i
    );

    // Switch to List view and trigger Share on the Asset Group row
    await user.click(screen.getByRole('button', { name: /list view/i }));
    await user.click(screen.getByRole('button', { name: /^share craft kit$/i }));
    expect(ctx.shell.getSharedAssetGroupCalls().map((c) => c.groupId)).toEqual([kitId]);
    const skippedToast = await screen.findByTestId('share-feedback-toast');
    expect(skippedToast).toHaveTextContent(/sharing 2 files.*1 text asset skipped/i);
    await user.click(within(skippedToast).getByRole('button', { name: /dismiss notification/i }));
    expect(screen.queryByTestId('share-feedback-toast')).not.toBeInTheDocument();
    expect(screen.queryByTestId('asset-group-inspector-drawer')).not.toBeInTheDocument();
  });

  it('copies and shares from Asset Inspector (file & text) and Asset Group Inspector, and shows error toast on Share failure', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'ShareInspectorVault',
      seed: {
        fileAssets: [
          { key: 'pdf', filename: 'lesson.pdf', title: 'Lesson Handout' },
          { key: 'img', filename: 'poster.png', title: 'Poster Image' },
        ],
        textAssets: [
          { key: 'idea', title: 'Circle Game', notesMarkdown: 'Pass the ball around.' },
        ],
      },
    });

    const pack = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Poster Pack',
        assetIds: [ctx.assets.img.id],
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();

    const pdfId = ctx.assets.pdf.id;
    const ideaId = ctx.assets.idea.id;
    const packId = pack.id;

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Lesson Handout'));

    const drawer = await screen.findByTestId('asset-inspector-drawer');
    await user.click(within(drawer).getByRole('button', { name: /^copy$/i }));
    expect(ctx.shell.getCopiedAssetIds()).toEqual([pdfId]);
    expect(await screen.findByTestId('share-feedback-toast')).toHaveTextContent(
      /copied file to clipboard/i
    );

    // Simulate Share Sheet failure -> error toast shown
    ctx.shell.setShareError(pdfId, 'Share Sheet unavailable');
    await user.click(within(drawer).getByRole('button', { name: /^share$/i }));
    const errToast = await screen.findByTestId('share-feedback-toast');
    expect(errToast).toHaveTextContent(/could not open share sheet/i);
    expect(errToast).toHaveTextContent(/share sheet unavailable/i);

    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // Open text-only Asset in Inspector -> Copy & Share are present and enabled
    await user.click(await screen.findByText('Circle Game'));
    const textDrawer = await screen.findByTestId('asset-inspector-drawer');
    ctx.shell.setShareOutcome(ideaId, {
      kind: 'text',
      itemCount: 1,
      skippedTextCount: 0,
      skippedMissingCount: 0,
    });
    await user.click(within(textDrawer).getByRole('button', { name: /^copy$/i }));
    expect(ctx.shell.getCopiedAssetIds()).toContain(ideaId);
    expect(await screen.findByTestId('share-feedback-toast')).toHaveTextContent(
      /copied text to clipboard/i
    );
    await user.click(within(textDrawer).getByRole('button', { name: /close asset inspector/i }));

    // Open Asset Group Inspector -> Copy & Share work
    await user.click(await screen.findByText('Poster Pack'));
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    await user.click(within(groupDrawer).getByRole('button', { name: /^share$/i }));
    expect(ctx.shell.getSharedAssetGroupCalls().map((c) => c.groupId)).toEqual([packId]);

    ctx.shell.setShareError(packId, 'Clipboard unavailable');
    await user.click(within(groupDrawer).getByRole('button', { name: /^copy$/i }));
    expect(await screen.findByTestId('share-feedback-toast')).toHaveTextContent(
      /could not copy asset group.*clipboard unavailable/i
    );
    expect(within(groupDrawer).getByRole('button', { name: /^copy$/i })).toBeEnabled();
  });

  it('copies and shares linked Assets and Asset Groups from Lesson Detail rows', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'ShareLessonVault',
      seed: {
        lessons: [{ key: 'weatherLesson', title: 'Sunny & Cloudy' }],
        fileAssets: [
          {
            key: 'card',
            filename: 'flashcard.png',
            title: 'Sun Flashcard',
            lessonKey: 'weatherLesson',
          },
          { key: 'cutout', filename: 'cutout.pdf', title: 'Cloud Cutout' },
        ],
      },
    });

    const weatherKit = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Weather Craft',
        assetIds: [ctx.assets.cutout.id],
      },
    });
    await ctx.vault.mutate({
      op: 'linkAssetGroupsToLesson',
      lessonId: ctx.lessons.weatherLesson.id,
      groupIds: [weatherKit.id],
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();

    const cardId = ctx.assets.card.id;
    const kitId = weatherKit.id;

    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Sunny & Cloudy'));
    await screen.findByText('Sun Flashcard');
    await screen.findByText('Weather Craft');

    await user.click(screen.getByRole('button', { name: /^copy sun flashcard$/i }));
    expect(ctx.shell.getCopiedAssetIds()).toEqual([cardId]);

    await user.click(screen.getByRole('button', { name: /^share weather craft$/i }));
    await waitFor(() => {
      expect(ctx.shell.getSharedAssetGroupCalls().map((c) => c.groupId)).toEqual([kitId]);
    });
  });
});
