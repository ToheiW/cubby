import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { createTestVault } from './test/testVaultHarness';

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

    // 1. Open Settings from the sidebar and create a Print Profile
    await user.click(await screen.findByTestId('sidebar-settings-button'));
    const settingsModal = await screen.findByTestId('settings-modal');
    expect(within(settingsModal).getByText(/no print profiles yet/i)).toBeInTheDocument();

    await user.click(within(settingsModal).getByRole('button', { name: /new print profile/i }));
    const form = await within(settingsModal).findByTestId('print-profile-form');

    await user.type(within(form).getByLabelText(/profile name/i), 'Class Worksheet');
    const copiesInput = within(form).getByLabelText(/copies/i);
    await user.clear(copiesInput);
    await user.type(copiesInput, '18');
    await user.selectOptions(within(form).getByLabelText(/duplex/i), 'twoSidedLongEdge');
    await user.click(within(form).getByRole('button', { name: /create profile/i }));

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

    await waitFor(() => {
      expect(
        (within(printSection).getByLabelText(/^copies$/i) as HTMLInputElement).value
      ).toBe('18');
    });
    expect(within(printSection).getByTestId('print-field-badge-copies')).toHaveTextContent(
      'Inherited'
    );
    expect(within(printSection).getByTestId('print-field-badge-duplexMode')).toHaveTextContent(
      'Inherited'
    );
    expect(
      (within(printSection).getByLabelText(/^duplex$/i) as HTMLSelectElement).value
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
    const editCopies = within(editForm).getByLabelText(/copies/i);
    await user.clear(editCopies);
    await user.type(editCopies, '22');
    await user.click(within(editForm).getByRole('button', { name: /save profile/i }));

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

    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await user.click(await screen.findByText('Weather Poster'));

    const drawer = await screen.findByTestId('asset-inspector-drawer');
    const printSection = within(drawer).getByTestId('asset-print-settings-section');

    // Image Asset defaults to Fit to page with no profile
    expect(
      (within(printSection).getByLabelText(/^scaling$/i) as HTMLSelectElement).value
    ).toBe('fitToPage');
    expect(within(printSection).getByTestId('print-field-badge-scalingMode')).toHaveTextContent(
      'Default'
    );

    // Set standalone custom copies = 4 and color = Color
    const copiesInput = within(printSection).getByLabelText(/^copies$/i) as HTMLInputElement;
    await fireEvent.change(copiesInput, { target: { value: '4' } });
    await waitFor(() => {
      expect(within(printSection).getByTestId('print-field-badge-copies')).toHaveTextContent(
        'Custom'
      );
    });

    await user.selectOptions(within(printSection).getByLabelText(/^color$/i), 'color');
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
      colorMode: 'color',
    });
    expect(snapshot.inspectedAsset?.effectivePrintSettings).toMatchObject({
      copies: 4,
      colorMode: 'color',
      scalingMode: 'fitToPage',
      paperSize: 'a4',
      paperSource: 'auto',
      duplexMode: 'oneSided',
    });
  });
});
