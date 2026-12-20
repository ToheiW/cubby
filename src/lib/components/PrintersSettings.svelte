<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    Plus,
    Printer,
    RefreshCw,
    X,
    XCircle,
  } from 'lucide-svelte';
  import { onDestroy, tick } from 'svelte';
  import { useDesktopShell } from '$lib/context/appContext';
  import { PrinterSettingsSession } from '$lib/store/printerSettingsSession.svelte';
  import PrinterCard from './PrinterCard.svelte';
  import PrinterFormPanel from './PrinterFormPanel.svelte';
  import { tryUseSettingsTabGuard } from './SettingsModal.svelte';

  const desktopShell = useDesktopShell();
  const registerTabGuard = tryUseSettingsTabGuard();

  let formPanelRef: PrinterFormPanel | null = $state(null);
  const cardRefs = $state<Record<string, PrinterCard | null>>({});
  let headerAddBtnEl = $state<HTMLButtonElement | null>(null);
  let emptyAddBtnEl = $state<HTMLButtonElement | null>(null);

  let lastFormTriggerEl: HTMLElement | null = null;
  let lastDeleteTriggerEl: HTMLElement | null = null;

  function captureActiveElement(): HTMLElement | null {
    return document.activeElement instanceof HTMLElement ? document.activeElement : null;
  }

  async function focusAddButton() {
    await tick();
    if (headerAddBtnEl?.isConnected) {
      headerAddBtnEl.focus();
    } else if (emptyAddBtnEl?.isConnected) {
      emptyAddBtnEl.focus();
    }
  }

  const session = new PrinterSettingsSession(desktopShell, {
    captureFormTrigger: () => {
      lastFormTriggerEl = captureActiveElement();
    },
    captureDeleteTrigger: () => {
      lastDeleteTriggerEl = captureActiveElement();
    },
    focusForm: async (target) => {
      await tick();
      formPanelRef?.focus(target);
    },
    focusDeleteConfirm: async (printerId) => {
      await tick();
      cardRefs[printerId]?.focusDeleteConfirm();
    },
    restoreFormTrigger: async () => {
      await tick();
      if (lastFormTriggerEl?.isConnected) {
        lastFormTriggerEl.focus();
      } else if (headerAddBtnEl?.isConnected) {
        headerAddBtnEl.focus();
      } else if (emptyAddBtnEl?.isConnected) {
        emptyAddBtnEl.focus();
      }
    },
    restoreDeleteTrigger: async () => {
      await tick();
      if (lastDeleteTriggerEl?.isConnected) {
        lastDeleteTriggerEl.focus();
      }
    },
    focusAddButton,
  });

  $effect(() => {
    void session.loadInitialData();
  });

  $effect(() => {
    if (!registerTabGuard) {
      return;
    }
    return registerTabGuard({
      handleEscape: session.handleEscape,
      hasUnsavedChanges: session.hasUnsavedChanges,
      discardUnsavedChanges: session.forceDiscardForm,
    });
  });

  onDestroy(() => {
    session.destroy();
  });
</script>

<div class="space-y-5" data-testid="printers-settings">
  <div class="flex items-start justify-between gap-4">
    <div class="min-w-0">
      <h3 class="text-sm font-semibold text-slate-900">Local Printers</h3>
      <p class="mt-1 text-xs leading-relaxed text-slate-500">
        Saved on this Mac only (kept out of your portable Vault folder) so your Lessons stay
        device-independent.
      </p>
    </div>
    {#if session.formMode === null && !session.isLoading && session.printers.length > 0}
      <button
        bind:this={headerAddBtnEl}
        type="button"
        onclick={() => session.openCreateForm()}
        class="lv-press inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>Add Printer</span>
      </button>
    {/if}
  </div>

  {#if session.statusMessage}
    <div
      role="status"
      aria-live="polite"
      data-testid="printer-status-banner"
      class="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs font-medium text-emerald-900"
    >
      <CheckCircle2 class="h-4 w-4 shrink-0 text-emerald-600" />
      <span>{session.statusMessage}</span>
    </div>
  {/if}

  {#if session.actionError}
    <div
      role="alert"
      class="flex items-start justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-900"
    >
      <div class="flex items-start gap-2">
        <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-rose-600" />
        <span>{session.actionError}</span>
      </div>
      <button
        type="button"
        aria-label="Dismiss error"
        onclick={session.dismissActionError}
        class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-rose-700 transition hover:bg-rose-100 hover:text-rose-950 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1"
      >
        <X class="h-3.5 w-3.5" />
      </button>
    </div>
  {/if}

  {#if session.loadError && session.printers.length > 0}
    <div
      role="alert"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs text-rose-900"
    >
      <span>Couldn&rsquo;t refresh saved printers: {session.loadError}</span>
      <button
        type="button"
        onclick={() => void session.loadInitialData()}
        class="lv-press rounded-lg border border-rose-300 bg-white px-2.5 py-1 text-xs font-medium text-rose-900 transition hover:bg-rose-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1"
      >
        Try Again
      </button>
    </div>
  {/if}

  {#if session.formMode !== null}
    <PrinterFormPanel bind:this={formPanelRef} {session} />
  {/if}

  {#if session.isLoading}
    <p role="status" aria-live="polite" class="py-6 text-center text-xs text-slate-500">
      Loading printers…
    </p>
  {:else if session.loadError && session.printers.length === 0}
    <div
      role="alert"
      data-testid="printers-load-error"
      class="flex flex-col items-center justify-center rounded-xl border border-rose-200 bg-rose-50/70 px-6 py-8 text-center"
    >
      <XCircle class="h-7 w-7 text-rose-600" />
      <p class="mt-2.5 text-sm font-semibold text-rose-950">
        Couldn&rsquo;t load your saved printers.
      </p>
      <p class="mt-1 max-w-md break-words text-xs text-rose-800">{session.loadError}</p>
      <button
        type="button"
        onclick={() => void session.loadInitialData()}
        class="lv-press mt-4 inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <RefreshCw class="h-3.5 w-3.5" />
        <span>Try Again</span>
      </button>
    </div>
  {:else if session.printers.length === 0 && session.formMode === null}
    <div
      data-testid="printers-empty-state"
      class="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-200 bg-slate-50/50 px-6 py-8 text-center"
    >
      <Printer class="h-7 w-7 text-slate-400" />
      <p class="mt-2.5 text-sm font-semibold text-slate-800">No printers configured yet</p>
      <p class="mt-1 max-w-md text-xs leading-relaxed text-slate-600">
        Add a printer installed on this Mac to send Lessons and Assets directly from Cubby.
      </p>
      <div class="mt-4 flex flex-wrap items-center justify-center gap-2">
        <button
          bind:this={emptyAddBtnEl}
          type="button"
          onclick={() => session.openCreateForm()}
          class="lv-press inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
        >
          <Plus class="h-3.5 w-3.5" />
          <span>Add Printer</span>
        </button>
        <button
          type="button"
          onclick={() => session.openCreateForm('c458')}
          class="lv-press inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
        >
          <Printer class="h-3.5 w-3.5 text-slate-500" />
          <span>Quick-fill Konica Minolta C458</span>
        </button>
      </div>
    </div>
  {:else if session.printers.length > 0}
    <ul class="space-y-3" data-testid="printers-list">
      {#each session.printers as printer (printer.id)}
        <PrinterCard bind:this={cardRefs[printer.id]} {printer} {session} />
      {/each}
    </ul>
  {/if}
</div>
