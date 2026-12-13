<script lang="ts">
  import {
    AlertCircle,
    CheckCircle2,
    Clock,
    RefreshCw,
    ShieldCheck,
    Smartphone,
    Trash2,
    Wifi,
  } from 'lucide-svelte';
  import { onMount } from 'svelte';
  import { useDesktopShell } from '$lib/context/appContext';
  import type { LocalSyncStatus, QrPairingPayload } from '$lib/types';
  import { encodeQrSvg } from '$lib/utils/qrCode';

  interface Props {
    onStatusChange?: (status: LocalSyncStatus) => void;
  }

  let { onStatusChange }: Props = $props();

  const shell = useDesktopShell();

  let status = $state<LocalSyncStatus | null>(null);
  let loading = $state(true);
  let toggling = $state(false);
  let refreshingCode = $state(false);
  let revokingDeviceId = $state<string | null>(null);
  let errorMessage = $state<string | null>(null);
  let nowMs = $state(Date.now());
  let requestGen = 0;
  let disposed = false;

  function isTailscaleIp(host: string): boolean {
    const parts = host.split('.').map(Number);
    return (
      parts.length === 4 &&
      parts.every((n) => Number.isInteger(n) && n >= 0 && n <= 255) &&
      parts[0] === 100 &&
      parts[1] >= 64 &&
      parts[1] <= 127
    );
  }

  function isPrivateLanIp(host: string): boolean {
    const parts = host.split('.').map(Number);
    if (parts.length !== 4 || !parts.every((n) => Number.isInteger(n) && n >= 0 && n <= 255)) {
      return false;
    }
    return (
      parts[0] === 10 ||
      (parts[0] === 172 && parts[1] >= 16 && parts[1] <= 31) ||
      (parts[0] === 192 && parts[1] === 168)
    );
  }

  function formatHostLabel(host: string): string {
    if (isTailscaleIp(host)) {
      return `Tailscale · ${host}`;
    }
    if (isPrivateLanIp(host)) {
      return `LAN · ${host}`;
    }
    if (host === '127.0.0.1' || host === '::1') {
      return `Local · ${host}`;
    }
    return host;
  }

  function formatTimestamp(iso: string | null): string {
    if (!iso) {
      return 'Never';
    }
    const parsed = Date.parse(iso);
    if (Number.isNaN(parsed)) {
      return iso;
    }
    return new Intl.DateTimeFormat(undefined, {
      dateStyle: 'medium',
      timeStyle: 'short',
    }).format(new Date(parsed));
  }

  function formatExpiry(expiresAt: string, currentMs: number): {
    label: string;
    expired: boolean;
  } {
    const targetMs = Date.parse(expiresAt);
    if (Number.isNaN(targetMs)) {
      return { label: 'Active', expired: false };
    }
    const remainingSec = Math.floor((targetMs - currentMs) / 1000);
    if (remainingSec <= 0) {
      return { label: 'Code expired', expired: true };
    }
    const mins = Math.floor(remainingSec / 60);
    const secs = remainingSec % 60;
    const formatted = mins > 0 ? `${mins}m ${String(secs).padStart(2, '0')}s` : `${secs}s`;
    return { label: `Expires in ${formatted}`, expired: false };
  }

  function serializeQrPayload(qr: QrPairingPayload): string {
    return JSON.stringify({
      version: qr.version,
      host: qr.host,
      port: qr.port,
      vaultId: qr.vaultId,
      certFingerprint: qr.certFingerprint,
      pairingCode: qr.pairingCode,
      fallbackHosts: qr.fallbackHosts ?? [],
      expiresAt: qr.expiresAt,
    });
  }

  const availableHosts = $derived.by(() => {
    const qr = status?.qrPayload;
    if (!qr) {
      return [] as string[];
    }
    const seen = new Set<string>();
    const list: string[] = [];
    for (const h of [qr.host, ...(qr.fallbackHosts ?? [])]) {
      if (h && !seen.has(h)) {
        seen.add(h);
        list.push(h);
      }
    }
    return list;
  });

  const pairedDevices = $derived(status?.pairedDevices ?? []);

  const qrJson = $derived.by(() => {
    const qr = status?.qrPayload;
    return qr ? serializeQrPayload(qr) : null;
  });

  const qrSvg = $derived.by(() => {
    if (!qrJson) {
      return null;
    }
    try {
      return encodeQrSvg(qrJson);
    } catch {
      return null;
    }
  });

  const expiryInfo = $derived.by(() => {
    const qr = status?.qrPayload;
    if (!qr) {
      return null;
    }
    return formatExpiry(qr.expiresAt, nowMs);
  });

  function applyStatus(next: LocalSyncStatus) {
    status = next;
    onStatusChange?.(next);
  }

  async function loadStatus() {
    const gen = ++requestGen;
    loading = true;
    errorMessage = null;
    try {
      const next = await shell.getLocalSyncStatus();
      if (disposed || gen !== requestGen) {
        return;
      }
      applyStatus(next);
      nowMs = Date.now();
    } catch (err) {
      if (disposed || gen !== requestGen) {
        return;
      }
      errorMessage = err instanceof Error ? err.message : String(err);
    } finally {
      if (!disposed && gen === requestGen) {
        loading = false;
      }
    }
  }

  async function refreshStatusSilently() {
    if (disposed || toggling || refreshingCode || revokingDeviceId !== null) {
      return;
    }
    const gen = requestGen;
    try {
      const next = await shell.getLocalSyncStatus();
      if (disposed || gen !== requestGen || toggling || refreshingCode || revokingDeviceId !== null) {
        return;
      }
      applyStatus(next);
      nowMs = Date.now();
    } catch {
      // Silent background refresh ignores transient errors to avoid disrupting active UI
    }
  }

  async function handleToggleSync() {
    if (!status || toggling || refreshingCode) {
      return;
    }
    const gen = ++requestGen;
    const nextEnabled = !status.running;
    toggling = true;
    errorMessage = null;
    try {
      const next = await shell.setLocalSyncEnabled(nextEnabled);
      if (disposed || gen !== requestGen) {
        return;
      }
      applyStatus(next);
      nowMs = Date.now();
    } catch (err) {
      if (disposed || gen !== requestGen) {
        return;
      }
      errorMessage = err instanceof Error ? err.message : String(err);
    } finally {
      if (!disposed && gen === requestGen) {
        toggling = false;
      }
    }
  }

  async function handleRefreshCode(preferredHost?: string) {
    if (!status?.running || toggling || refreshingCode) {
      return;
    }
    const gen = ++requestGen;
    refreshingCode = true;
    errorMessage = null;
    try {
      const targetHost = preferredHost ?? status.qrPayload?.host ?? null;
      const freshQr = await shell.regenerateSyncPairingCode(targetHost);
      if (disposed || gen !== requestGen || !status?.running) {
        return;
      }
      const next: LocalSyncStatus = {
        ...status,
        host: freshQr.host,
        fallbackHosts: freshQr.fallbackHosts,
        qrPayload: freshQr,
      };
      applyStatus(next);
      nowMs = Date.now();
    } catch (err) {
      if (disposed || gen !== requestGen) {
        return;
      }
      errorMessage = err instanceof Error ? err.message : String(err);
    } finally {
      if (!disposed && gen === requestGen) {
        refreshingCode = false;
      }
    }
  }

  async function handleRevokeDevice(deviceId: string) {
    if (revokingDeviceId || toggling) {
      return;
    }
    const gen = ++requestGen;
    revokingDeviceId = deviceId;
    errorMessage = null;
    try {
      await shell.revokePairedDevice(deviceId);
      if (disposed || gen !== requestGen) {
        return;
      }
      const next = await shell.getLocalSyncStatus();
      if (disposed || gen !== requestGen) {
        return;
      }
      applyStatus(next);
      nowMs = Date.now();
    } catch (err) {
      if (disposed || gen !== requestGen) {
        return;
      }
      errorMessage = err instanceof Error ? err.message : String(err);
    } finally {
      if (!disposed && gen === requestGen) {
        revokingDeviceId = null;
      }
    }
  }

  onMount(() => {
    disposed = false;
    void loadStatus();
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 1000);

    let unlistenVaultChanged: (() => void) | null = null;
    void shell
      .onVaultChanged(() => {
        void refreshStatusSilently();
      })
      .then((unlisten) => {
        if (disposed) {
          unlisten();
        } else {
          unlistenVaultChanged = unlisten;
        }
      })
      .catch(() => {});

    return () => {
      disposed = true;
      clearInterval(timer);
      if (unlistenVaultChanged) {
        unlistenVaultChanged();
      }
    };
  });
</script>

<div class="space-y-5" data-testid="iphone-sync-settings">
  {#if errorMessage}
    <div
      role="alert"
      data-testid="iphone-sync-error"
      class="flex items-start justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-800"
    >
      <div class="flex items-start gap-2">
        <AlertCircle class="mt-0.5 h-4 w-4 shrink-0 text-rose-600" />
        <span>{errorMessage}</span>
      </div>
      <button
        type="button"
        onclick={() => (errorMessage = null)}
        class="shrink-0 font-medium text-rose-700 hover:text-rose-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  {#if loading && !status}
    <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-6 text-center text-xs text-slate-500">
      Loading iPhone Sync status…
    </div>
  {:else if status}
    <!-- Local Sync listener toggle card -->
    <section
      aria-label="Local Sync listener"
      class="rounded-xl border border-slate-200 bg-slate-50/70 p-4"
    >
      <div class="flex items-start justify-between gap-4">
        <div class="space-y-1">
          <div class="flex items-center gap-2">
            <h3 class="text-sm font-semibold text-slate-900">Local Sync</h3>
            {#if status.running}
              <span
                data-testid="sync-status-badge"
                class="inline-flex items-center gap-1.5 rounded-full bg-emerald-100 px-2 py-0.5 text-[11px] font-semibold text-emerald-800"
              >
                <span class="h-1.5 w-1.5 rounded-full bg-emerald-600"></span>
                Listening
              </span>
            {:else}
              <span
                data-testid="sync-status-badge"
                class="inline-flex items-center gap-1.5 rounded-full bg-slate-200/80 px-2 py-0.5 text-[11px] font-medium text-slate-600"
              >
                Off
              </span>
            {/if}
          </div>
          <p class="text-xs leading-relaxed text-slate-600">
            Sync directly with Cubby on your iPhone over encrypted local Wi-Fi or Tailscale—zero
            cloud servers or accounts required.
          </p>
        </div>

        <button
          type="button"
          role="switch"
          aria-checked={status.running}
          aria-label="Enable Local Sync"
          data-testid="local-sync-toggle"
          disabled={toggling || refreshingCode}
          onclick={() => void handleToggleSync()}
          class="relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-2 disabled:cursor-not-allowed disabled:opacity-60 {status.running
            ? 'bg-emerald-600'
            : 'bg-slate-300'}"
        >
          <span
            class="pointer-events-none inline-block h-4 w-4 rounded-full bg-white shadow-xs transition-transform {status.running
              ? 'translate-x-6'
              : 'translate-x-1'}"
          ></span>
        </button>
      </div>

      {#if status.running && status.host && status.port}
        <div
          data-testid="sync-listener-details"
          class="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1.5 border-t border-slate-200/80 pt-3 text-[11px] text-slate-600"
        >
          <span class="inline-flex items-center gap-1.5 font-mono">
            <Wifi class="h-3.5 w-3.5 text-emerald-600" />
            {status.host}:{status.port}
          </span>
          <span class="inline-flex items-center gap-1.5">
            <CheckCircle2 class="h-3.5 w-3.5 text-emerald-600" />
            Bonjour <code class="font-mono text-slate-700">_cubby-sync._tcp</code>
          </span>
          {#if status.certFingerprint}
            <span
              class="inline-flex items-center gap-1.5 font-mono"
              title="Pinned TLS SHA-256 fingerprint: {status.certFingerprint}"
            >
              <ShieldCheck class="h-3.5 w-3.5 text-slate-500" />
              TLS {status.certFingerprint.slice(0, 12)}…
            </span>
          {/if}
        </div>
      {/if}
    </section>

    <!-- Live Pair / Connect QR Code -->
    {#if status.running && status.qrPayload && qrSvg && qrJson}
      {@const qr = status.qrPayload}
      <section
        aria-label="Pair and Connect QR Code"
        data-testid="sync-qr-section"
        class="rounded-xl border border-slate-200 bg-white p-4"
      >
        <div class="flex flex-col gap-4 sm:flex-row sm:items-start">
          <div class="shrink-0 self-center sm:self-start">
            <div class="rounded-xl border border-slate-200 bg-white p-2 shadow-xs">
              <svg
                data-testid="sync-qr-svg"
                data-qr-payload={qrJson}
                role="img"
                aria-label="Pair and Connect QR Code for {qr.host}:{qr.port}"
                viewBox="0 0 {qrSvg.viewBoxSize} {qrSvg.viewBoxSize}"
                class="h-44 w-44"
                shape-rendering="crispEdges"
              >
                <rect width={qrSvg.viewBoxSize} height={qrSvg.viewBoxSize} fill="#ffffff" />
                <path d={qrSvg.pathData} fill="#0f172a" />
              </svg>
            </div>
          </div>

          <div class="min-w-0 flex-1 space-y-3">
            <div>
              <h3 class="text-sm font-semibold text-slate-900">Pair / Connect QR Code</h3>
              <p class="mt-1 text-xs leading-relaxed text-slate-600">
                Scan from Cubby on your iPhone to pair for the first time, or to connect directly
                when school Wi-Fi blocks Bonjour discovery.
              </p>
            </div>

            {#if availableHosts.length > 1}
              <div class="space-y-1.5">
                <label
                  for="sync-host-select"
                  class="block text-[11px] font-semibold uppercase tracking-wider text-slate-500"
                >
                  Connection Address
                </label>
                <select
                  id="sync-host-select"
                  data-testid="sync-host-selector"
                  value={qr.host}
                  disabled={refreshingCode}
                  onchange={(e) => void handleRefreshCode(e.currentTarget.value)}
                  class="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-900 focus:border-slate-900 focus:outline-none focus:ring-2 focus:ring-slate-900/15 disabled:opacity-60"
                >
                  {#each availableHosts as hostOption (hostOption)}
                    <option value={hostOption}>{formatHostLabel(hostOption)}</option>
                  {/each}
                </select>
              </div>
            {/if}

            <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2">
              <div class="min-w-0 space-y-0.5">
                <div class="text-[10px] font-semibold uppercase tracking-wider text-slate-500">
                  One-time Pairing Code
                </div>
                <div
                  data-testid="sync-pairing-code"
                  class="font-mono text-xs font-semibold tracking-wide text-slate-900"
                >
                  {qr.pairingCode}
                </div>
                {#if expiryInfo}
                  <div
                    data-testid="sync-pairing-expiry"
                    class="inline-flex items-center gap-1 text-[11px] {expiryInfo.expired
                      ? 'font-medium text-amber-700'
                      : 'text-slate-500'}"
                  >
                    <Clock class="h-3 w-3" />
                    <span>{expiryInfo.label}</span>
                  </div>
                {/if}
              </div>

              <button
                type="button"
                data-testid="sync-refresh-code-button"
                disabled={refreshingCode}
                onclick={() => void handleRefreshCode()}
                class="lv-press inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-800 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
              >
                <RefreshCw class="h-3.5 w-3.5 {refreshingCode ? 'animate-spin' : ''}" />
                <span>Refresh Code</span>
              </button>
            </div>
          </div>
        </div>
      </section>
    {/if}

    <!-- Paired Devices list -->
    <section aria-label="Paired Devices" class="space-y-2.5">
      <div class="flex items-center justify-between">
        <h3 class="text-sm font-semibold text-slate-900">Paired Devices</h3>
        <span class="text-xs text-slate-500">
          {pairedDevices.length}
          {pairedDevices.length === 1 ? 'device' : 'devices'}
        </span>
      </div>

      {#if pairedDevices.length === 0}
        <div
          data-testid="paired-devices-empty"
          class="rounded-xl border border-dashed border-slate-300 bg-slate-50/50 px-4 py-6 text-center"
        >
          <Smartphone class="mx-auto h-5 w-5 text-slate-400" />
          <p class="mt-2 text-xs font-medium text-slate-700">No Paired Devices yet</p>
          <p class="mt-0.5 text-[11px] text-slate-500">
            Enable Local Sync above and scan the QR code from Cubby on your iPhone.
          </p>
        </div>
      {:else}
        <ul
          data-testid="paired-devices-list"
          class="divide-y divide-slate-200 overflow-hidden rounded-xl border border-slate-200 bg-white"
        >
          {#each pairedDevices as device (device.deviceId)}
            <li
              data-testid="paired-device-row"
              class="flex items-center justify-between gap-3 px-4 py-3"
            >
              <div class="flex min-w-0 items-center gap-3">
                <div
                  class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-slate-100 text-slate-600"
                >
                  <Smartphone class="h-4 w-4" />
                </div>
                <div class="min-w-0">
                  <div class="truncate text-xs font-semibold text-slate-900">
                    {device.deviceName}
                  </div>
                  <div class="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-slate-500">
                    <span>Paired {formatTimestamp(device.pairedAt)}</span>
                    <span aria-hidden="true">·</span>
                    <span data-testid="paired-device-last-synced">
                      Last synced: {formatTimestamp(device.lastSyncedAt)}
                    </span>
                  </div>
                </div>
              </div>

              <button
                type="button"
                data-testid="revoke-device-{device.deviceId}"
                aria-label="Revoke {device.deviceName}"
                disabled={revokingDeviceId === device.deviceId}
                onclick={() => void handleRevokeDevice(device.deviceId)}
                class="lv-press inline-flex shrink-0 items-center gap-1 rounded-lg border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-100 hover:text-rose-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1 disabled:opacity-60"
              >
                <Trash2 class="h-3.5 w-3.5" />
                <span>{revokingDeviceId === device.deviceId ? 'Revoking…' : 'Revoke'}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}
</div>
