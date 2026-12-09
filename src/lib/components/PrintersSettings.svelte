<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    Pencil,
    Plus,
    Printer,
    RefreshCw,
    Star,
    Trash2,
    Wifi,
    XCircle,
  } from 'lucide-svelte';
  import { useDesktopShell } from '$lib/context/appContext';
  import type { DriverDialect, PrinterConfig, PrinterStatus } from '$lib/types';

  const desktopShell = useDesktopShell();

  type FormMode = 'create' | 'edit' | null;

  let printers = $state<PrinterConfig[]>([]);
  let cupsQueues = $state<string[]>([]);
  let macOsPresets = $state<string[]>([]);
  let isLoading = $state(true);
  let loadError = $state<string | null>(null);

  let formMode = $state<FormMode>(null);
  let editingId = $state<string | null>(null);
  let name = $state('');
  let cupsQueue = $state('');
  let ippUri = $state('');
  let macosPresetName = $state('');
  let driverDialect = $state<DriverDialect>('konicaMinoltaC458');
  let isDefault = $state(false);
  let maxCopiesPerItem = $state(100);
  let maxTotalSheetsPerBatch = $state(500);
  let formError = $state<string | null>(null);
  let isSaving = $state(false);

  let testingPrinterId = $state<string | null>(null);
  let testStatuses = $state<Record<string, PrinterStatus>>({});
  let testErrors = $state<Record<string, string>>({});

  async function loadInitialData() {
    isLoading = true;
    loadError = null;
    try {
      const [loadedPrinters, loadedQueues] = await Promise.all([
        desktopShell.listPrinters(),
        desktopShell.listCupsQueues().catch(() => [] as string[]),
      ]);
      printers = loadedPrinters;
      cupsQueues = loadedQueues;
    } catch (err) {
      loadError = err instanceof Error ? err.message : String(err);
    } finally {
      isLoading = false;
    }
  }

  $effect(() => {
    void loadInitialData();
  });

  let presetRefreshSeq = 0;

  async function refreshPresetsForQueue(queue: string) {
    const seq = ++presetRefreshSeq;
    const trimmed = queue.trim();
    if (!trimmed) {
      macOsPresets = [];
      return;
    }
    try {
      const presets = await desktopShell.listMacOsPrintPresets(trimmed);
      if (seq === presetRefreshSeq) {
        macOsPresets = presets;
      }
    } catch {
      if (seq === presetRefreshSeq) {
        macOsPresets = [];
      }
    }
  }

  function openCreateForm(template?: 'c458') {
    formMode = 'create';
    editingId = null;
    if (template === 'c458') {
      name = 'KONICA MINOLTA bizhub C458';
      cupsQueue = 'KONICA_MINOLTA_bizhub_C458';
      ippUri = 'http://192.168.48.255:631/ipp';
      driverDialect = 'konicaMinoltaC458';
    } else {
      name = '';
      cupsQueue = cupsQueues[0] ?? '';
      ippUri = '';
      driverDialect = 'genericCups';
    }
    macosPresetName = '';
    isDefault = printers.length === 0;
    maxCopiesPerItem = 100;
    maxTotalSheetsPerBatch = 500;
    formError = null;
    void refreshPresetsForQueue(cupsQueue);
  }

  function openEditForm(printer: PrinterConfig) {
    formMode = 'edit';
    editingId = printer.id;
    name = printer.name;
    cupsQueue = printer.cupsQueue;
    ippUri = printer.ippUri ?? '';
    macosPresetName = printer.macosPresetName ?? '';
    driverDialect = printer.driverDialect ?? 'konicaMinoltaC458';
    isDefault = printer.isDefault ?? false;
    maxCopiesPerItem = printer.maxCopiesPerItem ?? 100;
    maxTotalSheetsPerBatch = printer.maxTotalSheetsPerBatch ?? 500;
    formError = null;
    void refreshPresetsForQueue(printer.cupsQueue);
  }

  function closeForm() {
    formMode = null;
    editingId = null;
    formError = null;
  }

  function slugifyId(rawName: string): string {
    const base = rawName
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 32);
    const prefix = base || 'printer';
    const existing = new Set(printers.map((p) => p.id));
    if (!existing.has(prefix)) {
      return prefix;
    }
    let suffix = 2;
    while (existing.has(`${prefix}-${suffix}`)) {
      suffix += 1;
    }
    return `${prefix}-${suffix}`;
  }

  async function handleSaveForm(event: SubmitEvent) {
    event.preventDefault();
    const trimmedName = name.trim();
    const trimmedQueue = cupsQueue.trim();
    if (!trimmedName) {
      formError = 'Printer display name is required.';
      return;
    }
    if (!trimmedQueue) {
      formError = 'CUPS queue name is required.';
      return;
    }
    const parsedMaxCopies = Math.trunc(Number(maxCopiesPerItem));
    if (!Number.isFinite(parsedMaxCopies) || parsedMaxCopies < 1 || parsedMaxCopies > 999) {
      formError = 'Max copies per item must be between 1 and 999.';
      return;
    }
    const parsedMaxSheets = Math.trunc(Number(maxTotalSheetsPerBatch));
    if (!Number.isFinite(parsedMaxSheets) || parsedMaxSheets < 1 || parsedMaxSheets > 10000) {
      formError = 'Max total sheets per batch must be between 1 and 10000.';
      return;
    }

    const nextPrinter: PrinterConfig = {
      id: formMode === 'edit' && editingId ? editingId : slugifyId(trimmedName),
      name: trimmedName,
      cupsQueue: trimmedQueue,
      ippUri: ippUri.trim() ? ippUri.trim() : null,
      macosPresetName: macosPresetName.trim() ? macosPresetName.trim() : null,
      driverDialect,
      isDefault,
      maxCopiesPerItem: parsedMaxCopies,
      maxTotalSheetsPerBatch: parsedMaxSheets,
    };

    const nextList =
      formMode === 'edit' && editingId
        ? printers.map((p) => {
            if (p.id === editingId) {
              return nextPrinter;
            }
            return nextPrinter.isDefault ? { ...p, isDefault: false } : p;
          })
        : [
            ...printers.map((p) => (nextPrinter.isDefault ? { ...p, isDefault: false } : p)),
            nextPrinter,
          ];

    formError = null;
    isSaving = true;
    try {
      printers = await desktopShell.savePrinters(nextList);
      closeForm();
    } catch (err) {
      formError = err instanceof Error ? err.message : String(err);
    } finally {
      isSaving = false;
    }
  }

  async function handleSetDefault(printerId: string) {
    const nextList = printers.map((p) => ({ ...p, isDefault: p.id === printerId }));
    isSaving = true;
    loadError = null;
    try {
      printers = await desktopShell.savePrinters(nextList);
    } catch (err) {
      loadError = err instanceof Error ? err.message : String(err);
    } finally {
      isSaving = false;
    }
  }

  async function handleDelete(printerId: string) {
    const nextList = printers.filter((p) => p.id !== printerId);
    isSaving = true;
    loadError = null;
    try {
      printers = await desktopShell.savePrinters(nextList);
      if (editingId === printerId) {
        closeForm();
      }
    } catch (err) {
      loadError = err instanceof Error ? err.message : String(err);
    } finally {
      isSaving = false;
    }
  }

  async function handleTestConnection(printer: PrinterConfig) {
    testingPrinterId = printer.id;
    const nextErrors = { ...testErrors };
    delete nextErrors[printer.id];
    testErrors = nextErrors;
    try {
      const status = await desktopShell.getPrinterStatus(printer);
      testStatuses = { ...testStatuses, [printer.id]: status };
    } catch (err) {
      testErrors = {
        ...testErrors,
        [printer.id]: err instanceof Error ? err.message : String(err),
      };
    } finally {
      if (testingPrinterId === printer.id) {
        testingPrinterId = null;
      }
    }
  }
</script>

<div class="space-y-5" data-testid="printers-settings">
  <div class="flex items-start justify-between gap-4">
    <div>
      <h3 class="text-sm font-semibold text-slate-900">Local Printers</h3>
      <p class="mt-1 text-xs text-slate-500">
        Machine-local printer settings stored outside your Vault and shared with Cubby, the
        standalone print utility, and MCP.
      </p>
    </div>
    {#if formMode === null}
      <div class="flex shrink-0 items-center gap-2">
        {#if !printers.some((p) => p.cupsQueue === 'KONICA_MINOLTA_bizhub_C458')}
          <button
            type="button"
            onclick={() => openCreateForm('c458')}
            class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
          >
            <Plus class="h-3.5 w-3.5" />
            <span>Add School C458</span>
          </button>
        {/if}
        <button
          type="button"
          onclick={() => openCreateForm()}
          class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800"
        >
          <Plus class="h-3.5 w-3.5" />
          <span>Add Printer</span>
        </button>
      </div>
    {/if}
  </div>

  {#if loadError}
    <div
      role="alert"
      class="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-800"
    >
      {loadError}
    </div>
  {/if}

  {#if formMode !== null}
    <form
      onsubmit={handleSaveForm}
      data-testid="printer-form"
      class="space-y-4 rounded-xl border border-slate-200 bg-slate-50/70 p-4"
    >
      <div class="flex items-center justify-between">
        <h4 class="text-xs font-semibold uppercase tracking-wide text-slate-700">
          {formMode === 'edit' ? 'Edit Printer' : 'Add Printer'}
        </h4>
        <button
          type="button"
          onclick={closeForm}
          class="text-xs font-medium text-slate-500 hover:text-slate-800"
        >
          Cancel
        </button>
      </div>

      {#if formError}
        <div
          role="alert"
          class="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
        >
          {formError}
        </div>
      {/if}

      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label class="block space-y-1">
          <span class="text-xs font-medium text-slate-700">Display Name</span>
          <input
            type="text"
            bind:value={name}
            placeholder="KONICA MINOLTA bizhub C458"
            class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          />
        </label>

        <label class="block space-y-1">
          <span class="text-xs font-medium text-slate-700">CUPS Queue</span>
          <input
            type="text"
            list="discovered-cups-queues"
            bind:value={cupsQueue}
            onchange={() => void refreshPresetsForQueue(cupsQueue)}
            placeholder="KONICA_MINOLTA_bizhub_C458"
            class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          />
          <datalist id="discovered-cups-queues">
            {#each cupsQueues as queue (queue)}
              <option value={queue}></option>
            {/each}
          </datalist>
        </label>

        <label class="block space-y-1">
          <span class="text-xs font-medium text-slate-700">Saved macOS Print Preset (optional)</span>
          <input
            type="text"
            list="discovered-macos-presets"
            bind:value={macosPresetName}
            placeholder="None (no driver auth preset)"
            class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          />
          <datalist id="discovered-macos-presets">
            {#each macOsPresets as preset (preset)}
              <option value={preset}></option>
            {/each}
          </datalist>
        </label>

        <label class="block space-y-1">
          <span class="text-xs font-medium text-slate-700">IPP Status URI (optional)</span>
          <input
            type="text"
            bind:value={ippUri}
            placeholder="http://192.168.48.255:631/ipp"
            class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          />
        </label>

        <label class="block space-y-1">
          <span class="text-xs font-medium text-slate-700">Driver Dialect</span>
          <select
            bind:value={driverDialect}
            class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          >
            <option value="konicaMinoltaC458">Konica Minolta bizhub C458</option>
            <option value="genericCups">Generic CUPS</option>
          </select>
        </label>

        <div class="grid grid-cols-2 gap-2">
          <label class="block space-y-1">
            <span class="text-xs font-medium text-slate-700">Max Copies / Item</span>
            <input
              type="number"
              min="1"
              max="999"
              bind:value={maxCopiesPerItem}
              class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
            />
          </label>
          <label class="block space-y-1">
            <span class="text-xs font-medium text-slate-700">Max Sheets / Batch</span>
            <input
              type="number"
              min="1"
              max="10000"
              bind:value={maxTotalSheetsPerBatch}
              class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
            />
          </label>
        </div>
      </div>

      <label class="inline-flex items-center gap-2 text-xs text-slate-700">
        <input
          type="checkbox"
          bind:checked={isDefault}
          class="h-3.5 w-3.5 rounded border-slate-300 text-slate-900 focus:ring-slate-500"
        />
        <span>Set as default printer</span>
      </label>

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={closeForm}
          class="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isSaving}
          class="rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
        >
          {isSaving ? 'Saving…' : formMode === 'edit' ? 'Save Printer' : 'Add Printer'}
        </button>
      </div>
    </form>
  {/if}

  {#if isLoading}
    <p class="py-6 text-center text-xs text-slate-500">Loading printers…</p>
  {:else if printers.length === 0}
    <div
      class="rounded-xl border border-dashed border-slate-200 bg-slate-50/50 px-6 py-8 text-center"
    >
      <Printer class="mx-auto h-7 w-7 text-slate-400" />
      <p class="mt-2 text-xs font-medium text-slate-700">No printers configured yet</p>
      <p class="mt-1 text-xs text-slate-500">
        Add your school KONICA MINOLTA bizhub C458 or a home CUPS printer to start batch printing.
      </p>
    </div>
  {:else}
    <ul class="space-y-3" data-testid="printers-list">
      {#each printers as printer (printer.id)}
        {@const status = testStatuses[printer.id]}
        {@const testError = testErrors[printer.id]}
        <li
          data-testid="printer-card"
          data-printer-id={printer.id}
          class="rounded-xl border border-slate-200 bg-white p-3.5 shadow-2xs"
        >
          <div class="flex items-start justify-between gap-3">
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-sm font-semibold text-slate-900">{printer.name}</span>
                {#if printer.isDefault}
                  <span
                    class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 ring-1 ring-emerald-200"
                  >
                    <Star class="h-3 w-3 fill-emerald-600 text-emerald-600" />
                    <span>Default</span>
                  </span>
                {/if}
              </div>
              <div class="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs text-slate-500">
                <span>Queue: <code class="text-slate-700">{printer.cupsQueue}</code></span>
                {#if printer.macosPresetName}
                  <span>Preset: <strong class="font-medium text-slate-700">{printer.macosPresetName}</strong></span>
                {/if}
                {#if printer.ippUri}
                  <span>IPP: <code class="text-slate-700">{printer.ippUri}</code></span>
                {/if}
                <span>Caps: {printer.maxCopiesPerItem} copies / {printer.maxTotalSheetsPerBatch} sheets</span>
              </div>
            </div>

            <div class="flex shrink-0 items-center gap-1.5">
              {#if printer.ippUri}
                <button
                  type="button"
                  disabled={testingPrinterId === printer.id}
                  onclick={() => void handleTestConnection(printer)}
                  class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
                >
                  {#if testingPrinterId === printer.id}
                    <RefreshCw class="h-3.5 w-3.5 animate-spin" />
                    <span>Testing…</span>
                  {:else}
                    <Wifi class="h-3.5 w-3.5" />
                    <span>Test Connection</span>
                  {/if}
                </button>
              {/if}
              {#if !printer.isDefault}
                <button
                  type="button"
                  disabled={isSaving}
                  onclick={() => void handleSetDefault(printer.id)}
                  class="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50"
                >
                  Set Default
                </button>
              {/if}
              <button
                type="button"
                aria-label="Edit {printer.name}"
                onclick={() => openEditForm(printer)}
                class="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 hover:text-slate-800"
              >
                <Pencil class="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                aria-label="Delete {printer.name}"
                disabled={isSaving}
                onclick={() => void handleDelete(printer.id)}
                class="rounded-lg p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
              >
                <Trash2 class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          {#if testError}
            <div
              role="alert"
              class="mt-2.5 flex items-center gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
            >
              <XCircle class="h-4 w-4 shrink-0 text-rose-600" />
              <span>{testError}</span>
            </div>
          {:else if status}
            <div
              data-testid="printer-test-status"
              class="mt-2.5 rounded-lg border px-3 py-2 text-xs {status.blockingErrors.length > 0
                ? 'border-rose-200 bg-rose-50 text-rose-800'
                : status.warnings.length > 0
                  ? 'border-amber-200 bg-amber-50 text-amber-800'
                  : 'border-emerald-200 bg-emerald-50 text-emerald-800'}"
            >
              <div class="flex items-center gap-2 font-medium">
                {#if status.blockingErrors.length > 0}
                  <XCircle class="h-4 w-4 shrink-0 text-rose-600" />
                  <span>Unavailable ({status.state}) — {status.blockingErrors.join('; ')}</span>
                {:else if status.warnings.length > 0}
                  <AlertTriangle class="h-4 w-4 shrink-0 text-amber-600" />
                  <span>Ready with warnings ({status.state}) — {status.warnings.join('; ')}</span>
                {:else}
                  <CheckCircle2 class="h-4 w-4 shrink-0 text-emerald-600" />
                  <span>Connected ({status.state}) · {status.queuedJobCount} queued</span>
                {/if}
              </div>

              {#if status.inputTrays.length > 0}
                <div class="mt-2 flex flex-wrap gap-1.5" data-testid="printer-test-trays">
                  {#each status.inputTrays as tray}
                    <span class="inline-flex items-center gap-1 rounded bg-white/70 px-2 py-0.5 text-[11px] font-medium ring-1 ring-current/15">
                      <span>{tray.name}:</span>
                      <span>
                        {#if tray.level != null && tray.level >= 0 && tray.maxCapacity != null && tray.maxCapacity > 0}
                          {tray.level}/{tray.maxCapacity}
                        {:else if tray.level === 0}
                          Empty
                        {:else if tray.level === -3}
                          Ready
                        {:else}
                          Unknown
                        {/if}
                      </span>
                    </span>
                  {/each}
                </div>
              {/if}

              {#if status.markers.length > 0}
                <div class="mt-2 flex flex-wrap gap-2" data-testid="printer-test-markers">
                  {#each status.markers as marker}
                    {@const pct =
                      marker.level != null && marker.level >= 0
                        ? Math.max(
                            0,
                            Math.min(
                              100,
                              marker.highLevel && marker.highLevel > 0
                                ? Math.round((marker.level / marker.highLevel) * 100)
                                : marker.level
                            )
                          )
                        : null}
                    <div class="flex items-center gap-1.5 rounded bg-white/70 px-2 py-0.5 text-[11px] ring-1 ring-current/15">
                      <span class="font-medium">{marker.name}</span>
                      {#if pct != null}
                        <div class="h-1.5 w-10 overflow-hidden rounded-full bg-slate-200">
                          <div
                            class="h-full rounded-full {pct <= 15 ? 'bg-rose-500' : pct <= 30 ? 'bg-amber-500' : 'bg-emerald-500'}"
                            style="width: {pct}%"
                          ></div>
                        </div>
                        <span class="tabular-nums">{pct}%</span>
                      {:else}
                        <span class="text-slate-500">N/A</span>
                      {/if}
                    </div>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>
