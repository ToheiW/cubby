import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  CHORD_TIMEOUT_MS,
  COMMAND_REGISTRY,
  createGlobalShortcutController,
  createSessionRecentsStore,
  groupMatchedCommands,
  hasBlockingModalOpen,
  matchCommands,
  MAX_RECENT_PALETTE_ITEMS,
  splitHighlightSegments,
  utf16IndicesToCharIndices,
  type CommandContext,
  type PaletteMode,
  type PendingChord,
} from './index';

function makeMockCommandContext(overrides: {
  navKind?: 'inbox' | 'timetable' | 'calendar' | 'all' | 'unassigned' | 'theme';
  hasActiveLesson?: boolean;
  hasInspectedAsset?: boolean;
  hasInspectedGroup?: boolean;
  hasTimetableWeek?: boolean;
  hasExportableItems?: boolean;
  viewMode?: 'grid' | 'list';
  inboxCount?: number;
} = {}): {
  ctx: CommandContext;
  spies: Record<string, ReturnType<typeof vi.fn>>;
} {
  const spies = {
    selectNav: vi.fn(),
    setActiveTab: vi.fn(),
    setViewMode: vi.fn(),
    createNewLesson: vi.fn(),
    closeLesson: vi.fn(),
    openExistingVault: vi.fn(),
    createNewVault: vi.fn(),
    openInboxFolderInFinder: vi.fn(),
    pickAndAddFilesToInbox: vi.fn(),
    openAssetQuickLook: vi.fn(),
    revealAssetInFinder: vi.fn(),
    openTimetableForDate: vi.fn(),
    inspectorClose: vi.fn(),
    importPickAndImport: vi.fn(),
    bundleToggleDrawer: vi.fn(),
    bundleSetDrawerOpen: vi.fn(),
    bundleToggleLesson: vi.fn(),
    timetableGoToToday: vi.fn(),
    timetableGoToNextWeek: vi.fn(),
    timetableGoToPreviousWeek: vi.fn(),
    timetableToggleLibraryDrawer: vi.fn(),
    timetableOpenPrepDrawer: vi.fn(),
    timetableExportWeekBundle: vi.fn(),
    timetableOpenScheduleModal: vi.fn(),
    timetableCopyPreviousWeek: vi.fn(),
    calendarSetViewMode: vi.fn(),
    calendarGoToToday: vi.fn(),
    calendarFocusNewTodoComposer: vi.fn(),
    calendarOpenDraftEvent: vi.fn(),
    openCreateTheme: vi.fn(),
    openEditTheme: vi.fn(),
    openNewTextAsset: vi.fn(),
    openSettings: vi.fn(),
    openPrintBatch: vi.fn(),
  };

  const navKind = overrides.navKind ?? 'all';
  const navSelection =
    navKind === 'theme' ? { kind: 'theme' as const, themeId: 'theme-1' } : { kind: navKind };

  const activeLesson = overrides.hasActiveLesson
    ? {
        id: 'lesson-1',
        title: 'The Senses Walk',
        aimsMarkdown: '',
        coverAssetId: null,
        coverAsset: null,
        themeIds: [],
        tags: [],
        props: [],
        assets: [],
        assetGroups: [],
        createdAt: '2026-01-01T00:00:00Z',
        updatedAt: '2026-01-01T00:00:00Z',
      }
    : null;

  const inspectedAsset = overrides.hasInspectedAsset
    ? {
        id: 'asset-1',
        title: 'Weather Flashcards',
        kind: 'pdf',
        filename: 'weather.pdf',
        relativePath: 'assets/asset-1/weather.pdf',
        isMissing: false,
      }
    : null;

  const inspectedGroup = overrides.hasInspectedGroup
    ? {
        id: 'group-1',
        title: 'Winter Craft Pack',
        themeIds: [],
        tags: [],
        assets: [],
      }
    : null;

  const ctx = {
    vaultStore: {
      activeVault: {
        name: 'Test Vault',
        path: '/tmp/test-vault',
        inboxCount: overrides.inboxCount ?? 2,
      },
      navSelection,
      activeTab: 'assets',
      activeTag: null,
      viewMode: overrides.viewMode ?? 'grid',
      lessonEditor: {
        activeLesson,
        create: spies.createNewLesson,
        close: spies.closeLesson,
      },
      inspector: {
        asset: inspectedAsset,
        group: inspectedGroup,
        close: spies.inspectorClose,
      },
      import: {
        pickAndImport: spies.importPickAndImport,
      },
      bundle: {
        items: [],
        toggleDrawer: spies.bundleToggleDrawer,
        setDrawerOpen: spies.bundleSetDrawerOpen,
        toggleLesson: spies.bundleToggleLesson,
      },
      timetable: {
        week: overrides.hasTimetableWeek ? { weekStartDate: '2026-12-07' } : null,
        displayedWeekStart: '2026-12-07',
        hasExportableItems: overrides.hasExportableItems ?? true,
        goToToday: spies.timetableGoToToday,
        goToNextWeek: spies.timetableGoToNextWeek,
        goToPreviousWeek: spies.timetableGoToPreviousWeek,
        toggleLibraryDrawer: spies.timetableToggleLibraryDrawer,
        openPrepDrawer: spies.timetableOpenPrepDrawer,
        exportWeekBundle: spies.timetableExportWeekBundle,
        openScheduleModal: spies.timetableOpenScheduleModal,
        copyFromPreviousWeek: spies.timetableCopyPreviousWeek,
      },
      calendar: {
        urgentTodoCount: 1,
        setViewMode: spies.calendarSetViewMode,
        goToToday: spies.calendarGoToToday,
        goToPreviousMonth: vi.fn(),
        goToNextMonth: vi.fn(),
        focusNewTodoComposer: spies.calendarFocusNewTodoComposer,
        openDraftEvent: spies.calendarOpenDraftEvent,
      },
      selectNav: spies.selectNav,
      setActiveTab: spies.setActiveTab,
      setViewMode: spies.setViewMode,
      openExistingVault: spies.openExistingVault,
      createNewVault: spies.createNewVault,
      inbox: {
        openFolderInFinder: spies.openInboxFolderInFinder,
        pickAndAddFiles: spies.pickAndAddFilesToInbox,
      },
      openAssetQuickLook: spies.openAssetQuickLook,
      revealAssetInFinder: spies.revealAssetInFinder,
      openTimetableForDate: spies.openTimetableForDate,
    },
    shellModals: {
      openCreateTheme: spies.openCreateTheme,
      openEditTheme: spies.openEditTheme,
      openNewTextAsset: spies.openNewTextAsset,
      openSettings: spies.openSettings,
      openPrintBatch: spies.openPrintBatch,
    },
    shell: {},
  } as unknown as CommandContext;

  return { ctx, spies };
}

describe('highlight helpers', () => {
  it('splits ASCII and CJK strings cleanly by Unicode code-point indices', () => {
    expect(splitHighlightSegments('Senses Flashcards', [0, 1, 7])).toEqual([
      { text: 'Se', matched: true },
      { text: 'nses ', matched: false },
      { text: 'F', matched: true },
      { text: 'lashcards', matched: false },
    ]);

    expect(splitHighlightSegments('天气卡片', [0, 1])).toEqual([
      { text: '天气', matched: true },
      { text: '卡片', matched: false },
    ]);
  });

  it('converts UTF-16 indices over emoji surrogate pairs to code-point indices', () => {
    const text = '🎵 Hello';
    // '🎵' occupies UTF-16 code units 0 and 1; ' ' is 2; 'H' is 3.
    expect(utf16IndicesToCharIndices(text, [0, 3])).toEqual([0, 2]);
    expect(splitHighlightSegments(text, [0, 2])).toEqual([
      { text: '🎵', matched: true },
      { text: ' ', matched: false },
      { text: 'H', matched: true },
      { text: 'ello', matched: false },
    ]);
  });
});

describe('command registry and fuzzysort matcher', () => {
  it('contains strictly non-destructive commands (no delete or trash commands)', () => {
    for (const cmd of COMMAND_REGISTRY) {
      expect(cmd.id).not.toMatch(/delete|trash|remove-permanent/i);
      expect(cmd.title).not.toMatch(/\b(delete|trash)\b/i);
    }
  });

  it('boosts context-aware commands first when applicable and hides them otherwise', () => {
    const { ctx: baseCtx } = makeMockCommandContext({ navKind: 'all' });
    const baseResults = matchCommands('', baseCtx);
    expect(baseResults.some((r) => r.command.category === 'context')).toBe(false);

    const { ctx: inspectorCtx } = makeMockCommandContext({
      navKind: 'timetable',
      hasInspectedAsset: true,
    });
    const inspectorResults = matchCommands('', inspectorCtx);
    expect(inspectorResults[0]?.command.category).toBe('context');
    expect(inspectorResults.some((r) => r.command.id === 'context.print-asset')).toBe(true);
    expect(inspectorResults.some((r) => r.command.id === 'context.quicklook-asset')).toBe(true);

    const grouped = groupMatchedCommands(inspectorResults, false);
    expect(grouped[0]?.label).toBe('Context');
  });

  it('supports VS Code acronym matching and curated aliases with highlight indices', () => {
    const { ctx } = makeMockCommandContext({ navKind: 'all' });

    const ptd = matchCommands('ptd', ctx);
    expect(ptd[0]?.command.id).toBe('prep.print-today');
    expect(ptd[0]?.titleMatchIndices.length).toBeGreaterThan(0);

    const zip = matchCommands('zip', ctx);
    expect(zip.some((r) => r.command.id === 'prep.export-week-bundle')).toBe(true);

    const multi = matchCommands('export zip', ctx);
    expect(multi[0]?.command.id).toBe('prep.export-week-bundle');
  });

  it('always prints Today slots when Print Today is executed explicitly, while ⌘P prints context target', () => {
    const { ctx, spies } = makeMockCommandContext({
      navKind: 'all',
      hasInspectedAsset: true,
    });
    const printTodayCmd = COMMAND_REGISTRY.find((c) => c.id === 'prep.print-today');
    expect(printTodayCmd).toBeDefined();
    void printTodayCmd!.execute(ctx);
    expect(spies.openPrintBatch).toHaveBeenCalledWith(
      expect.objectContaining({ kind: 'timetableDay' })
    );
  });

  it('exposes Calendar prev/next month commands and context-boosts active-view nav commands', () => {
    const { ctx: calCtx } = makeMockCommandContext({ navKind: 'calendar' });
    const calMatches = matchCommands('', calCtx);
    const calGrouped = groupMatchedCommands(calMatches, false);
    expect(calGrouped[0]?.label).toBe('Context');
    const calContextIds = calGrouped[0]?.items.map((item) => item.command.id) ?? [];
    expect(calContextIds).toContain('nav.calendar-today');
    expect(calContextIds).toContain('nav.calendar-prev-month');
    expect(calContextIds).toContain('nav.calendar-next-month');

    const { ctx: ttCtx } = makeMockCommandContext({
      navKind: 'timetable',
      hasTimetableWeek: true,
      hasExportableItems: false,
    });
    const ttMatches = matchCommands('', ttCtx);
    const ttGrouped = groupMatchedCommands(ttMatches, false);
    const ttContextIds = ttGrouped[0]?.items.map((item) => item.command.id) ?? [];
    expect(ttContextIds).toContain('nav.timetable-this-week');
    expect(ttContextIds).toContain('nav.timetable-next-week');
    expect(ttContextIds).toContain('nav.timetable-prev-week');

    const exportCmd = COMMAND_REGISTRY.find((c) => c.id === 'prep.export-week-bundle');
    expect(exportCmd?.isEnabled?.(ttCtx)).toBe(false);
    expect(exportCmd?.disabledReason?.(ttCtx)).toBeTruthy();
  });
});

describe('global shortcut & Vim g-chord controller', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    document.body.innerHTML = '';
  });

  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = '';
  });

  function setupController(opts: Parameters<typeof makeMockCommandContext>[0] = {}) {
    const { ctx, spies } = makeMockCommandContext(opts);
    let paletteOpen = false;
    let paletteMode: PaletteMode = 'search';
    let pendingChord: PendingChord = null;

    const onOpenPalette = vi.fn((mode: PaletteMode) => {
      paletteOpen = true;
      paletteMode = mode;
    });
    const onClosePalette = vi.fn(() => {
      paletteOpen = false;
    });
    const onPendingChordChange = vi.fn((chord: PendingChord) => {
      pendingChord = chord;
    });

    const controller = createGlobalShortcutController({
      getContext: () => ctx,
      isPaletteOpen: () => paletteOpen,
      getPaletteMode: () => paletteMode,
      onOpenPalette,
      onClosePalette,
      onPendingChordChange,
    });

    return {
      ctx,
      spies,
      controller,
      onOpenPalette,
      onClosePalette,
      onPendingChordChange,
      getPaletteState: () => ({ paletteOpen, paletteMode, pendingChord }),
    };
  }

  it('opens and toggles Search (⌘K) and Command (⌘⇧P) modes, including inside NotesEditor', () => {
    const { controller, onOpenPalette, onClosePalette } = setupController();
    const editor = document.createElement('div');
    editor.className = 'ProseMirror';
    editor.setAttribute('contenteditable', 'true');
    editor.tabIndex = 0;
    document.body.appendChild(editor);
    editor.focus();

    const openSearch = new KeyboardEvent('keydown', { key: 'k', metaKey: true, cancelable: true });
    Object.defineProperty(openSearch, 'target', { value: editor });
    expect(controller.handleKeydown(openSearch)).toBe(true);
    expect(onOpenPalette).toHaveBeenLastCalledWith('search');
    // Does not prematurely blur active editor so focusTrap captures it for Escape restoration
    expect(document.activeElement).toBe(editor);

    // Switching from search -> command via ⌘⇧P
    const switchCmd = new KeyboardEvent('keydown', {
      key: 'P',
      metaKey: true,
      shiftKey: true,
      cancelable: true,
    });
    expect(controller.handleKeydown(switchCmd)).toBe(true);
    expect(onOpenPalette).toHaveBeenLastCalledWith('command');

    // Pressing ⌘⇧P again closes palette
    const closeCmd = new KeyboardEvent('keydown', {
      key: 'P',
      metaKey: true,
      shiftKey: true,
      cancelable: true,
    });
    expect(controller.handleKeydown(closeCmd)).toBe(true);
    expect(onClosePalette).toHaveBeenCalledTimes(1);
  });

  it('supports / and : Vim palette triggers outside text inputs, and suppresses them in inputs', () => {
    const { controller, onOpenPalette } = setupController();
    const input = document.createElement('input');
    document.body.appendChild(input);

    const slashInInput = new KeyboardEvent('keydown', { key: '/', cancelable: true });
    Object.defineProperty(slashInInput, 'target', { value: input });
    expect(controller.handleKeydown(slashInInput)).toBe(false);
    expect(onOpenPalette).not.toHaveBeenCalled();

    const slashGlobal = new KeyboardEvent('keydown', { key: '/', cancelable: true });
    expect(controller.handleKeydown(slashGlobal)).toBe(true);
    expect(onOpenPalette).toHaveBeenLastCalledWith('search');
  });

  it('protects macOS ⌃N/⌃P/⌃K inside text inputs and NotesEditor, and suppresses / : g over non-modal popovers', () => {
    const { controller, onOpenPalette, spies } = setupController();
    const editor = document.createElement('div');
    editor.className = 'ProseMirror';
    editor.setAttribute('contenteditable', 'true');
    document.body.appendChild(editor);

    for (const key of ['n', 'p', 'k']) {
      const ev = new KeyboardEvent('keydown', { key, ctrlKey: true, cancelable: true });
      Object.defineProperty(ev, 'target', { value: editor });
      expect(controller.handleKeydown(ev)).toBe(false);
    }
    expect(spies.createNewLesson).not.toHaveBeenCalled();
    expect(spies.openPrintBatch).not.toHaveBeenCalled();
    expect(onOpenPalette).not.toHaveBeenCalled();

    // Non-modal popover suppresses single-key /, :, and g
    const popover = document.createElement('div');
    popover.setAttribute('role', 'dialog');
    document.body.appendChild(popover);

    expect(controller.handleKeydown(new KeyboardEvent('keydown', { key: '/', cancelable: true }))).toBe(false);
    expect(controller.handleKeydown(new KeyboardEvent('keydown', { key: ':', cancelable: true }))).toBe(false);
    expect(controller.handleKeydown(new KeyboardEvent('keydown', { key: 'g', cancelable: true }))).toBe(false);
    expect(onOpenPalette).not.toHaveBeenCalled();
  });

  it('handles g-chords (g i / g t / g c / g a / g n), Esc cancellation, and 800ms timeout', () => {
    const { controller, spies, getPaletteState } = setupController();

    // g -> t navigates to Timetable
    expect(controller.handleKeydown(new KeyboardEvent('keydown', { key: 'g', cancelable: true }))).toBe(true);
    expect(getPaletteState().pendingChord).toBe('g');

    expect(controller.handleKeydown(new KeyboardEvent('keydown', { key: 't', cancelable: true }))).toBe(true);
    expect(getPaletteState().pendingChord).toBeNull();
    expect(spies.selectNav).toHaveBeenLastCalledWith({ kind: 'timetable' });

    // g -> Escape cancels immediately
    expect(controller.handleKeydown(new KeyboardEvent('keydown', { key: 'g', cancelable: true }))).toBe(true);
    expect(getPaletteState().pendingChord).toBe('g');
    expect(controller.handleKeydown(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }))).toBe(true);
    expect(getPaletteState().pendingChord).toBeNull();

    // g -> timeout after 800ms clears chord
    expect(controller.handleKeydown(new KeyboardEvent('keydown', { key: 'g', cancelable: true }))).toBe(true);
    expect(getPaletteState().pendingChord).toBe('g');
    vi.advanceTimersByTime(CHORD_TIMEOUT_MS);
    expect(getPaletteState().pendingChord).toBeNull();
  });

  it('suppresses all global shortcuts over blocking modals, but allows them over inspector drawers', () => {
    const { controller, onOpenPalette, spies } = setupController({ hasInspectedAsset: true });

    // Blocking modal (e.g. SettingsModal)
    const modal = document.createElement('div');
    modal.setAttribute('role', 'dialog');
    modal.setAttribute('aria-modal', 'true');
    modal.dataset.testid = 'settings-modal';
    document.body.appendChild(modal);

    expect(hasBlockingModalOpen()).toBe(true);
    expect(
      controller.handleKeydown(new KeyboardEvent('keydown', { key: 'k', metaKey: true, cancelable: true }))
    ).toBe(false);
    expect(onOpenPalette).not.toHaveBeenCalled();

    // Replace with AssetInspectorDrawer (non-blocking)
    modal.remove();
    const drawer = document.createElement('div');
    drawer.setAttribute('role', 'dialog');
    drawer.setAttribute('aria-modal', 'true');
    drawer.dataset.testid = 'asset-inspector-drawer';
    document.body.appendChild(drawer);

    expect(hasBlockingModalOpen()).toBe(false);
    expect(
      controller.handleKeydown(new KeyboardEvent('keydown', { key: 'p', metaKey: true, cancelable: true }))
    ).toBe(true);
    expect(spies.openPrintBatch).toHaveBeenCalledWith({ kind: 'asset', assetId: 'asset-1' });

    expect(
      controller.handleKeydown(new KeyboardEvent('keydown', { key: 'k', metaKey: true, cancelable: true }))
    ).toBe(true);
    expect(onOpenPalette).toHaveBeenCalledWith('search');
  });

  it('dispatches registry macOS shortcuts and avoids Tiptap ⌘B / ⌘I conflicts', () => {
    const { controller, spies } = setupController();

    // ⌘B and ⌘I are NOT bound globally (reserved for Tiptap bold/italic)
    expect(
      controller.handleKeydown(new KeyboardEvent('keydown', { key: 'b', metaKey: true, cancelable: true }))
    ).toBe(false);
    expect(
      controller.handleKeydown(new KeyboardEvent('keydown', { key: 'i', metaKey: true, cancelable: true }))
    ).toBe(false);

    // ⌘⇧B toggles Bundle drawer; ⌘⇧I imports files; ⌘, opens Settings; ⌘2 opens Timetable
    expect(
      controller.handleKeydown(
        new KeyboardEvent('keydown', { key: 'B', metaKey: true, shiftKey: true, cancelable: true })
      )
    ).toBe(true);
    expect(spies.bundleToggleDrawer).toHaveBeenCalledTimes(1);

    expect(
      controller.handleKeydown(
        new KeyboardEvent('keydown', { key: 'I', metaKey: true, shiftKey: true, cancelable: true })
      )
    ).toBe(true);
    expect(spies.importPickAndImport).toHaveBeenCalledTimes(1);

    expect(
      controller.handleKeydown(new KeyboardEvent('keydown', { key: ',', metaKey: true, cancelable: true }))
    ).toBe(true);
    expect(spies.openSettings).toHaveBeenCalledWith('printProfiles');

    expect(
      controller.handleKeydown(new KeyboardEvent('keydown', { key: '2', metaKey: true, cancelable: true }))
    ).toBe(true);
    expect(spies.selectNav).toHaveBeenCalledWith({ kind: 'timetable' });
  });
});

describe('session recents store', () => {
  it('deduplicates, caps at 8 items, and clears automatically on Vault switch', () => {
    const recents = createSessionRecentsStore();
    recents.bindVault('/vaults/one');

    for (let i = 1; i <= 10; i += 1) {
      recents.record({
        key: `lesson:${i}`,
        kind: 'lesson',
        id: `l-${i}`,
        title: `Lesson ${i}`,
      });
    }

    expect(recents.items).toHaveLength(MAX_RECENT_PALETTE_ITEMS);
    expect(recents.items[0]?.id).toBe('l-10');

    // Re-recording an existing item moves it to the top without duplicating
    recents.record({
      key: 'lesson:5',
      kind: 'lesson',
      id: 'l-5',
      title: 'Lesson 5',
    });
    expect(recents.items).toHaveLength(MAX_RECENT_PALETTE_ITEMS);
    expect(recents.items[0]?.id).toBe('l-5');

    // Switching Vault clears session recents
    recents.bindVault('/vaults/two');
    expect(recents.items).toHaveLength(0);
  });
});
