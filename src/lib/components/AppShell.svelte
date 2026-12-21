<script lang="ts">
  import {
    createGlobalShortcutController,
    createSessionRecentsStore,
    type CommandContext,
    type PaletteMode,
    type PendingChord,
  } from '$lib/commands';
  import {
    useAssetInspector,
    useBundleQueue,
    useDesktopShell,
    useLessonEditor,
    useVaultStore,
  } from '$lib/context/appContext';
  import {
    setShellModals,
    type NewTextAssetContext,
    type OpenLegacyImportOptions,
    type OpenQuickCaptureOptions,
    type OpenSettingsOptions,
    type PrintProfileDraftSeed,
    type ShellModals,
  } from '$lib/context/shellModals';
  import type { ResolvePrintBatchInput, Theme } from '$lib/types';
  import AssetGroupInspectorDrawer from './AssetGroupInspectorDrawer.svelte';
  import AssetInspectorDrawer from './AssetInspectorDrawer.svelte';
  import AssetsCanvas from './AssetsCanvas.svelte';
  import BundleDrawer from './BundleDrawer.svelte';
  import CalendarWorkspace from './CalendarWorkspace.svelte';
  import ClassroomWorkspace from './ClassroomWorkspace.svelte';
  import CommandPaletteModal from './CommandPaletteModal.svelte';
  import DuplicateImportModal from './DuplicateImportModal.svelte';
  import ImportFeedbackToasts from './ImportFeedbackToasts.svelte';
  import InboxWorkspace from './InboxWorkspace.svelte';
  import LegacyImportModal from './LegacyImportModal.svelte';
  import LessonDetail from './LessonDetail.svelte';
  import LessonsCanvas from './LessonsCanvas.svelte';
  import NewTextAssetModal from './NewTextAssetModal.svelte';
  import PrintBatchModal from './PrintBatchModal.svelte';
  import QuickCaptureModal from './QuickCaptureModal.svelte';
  import ReplaceAssetFileModal from './ReplaceAssetFileModal.svelte';
  import SettingsModal, { type SettingsTab } from './SettingsModal.svelte';
  import ThemeModal from './ThemeModal.svelte';
  import TimetableWorkspace from './TimetableWorkspace.svelte';
  import VaultSidebar from './VaultSidebar.svelte';
  import VaultTopBar from './VaultTopBar.svelte';

  const vaultStore = useVaultStore();
  const lessonEditor = useLessonEditor();
  const bundle = useBundleQueue();
  const inspector = useAssetInspector();
  const shell = useDesktopShell();

  const recents = createSessionRecentsStore();
  let paletteOpen = $state(false);
  let paletteMode = $state<PaletteMode>('search');
  let pendingChord = $state<PendingChord>(null);

  $effect(() => {
    recents.bindVault(vaultStore.activeVault?.path ?? null);
  });

  // Track active Lesson / inspected Asset / inspected Asset Group in session recents
  $effect(() => {
    const lesson = lessonEditor.activeLesson;
    if (lesson) {
      const themeNames = lesson.themeIds
        .map((id) => vaultStore.themes.find((t) => t.id === id)?.name)
        .filter((name): name is string => Boolean(name));
      recents.record({
        key: `lesson:${lesson.id}`,
        kind: 'lesson',
        id: lesson.id,
        title: lesson.title,
        subtitle: themeNames.length > 0 ? themeNames.join(' · ') : 'Lesson',
      });
    }
  });

  $effect(() => {
    const asset = inspector.asset;
    if (asset) {
      recents.record({
        key: `asset:${asset.id}`,
        kind: 'asset',
        id: asset.id,
        title: asset.title,
        subtitle: asset.filename ?? (asset.kind === 'text' ? 'Text Asset' : null),
        assetKind: asset.kind,
        hasFile: asset.kind !== 'text' && !asset.isMissing,
      });
    }
  });

  $effect(() => {
    const group = inspector.group;
    if (group && !inspector.asset) {
      recents.record({
        key: `assetGroup:${group.id}`,
        kind: 'assetGroup',
        id: group.id,
        title: group.title,
        subtitle: `${group.assets.length} ${group.assets.length === 1 ? 'Asset' : 'Assets'}`,
      });
    }
  });

  const isTimetableView = $derived(
    !lessonEditor.activeLesson && vaultStore.navSelection.kind === 'timetable'
  );
  const isCalendarView = $derived(
    !lessonEditor.activeLesson && vaultStore.navSelection.kind === 'calendar'
  );
  const isClassroomView = $derived(
    !lessonEditor.activeLesson && vaultStore.navSelection.kind === 'classroom'
  );

  let themeModalMode = $state<'create' | 'edit' | null>(null);
  let editingTheme = $state<Theme | null>(null);
  let newTextAssetContext = $state<NewTextAssetContext | null>(null);
  let settingsTab = $state<SettingsTab | null>(null);
  let settingsInitialProfileDraft = $state<PrintProfileDraftSeed | null>(null);
  let settingsCloseCount = $state(0);
  let printBatchInput = $state<ResolvePrintBatchInput | null>(null);
  let quickCaptureOptions = $state<OpenQuickCaptureOptions | null>(null);
  let legacyImportOptions = $state<OpenLegacyImportOptions | null>(null);
  let localSyncRunning = $state(false);

  $effect(() => {
    const vaultPath = vaultStore.activeVault?.path ?? null;
    if (!vaultPath) {
      localSyncRunning = false;
      return;
    }
    let cancelled = false;
    const timer = setTimeout(() => {
      void shell
        .getLocalSyncStatus()
        .then((status) => {
          if (!cancelled) {
            localSyncRunning = status.running;
          }
        })
        .catch(() => {
          if (!cancelled) {
            localSyncRunning = false;
          }
        });
    }, 0);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  });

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

  function openCommandPalette(mode: PaletteMode = 'search') {
    paletteMode = mode;
    paletteOpen = true;
  }

  function closeCommandPalette() {
    paletteOpen = false;
  }

  function openQuickCapture(options: OpenQuickCaptureOptions = {}) {
    paletteOpen = false;
    quickCaptureOptions = options;
  }

  function closeQuickCapture() {
    quickCaptureOptions = null;
  }

  function openLegacyImportModal(options: OpenLegacyImportOptions = {}) {
    legacyImportOptions = options;
  }

  const shellModals: ShellModals = setShellModals({
    openCreateTheme: openCreateThemeModal,
    openEditTheme: openEditThemeModal,
    openNewTextAsset: openNewTextAssetModal,
    openSettings: openSettingsModal,
    openPrintBatch: openPrintBatchModal,
    openCommandPalette,
    openQuickCapture,
    openLegacyImport: openLegacyImportModal,
  });

  const commandContext: CommandContext = {
    vaultStore,
    shellModals,
    shell,
    openPalette: openCommandPalette,
    closePalette: closeCommandPalette,
  };

  const shortcutController = createGlobalShortcutController({
    getContext: () => commandContext,
    isPaletteOpen: () => paletteOpen,
    getPaletteMode: () => paletteMode,
    onOpenPalette: openCommandPalette,
    onClosePalette: closeCommandPalette,
    onPendingChordChange: (chord) => {
      pendingChord = chord;
    },
  });

  $effect(() => {
    return () => {
      shortcutController.destroy();
    };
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

<svelte:window onkeydown={(event) => shortcutController.handleKeydown(event)} />

<div class="flex h-full min-h-screen w-full overflow-hidden bg-[#f5f6f8] text-slate-900">
  <VaultSidebar {localSyncRunning} />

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
      {#if !lessonEditor.activeLesson && vaultStore.navSelection.kind === 'inbox'}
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
      {:else if isClassroomView}
        <main class="flex min-h-0 min-w-0 flex-1 overflow-hidden">
          <ClassroomWorkspace isModalBackgrounded={legacyImportOptions !== null} />
        </main>
      {:else}
        <main class="@container min-w-0 flex-1 overflow-y-auto p-6">
          {#if lessonEditor.activeLesson}
            <LessonDetail lesson={lessonEditor.activeLesson} />
          {:else if vaultStore.activeTab === 'assets'}
            <AssetsCanvas />
          {:else}
            <LessonsCanvas />
          {/if}
        </main>
      {/if}

      {#if bundle.drawerOpen && vaultStore.navSelection.kind !== 'timetable' && vaultStore.navSelection.kind !== 'calendar' && vaultStore.navSelection.kind !== 'classroom'}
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
    isBackgrounded={legacyImportOptions !== null}
    onConsumeInitialProfileDraft={() => {
      settingsInitialProfileDraft = null;
    }}
    onSyncStatusChange={(status) => {
      localSyncRunning = status.running;
    }}
    onClose={() => {
      settingsTab = null;
      settingsInitialProfileDraft = null;
      settingsCloseCount += 1;
    }}
  />
{/if}

{#if legacyImportOptions !== null}
  <LegacyImportModal
    initialTargetClassId={legacyImportOptions.initialTargetClassId ?? null}
    onOpenClassroom={(targetClassId) => {
      legacyImportOptions = null;
      settingsTab = null;
      vaultStore.classroom.closeManageClass();
      vaultStore.inspector.close();
      if (vaultStore.classroom.activeClass?.id !== targetClassId) {
        void vaultStore.classroom.selectActiveClass(targetClassId);
      }
      void vaultStore.selectNav({ kind: 'classroom' });
    }}
    onClose={() => {
      legacyImportOptions = null;
    }}
  />
{/if}

{#if paletteOpen}
  <CommandPaletteModal
    mode={paletteMode}
    {commandContext}
    {recents}
    onModeChange={(nextMode) => {
      paletteMode = nextMode;
    }}
    onClose={closeCommandPalette}
  />
{/if}

{#if quickCaptureOptions}
  <QuickCaptureModal
    initialText={quickCaptureOptions.initialText ?? ''}
    initialMode={quickCaptureOptions.initialMode ?? 'observation'}
    onClose={closeQuickCapture}
  />
{/if}

{#if vaultStore.classroom.captureToastMessage}
  <div
    role="status"
    aria-live="polite"
    data-testid="quick-capture-toast"
    class="fixed bottom-4 left-1/2 z-50 flex -translate-x-1/2 items-center gap-2 rounded-xl border border-emerald-200 bg-emerald-50/95 px-3.5 py-2 text-xs font-semibold text-emerald-900 shadow-lg backdrop-blur-xs"
  >
    <span>{vaultStore.classroom.captureToastMessage}</span>
    <button
      type="button"
      onclick={() => vaultStore.classroom.dismissCaptureToast()}
      class="text-emerald-700 hover:text-emerald-950"
    >
      Dismiss
    </button>
  </div>
{/if}

{#if pendingChord === 'g'}
  <div
    role="status"
    aria-live="polite"
    data-testid="vim-chord-indicator"
    class="pointer-events-none fixed bottom-4 right-4 z-40 flex items-center gap-2 rounded-xl border border-slate-700/80 bg-[#1e232a]/95 px-3 py-1.5 text-xs text-slate-200 shadow-lg backdrop-blur-xs"
  >
    <kbd class="rounded border border-white/20 bg-white/10 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-white">g</kbd>
    <span class="text-slate-400">i Inbox · t Timetable · c Calendar · l Daily Log · p Photos · s Students · r Reports · a All · n No Theme</span>
  </div>
{/if}

<DuplicateImportModal />
<ReplaceAssetFileModal />
<ImportFeedbackToasts />
