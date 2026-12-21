import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { createTestVault, openLibraryAll } from './test/testVaultHarness';

describe('Print Profiles & live per-Asset Print Settings', () => {
  it('manages Print Profiles in Settings, links them in Asset Inspector with live propagation, overrides, and clean detachment on delete', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintProfilesUiVault',
      seed: {
        fileAssets: [
          { key: 'worksheet', filename: 'math-sheet.pdf', title: 'Math Worksheet' },
          { key: 'poster', filename: 'seasons.png', title: 'Seasons Poster' },
        ],
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();

    // 1. Open Settings from the sidebar and create a Print Profile
    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    expect(within(settingsModal).getByText(/no print profiles yet/i)).toBeInTheDocument();

    await user.click(within(settingsModal).getByRole('button', { name: /new print profile/i }));
    const form = await within(settingsModal).findByTestId('print-profile-form');

    // New Print Profile defaults to Color (not Grayscale)
    const profileColorRadio = within(form).getByRole('radio', {
      name: /^color$/i,
    }) as HTMLInputElement;
    const profileGrayscaleRadio = within(form).getByRole('radio', {
      name: /^grayscale$/i,
    }) as HTMLInputElement;
    expect(profileColorRadio.checked).toBe(true);
    expect(profileGrayscaleRadio.checked).toBe(false);

    await user.type(within(form).getByLabelText(/print profile name/i), 'Class Worksheet');
    const copiesInput = within(form).getByLabelText(/copies/i);
    await user.clear(copiesInput);
    await user.type(copiesInput, '18');
    await user.selectOptions(within(form).getByLabelText(/sides/i), 'twoSidedLongEdge');
    await user.click(within(form).getByRole('button', { name: /create print profile/i }));

    await waitFor(() => {
      expect(within(settingsModal).getByText('Class Worksheet')).toBeInTheDocument();
    });
    expect(within(settingsModal).getByTestId('print-profile-linked-count')).toHaveTextContent(
      '0 Assets'
    );
    expect(within(settingsModal).getByText(/18 copies/i)).toBeInTheDocument();

    // Close Settings
    await user.click(within(settingsModal).getByRole('button', { name: /close settings/i }));
    await waitFor(() => {
      expect(screen.queryByTestId('settings-modal')).not.toBeInTheDocument();
    });

    // 2. Open Math Worksheet in Asset Inspector and link Class Worksheet
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Math Worksheet'));

    const drawer = await screen.findByTestId('asset-inspector-drawer');
    const printSection = within(drawer).getByTestId('asset-print-settings-section');

    const profileSelect = within(printSection).getByTestId(
      'asset-print-profile-select'
    ) as HTMLSelectElement;
    const worksheetOption = within(profileSelect).getByRole('option', {
      name: 'Class Worksheet',
    }) as HTMLOptionElement;
    await user.selectOptions(profileSelect, worksheetOption.value);

    // Summary-first disclosure: effective settings strip & live inheritance reassurance appear before expanding
    await waitFor(() => {
      expect(within(printSection).getByTestId('asset-print-summary')).toHaveTextContent(
        /A4 · 18 copies · Color · Two-sided \(long edge\)/i
      );
    });
    expect(within(printSection).getByTestId('linked-print-profile-summary')).toHaveTextContent(
      /18 copies/i
    );
    expect(
      within(printSection).getByText(/Inherits live from Class Worksheet/i)
    ).toBeInTheDocument();
    expect(within(printSection).queryByLabelText(/^copies$/i)).not.toBeInTheDocument();

    // Expand per-Asset customization
    await user.click(within(printSection).getByTestId('toggle-print-overrides'));

    expect((within(printSection).getByLabelText(/^copies$/i) as HTMLInputElement).value).toBe('18');
    expect(within(printSection).getByTestId('print-field-badge-copies')).toHaveTextContent(
      'Inherited'
    );
    expect(within(printSection).getByTestId('print-field-badge-duplexMode')).toHaveTextContent(
      'Inherited'
    );
    expect(
      (within(printSection).getByLabelText(/^sides$/i) as HTMLSelectElement).value
    ).toBe('twoSidedLongEdge');

    // 3. Override Tray to Bypass Tray and Paper Size to A3
    await user.selectOptions(within(printSection).getByLabelText(/^tray$/i), 'bypassTray');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-paperSource')).toHaveTextContent(
        'Overridden'
      );
    });
    expect(within(printSection).getByTestId('print-field-badge-copies')).toHaveTextContent(
      'Inherited'
    );

    await user.selectOptions(within(printSection).getByLabelText(/^paper size$/i), 'a3');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-paperSize')).toHaveTextContent(
        'Overridden'
      );
    });

    // Clear individual Tray override -> reverts to Auto (Inherited)
    await user.click(
      within(printSection).getByRole('button', { name: /clear tray override/i })
    );
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-paperSource')).toHaveTextContent(
        'Inherited'
      );
    });
    expect((within(printSection).getByLabelText(/^tray$/i) as HTMLSelectElement).value).toBe(
      'auto'
    );

    // 4. Open Settings, verify linked Asset count is 1, edit Class Worksheet copies 18 -> 22
    await user.click(screen.getByTestId('sidebar-settings-button'));
    const settingsModal2 = await screen.findByTestId('settings-modal');
    expect(within(settingsModal2).getByTestId('print-profile-linked-count')).toHaveTextContent(
      '1 Asset'
    );

    await user.click(
      within(settingsModal2).getByRole('button', { name: /edit print profile class worksheet/i })
    );
    const editForm = await within(settingsModal2).findByTestId('print-profile-form');
    expect(within(editForm).getByTestId('print-profile-live-impact')).toHaveTextContent(
      /1 linked Asset/i
    );
    const editCopies = within(editForm).getByLabelText(/copies/i);
    await user.clear(editCopies);
    await user.type(editCopies, '22');
    await user.click(within(editForm).getByRole('button', { name: /save print profile/i }));

    await waitFor(() => {
      expect(within(settingsModal2).getByText(/22 copies/i)).toBeInTheDocument();
    });

    await user.click(within(settingsModal2).getByRole('button', { name: /close settings/i }));

    // Verify live propagation in the open Asset Inspector: copies updated to 22, Paper Size stays A3 (Overridden)
    await waitFor(() => {
      expect(
        (within(printSection).getByLabelText(/^copies$/i) as HTMLInputElement).value
      ).toBe('22');
    });
    expect(within(printSection).getByTestId('print-field-badge-copies')).toHaveTextContent(
      'Inherited'
    );
    expect(
      (within(printSection).getByLabelText(/^paper size$/i) as HTMLSelectElement).value
    ).toBe('a3');
    expect(within(printSection).getByTestId('print-field-badge-paperSize')).toHaveTextContent(
      'Overridden'
    );

    // 5. Delete Class Worksheet from Settings (confirming linked Asset count is shown before deleting)
    await user.click(screen.getByTestId('sidebar-settings-button'));
    const settingsModal3 = await screen.findByTestId('settings-modal');
    await user.click(
      within(settingsModal3).getByRole('button', { name: /delete print profile class worksheet/i })
    );
    const confirmBox = await within(settingsModal3).findByTestId('delete-print-profile-confirm');
    expect(confirmBox).toHaveTextContent(/1 Asset/);

    await user.click(within(confirmBox).getByRole('button', { name: /^delete print profile$/i }));
    await waitFor(() => {
      expect(within(settingsModal3).getByText(/no print profiles yet/i)).toBeInTheDocument();
    });
    await user.click(within(settingsModal3).getByRole('button', { name: /close settings/i }));

    // Verify clean detachment: profile unlinked, copies fell back to 1 (Default), Paper Size preserved A3 (Custom)
    await waitFor(() => {
      expect(profileSelect.value).toBe('');
    });
    expect(
      (within(printSection).getByLabelText(/^copies$/i) as HTMLInputElement).value
    ).toBe('1');
    expect(within(printSection).getByTestId('print-field-badge-copies')).toHaveTextContent(
      'Default'
    );
    expect(
      (within(printSection).getByLabelText(/^paper size$/i) as HTMLSelectElement).value
    ).toBe('a3');
    expect(within(printSection).getByTestId('print-field-badge-paperSize')).toHaveTextContent(
      'Custom'
    );
  });

  it('supports standalone custom print settings on an image Asset without a Print Profile', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'StandalonePrintVault',
      seed: {
        fileAssets: [{ key: 'poster', filename: 'weather-poster.png', title: 'Weather Poster' }],
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Weather Poster'));

    const drawer = await screen.findByTestId('asset-inspector-drawer');
    const printSection = within(drawer).getByTestId('asset-print-settings-section');

    // Summary-first state shows image default (Fit to page) before expanding
    expect(within(printSection).getByTestId('asset-print-summary')).toHaveTextContent(
      /A4 · 1 copy · Color · One-sided · Auto tray · Fit to page/i
    );
    await user.click(within(printSection).getByTestId('toggle-print-overrides'));

    // Image Asset defaults to Fit to page with no profile
    expect(
      (within(printSection).getByLabelText(/^scaling$/i) as HTMLSelectElement).value
    ).toBe('fitToPage');
    expect(within(printSection).getByTestId('print-field-badge-scalingMode')).toHaveTextContent(
      'Default'
    );

    // Set standalone custom copies = 4 and select Grayscale
    const copiesInput = within(printSection).getByLabelText(/^copies$/i) as HTMLInputElement;
    await fireEvent.change(copiesInput, { target: { value: '4' } });
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-copies')).toHaveTextContent(
        'Custom'
      );
    });

    const colorSelect = within(printSection).getByLabelText(/^color$/i) as HTMLSelectElement;
    expect(colorSelect.value).toBe('color');
    await user.selectOptions(colorSelect, 'grayscale');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-colorMode')).toHaveTextContent(
        'Custom'
      );
    });

    // Verify persisted in Rust Vault snapshot
    const snapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetId: ctx.assets.poster.id },
    });
    expect(snapshot.inspectedAsset?.printProfileId).toBeNull();
    expect(snapshot.inspectedAsset?.printOverrides).toEqual({
      copies: 4,
      colorMode: 'grayscale',
    });
    expect(snapshot.inspectedAsset?.effectivePrintSettings).toMatchObject({
      copies: 4,
      colorMode: 'grayscale',
      scalingMode: 'fitToPage',
      paperSize: 'a4',
      paperSource: 'auto',
      duplexMode: 'oneSided',
    });
  });

  it('supports starter templates, Duplicate, field validation, layered Escape, and dirty tab-switch guard in Settings', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({ vaultName: 'PrintProfilesUxVault' });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();

    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');

    // Empty state starter template opens pre-filled Create form and hides empty state
    await user.click(within(settingsModal).getByTestId('starter-template-class-worksheet'));
    expect(within(settingsModal).queryByTestId('print-profiles-empty-state')).not.toBeInTheDocument();

    const form = await within(settingsModal).findByTestId('print-profile-form');
    expect(
      (within(form).getByLabelText(/print profile name/i) as HTMLInputElement).value
    ).toBe('Class Worksheet');
    expect((within(form).getByRole('radio', { name: /^grayscale$/i }) as HTMLInputElement).checked).toBe(
      true
    );
    expect(within(form).getByTestId('print-profile-live-preview')).toHaveTextContent(
      /A4 · 20 copies · Grayscale · Two-sided \(long edge\)/i
    );

    await user.click(within(form).getByRole('button', { name: /create print profile/i }));
    await waitFor(() => {
      expect(within(settingsModal).getByText('Class Worksheet')).toBeInTheDocument();
    });
    expect(within(settingsModal).getByTestId('print-profile-status')).toHaveTextContent(
      /Created “Class Worksheet”/
    );

    // Duplicate opens pre-filled Create form with "(Copy)" suffix and validates duplicate names
    await user.click(
      within(settingsModal).getByRole('button', {
        name: /duplicate print profile class worksheet/i,
      })
    );
    const dupForm = await within(settingsModal).findByTestId('print-profile-form');
    const dupNameInput = within(dupForm).getByLabelText(/print profile name/i) as HTMLInputElement;
    expect(dupNameInput.value).toBe('Class Worksheet (Copy)');

    // Type duplicate name (case-insensitive) -> field-level validation error
    await user.clear(dupNameInput);
    await user.type(dupNameInput, 'class worksheet');
    await user.click(within(dupForm).getByRole('button', { name: /create print profile/i }));
    expect(dupNameInput).toHaveAttribute('aria-invalid', 'true');
    expect(within(dupForm).getByRole('alert')).toHaveTextContent(/already exists/i);

    // Trying to switch to Printers tab while form is dirty triggers modal unsaved guard
    await user.click(within(settingsModal).getByRole('tab', { name: /^printers$/i }));
    const unsavedGuard = await within(settingsModal).findByTestId('settings-unsaved-guard');
    expect(unsavedGuard).toHaveTextContent(/discard and switch to printers/i);

    // Keep editing stays on Print Profiles tab with draft intact
    await user.click(within(unsavedGuard).getByRole('button', { name: /keep editing/i }));
    expect(within(settingsModal).queryByTestId('settings-unsaved-guard')).not.toBeInTheDocument();
    expect(within(settingsModal).getByTestId('print-profile-form')).toBeInTheDocument();

    // Layered Escape on dirty form prompts inline discard rather than closing SettingsModal
    await user.keyboard('{Escape}');
    const discardPrompt = await within(settingsModal).findByTestId('print-profile-discard-confirm');
    expect(screen.getByTestId('settings-modal')).toBeInTheDocument();
    await user.click(within(discardPrompt).getByRole('button', { name: /discard changes/i }));
    expect(within(settingsModal).queryByTestId('print-profile-form')).not.toBeInTheDocument();
    expect(screen.getByTestId('settings-modal')).toBeInTheDocument();

    // Layered Escape on inline Delete confirmation dismisses confirmation without closing modal
    await user.click(
      within(settingsModal).getByRole('button', {
        name: /delete print profile class worksheet/i,
      })
    );
    expect(await within(settingsModal).findByTestId('delete-print-profile-confirm')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(within(settingsModal).queryByTestId('delete-print-profile-confirm')).not.toBeInTheDocument();
    expect(screen.getByTestId('settings-modal')).toBeInTheDocument();

    // Final Escape closes SettingsModal when neither form nor delete confirm is active
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('settings-modal')).not.toBeInTheDocument();
    });
  });

  it('omits Print Settings for Text and Audio Assets and shows a muted unavailable note for missing printable files', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintableGateVault',
      seed: {
        textAssets: [{ key: 'note', title: 'Warmup Activity' }],
        fileAssets: [
          { key: 'song', filename: 'hello-song.mp3', title: 'Hello Song' },
          {
            key: 'missingPdf',
            filename: 'lost-sheet.pdf',
            title: 'Lost Worksheet',
            missingOnDisk: true,
          },
        ],
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));

    // Text Asset omits Print Settings
    await user.click(await screen.findByText('Warmup Activity'));
    let drawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(drawer).queryByTestId('asset-print-settings-section')).not.toBeInTheDocument();
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // Audio Asset omits Print Settings & Print button
    await user.click(await screen.findByText('Hello Song'));
    drawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(drawer).queryByTestId('asset-print-settings-section')).not.toBeInTheDocument();
    expect(within(drawer).queryByTestId('print-asset-btn')).not.toBeInTheDocument();
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // Missing PDF shows Print Settings heading with muted unavailable note and no profile select
    await user.click(await screen.findByText('Lost Worksheet'));
    drawer = await screen.findByTestId('asset-inspector-drawer');
    const printSection = within(drawer).getByTestId('asset-print-settings-section');
    expect(within(printSection).getByTestId('print-settings-missing-note')).toHaveTextContent(
      /unavailable until the missing file is restored/i
    );
    expect(
      within(printSection).queryByTestId('asset-print-profile-select')
    ).not.toBeInTheDocument();
  });

  it('validates page ranges, surfaces Collate for multi-copy jobs, auto-clears matching overrides, flushes Copies on close, and promotes to a Print Profile', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintGuardrailsVault',
      pdfOptions: { pageCount: 4 },
      seed: {
        fileAssets: [{ key: 'packet', filename: 'unit-packet.pdf', title: 'Unit Packet' }],
      },
    });

    // Seed a Print Profile via Rust Vault
    const profile = await ctx.vault.mutate({
      op: 'createPrintProfile',
      input: {
        name: 'Standard Handout',
        paperSize: 'a4',
        paperSource: 'auto',
        copies: 10,
        colorMode: 'grayscale',
        duplexMode: 'twoSidedLongEdge',
        scalingMode: 'actualSize',
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Unit Packet'));

    const drawer = await screen.findByTestId('asset-inspector-drawer');
    const printSection = within(drawer).getByTestId('asset-print-settings-section');

    // Link Standard Handout (10 copies) and expand customization
    await user.selectOptions(
      within(printSection).getByTestId('asset-print-profile-select'),
      profile.id
    );
    await waitFor(() => {
      expect(within(printSection).getByTestId('asset-print-summary')).toHaveTextContent(
        /10 copies/i
      );
    });
    await user.click(within(printSection).getByTestId('toggle-print-overrides'));

    // 1. Page range validation: rejects reversed range, garbage, and > pdfPageCount (4), then saves valid "1-3"
    const pagesInput = within(printSection).getByLabelText(/^pages$/i) as HTMLInputElement;
    await user.type(pagesInput, '5-2{Enter}');
    expect(within(printSection).getByRole('alert')).toHaveTextContent(/reversed/i);

    await user.clear(pagesInput);
    await user.type(pagesInput, '1-6{Enter}');
    expect(within(printSection).getByRole('alert')).toHaveTextContent(/exceeds 4 pages/i);

    await user.clear(pagesInput);
    await user.type(pagesInput, '1-3{Enter}');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-pageRange')).toHaveTextContent(
        'Overridden'
      );
    });

    // 2. Collate control is surfaced because effectiveCopies (10) > 1
    const collateSelect = within(printSection).getByLabelText(/^collate$/i) as HTMLSelectElement;
    await user.selectOptions(collateSelect, 'false');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-collate')).toHaveTextContent(
        'Overridden'
      );
    });

    // 3. Matching the inherited/default value automatically clears the override (F7)
    await user.selectOptions(collateSelect, 'true');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-collate')).toHaveTextContent(
        'Inherited'
      );
    });

    await user.selectOptions(within(printSection).getByLabelText(/^paper size$/i), 'a3');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-paperSize')).toHaveTextContent(
        'Overridden'
      );
    });
    // Switching Paper Size back to A4 (matching Standard Handout) clears override automatically
    await user.selectOptions(within(printSection).getByLabelText(/^paper size$/i), 'a4');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-paperSize')).toHaveTextContent(
        'Inherited'
      );
    });

    // 4. "Save as Print Profile…" opens SettingsModal on Print Profiles tab pre-filled with effective settings (F15)
    await user.click(within(printSection).getByTestId('save-as-print-profile-btn'));
    const settingsModal = await screen.findByTestId('settings-modal');
    const createForm = await within(settingsModal).findByTestId('print-profile-form');
    expect(
      (within(createForm).getByLabelText(/print profile name/i) as HTMLInputElement).value
    ).toBe('Unit Packet');
    expect((within(createForm).getByLabelText(/copies/i) as HTMLInputElement).value).toBe('10');
    expect(
      (within(createForm).getByRole('radio', { name: /^grayscale$/i }) as HTMLInputElement).checked
    ).toBe(true);
    // Escape closes the create form (and does NOT close AssetInspectorDrawer underneath)
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(within(settingsModal).queryByTestId('print-profile-form')).not.toBeInTheDocument();
    });
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('settings-modal')).not.toBeInTheDocument();
    });
    expect(screen.getByTestId('asset-inspector-drawer')).toBeInTheDocument();

    // 5. Unlink Print Profile offers Undo bar that restores the link (F12)
    await user.click(
      within(printSection).getByRole('button', { name: /unlink print profile/i })
    );
    const unlinkBar = await within(printSection).findByTestId('print-profile-unlink-notice');
    expect(unlinkBar).toHaveTextContent(/Unlinked Standard Handout/i);
    await user.click(within(unlinkBar).getByRole('button', { name: /^undo$/i }));
    await waitFor(() => {
      expect(
        (within(printSection).getByTestId('asset-print-profile-select') as HTMLSelectElement).value
      ).toBe(profile.id);
    });

    // 6. Out-of-range Copies shows inline feedback, and valid unblurred Copies flushes on Escape close (F5)
    const copiesInput = within(printSection).getByLabelText(/^copies$/i) as HTMLInputElement;
    await user.clear(copiesInput);
    await user.type(copiesInput, '0{Enter}');
    expect(within(printSection).getByRole('alert')).toHaveTextContent(/between 1 and 999/i);

    await user.clear(copiesInput);
    await user.type(copiesInput, '15');
    // Immediately press Escape without blurring first -> drawer flushes Copies before closing
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('asset-inspector-drawer')).not.toBeInTheDocument();
    });

    const snapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetId: ctx.assets.packet.id },
    });
    expect(snapshot.inspectedAsset?.printProfileId).toBe(profile.id);
    expect(snapshot.inspectedAsset?.printOverrides).toEqual({
      copies: 15,
      pageRange: '1-3',
    });
  });

  it('prunes matching overrides on profile switch, consumes initialProfileDraft once across tab switches, and guards dirty Edit/Duplicate in Print Profiles', async () => {
    const user = userEvent.setup();
    const ctx = await createTestVault({
      vaultName: 'PrintProfilesReviewFixesVault',
      seed: {
        fileAssets: [{ key: 'poster', filename: 'science-poster.pdf', title: 'Science Poster' }],
      },
    });

    const worksheetProfile = await ctx.vault.mutate({
      op: 'createPrintProfile',
      input: {
        name: 'Worksheet A4',
        paperSize: 'a4',
        paperSource: 'auto',
        copies: 20,
        colorMode: 'grayscale',
        duplexMode: 'twoSidedLongEdge',
        scalingMode: 'actualSize',
      },
    });

    const posterProfile = await ctx.vault.mutate({
      op: 'createPrintProfile',
      input: {
        name: 'A3 Color Poster',
        paperSize: 'a3',
        paperSource: 'auto',
        copies: 1,
        colorMode: 'color',
        duplexMode: 'oneSided',
        scalingMode: 'fitToPage',
      },
    });

    render(App, { props: { vault: ctx.vault, shell: ctx.shell, pdf: ctx.pdf } });
    await openLibraryAll();
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Science Poster'));

    const drawer = await screen.findByTestId('asset-inspector-drawer');
    const printSection = within(drawer).getByTestId('asset-print-settings-section');

    // Link Worksheet A4, then override Paper Size -> A3 and Tray -> Bypass Tray
    const profileSelect = within(printSection).getByTestId(
      'asset-print-profile-select'
    ) as HTMLSelectElement;
    await user.selectOptions(profileSelect, worksheetProfile.id);
    await waitFor(() => {
      expect(within(printSection).getByTestId('asset-print-summary')).toHaveTextContent(
        /20 copies/i
      );
    });
    await user.click(within(printSection).getByTestId('toggle-print-overrides'));
    await user.selectOptions(within(printSection).getByLabelText(/^paper size$/i), 'a3');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-paperSize')).toHaveTextContent(
        'Overridden'
      );
    });
    await user.selectOptions(within(printSection).getByLabelText(/^tray$/i), 'bypassTray');
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-paperSource')).toHaveTextContent(
        'Overridden'
      );
    });

    // R9: Switching to A3 Color Poster auto-prunes paperSize=a3 (matches baseline) and keeps ONLY paperSource=bypassTray
    await user.selectOptions(profileSelect, posterProfile.id);
    const switchNotice = await within(printSection).findByTestId('print-profile-switch-notice');
    expect(switchNotice).toHaveTextContent(/Kept 1 Asset override on top of A3 Color Poster/i);
    expect(within(printSection).getByTestId('print-field-badge-paperSize')).toHaveTextContent(
      'Inherited'
    );
    expect(within(printSection).getByTestId('print-field-badge-paperSource')).toHaveTextContent(
      'Overridden'
    );

    const prunedSnapshot = await ctx.vault.query({
      op: 'getVaultSnapshot',
      input: { inspectedAssetId: ctx.assets.poster.id },
    });
    expect(prunedSnapshot.inspectedAsset?.printOverrides).toEqual({
      paperSource: 'bypassTray',
    });

    // R10: Open Settings via "Save as Print Profile…", dismiss Create form, switch tabs & back -> Create form must NOT reopen
    await user.click(within(printSection).getByTestId('save-as-print-profile-btn'));
    const settingsModal = await screen.findByTestId('settings-modal');
    expect(await within(settingsModal).findByTestId('print-profile-form')).toBeInTheDocument();

    await user.click(within(settingsModal).getByRole('button', { name: /^cancel$/i }));
    await waitFor(() => {
      expect(within(settingsModal).queryByTestId('print-profile-form')).not.toBeInTheDocument();
    });

    await user.click(within(settingsModal).getByRole('tab', { name: /^printers$/i }));
    await within(settingsModal).findByTestId('printers-settings');
    await user.click(within(settingsModal).getByRole('tab', { name: /^print profiles$/i }));
    await within(settingsModal).findByTestId('print-profiles-settings');
    expect(within(settingsModal).queryByTestId('print-profile-form')).not.toBeInTheDocument();

    // R8: Dirty Edit guard when clicking Edit or Duplicate on another Print Profile
    await user.click(
      within(settingsModal).getByRole('button', { name: /edit print profile worksheet a4/i })
    );
    const editForm = await within(settingsModal).findByTestId('print-profile-form');
    const nameInput = within(editForm).getByLabelText(/print profile name/i) as HTMLInputElement;
    await user.type(nameInput, ' Draft');

    await user.click(
      within(settingsModal).getByRole('button', { name: /edit print profile a3 color poster/i })
    );
    const discardBanner = await within(editForm).findByTestId('print-profile-discard-confirm');
    expect(nameInput.value).toBe('Worksheet A4 Draft');

    await user.click(within(discardBanner).getByRole('button', { name: /discard changes/i }));
    await waitFor(() => {
      expect(
        (within(editForm).getByLabelText(/print profile name/i) as HTMLInputElement).value
      ).toBe('A3 Color Poster');
    });
  });
});
