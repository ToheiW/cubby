import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { openLibraryAll, renderApp } from './test/testVaultHarness';

describe('iPhone Sync desktop settings modal & live refresh (real Rust SyncServerManager)', () => {
  it('toggles Local Sync on and off, renders a scannable QR payload, and updates the sidebar indicator', async () => {
    const user = userEvent.setup();
    const { shell } = await renderApp(App);

    // Wait for AppShell to finish booting
    const syncButton = await screen.findByTestId('sidebar-iphone-sync-button');
    expect(screen.queryByTestId('sidebar-iphone-sync-active-dot')).toBeNull();

    // Open Settings directly to iPhone Sync tab
    await user.click(syncButton);
    const modal = await screen.findByTestId('settings-modal');
    expect(within(modal).getByTestId('iphone-sync-settings')).toBeInTheDocument();

    const toggle = await screen.findByTestId('local-sync-toggle');
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByTestId('sync-status-badge')).toHaveTextContent('Off');
    expect(screen.queryByTestId('sync-qr-section')).toBeNull();

    // Enable Local Sync -> real Rust SyncServerManager starts TLS listener on ephemeral port
    await user.click(toggle);

    await waitFor(() => {
      expect(screen.getByTestId('local-sync-toggle')).toHaveAttribute('aria-checked', 'true');
    });
    expect(screen.getByTestId('sync-status-badge')).toHaveTextContent('Listening');
    expect(screen.getByTestId('sync-listener-details')).toHaveTextContent('_cubby-sync._tcp');
    expect(screen.getByTestId('sidebar-iphone-sync-active-dot')).toBeInTheDocument();

    // Verify rendered SVG QR code encodes the exact live QrPairingPayload JSON
    const qrSvg = screen.getByTestId('sync-qr-svg');
    const pathEl = qrSvg.querySelector('path');
    expect(pathEl?.getAttribute('d')).toBeTruthy();

    const encodedRaw = qrSvg.getAttribute('data-qr-payload');
    expect(encodedRaw).toBeTruthy();
    const encoded = JSON.parse(encodedRaw!);
    const liveStatus = await shell.getLocalSyncStatus();
    expect(liveStatus.running).toBe(true);
    expect(encoded).toMatchObject({
      host: liveStatus.qrPayload!.host,
      port: liveStatus.qrPayload!.port,
      vaultId: liveStatus.qrPayload!.vaultId,
      certFingerprint: liveStatus.qrPayload!.certFingerprint,
      pairingCode: liveStatus.qrPayload!.pairingCode,
    });
    expect(encoded.port).toBeGreaterThan(0);
    expect(encoded.certFingerprint).toMatch(/^[0-9a-f]{64}$/);

    // Disable Local Sync -> listener stops cleanly and sidebar indicator clears
    await user.click(screen.getByTestId('local-sync-toggle'));
    await waitFor(() => {
      expect(screen.getByTestId('local-sync-toggle')).toHaveAttribute('aria-checked', 'false');
    });
    expect(screen.queryByTestId('sync-qr-section')).toBeNull();
    expect(screen.queryByTestId('sidebar-iphone-sync-active-dot')).toBeNull();

    // Escape closes the modal cleanly
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByTestId('settings-modal')).toBeNull();
    });
  });

  it('switches between LAN and Tailscale hosts and refreshes the single-use pairing code', async () => {
    const user = userEvent.setup();
    const { bridge } = await renderApp(App);

    await bridge.setSyncHostsOverride('192.168.1.42', ['100.64.12.8']);

    await user.click(await screen.findByTestId('sidebar-iphone-sync-button'));
    await user.click(await screen.findByTestId('local-sync-toggle'));

    const qrSvg = await screen.findByTestId('sync-qr-svg');
    const initialPayload = JSON.parse(qrSvg.getAttribute('data-qr-payload')!);
    expect(initialPayload.host).toBe('192.168.1.42');
    expect(initialPayload.fallbackHosts).toEqual(['100.64.12.8']);

    // Host selector lists both LAN and Tailscale options
    const hostSelect = screen.getByTestId('sync-host-selector') as HTMLSelectElement;
    expect(Array.from(hostSelect.options).map((o) => o.textContent)).toEqual([
      'LAN · 192.168.1.42',
      'Tailscale · 100.64.12.8',
    ]);

    // Switch to Tailscale IP -> QR payload promotes Tailscale IP and mints a fresh code
    await user.selectOptions(hostSelect, '100.64.12.8');

    await waitFor(() => {
      const updated = JSON.parse(screen.getByTestId('sync-qr-svg').getAttribute('data-qr-payload')!);
      expect(updated.host).toBe('100.64.12.8');
    });

    const tailscalePayload = JSON.parse(
      screen.getByTestId('sync-qr-svg').getAttribute('data-qr-payload')!
    );
    expect(tailscalePayload.fallbackHosts).toEqual(['192.168.1.42']);
    expect(tailscalePayload.pairingCode).not.toBe(initialPayload.pairingCode);

    // Click Refresh Code -> mints another fresh pairing code while keeping Tailscale host
    await user.click(screen.getByTestId('sync-refresh-code-button'));

    await waitFor(() => {
      const refreshed = JSON.parse(
        screen.getByTestId('sync-qr-svg').getAttribute('data-qr-payload')!
      );
      expect(refreshed.pairingCode).not.toBe(tailscalePayload.pairingCode);
    });

    const refreshedPayload = JSON.parse(
      screen.getByTestId('sync-qr-svg').getAttribute('data-qr-payload')!
    );
    expect(refreshedPayload.host).toBe('100.64.12.8');
    expect(screen.getByTestId('sync-pairing-code')).toHaveTextContent(refreshedPayload.pairingCode);
  });

  it('lists Paired Devices with last-synced timestamps and revokes them via real Rust storage', async () => {
    const user = userEvent.setup();
    const { bridge, shell } = await renderApp(App);

    // Start with empty Paired Devices list
    await user.click(await screen.findByTestId('sidebar-iphone-sync-button'));
    expect(await screen.findByTestId('paired-devices-empty')).toBeInTheDocument();

    // Enable sync and pair two devices through real Rust SyncAuthStore + vault.db sync_peers
    await user.click(screen.getByTestId('local-sync-toggle'));
    const initialQrSvg = await screen.findByTestId('sync-qr-svg');
    const codeBeforePair = JSON.parse(initialQrSvg.getAttribute('data-qr-payload')!).pairingCode;

    await bridge.pairTestDevice({
      deviceId: 'iphone-scott-1',
      deviceName: 'Scott’s iPhone 16 Pro',
      markSynced: true,
    });
    await bridge.pairTestDevice({
      deviceId: 'ipad-classroom-2',
      deviceName: 'Classroom iPad',
      markSynced: false,
    });

    // VaultDbWatcher emits `vault-changed` while modal stays open -> live-refreshes Paired Devices
    // and replaces the consumed single-use pairing code without closing/reopening Settings
    shell.emitVaultChanged();

    const list = await screen.findByTestId('paired-devices-list');
    await waitFor(() => {
      expect(within(list).getAllByTestId('paired-device-row')).toHaveLength(2);
    });
    expect(list).toHaveTextContent('Scott’s iPhone 16 Pro');
    expect(list).toHaveTextContent('Classroom iPad');
    expect(list).toHaveTextContent('Last synced: Never');
    const codeAfterPair = JSON.parse(
      screen.getByTestId('sync-qr-svg').getAttribute('data-qr-payload')!
    ).pairingCode;
    expect(codeAfterPair).not.toBe(codeBeforePair);

    // Revoke the first device and verify real Rust backend drops it immediately
    await user.click(screen.getByTestId('revoke-device-iphone-scott-1'));

    await waitFor(() => {
      expect(within(screen.getByTestId('paired-devices-list')).getAllByTestId('paired-device-row')).toHaveLength(1);
    });
    expect(screen.getByTestId('paired-devices-list')).not.toHaveTextContent('Scott’s iPhone 16 Pro');
    expect(await shell.listPairedDevices()).toHaveLength(1);

    // Revoke the remaining device -> returns to clean empty state
    await user.click(screen.getByTestId('revoke-device-ipad-classroom-2'));
    expect(await screen.findByTestId('paired-devices-empty')).toBeInTheDocument();
    expect(await shell.listPairedDevices()).toEqual([]);
  });

  it('bumps PRAGMA data_version on incoming synced writes and live-refreshes open desktop views', async () => {
    const user = userEvent.setup();
    const { bridge, shell } = await renderApp(App, {
      seed: {
        lessons: [{ title: 'Morning Warmup' }],
      },
    });

    // Switch to Lessons tab so open Lessons view is visible
    await openLibraryAll();
    const lessonsTab = await screen.findByRole('tab', { name: /Lessons/i });
    await user.click(lessonsTab);
    expect(await screen.findByText('Morning Warmup')).toBeInTheDocument();

    // Simulate an incoming synced write applied by a separate SQLite connection
    const writeInfo = await bridge.applyExternalVaultWrite('Phonics Game From iPhone');
    expect(writeInfo.dataVersionBefore).not.toBeNull();
    expect(writeInfo.dataVersionAfter).not.toBeNull();
    expect(writeInfo.dataVersionAfter!).toBeGreaterThan(writeInfo.dataVersionBefore!);

    // VaultDbWatcher emits `vault-changed` -> VaultStore calls GetVaultSnapshot -> live UI update
    shell.emitVaultChanged();

    expect(await screen.findByText('Phonics Game From iPhone')).toBeInTheDocument();
  });
});
