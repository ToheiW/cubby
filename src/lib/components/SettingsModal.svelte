<script module lang="ts">
  import { getContext } from 'svelte';

  export type SettingsTab = 'printProfiles' | 'printers' | 'iphoneSync' | 'classroom' | 'classroomStorage';

  export interface SettingsTabGuard {
    /**
     * Handle Escape within the active tab before SettingsModal closes.
     * Return true if the tab handled Escape so SettingsModal stays open.
     */
    handleEscape?: () => boolean;
    /**
     * Report whether the active tab currently has unsaved draft edits.
     */
    hasUnsavedChanges?: () => boolean;
    /**
     * Discard unsaved draft edits after the user confirms leaving or closing.
     */
    discardUnsavedChanges?: () => void;
  }

  export type RegisterSettingsTabGuard = (guard: SettingsTabGuard) => () => void;

  const SETTINGS_TAB_GUARD_KEY = Symbol('lesson-vault:settings-tab-guard');

  export function tryUseSettingsTabGuard(): RegisterSettingsTabGuard | undefined {
    return getContext<RegisterSettingsTabGuard | undefined>(SETTINGS_TAB_GUARD_KEY);
  }
</script>

<script lang="ts">
  import { AlertTriangle, GraduationCap, HardDrive, Printer, SlidersHorizontal, Smartphone, X } from 'lucide-svelte';
  import { setContext, tick, untrack } from 'svelte';
  import type { PrintProfileDraftSeed } from '$lib/context/shellModals';
  import type { LocalSyncStatus } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';
  import ClassroomSettings from './ClassroomSettings.svelte';
  import ClassroomStoragePanel from './ClassroomStoragePanel.svelte';
  import IphoneSyncSettings from './IphoneSyncSettings.svelte';
  import PrintProfilesSettings from './PrintProfilesSettings.svelte';
  import PrintersSettings from './PrintersSettings.svelte';

  interface Props {
    initialTab?: SettingsTab;
    initialProfileDraft?: PrintProfileDraftSeed | null;
    isBackgrounded?: boolean;
    onConsumeInitialProfileDraft?: () => void;
    onSyncStatusChange?: (status: LocalSyncStatus) => void;
    onClose: () => void;
  }

  type PendingNavigation = { type: 'close' } | { type: 'tab'; tab: SettingsTab };

  const TAB_ORDER: SettingsTab[] = ['printProfiles', 'printers', 'iphoneSync', 'classroom', 'classroomStorage'];
  const TAB_LABELS: Record<SettingsTab, string> = {
    printProfiles: 'Print Profiles',
    printers: 'Printers',
    iphoneSync: 'iPhone Sync',
    classroom: 'Classroom',
    classroomStorage: 'Classroom Storage',
  };

  let {
    initialTab = 'printProfiles',
    initialProfileDraft = null,
    isBackgrounded = false,
    onConsumeInitialProfileDraft,
    onSyncStatusChange,
    onClose,
  }: Props = $props();

  let activeTab = $state<SettingsTab>(untrack(() => initialTab));
  let lastInitialTab = untrack(() => initialTab);
  let activeTabGuard: SettingsTabGuard | null = null;
  let pendingNavigation = $state<PendingNavigation | null>(null);

  let printProfilesTabEl = $state<HTMLButtonElement | null>(null);
  let printersTabEl = $state<HTMLButtonElement | null>(null);
  let iphoneSyncTabEl = $state<HTMLButtonElement | null>(null);
  let classroomTabEl = $state<HTMLButtonElement | null>(null);
  let classroomStorageTabEl = $state<HTMLButtonElement | null>(null);
  let keepEditingBtnEl = $state<HTMLButtonElement | null>(null);

  function registerGuard(guard: SettingsTabGuard): () => void {
    activeTabGuard = guard;
    return () => {
      if (activeTabGuard === guard) {
        activeTabGuard = null;
      }
    };
  }

  setContext<RegisterSettingsTabGuard>(SETTINGS_TAB_GUARD_KEY, registerGuard);

  $effect(() => {
    if (initialTab !== lastInitialTab) {
      lastInitialTab = initialTab;
      activeTab = initialTab;
      pendingNavigation = null;
    }
  });

  function hasUnsavedChanges(): boolean {
    return Boolean(activeTabGuard?.hasUnsavedChanges?.());
  }

  async function showPendingNavigation(next: PendingNavigation) {
    pendingNavigation = next;
    await tick();
    keepEditingBtnEl?.focus();
  }

  function requestClose() {
    if (hasUnsavedChanges()) {
      void showPendingNavigation({ type: 'close' });
      return;
    }
    pendingNavigation = null;
    onClose();
  }

  function requestTabSwitch(nextTab: SettingsTab, focusNewTab = false) {
    if (nextTab === activeTab) {
      return;
    }
    if (hasUnsavedChanges()) {
      void showPendingNavigation({ type: 'tab', tab: nextTab });
      return;
    }
    pendingNavigation = null;
    activeTab = nextTab;
    if (focusNewTab) {
      void tick().then(() => {
        if (nextTab === 'printProfiles') {
          printProfilesTabEl?.focus();
        } else if (nextTab === 'printers') {
          printersTabEl?.focus();
        } else if (nextTab === 'iphoneSync') {
          iphoneSyncTabEl?.focus();
        } else if (nextTab === 'classroom') {
          classroomTabEl?.focus();
        } else {
          classroomStorageTabEl?.focus();
        }
      });
    }
  }

  function cancelPendingNavigation() {
    pendingNavigation = null;
  }

  function confirmDiscardAndProceed() {
    const action = pendingNavigation;
    pendingNavigation = null;
    activeTabGuard?.discardUnsavedChanges?.();
    if (!action) {
      return;
    }
    if (action.type === 'close') {
      onClose();
    } else {
      activeTab = action.tab;
    }
  }

  function handleTablistKeydown(event: KeyboardEvent) {
    const currentIndex = TAB_ORDER.indexOf(activeTab);
    if (currentIndex === -1) {
      return;
    }
    let nextIndex: number | null = null;
    if (event.key === 'ArrowRight') {
      nextIndex = (currentIndex + 1) % TAB_ORDER.length;
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (currentIndex - 1 + TAB_ORDER.length) % TAB_ORDER.length;
    } else if (event.key === 'Home') {
      nextIndex = 0;
    } else if (event.key === 'End') {
      nextIndex = TAB_ORDER.length - 1;
    }
    if (nextIndex === null) {
      return;
    }
    event.preventDefault();
    requestTabSwitch(TAB_ORDER[nextIndex], true);
  }

  function handleKeydown(event: KeyboardEvent) {
    if (isBackgrounded || event.key !== 'Escape') {
      return;
    }
    event.preventDefault();
    event.stopPropagation();

    if (pendingNavigation !== null) {
      pendingNavigation = null;
      return;
    }
    if (activeTabGuard?.handleEscape?.()) {
      return;
    }
    requestClose();
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-900/50 p-4 backdrop-blur-[1px]"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget && !isBackgrounded) {
      requestClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: !isBackgrounded }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="settings-modal-title"
    data-testid="settings-modal"
    class="lv-modal-enter flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <header class="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
      <div class="flex items-center gap-2.5">
        <h2 id="settings-modal-title" class="text-base font-semibold text-slate-900">Settings</h2>
      </div>
      <button
        type="button"
        aria-label="Close Settings"
        title="Close Settings"
        onclick={requestClose}
        class="lv-press rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <div class="border-b border-slate-200 bg-slate-50/70 px-5">
      <div
        role="tablist"
        aria-label="Settings sections"
        tabindex="-1"
        onkeydown={handleTablistKeydown}
        class="flex items-center gap-1"
      >
        <button
          bind:this={printProfilesTabEl}
          id="settings-tab-printProfiles"
          type="button"
          role="tab"
          aria-selected={activeTab === 'printProfiles'}
          aria-controls="settings-panel-printProfiles"
          tabindex={activeTab === 'printProfiles' ? 0 : -1}
          data-autofocus={activeTab === 'printProfiles' ? '' : undefined}
          onclick={() => requestTabSwitch('printProfiles')}
          class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2.5 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-slate-900 {activeTab ===
          'printProfiles'
            ? 'border-slate-900 text-slate-900'
            : 'border-transparent text-slate-500 hover:text-slate-800'}"
        >
          <SlidersHorizontal class="h-3.5 w-3.5" />
          <span>Print Profiles</span>
        </button>
        <button
          bind:this={printersTabEl}
          id="settings-tab-printers"
          type="button"
          role="tab"
          aria-selected={activeTab === 'printers'}
          aria-controls="settings-panel-printers"
          tabindex={activeTab === 'printers' ? 0 : -1}
          data-autofocus={activeTab === 'printers' ? '' : undefined}
          onclick={() => requestTabSwitch('printers')}
          class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2.5 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-slate-900 {activeTab ===
          'printers'
            ? 'border-slate-900 text-slate-900'
            : 'border-transparent text-slate-500 hover:text-slate-800'}"
        >
          <Printer class="h-3.5 w-3.5" />
          <span>Printers</span>
        </button>
        <button
          bind:this={iphoneSyncTabEl}
          id="settings-tab-iphoneSync"
          type="button"
          role="tab"
          aria-selected={activeTab === 'iphoneSync'}
          aria-controls="settings-panel-iphoneSync"
          tabindex={activeTab === 'iphoneSync' ? 0 : -1}
          data-autofocus={activeTab === 'iphoneSync' ? '' : undefined}
          onclick={() => requestTabSwitch('iphoneSync')}
          class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2.5 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-slate-900 {activeTab ===
          'iphoneSync'
            ? 'border-slate-900 text-slate-900'
            : 'border-transparent text-slate-500 hover:text-slate-800'}"
        >
          <Smartphone class="h-3.5 w-3.5" />
          <span>iPhone Sync</span>
        </button>
        <button
          bind:this={classroomTabEl}
          id="settings-tab-classroom"
          type="button"
          role="tab"
          aria-selected={activeTab === 'classroom'}
          aria-controls="settings-panel-classroom"
          tabindex={activeTab === 'classroom' ? 0 : -1}
          data-autofocus={activeTab === 'classroom' ? '' : undefined}
          onclick={() => requestTabSwitch('classroom')}
          class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2.5 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-slate-900 {activeTab ===
          'classroom'
            ? 'border-slate-900 text-slate-900'
            : 'border-transparent text-slate-500 hover:text-slate-800'}"
        >
          <GraduationCap class="h-3.5 w-3.5" />
          <span>Classroom</span>
        </button>
        <button
          bind:this={classroomStorageTabEl}
          id="settings-tab-classroomStorage"
          type="button"
          role="tab"
          aria-selected={activeTab === 'classroomStorage'}
          aria-controls="settings-panel-classroomStorage"
          tabindex={activeTab === 'classroomStorage' ? 0 : -1}
          data-autofocus={activeTab === 'classroomStorage' ? '' : undefined}
          onclick={() => requestTabSwitch('classroomStorage')}
          class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2.5 text-xs font-semibold transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-slate-900 {activeTab ===
          'classroomStorage'
            ? 'border-slate-900 text-slate-900'
            : 'border-transparent text-slate-500 hover:text-slate-800'}"
        >
          <HardDrive class="h-3.5 w-3.5" />
          <span>Classroom Storage</span>
        </button>
      </div>
    </div>

    {#if pendingNavigation}
      <div
        role="alertdialog"
        aria-label="Unsaved changes"
        data-testid="settings-unsaved-guard"
        class="flex flex-wrap items-center justify-between gap-3 border-b border-amber-200 bg-amber-50 px-5 py-2.5 text-xs text-amber-950"
      >
        <div class="flex items-center gap-2">
          <AlertTriangle class="h-4 w-4 shrink-0 text-amber-700" />
          <span>
            {#if pendingNavigation.type === 'close'}
              You have unsaved changes. Discard and close Settings?
            {:else}
              You have unsaved changes. Discard and switch to {TAB_LABELS[pendingNavigation.tab]}?
            {/if}
          </span>
        </div>
        <div class="flex shrink-0 items-center gap-2">
          <button
            bind:this={keepEditingBtnEl}
            type="button"
            onclick={cancelPendingNavigation}
            class="lv-press rounded-lg border border-amber-300 bg-white px-2.5 py-1 text-xs font-medium text-slate-800 hover:bg-amber-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
          >
            Keep editing
          </button>
          <button
            type="button"
            onclick={confirmDiscardAndProceed}
            class="lv-press rounded-lg bg-rose-600 px-2.5 py-1 text-xs font-semibold text-white hover:bg-rose-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1"
          >
            {pendingNavigation.type === 'close' ? 'Discard & close' : 'Discard & switch'}
          </button>
        </div>
      </div>
    {/if}

    <div
      id="settings-panel-{activeTab}"
      role="tabpanel"
      aria-labelledby="settings-tab-{activeTab}"
      class="flex-1 overflow-y-auto p-5"
    >
      {#if activeTab === 'printProfiles'}
        <PrintProfilesSettings {initialProfileDraft} {onConsumeInitialProfileDraft} />
      {:else if activeTab === 'printers'}
        <PrintersSettings />
      {:else if activeTab === 'iphoneSync'}
        <IphoneSyncSettings onStatusChange={onSyncStatusChange} />
      {:else if activeTab === 'classroom'}
        <ClassroomSettings />
      {:else if activeTab === 'classroomStorage'}
        <ClassroomStoragePanel />
      {/if}
    </div>
  </div>
</div>
