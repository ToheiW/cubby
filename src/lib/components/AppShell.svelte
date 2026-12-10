<script lang="ts">
  import {
    useAssetInspector,
    useBundleQueue,
    useVaultStore,
  } from '$lib/context/appContext';
  import {
    setShellModals,
    type NewTextAssetContext,
    type OpenSettingsOptions,
    type PrintProfileDraftSeed,
  } from '$lib/context/shellModals';
  import type { ResolvePrintBatchInput, Theme } from '$lib/types';
  import AssetGroupInspectorDrawer from './AssetGroupInspectorDrawer.svelte';
  import AssetInspectorDrawer from './AssetInspectorDrawer.svelte';
  import AssetsCanvas from './AssetsCanvas.svelte';
  import BundleDrawer from './BundleDrawer.svelte';
  import CalendarWorkspace from './CalendarWorkspace.svelte';
  import ImportFeedbackToasts from './ImportFeedbackToasts.svelte';
  import InboxWorkspace from './InboxWorkspace.svelte';
  import LessonDetail from './LessonDetail.svelte';
  import LessonsCanvas from './LessonsCanvas.svelte';
  import NewTextAssetModal from './NewTextAssetModal.svelte';
  import PrintBatchModal from './PrintBatchModal.svelte';
  import SettingsModal, { type SettingsTab } from './SettingsModal.svelte';
  import ThemeModal from './ThemeModal.svelte';
  import TimetableWorkspace from './TimetableWorkspace.svelte';
  import VaultSidebar from './VaultSidebar.svelte';
  import VaultTopBar from './VaultTopBar.svelte';

  const vaultStore = useVaultStore();
  const bundle = useBundleQueue();
  const inspector = useAssetInspector();

  const isTimetableView = $derived(
    !vaultStore.activeLesson && vaultStore.navSelection.kind === 'timetable'
  );
  const isCalendarView = $derived(
    !vaultStore.activeLesson && vaultStore.navSelection.kind === 'calendar'
  );

  let themeModalMode = $state<'create' | 'edit' | null>(null);
  let editingTheme = $state<Theme | null>(null);
  let newTextAssetContext = $state<NewTextAssetContext | null>(null);
  let settingsTab = $state<SettingsTab | null>(null);
  let settingsInitialProfileDraft = $state<PrintProfileDraftSeed | null>(null);
  let settingsCloseCount = $state(0);
  let printBatchInput = $state<ResolvePrintBatchInput | null>(null);

  function openCreateThemeModal() {
    editingTheme = null;
    themeModalMode = 'create';
  }

  function openEditThemeModal(theme: Theme) {
    editingTheme = theme;
    themeModalMode = 'edit';
  }

  function closeThemeModal() {
    themeModalMode = null;
    editingTheme = null;
  }

  function openNewTextAssetModal(context: NewTextAssetContext) {
    newTextAssetContext = context;
  }

  function openSettingsModal(
    initialTab: SettingsTab = 'printProfiles',
    options?: OpenSettingsOptions
  ) {
    settingsTab = initialTab;
    settingsInitialProfileDraft = options?.initialProfileDraft ?? null;
  }

  function openPrintBatchModal(input: ResolvePrintBatchInput) {
    if (
      vaultStore.navSelection.kind === 'timetable' &&
      (input.kind === 'lesson' || input.kind === 'assetGroup' || input.kind === 'asset') &&
      input.weekStartDate === undefined
    ) {
      printBatchInput = {
        ...input,
        weekStartDate: vaultStore.timetable.displayedWeekStart,
      };
      return;
    }
    printBatchInput = input;
  }

  setShellModals({
    openCreateTheme: openCreateThemeModal,
    openEditTheme: openEditThemeModal,
    openNewTextAsset: openNewTextAssetModal,
    openSettings: openSettingsModal,
    openPrintBatch: openPrintBatchModal,
  });

  async function handleThemeModalSubmit(values: { name: string; icon: string; color: string }) {
    if (themeModalMode === 'edit' && editingTheme) {
      const updated = await vaultStore.updateTheme({
        id: editingTheme.id,
        name: values.name,
        icon: values.icon,
        color: values.color,
      });
      if (updated) {
        closeThemeModal();
      }
    } else {
      const created = await vaultStore.createTheme(values);
      if (created) {
        closeThemeModal();
      }
    }
  }
</script>

<div class="flex h-full min-h-screen w-full overflow-hidden bg-[#f5f6f8] text-slate-900">
  <VaultSidebar />

  <!-- Main light content area -->
  <div class="flex min-w-0 flex-1 flex-col">
    <VaultTopBar />

    {#if vaultStore.errorMessage}
      <div
        role="alert"
        class="mx-6 mt-4 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-800"
      >
        <span>{vaultStore.errorMessage}</span>
        <button
          type="button"
          onclick={() => vaultStore.clearError()}
          class="text-xs font-medium text-rose-700 hover:text-rose-900"
        >
          Dismiss
        </button>
      </div>
    {/if}

    <!-- Main scrollable canvas + collapsible right-side Bundle drawer -->
    <div class="flex min-h-0 flex-1 overflow-hidden">
      {#if !vaultStore.activeLesson && vaultStore.navSelection.kind === 'inbox'}
        <main class="flex min-h-0 min-w-0 flex-1 overflow-hidden">
          <InboxWorkspace />
        </main>
      {:else if isTimetableView}
        <main class="flex min-h-0 min-w-0 flex-1 overflow-hidden">
          <TimetableWorkspace />
        </main>
      {:else if isCalendarView}
        <main class="flex min-h-0 min-w-0 flex-1 overflow-hidden">
          <CalendarWorkspace />
        </main>
      {:else}
        <main class="@container min-w-0 flex-1 overflow-y-auto p-6">
          {#if vaultStore.activeLesson}
            <LessonDetail lesson={vaultStore.activeLesson} />
          {:else if vaultStore.activeTab === 'assets'}
            <AssetsCanvas />
          {:else}
            <LessonsCanvas />
          {/if}
        </main>
      {/if}

      {#if bundle.drawerOpen && vaultStore.navSelection.kind !== 'timetable' && vaultStore.navSelection.kind !== 'calendar'}
        <BundleDrawer />
      {/if}
    </div>
  </div>
</div>

{#if themeModalMode}
  <ThemeModal
    mode={themeModalMode}
    theme={editingTheme}
    onSubmit={handleThemeModalSubmit}
    onClose={closeThemeModal}
  />
{/if}

{#if inspector.asset}
  <AssetInspectorDrawer asset={inspector.asset} />
{:else if inspector.group}
  <AssetGroupInspectorDrawer group={inspector.group} />
{/if}

{#if newTextAssetContext}
  <NewTextAssetModal
    themes={vaultStore.themes}
    allTags={vaultStore.tags}
    initialThemeIds={newTextAssetContext.themeIds}
    initialTagNames={newTextAssetContext.tagNames}
    lessonId={newTextAssetContext.lessonId}
    lessonTitle={newTextAssetContext.lessonTitle}
    groupId={newTextAssetContext.groupId ?? null}
    groupTitle={newTextAssetContext.groupTitle ?? null}
    onSubmit={(input) => vaultStore.createTextAsset(input)}
    onClose={() => (newTextAssetContext = null)}
  />
{/if}

{#if printBatchInput}
  <PrintBatchModal
    input={printBatchInput}
    isBackgrounded={settingsTab !== null}
    printersRefreshToken={settingsCloseCount}
    onClose={() => (printBatchInput = null)}
  />
{/if}

{#if settingsTab}
  <SettingsModal
    initialTab={settingsTab}
    initialProfileDraft={settingsInitialProfileDraft}
    onConsumeInitialProfileDraft={() => {
      settingsInitialProfileDraft = null;
    }}
    onClose={() => {
      settingsTab = null;
      settingsInitialProfileDraft = null;
      settingsCloseCount += 1;
    }}
  />
{/if}

<ImportFeedbackToasts />
