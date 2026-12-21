import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderLibraryApp as renderApp } from './test/testVaultHarness';

describe('Asset Inspector Native Quick Look Panel', () => {
  it('shows Quick Look action across all non-missing file kinds, opens via Office preview image click, keeps Quick Look enabled on failed Office thumbnails, disables for missing files, hides for text-only Assets, and preserves inline previews', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'QuickLookAllKindsVault',
      seed: {
        fileAssets: [
          { key: 'officeDeck', filename: 'weather.pptx', title: 'Weather Deck' },
          { key: 'lockedDoc', filename: 'locked.docx', title: 'Locked Worksheet' },
          { key: 'missingDoc', filename: 'missing.xlsx', title: 'Missing Sheet', missingOnDisk: true },
          { key: 'pdf', filename: 'cards.pdf', title: 'Flashcards PDF' },
          { key: 'image', filename: 'sun.png', title: 'Sun Illustration' },
          { key: 'audio', filename: 'rain.mp3', title: 'Rain Song' },
          { key: 'otherCsv', filename: 'roster.csv', title: 'Class Roster' },
        ],
        textAssets: [{ key: 'note', title: 'Warmup Chant', notesMarkdown: 'Clap along' }],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId, bucket) =>
          `asset://localhost/cache/${assetId}__${bucket}.png`,
      },
      pdfOptions: {
        pageCount: 3,
      },
    });

    // Simulate failed/unavailable thumbnail for lockedDoc while file remains present on disk
    ctx.shell.setOfficeThumbnailUrl(ctx.assets.lockedDoc.id, null, 'inspector');

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');

    // 1. Office Asset with rendered preview: clicking preview image AND clicking Quick Look button both open Quick Look
    const officeCard = within(grid).getByTestId(`asset-card-${ctx.assets.officeDeck.id}`);
    await user.click(within(officeCard).getByRole('button', { name: /inspect weather deck/i }));

    let drawer = await screen.findByTestId('asset-inspector-drawer');
    const previewImg = await within(drawer).findByRole('img', { name: /weather deck/i });
    expect(within(drawer).getByText(/click or press space for quick look/i)).toBeInTheDocument();

    await user.click(previewImg);
    expect(ctx.shell.getQuickLookCalls()).toEqual([
      { assetId: ctx.assets.officeDeck.id, mode: 'open' },
    ]);

    const quickLookBtn = within(drawer).getByRole('button', { name: /^quick look$/i });
    expect(quickLookBtn).toBeEnabled();
    await user.click(quickLookBtn);
    expect(ctx.shell.getQuickLookCalls()).toEqual([
      { assetId: ctx.assets.officeDeck.id, mode: 'open' },
      { assetId: ctx.assets.officeDeck.id, mode: 'open' },
    ]);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 2. Unreadable non-missing Office Asset (thumbnail null): Quick Look remains enabled in actions row
    ctx.shell.clearRecordedActions();
    const lockedCard = within(grid).getByTestId(`asset-card-${ctx.assets.lockedDoc.id}`);
    await user.click(within(lockedCard).getByRole('button', { name: /inspect locked worksheet/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');

    await waitFor(() => {
      expect(drawer.querySelector('[data-office-format="word"]')).not.toBeNull();
    });
    const lockedQlBtn = within(drawer).getByRole('button', { name: /^quick look$/i });
    expect(lockedQlBtn).toBeEnabled();
    await user.click(lockedQlBtn);
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.lockedDoc.id]);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 3. Missing Office Asset: Quick Look button is rendered but disabled
    ctx.shell.clearRecordedActions();
    const missingCard = within(grid).getByTestId(`asset-card-${ctx.assets.missingDoc.id}`);
    await user.click(within(missingCard).getByRole('button', { name: /inspect missing sheet/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');

    const missingQlBtn = within(drawer).getByRole('button', { name: /^quick look$/i });
    expect(missingQlBtn).toBeDisabled();
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 4. PDF Asset: inline Page X of Y + Left/Right arrows stay intact alongside Quick Look button
    ctx.shell.clearRecordedActions();
    const pdfCard = within(grid).getByTestId(`asset-card-${ctx.assets.pdf.id}`);
    await user.click(within(pdfCard).getByRole('button', { name: /inspect flashcards pdf/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');

    expect(await within(drawer).findByText('Page 1 of 3')).toBeInTheDocument();
    await fireEvent.keyDown(window, { key: 'ArrowRight' });
    expect(await within(drawer).findByText('Page 2 of 3')).toBeInTheDocument();
    await fireEvent.keyDown(window, { key: 'ArrowLeft' });
    expect(await within(drawer).findByText('Page 1 of 3')).toBeInTheDocument();

    await user.click(within(drawer).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.pdf.id]);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 5. Image Asset: inline <img> intact + Quick Look button works
    ctx.shell.clearRecordedActions();
    const imageCard = within(grid).getByTestId(`asset-card-${ctx.assets.image.id}`);
    await user.click(within(imageCard).getByRole('button', { name: /inspect sun illustration/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');

    expect(within(drawer).getByRole('img', { name: /sun illustration/i })).toBeInTheDocument();
    await user.click(within(drawer).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.image.id]);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 6. Audio Asset: inline <audio> player intact + Quick Look button works
    ctx.shell.clearRecordedActions();
    const audioCard = within(grid).getByTestId(`asset-card-${ctx.assets.audio.id}`);
    await user.click(within(audioCard).getByRole('button', { name: /inspect rain song/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');

    expect(drawer.querySelector('audio[controls]')).not.toBeNull();
    await user.click(within(drawer).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.audio.id]);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 7. Other file-backed Asset (.csv): Quick Look button works
    ctx.shell.clearRecordedActions();
    const otherCard = within(grid).getByTestId(`asset-card-${ctx.assets.otherCsv.id}`);
    await user.click(within(otherCard).getByRole('button', { name: /inspect class roster/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');

    await user.click(within(drawer).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.otherCsv.id]);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 8. Text-only Asset: Quick Look button is hidden
    const textCard = within(grid).getByTestId(`asset-card-${ctx.assets.note.id}`);
    await user.click(within(textCard).getByRole('button', { name: /inspect warmup chant/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');

    expect(within(drawer).queryByRole('button', { name: /^quick look$/i })).not.toBeInTheDocument();
  });

  it('triggers Quick Look on Space for non-missing file-backed Assets while strictly ignoring Space in title input, Markdown notes editor, buttons, delete confirmation dialog, open Tag/Theme picker dropdowns, and text/missing Assets', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'QuickLookSpaceGuardsVault',
      seed: {
        themes: [{ key: 'science', name: 'Science', icon: 'flask', color: 'sky' }],
        fileAssets: [
          {
            key: 'docx',
            filename: 'worksheet.docx',
            title: 'Weather Sheet',
            tagNames: ['Worksheet'],
          },
          {
            key: 'missingPdf',
            filename: 'gone.pdf',
            title: 'Gone PDF',
            missingOnDisk: true,
          },
        ],
        textAssets: [{ key: 'textNote', title: 'Song Lyrics', notesMarkdown: 'La la la' }],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId, bucket) =>
          `asset://localhost/cache/${assetId}__${bucket}.png`,
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');

    // Open Weather Sheet in Asset Inspector
    const docxCard = within(grid).getByTestId(`asset-card-${ctx.assets.docx.id}`);
    await user.click(within(docxCard).getByRole('button', { name: /inspect weather sheet/i }));
    let drawer = await screen.findByTestId('asset-inspector-drawer');

    // 1. Space on non-interactive drawer area sends 'toggle' (opening or toggling closed if Inspector regains focus)
    (document.activeElement as HTMLElement | null)?.blur?.();
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getQuickLookCalls()).toEqual([
      { assetId: ctx.assets.docx.id, mode: 'toggle' },
    ]);
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getQuickLookCalls()).toEqual([
      { assetId: ctx.assets.docx.id, mode: 'toggle' },
      { assetId: ctx.assets.docx.id, mode: 'toggle' },
    ]);

    // 2. Typing Space inside Title input does NOT trigger Quick Look
    ctx.shell.clearRecordedActions();
    const titleInput = within(drawer).getByRole('textbox', { name: /asset title/i });
    await user.click(titleInput);
    await user.keyboard(' Unit');
    expect(titleInput).toHaveValue('Weather Sheet Unit');
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);

    // 3. Typing Space inside TipTap Markdown notes editor does NOT trigger Quick Look
    const notesContainer = within(drawer).getByTestId('asset-notes-editor');
    const editable = notesContainer.querySelector('[contenteditable="true"]') as HTMLElement;
    expect(editable).not.toBeNull();
    editable.focus();
    await fireEvent.keyDown(editable, { key: ' ' });
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);

    // 4. Space while focused on a button (e.g. Reveal in Finder) activates the button, NOT Quick Look
    const revealBtn = within(drawer).getByRole('button', { name: /reveal in finder/i });
    revealBtn.focus();
    await user.keyboard(' ');
    expect(ctx.shell.getRevealedAssetIds()).toEqual([ctx.assets.docx.id]);
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);

    // 5. Space while ThemePicker dropdown is open does NOT trigger Quick Look (even if dispatched on window)
    await user.click(within(drawer).getByRole('button', { name: /add theme/i }));
    expect(within(drawer).getByRole('menu', { name: /assign themes/i })).toBeInTheDocument();
    (document.activeElement as HTMLElement | null)?.blur?.();
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);
    // Dismiss ThemePicker dropdown
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(within(drawer).queryByRole('menu', { name: /assign themes/i })).not.toBeInTheDocument();
    });

    // 6. Space while TagPicker dropdown is open does NOT trigger Quick Look
    const tagInput = within(drawer).getByRole('combobox', { name: /add tag/i });
    await user.click(tagInput);
    await user.type(tagInput, 'NewTag');
    expect(within(drawer).getByRole('listbox', { name: /tag suggestions/i })).toBeInTheDocument();
    await user.keyboard(' ');
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);
    // Dismiss TagPicker dropdown
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(
        within(drawer).queryByRole('listbox', { name: /tag suggestions/i })
      ).not.toBeInTheDocument();
    });

    // 7. Space while Delete confirmation dialog is open does NOT trigger Quick Look
    await user.click(within(drawer).getByRole('button', { name: /delete asset/i }));
    const deleteDialog = await screen.findByRole('dialog', { name: /delete asset/i });
    (document.activeElement as HTMLElement | null)?.blur?.();
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);
    await user.click(within(deleteDialog).getByRole('button', { name: /cancel/i }));

    // 8. Modifier + Space (e.g. Cmd+Space) does NOT trigger Quick Look
    (document.activeElement as HTMLElement | null)?.blur?.();
    await fireEvent.keyDown(window, { key: ' ', metaKey: true });
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);

    // Close drawer
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 9. Missing file Asset: Space does NOT trigger Quick Look
    ctx.shell.clearRecordedActions();
    const missingCard = within(grid).getByTestId(`asset-card-${ctx.assets.missingPdf.id}`);
    await user.click(within(missingCard).getByRole('button', { name: /inspect gone pdf/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');
    (document.activeElement as HTMLElement | null)?.blur?.();
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // 10. Text-only Asset: Space does NOT trigger Quick Look
    ctx.shell.clearRecordedActions();
    const textCard = within(grid).getByTestId(`asset-card-${ctx.assets.textNote.id}`);
    await user.click(within(textCard).getByRole('button', { name: /inspect song lyrics/i }));
    drawer = await screen.findByTestId('asset-inspector-drawer');
    (document.activeElement as HTMLElement | null)?.blur?.();
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);
  });

  it('preserves standard Space button activation on Assets Grid cards and Assets List rows outside the Asset Inspector', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'QuickLookGridListSpaceVault',
      seed: {
        fileAssets: [
          { key: 'pptx', filename: 'deck.pptx', title: 'Slide Deck' },
          { key: 'docx', filename: 'notes.docx', title: 'Class Handout' },
        ],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId, bucket) =>
          `asset://localhost/cache/${assetId}__${bucket}.png`,
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');

    // Focus Assets Grid card button and press Space -> opens Asset Inspector via standard button activation, does NOT trigger Quick Look
    const gridBtn = within(
      within(grid).getByTestId(`asset-card-${ctx.assets.pptx.id}`)
    ).getByRole('button', { name: /inspect slide deck/i });
    gridBtn.focus();
    await user.keyboard(' ');

    let drawer = await screen.findByTestId('asset-inspector-drawer');
    expect(drawer).toHaveAttribute('aria-label', 'Slide Deck');
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);

    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();
    });

    // Switch to List View, focus row button, press Space -> opens Asset Inspector without triggering Quick Look
    await user.click(screen.getByRole('button', { name: /list view/i }));
    const list = await screen.findByTestId('asset-list');
    const listBtn = within(
      within(list).getByTestId(`asset-row-${ctx.assets.docx.id}`)
    ).getByRole('button', { name: /inspect class handout/i });
    listBtn.focus();
    await user.keyboard(' ');

    drawer = await screen.findByTestId('asset-inspector-drawer');
    expect(drawer).toHaveAttribute('aria-label', 'Class Handout');
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);
  });

  it('synchronizes or closes Quick Look across drawer close, Back to Group, Asset switch, text/missing switch, delete, and Vault switch', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'QuickLookLifecycleVault',
      seed: {
        fileAssets: [
          { key: 'pptx', filename: 'slides.pptx', title: 'Slide Deck' },
          { key: 'docx', filename: 'sheet.docx', title: 'Worksheet Doc' },
          { key: 'pdf', filename: 'guide.pdf', title: 'Teacher Guide' },
          { key: 'missingXlsx', filename: 'missing.xlsx', title: 'Missing Sheet', missingOnDisk: true },
        ],
        textAssets: [{ key: 'textNote', title: 'Circle Time Notes', notesMarkdown: 'Sit in a circle' }],
      },
      shellOptions: {
        officeThumbnailResolver: async (assetId, bucket) =>
          `asset://localhost/cache/${assetId}__${bucket}.png`,
      },
    });

    // Put Slide Deck & Teacher Guide into an Asset Group for Back-to-Group verification
    const group = await ctx.vault.mutate({
      op: 'createAssetGroup',
      input: {
        title: 'Lesson Pack',
        assetIds: [ctx.assets.pptx.id, ctx.assets.pdf.id],
        themeIds: [],
        tagNames: [],
      },
    });

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');

    // 1. Open Worksheet Doc, trigger Quick Look, then close drawer via Close button -> closes Quick Look
    await user.click(
      within(within(grid).getByTestId(`asset-card-${ctx.assets.docx.id}`)).getByRole('button', {
        name: /inspect worksheet doc/i,
      })
    );
    let drawer = await screen.findByTestId('asset-inspector-drawer');
    await user.click(within(drawer).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.docx.id]);
    expect(ctx.shell.getQuickLookCloseCount()).toBe(0);

    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();
    });
    expect(ctx.shell.getQuickLookCloseCount()).toBe(1);

    // 2. Open Asset Group -> inspect member -> open Quick Look -> Back to Parent Group -> closes Quick Look
    ctx.shell.clearRecordedActions();
    await user.click(
      within(within(grid).getByTestId(`asset-group-card-${group.id}`)).getByRole('button', {
        name: /inspect lesson pack/i,
      })
    );
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    await user.click(
      within(
        within(groupDrawer).getByTestId(`group-member-item-${ctx.assets.pptx.id}`)
      ).getByRole('button', { name: /inspect slide deck/i })
    );
    drawer = await screen.findByTestId('asset-inspector-drawer');
    await user.click(within(drawer).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.pptx.id]);

    await user.click(within(drawer).getByRole('button', { name: /back to lesson pack/i }));
    await screen.findByTestId('asset-group-inspector-drawer');
    expect(ctx.shell.getQuickLookCloseCount()).toBe(1);
    await user.click(
      within(screen.getByTestId('asset-group-inspector-drawer')).getByRole('button', {
        name: /close asset group inspector/i,
      })
    );

    // 3. Switching directly between Assets while drawer stays open:
    //    - When Quick Look was opened on docx, switching to another file-backed Asset keeps panel synced
    //    - Switching to a text-only Asset closes Quick Look
    //    - Switching to another file-backed Asset after closing does NOT auto-reopen Quick Look
    //    - Opening Quick Look again and switching to a missing Asset closes Quick Look
    ctx.shell.clearRecordedActions();
    await user.click(
      within(within(grid).getByTestId(`asset-card-${ctx.assets.docx.id}`)).getByRole('button', {
        name: /inspect worksheet doc/i,
      })
    );
    drawer = await screen.findByTestId('asset-inspector-drawer');
    await user.click(within(drawer).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.docx.id]);

    // Switch to text-only Asset -> closes Quick Look
    await user.click(
      within(within(grid).getByTestId(`asset-card-${ctx.assets.textNote.id}`)).getByRole('button', {
        name: /inspect circle time notes/i,
      })
    );
    await waitFor(() => {
      expect(screen.getByTestId('asset-inspector-drawer')).toHaveAttribute(
        'aria-label',
        'Circle Time Notes'
      );
    });
    expect(ctx.shell.getQuickLookCloseCount()).toBe(1);

    // Switch from text-only back to docx (Quick Look is now inactive) -> must NOT unexpectedly open Quick Look
    ctx.shell.clearRecordedActions();
    await user.click(
      within(within(grid).getByTestId(`asset-card-${ctx.assets.docx.id}`)).getByRole('button', {
        name: /inspect worksheet doc/i,
      })
    );
    await waitFor(() => {
      expect(screen.getByTestId('asset-inspector-drawer')).toHaveAttribute(
        'aria-label',
        'Worksheet Doc'
      );
    });
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([]);

    // Now open Quick Look on docx, then switch to missing Sheet -> closes Quick Look
    await user.click(
      within(screen.getByTestId('asset-inspector-drawer')).getByRole('button', {
        name: /^quick look$/i,
      })
    );
    expect(ctx.shell.getQuickLookOpenedAssetIds()).toEqual([ctx.assets.docx.id]);

    await user.click(
      within(within(grid).getByTestId(`asset-card-${ctx.assets.missingXlsx.id}`)).getByRole(
        'button',
        { name: /inspect missing sheet/i }
      )
    );
    await waitFor(() => {
      expect(screen.getByTestId('asset-inspector-drawer')).toHaveAttribute(
        'aria-label',
        'Missing Sheet'
      );
    });
    expect(ctx.shell.getQuickLookCloseCount()).toBe(1);

    // Close drawer, then test syncing between two non-missing file-backed Assets
    await user.click(
      within(screen.getByTestId('asset-inspector-drawer')).getByRole('button', {
        name: /close asset inspector/i,
      })
    );
    await waitFor(() => {
      expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();
    });

    // Ungroup Lesson Pack so Slide Deck & Teacher Guide are standalone cards in the grid for direct switch
    await ctx.vault.mutate({ op: 'ungroupAssetGroup', groupId: group.id });
    await user.click(screen.getByRole('tab', { name: /^lessons$/i }));
    await user.click(screen.getByRole('tab', { name: /^assets$/i }));
    const updatedGrid = await screen.findByTestId('asset-grid');

    ctx.shell.clearRecordedActions();
    await user.click(
      within(within(updatedGrid).getByTestId(`asset-card-${ctx.assets.pptx.id}`)).getByRole(
        'button',
        { name: /inspect slide deck/i }
      )
    );
    drawer = await screen.findByTestId('asset-inspector-drawer');
    await user.click(within(drawer).getByRole('button', { name: /^quick look$/i }));
    expect(ctx.shell.getQuickLookCalls()).toEqual([
      { assetId: ctx.assets.pptx.id, mode: 'open' },
    ]);

    // Switch directly to Teacher Guide (non-missing PDF) -> sends 'sync' (never 'open') so a natively dismissed panel stays closed
    await user.click(
      within(within(updatedGrid).getByTestId(`asset-card-${ctx.assets.pdf.id}`)).getByRole(
        'button',
        { name: /inspect teacher guide/i }
      )
    );
    await waitFor(() => {
      expect(ctx.shell.getQuickLookCalls()).toEqual([
        { assetId: ctx.assets.pptx.id, mode: 'open' },
        { assetId: ctx.assets.pdf.id, mode: 'sync' },
      ]);
    });
    expect(ctx.shell.getQuickLookCloseCount()).toBe(0);

    // Pressing Space on Teacher Guide sends 'toggle', and switching back to Slide Deck sends 'sync'
    ctx.shell.clearRecordedActions();
    (document.activeElement as HTMLElement | null)?.blur?.();
    await fireEvent.keyDown(window, { key: ' ' });
    expect(ctx.shell.getQuickLookCalls()).toEqual([
      { assetId: ctx.assets.pdf.id, mode: 'toggle' },
    ]);
    await user.click(
      within(within(updatedGrid).getByTestId(`asset-card-${ctx.assets.pptx.id}`)).getByRole(
        'button',
        { name: /inspect slide deck/i }
      )
    );
    await waitFor(() => {
      expect(ctx.shell.getQuickLookCalls()).toEqual([
        { assetId: ctx.assets.pdf.id, mode: 'toggle' },
        { assetId: ctx.assets.pptx.id, mode: 'sync' },
      ]);
    });
    // Switch back to Teacher Guide so step 4 deletes Teacher Guide as before
    await user.click(
      within(within(updatedGrid).getByTestId(`asset-card-${ctx.assets.pdf.id}`)).getByRole(
        'button',
        { name: /inspect teacher guide/i }
      )
    );
    await waitFor(() => {
      expect(screen.getByTestId('asset-inspector-drawer')).toHaveAttribute(
        'aria-label',
        'Teacher Guide'
      );
    });

    // 4. Delete the currently inspected Asset (Teacher Guide) -> closes Quick Look
    await user.click(
      within(screen.getByTestId('asset-inspector-drawer')).getByRole('button', {
        name: /delete asset/i,
      })
    );
    const deleteDialog = await screen.findByRole('dialog', { name: /delete asset/i });
    await user.click(within(deleteDialog).getByRole('button', { name: /^delete asset$/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();
    });
    expect(ctx.shell.getQuickLookCloseCount()).toBe(1);

    // 5. Switch Vaults -> automatically closes Quick Look
    ctx.shell.clearRecordedActions();
    const secondVaultPath = `${ctx.paths.vaultsDir}/QuickLookVaultTwo`;
    ctx.shell.queueFolderResponse(secondVaultPath);

    await user.click(screen.getByRole('button', { name: /switch vault/i }));
    await user.click(await screen.findByRole('menuitem', { name: /create new vault/i }));
    await waitFor(() => {
      expect(
        within(screen.getByRole('button', { name: /switch vault/i })).getByText('QuickLookVaultTwo')
      ).toBeInTheDocument();
    });
    expect(ctx.shell.getQuickLookCloseCount()).toBeGreaterThanOrEqual(1);
  });
});
