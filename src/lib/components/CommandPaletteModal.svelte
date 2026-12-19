<script lang="ts">
  import {
    BookOpen,
    Calendar,
    CalendarDays,
    CheckCircle2,
    Circle,
    ClipboardList,
    Clock,
    File,
    FileAudio,
    FileSpreadsheet,
    FileText,
    Folder,
    Image,
    Inbox,
    Layers,
    Quote,
    Search,
    Sparkles,
    Tag,
    Terminal,
    User,
    X,
  } from 'lucide-svelte';
  import { tick, untrack } from 'svelte';
  import {
    groupMatchedCommands,
    matchCommands,
    splitHighlightSegments,
    type CommandContext,
    type SessionRecentsStore,
  } from '$lib/commands';
  import {
    useClassroomStore,
    useInboxStore,
    useLessonEditor,
    useVaultStore,
  } from '$lib/context/appContext';
  import type { CommandPaletteSearchResult } from '$lib/types';
  import { getClassroomColorOption } from '$lib/types/classroomCatalog';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { formatEventDateSpan, formatShortIsoDate } from '$lib/utils/calendarDate';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { QuickCaptureController } from '$lib/utils/quickCapture.svelte';
  import CommandPaletteQuickCapture from './CommandPaletteQuickCapture.svelte';
  import {
    assetKindColor,
    buildPaletteSections,
    formatCommandBadges,
    formatRecentKindBadge,
    getCommandDisabledReason,
    getRowMatchHint,
    getRowMatchIndices,
    getRowSubtitle,
    getRowTitle,
    type PaletteMode,
    type PaletteRow,
  } from './commandPaletteRows';

  interface Props {
    mode: PaletteMode;
    commandContext: CommandContext;
    recents: SessionRecentsStore;
    onModeChange?: (mode: PaletteMode) => void;
    onClose: () => void;
  }

  let { mode, commandContext, recents, onModeChange, onClose }: Props = $props();

  const vaultStore = useVaultStore();
  const inbox = useInboxStore();
  const lessonEditor = useLessonEditor();
  const classroom = useClassroomStore();

  const quickCapture = new QuickCaptureController({
    classroom,
    toastOnSave: true,
  });

  let rawInput = $state(untrack(() => (mode === 'command' ? '>' : '')));
  let inputEl = $state<HTMLInputElement | null>(null);
  let listEl = $state<HTMLDivElement | null>(null);
  let activeIndex = $state(0);

  let searchResult = $state<CommandPaletteSearchResult | null>(null);
  let isSearching = $state(false);
  let searchError = $state<string | null>(null);

  let searchSeq = 0;
  let searchDebounceTimer: ReturnType<typeof setTimeout> | null = null;

  // Pointer hygiene: ignore mouseenter until pointer genuinely moves after keyboard navigation
  let ignoreHoverUntilPointerMoves = false;
  let lastPointerX: number | null = null;
  let lastPointerY: number | null = null;

  let quickCaptureLocked = $state(false);
  const isCommandMode = $derived(rawInput.startsWith('>'));
  const isQuickCaptureMode = $derived(
    !isCommandMode && (rawInput.startsWith('@') || quickCaptureLocked)
  );
  const currentMode = $derived<PaletteMode>(isCommandMode ? 'command' : 'search');
  const commandQuery = $derived(isCommandMode ? rawInput.slice(1).trimStart() : '');
  const searchQuery = $derived(isCommandMode || isQuickCaptureMode ? '' : rawInput.trim());

  // Lock Quick Capture mode once `@` starts until input is cleared or `>` command mode is entered
  $effect(() => {
    if (isCommandMode || rawInput.length === 0) {
      quickCaptureLocked = false;
    } else if (rawInput.startsWith('@')) {
      quickCaptureLocked = true;
    }
  });

  // Ensure Classroom workspace is hydrated whenever entering leading-@ Quick Capture mode
  $effect(() => {
    if (isQuickCaptureMode && !classroom.hasLoaded && !classroom.isLoading) {
      void classroom.loadWorkspace();
    }
  });

  // Sync Quick Capture input into Rust-backed QuickCaptureController (avoiding duplicate analyzeNow calls)
  $effect(() => {
    if (
      isQuickCaptureMode &&
      classroom.activeClass &&
      quickCapture.mode === 'observation' &&
      rawInput.length > 0
    ) {
      if (quickCapture.rawText !== rawInput) {
        const cursor = inputEl?.selectionStart ?? rawInput.length;
        quickCapture.updateInput(rawInput, cursor);
      } else if (!quickCapture.isAnalyzing && quickCapture.lastAnalyzedText !== rawInput) {
        void quickCapture.analyzeNow();
      }
    }
  });

  // Sync external mode switches (e.g. pressing ⌘⇧P while open in Search Mode or ⌘K while in Command Mode)
  let lastExternalMode = untrack(() => mode);
  $effect(() => {
    if (mode !== lastExternalMode) {
      lastExternalMode = mode;
      if (mode === 'command' && !rawInput.startsWith('>')) {
        rawInput = `>${rawInput}`;
      } else if (mode === 'search' && rawInput.startsWith('>')) {
        rawInput = rawInput.slice(1).trimStart();
      }
      activeIndex = 0;
      void tick().then(() => {
        inputEl?.focus();
        const len = rawInput.length;
        inputEl?.setSelectionRange(len, len);
      });
    }
  });

  // Notify parent whenever typing/deleting `>` switches modes
  $effect(() => {
    if (currentMode !== lastExternalMode) {
      lastExternalMode = currentMode;
      onModeChange?.(currentMode);
    }
  });

  // Run Rust global search whenever in Search Mode (immediate for empty state, debounced while typing)
  $effect(() => {
    if (isCommandMode || isQuickCaptureMode) {
      if (searchDebounceTimer !== null) {
        clearTimeout(searchDebounceTimer);
        searchDebounceTimer = null;
      }
      isSearching = false;
      return;
    }

    const query = searchQuery;
    const vaultPath = vaultStore.activeVault?.path ?? null;
    if (!vaultPath) {
      searchResult = null;
      isSearching = false;
      return;
    }

    const seq = ++searchSeq;
    searchError = null;

    if (searchDebounceTimer !== null) {
      clearTimeout(searchDebounceTimer);
      searchDebounceTimer = null;
    }

    const executeSearch = async () => {
      isSearching = true;
      try {
        const result = await vaultStore.searchCommandPalette({
          query,
          limitPerGroup: 5,
        });
        if (seq !== searchSeq || vaultStore.activeVault?.path !== vaultPath) {
          return;
        }
        searchResult = result;
      } catch (err) {
        if (seq !== searchSeq || vaultStore.activeVault?.path !== vaultPath) {
          return;
        }
        searchError = err instanceof Error ? err.message : String(err);
      } finally {
        if (seq === searchSeq) {
          isSearching = false;
        }
      }
    };

    if (query.length === 0) {
      void executeSearch();
    } else {
      isSearching = true;
      searchDebounceTimer = setTimeout(() => {
        searchDebounceTimer = null;
        void executeSearch();
      }, 65);
    }

    return () => {
      if (searchDebounceTimer !== null) {
        clearTimeout(searchDebounceTimer);
        searchDebounceTimer = null;
      }
    };
  });

  const commandGroups = $derived.by(() => {
    if (!isCommandMode) {
      return [];
    }
    const matches = matchCommands(commandQuery, commandContext);
    return groupMatchedCommands(matches, commandQuery.length > 0);
  });

  const sectionsAndFlat = $derived(
    buildPaletteSections({
      isCommandMode,
      commandGroups,
      searchQuery,
      recentItems: recents.items,
      searchResult,
    })
  );

  const sections = $derived(sectionsAndFlat.sections);
  const flatRows = $derived(sectionsAndFlat.flatRows);
  const clampedActiveIndex = $derived(
    flatRows.length === 0 ? -1 : Math.min(Math.max(0, activeIndex), flatRows.length - 1)
  );
  const activeRow = $derived(clampedActiveIndex >= 0 ? flatRows[clampedActiveIndex] : null);
  const activeOptionId = $derived(activeRow?.optionId ?? undefined);

  // Reset active index cleanly whenever query or mode changes
  $effect(() => {
    void rawInput;
    activeIndex = 0;
  });

  // Keep active row visible when navigating with keyboard
  $effect(() => {
    const id = activeOptionId;
    if (!id || !listEl) {
      return;
    }
    const target = listEl.querySelector<HTMLElement>(`#${id}`);
    target?.scrollIntoView({ block: 'nearest' });
  });

  function canQuickLookRow(row: PaletteRow | null): boolean {
    if (!row) return false;
    if (row.rowType === 'asset') {
      return row.hit.kind !== 'text' && !row.hit.isMissing;
    }
    if (row.rowType === 'inboxItem') {
      return true;
    }
    if (row.rowType === 'recent') {
      return row.item.kind === 'asset' && Boolean(row.item.hasFile);
    }
    return false;
  }

  async function runQuickLookForRow(row: PaletteRow): Promise<boolean> {
    if (row.rowType === 'asset' && row.hit.kind !== 'text' && !row.hit.isMissing) {
      onClose();
      await vaultStore.openAssetQuickLook(row.hit.id, 'open');
      return true;
    }
    if (row.rowType === 'inboxItem') {
      onClose();
      await inbox.openQuickLook(row.hit.relativePath, 'open');
      return true;
    }
    if (row.rowType === 'recent' && row.item.kind === 'asset' && row.item.hasFile) {
      onClose();
      await vaultStore.openAssetQuickLook(row.item.id, 'open');
      return true;
    }
    return false;
  }

  async function activateRow(row: PaletteRow): Promise<void> {
    if (row.rowType === 'command') {
      if (getCommandDisabledReason(row.matched.command, commandContext) !== null) {
        return;
      }
      onClose();
      await row.matched.command.execute(commandContext);
      return;
    }

    if (row.rowType === 'recent') {
      const item = row.item;
      onClose();
      recents.record(item);
      switch (item.kind) {
        case 'lesson':
          vaultStore.inspector.close();
          await lessonEditor.open(item.id);
          return;
        case 'asset':
          await vaultStore.inspector.openById(item.id);
          return;
        case 'assetGroup':
          await vaultStore.inspector.openGroupById(item.id);
          return;
        case 'theme':
          vaultStore.inspector.close();
          await vaultStore.selectNav({ kind: 'theme', themeId: item.id });
          return;
        case 'tag':
          await vaultStore.openTagFilter(item.id);
          return;
        case 'calendarEvent':
          vaultStore.inspector.close();
          await vaultStore.calendar.openEvent(item.id);
          return;
        case 'calendarTodo':
          vaultStore.inspector.close();
          await vaultStore.calendar.openTodo(item.id);
          return;
        case 'inboxItem':
          await vaultStore.openInboxItem(item.id);
          return;
        case 'timetableWeek':
          vaultStore.inspector.close();
          await vaultStore.openTimetableForDate(item.id);
          return;
        case 'student':
          vaultStore.inspector.close();
          await vaultStore.selectNav({ kind: 'classroom' });
          await classroom.openStudentFromPalette(
            item.id,
            item.classId ?? classroom.activeClass?.id ?? ''
          );
          return;
        case 'observation':
          vaultStore.inspector.close();
          await vaultStore.selectNav({ kind: 'classroom' });
          await classroom.openObservationFromPalette(
            item.id,
            item.classId ?? classroom.activeClass?.id ?? ''
          );
          return;
      }
    }

    onClose();

    switch (row.rowType) {
      case 'lesson': {
        const hit = row.hit;
        recents.record({
          key: `lesson:${hit.id}`,
          kind: 'lesson',
          id: hit.id,
          title: hit.title,
          subtitle: hit.themeNames.length > 0 ? hit.themeNames.join(' · ') : 'Lesson',
        });
        vaultStore.inspector.close();
        await lessonEditor.open(hit.id);
        return;
      }
      case 'asset': {
        const hit = row.hit;
        recents.record({
          key: `asset:${hit.id}`,
          kind: 'asset',
          id: hit.id,
          title: hit.title,
          subtitle: hit.filename ?? (hit.kind === 'text' ? 'Text Asset' : null),
          assetKind: hit.kind,
          hasFile: hit.kind !== 'text' && !hit.isMissing,
        });
        // Opens in-place over the current workspace without navigating away
        await vaultStore.inspector.openById(hit.id);
        return;
      }
      case 'assetGroup': {
        const hit = row.hit;
        recents.record({
          key: `assetGroup:${hit.id}`,
          kind: 'assetGroup',
          id: hit.id,
          title: hit.title,
          subtitle: `${hit.assetCount} ${hit.assetCount === 1 ? 'Asset' : 'Assets'}`,
        });
        // Opens in-place over the current workspace without navigating away
        await vaultStore.inspector.openGroupById(hit.id);
        return;
      }
      case 'theme': {
        const hit = row.hit;
        recents.record({
          key: `theme:${hit.id}`,
          kind: 'theme',
          id: hit.id,
          title: hit.name,
          subtitle: `${hit.lessonCount} Lessons · ${hit.assetCount} Assets`,
          color: hit.color,
        });
        vaultStore.inspector.close();
        await vaultStore.selectNav({ kind: 'theme', themeId: hit.id });
        return;
      }
      case 'tag': {
        const hit = row.hit;
        recents.record({
          key: `tag:${hit.id}`,
          kind: 'tag',
          id: hit.id,
          title: hit.name,
          subtitle: 'Tag',
        });
        await vaultStore.openTagFilter(hit.id);
        return;
      }
      case 'timetableWeek': {
        const hit = row.hit;
        recents.record({
          key: `timetableWeek:${hit.weekStartDate}`,
          kind: 'timetableWeek',
          id: hit.weekStartDate,
          title: hit.label,
          subtitle: hit.note ?? hit.weekStartDate,
        });
        vaultStore.inspector.close();
        await vaultStore.openTimetableForDate(hit.weekStartDate);
        return;
      }
      case 'calendarEvent': {
        const hit = row.hit;
        recents.record({
          key: `calendarEvent:${hit.id}`,
          kind: 'calendarEvent',
          id: hit.id,
          title: hit.title,
          subtitle: formatEventDateSpan(hit.startDate, hit.endDate),
          color: hit.color,
        });
        vaultStore.inspector.close();
        await vaultStore.calendar.openEvent(hit.id);
        return;
      }
      case 'calendarTodo': {
        const hit = row.hit;
        recents.record({
          key: `calendarTodo:${hit.id}`,
          kind: 'calendarTodo',
          id: hit.id,
          title: hit.title,
          subtitle: hit.dueDate ? `Due ${formatShortIsoDate(hit.dueDate)}` : 'Todo',
          completed: Boolean(hit.completedAt),
        });
        vaultStore.inspector.close();
        await vaultStore.calendar.openTodo(hit.id);
        return;
      }
      case 'inboxItem': {
        const hit = row.hit;
        await vaultStore.openInboxItem(hit.relativePath);
        return;
      }
      case 'student': {
        const hit = row.hit;
        recents.record({
          key: `student:${hit.id}`,
          kind: 'student',
          id: hit.id,
          classId: hit.classId,
          title: hit.fullName,
          subtitle: `@${hit.shortName}`,
          color: hit.avatarColor,
        });
        vaultStore.inspector.close();
        await vaultStore.selectNav({ kind: 'classroom' });
        await classroom.openStudentFromPalette(hit.id, hit.classId);
        return;
      }
      case 'observation': {
        const hit = row.hit;
        recents.record({
          key: `observation:${hit.id}`,
          kind: 'observation',
          id: hit.id,
          classId: hit.classId,
          title: hit.previewText,
          subtitle:
            hit.studentNames.length > 0 ? hit.studentNames.join(', ') : 'Whole Class',
        });
        vaultStore.inspector.close();
        await vaultStore.selectNav({ kind: 'classroom' });
        await classroom.openObservationFromPalette(hit.id, hit.classId);
        return;
      }
    }
  }

  function moveActive(delta: number) {
    if (flatRows.length === 0) {
      return;
    }
    ignoreHoverUntilPointerMoves = true;
    const base = clampedActiveIndex < 0 ? 0 : clampedActiveIndex;
    activeIndex = (base + delta + flatRows.length) % flatRows.length;
  }

  function applyQuickCaptureSuggestion(index: number) {
    const applied = quickCapture.applySuggestion(index);
    if (!applied) {
      return;
    }
    rawInput = applied.text;
    void tick().then(() => {
      if (inputEl) {
        inputEl.focus();
        inputEl.setSelectionRange(applied.cursorUtf16, applied.cursorUtf16);
      }
    });
  }

  function applyQuickCaptureResolvedText(resolvedText: string) {
    const applied = quickCapture.applyResolvedText(resolvedText);
    rawInput = applied.text;
    void tick().then(() => {
      if (inputEl) {
        inputEl.focus();
        inputEl.setSelectionRange(applied.cursorUtf16, applied.cursorUtf16);
      }
    });
  }

  async function submitQuickCaptureFromPalette() {
    const result = await quickCapture.submit();
    if (result) {
      onClose();
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    // IME composition guard (CJK input): never launch or dismiss while composing
    if (event.isComposing || event.keyCode === 229) {
      return;
    }

    const keyLower = event.key.toLowerCase();

    if (isQuickCaptureMode) {
      if (quickCapture.suggestions.length > 0) {
        if (
          event.key === 'ArrowDown' ||
          (event.ctrlKey && !event.metaKey && !event.altKey && (keyLower === 'j' || keyLower === 'n'))
        ) {
          event.preventDefault();
          quickCapture.moveSuggestion(1);
          return;
        }
        if (
          event.key === 'ArrowUp' ||
          (event.ctrlKey && !event.metaKey && !event.altKey && (keyLower === 'k' || keyLower === 'p'))
        ) {
          event.preventDefault();
          quickCapture.moveSuggestion(-1);
          return;
        }
        if (event.key === 'Tab' || (event.key === 'Enter' && !event.metaKey && !event.ctrlKey)) {
          event.preventDefault();
          applyQuickCaptureSuggestion(quickCapture.clampedSuggestionIndex);
          return;
        }
        if (event.key === 'Escape') {
          event.preventDefault();
          event.stopPropagation();
          quickCapture.dismissAutocomplete();
          return;
        }
      }

      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        onClose();
        return;
      }

      if (event.key === 'Enter') {
        event.preventDefault();
        event.stopPropagation();
        void submitQuickCaptureFromPalette();
        return;
      }
      return;
    }

    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      return;
    }

    // Down: ArrowDown, Ctrl+J, Ctrl+N
    if (
      event.key === 'ArrowDown' ||
      (event.ctrlKey && !event.metaKey && !event.altKey && (keyLower === 'j' || keyLower === 'n'))
    ) {
      event.preventDefault();
      moveActive(1);
      return;
    }

    // Up: ArrowUp, Ctrl+K, Ctrl+P
    if (
      event.key === 'ArrowUp' ||
      (event.ctrlKey && !event.metaKey && !event.altKey && (keyLower === 'k' || keyLower === 'p'))
    ) {
      event.preventDefault();
      moveActive(-1);
      return;
    }

    if (event.key === 'Home' && flatRows.length > 0) {
      event.preventDefault();
      ignoreHoverUntilPointerMoves = true;
      activeIndex = 0;
      return;
    }

    if (event.key === 'End' && flatRows.length > 0) {
      event.preventDefault();
      ignoreHoverUntilPointerMoves = true;
      activeIndex = flatRows.length - 1;
      return;
    }

    if (event.key === 'Enter') {
      if (!activeRow) {
        return;
      }
      // Guard against activating stale results while a non-empty Rust search is still debouncing/in-flight
      if (
        !isCommandMode &&
        searchQuery.length > 0 &&
        (!searchResult || searchResult.isEmptyQuery || searchResult.query.trim() !== searchQuery)
      ) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      if ((event.metaKey || event.ctrlKey) && canQuickLookRow(activeRow)) {
        void runQuickLookForRow(activeRow);
        return;
      }
      void activateRow(activeRow);
    }
  }

  function handlePointerMove(event: PointerEvent) {
    if (
      lastPointerX !== null &&
      lastPointerY !== null &&
      event.clientX === lastPointerX &&
      event.clientY === lastPointerY
    ) {
      return;
    }
    lastPointerX = event.clientX;
    lastPointerY = event.clientY;
    ignoreHoverUntilPointerMoves = false;
  }

  function handleOptionHover(flatIndex: number) {
    if (ignoreHoverUntilPointerMoves) {
      return;
    }
    activeIndex = flatIndex;
  }

  function toggleModeFromButton() {
    if (isCommandMode) {
      rawInput = rawInput.slice(1).trimStart();
    } else {
      rawInput = `>${rawInput}`;
    }
    void tick().then(() => {
      inputEl?.focus();
      const len = rawInput.length;
      inputEl?.setSelectionRange(len, len);
    });
  }

  const activeCanQuickLook = $derived(canQuickLookRow(activeRow));
</script>

<!-- Backdrop -->
<div
  class="fixed inset-0 z-50 flex items-start justify-center bg-slate-950/40 px-4 pt-[11vh] backdrop-blur-[1px]"
  role="presentation"
  onpointermove={handlePointerMove}
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      onClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-label="Command Palette"
    tabindex="-1"
    data-command-palette="true"
    data-testid="command-palette-modal"
    data-palette-mode={isQuickCaptureMode ? 'quickCapture' : currentMode}
    onkeydown={handleKeydown}
    class="flex max-h-[72vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl ring-1 ring-slate-900/5"
  >
    <!-- Search / Command / Quick Capture input header -->
    <div class="flex items-center gap-2.5 border-b border-slate-200 px-4 py-3">
      {#if isCommandMode}
        <Terminal class="h-4 w-4 shrink-0 text-emerald-600" />
      {:else if isQuickCaptureMode}
        <Sparkles class="h-4 w-4 shrink-0 text-emerald-600" />
      {:else}
        <Search class="h-4 w-4 shrink-0 text-slate-400" />
      {/if}

      <input
        bind:this={inputEl}
        bind:value={rawInput}
        oninput={(e) => {
          const target = e.currentTarget;
          if (target.value.length === 0 || target.value.startsWith('>')) {
            quickCaptureLocked = false;
          } else if (target.value.startsWith('@')) {
            quickCaptureLocked = true;
          }
          if (!target.value.startsWith('>') && (target.value.startsWith('@') || quickCaptureLocked)) {
            quickCapture.updateInput(target.value, target.selectionStart ?? target.value.length);
          }
        }}
        onclick={(e) => {
          if (isQuickCaptureMode) {
            const target = e.currentTarget;
            quickCapture.updateCursor(target.selectionStart ?? target.value.length);
          }
        }}
        onkeyup={(e) => {
          if (
            isQuickCaptureMode &&
            (e.key === 'ArrowLeft' ||
              e.key === 'ArrowRight' ||
              e.key === 'Home' ||
              e.key === 'End')
          ) {
            const target = e.currentTarget;
            quickCapture.updateCursor(target.selectionStart ?? target.value.length);
          }
        }}
        data-autofocus
        data-testid="command-palette-input"
        type="text"
        role="combobox"
        aria-expanded={isQuickCaptureMode ? quickCapture.suggestions.length > 0 : true}
        aria-autocomplete="list"
        aria-controls={isQuickCaptureMode ? undefined : 'command-palette-listbox'}
        aria-activedescendant={isQuickCaptureMode ? undefined : activeOptionId}
        aria-label={isCommandMode
          ? 'Run a command'
          : isQuickCaptureMode
            ? 'Quick capture observation'
            : 'Search Vault'}
        placeholder={isCommandMode
          ? 'Type a command (e.g. Print Today, Classroom, Settings)…'
          : 'Search Vault, Students, Observations… (> commands · @ log observation)'}
        spellcheck="false"
        autocomplete="off"
        class="min-w-0 flex-1 bg-transparent text-sm text-slate-900 placeholder:text-slate-400 focus:outline-none"
      />

      {#if rawInput.length > 0 && rawInput !== '>'}
        <button
          type="button"
          aria-label="Clear query"
          onclick={() => {
            rawInput = isCommandMode ? '>' : '';
            quickCaptureLocked = false;
            quickCapture.reset();
            inputEl?.focus();
          }}
          class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-600"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      {/if}

      {#if isQuickCaptureMode}
        <span
          data-testid="command-palette-quick-capture-badge"
          class="shrink-0 rounded-md border border-emerald-200 bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-800"
        >
          Quick Capture
        </span>
      {:else}
        <button
          type="button"
          data-testid="command-palette-mode-toggle"
          onclick={toggleModeFromButton}
          class="shrink-0 rounded-md border px-2 py-0.5 text-[11px] font-medium transition {isCommandMode
            ? 'border-emerald-200 bg-emerald-50 text-emerald-800 hover:bg-emerald-100'
            : 'border-slate-200 bg-slate-50 text-slate-600 hover:bg-slate-100'}"
        >
          {isCommandMode ? 'Commands' : 'Search'}
        </button>
      {/if}
    </div>

    <!-- Body: Quick Observation Capture OR Results listbox -->
    {#if isQuickCaptureMode}
      <CommandPaletteQuickCapture
        controller={quickCapture}
        isLoadingClassroom={!classroom.hasLoaded && classroom.isLoading}
        hasActiveClass={Boolean(classroom.activeClass)}
        onOpenClassroom={() => {
          onClose();
          void vaultStore.selectNav({ kind: 'classroom' });
        }}
        onApplySuggestion={applyQuickCaptureSuggestion}
        onApplyResolvedText={applyQuickCaptureResolvedText}
        onSubmit={() => void submitQuickCaptureFromPalette()}
      />
    {:else}
    <div
      bind:this={listEl}
      id="command-palette-listbox"
      role="listbox"
      aria-label={isCommandMode ? 'Commands' : 'Vault search results'}
      class="min-h-0 flex-1 overflow-y-auto px-2 py-2"
    >
      {#if searchError && !isCommandMode}
        <div
          role="alert"
          class="mx-2 my-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700"
        >
          Search failed: {searchError}
        </div>
      {:else if sections.length === 0}
        <div
          data-testid="command-palette-empty"
          class="flex flex-col items-center justify-center px-6 py-10 text-center"
        >
          {#if isCommandMode}
            <p class="text-sm font-medium text-slate-700">No matching commands</p>
            <p class="mt-1 text-xs text-slate-500">
              Try a different keyword or delete <kbd class="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 font-mono text-[10px]">&gt;</kbd> to search your Vault.
            </p>
          {:else if isSearching}
            <p class="text-sm text-slate-500">Searching Vault…</p>
          {:else if searchQuery.length > 0}
            <p class="text-sm font-medium text-slate-700">No matching items in Vault</p>
            <p class="mt-1 text-xs text-slate-500">
              Type <kbd class="rounded border border-slate-200 bg-slate-50 px-1 py-0.5 font-mono text-[10px]">&gt;</kbd> to switch to Command Mode.
            </p>
          {:else}
            <p class="text-sm font-medium text-slate-700">Start typing to search your Vault</p>
            <p class="mt-1 text-xs text-slate-500">
              Find Lessons, Assets, Asset Groups, Themes, Tags, Calendar Events, Todos, Inbox files, or Timetable Weeks.
            </p>
          {/if}
        </div>
      {:else}
        <div class="space-y-2.5">
          {#each sections as section (section.id)}
            <div role="group" aria-labelledby={`cp-sec-${section.id}`}>
              <div
                id={`cp-sec-${section.id}`}
                class="px-2.5 pb-1 pt-0.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400"
              >
                {section.label}
              </div>

              <div class="space-y-0.5">
                {#each section.rows as { row, flatIndex } (row.key)}
                  {@const isSelected = flatIndex === clampedActiveIndex}
                  {@const title = getRowTitle(row)}
                  {@const segments = splitHighlightSegments(title, getRowMatchIndices(row))}
                  {@const subtitle = getRowSubtitle(row, commandContext)}
                  {@const matchHint = getRowMatchHint(row)}
                  {@const isCommandDisabled =
                    row.rowType === 'command' &&
                    getCommandDisabledReason(row.matched.command, commandContext) !== null}
                  <button
                    type="button"
                    id={row.optionId}
                    tabindex="-1"
                    role="option"
                    aria-selected={isSelected}
                    aria-disabled={isCommandDisabled || undefined}
                    data-testid="command-palette-option"
                    data-row-type={row.rowType}
                    data-row-key={row.key}
                    onmouseenter={() => handleOptionHover(flatIndex)}
                    onclick={() => void activateRow(row)}
                    class="flex w-full items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left transition {isCommandDisabled
                      ? 'cursor-not-allowed opacity-55'
                      : ''} {isSelected
                      ? 'bg-emerald-50 text-slate-950 ring-1 ring-emerald-200/80'
                      : 'text-slate-700 hover:bg-slate-50'}"
                  >
                    <div class="flex min-w-0 flex-1 items-center gap-2.5">
                      <!-- Leading entity / command icon -->
                      <span class="flex h-6 w-6 shrink-0 items-center justify-center rounded-md {isSelected ? 'bg-white shadow-2xs' : 'bg-slate-100/80'}">
                        {#if row.rowType === 'command'}
                          <Terminal class="h-3.5 w-3.5 text-emerald-600" />
                        {:else if row.rowType === 'recent'}
                          <Clock class="h-3.5 w-3.5 text-slate-500" />
                        {:else if row.rowType === 'lesson'}
                          <BookOpen class="h-3.5 w-3.5 text-indigo-600" />
                        {:else if row.rowType === 'asset'}
                          {#if row.hit.kind === 'image'}
                            <Image class="h-3.5 w-3.5 {assetKindColor(row.hit.kind)}" />
                          {:else if row.hit.kind === 'audio'}
                            <FileAudio class="h-3.5 w-3.5 {assetKindColor(row.hit.kind)}" />
                          {:else if row.hit.kind === 'office'}
                            <FileSpreadsheet class="h-3.5 w-3.5 {assetKindColor(row.hit.kind)}" />
                          {:else if row.hit.kind === 'pdf' || row.hit.kind === 'text'}
                            <FileText class="h-3.5 w-3.5 {assetKindColor(row.hit.kind)}" />
                          {:else}
                            <File class="h-3.5 w-3.5 {assetKindColor(row.hit.kind)}" />
                          {/if}
                        {:else if row.rowType === 'assetGroup'}
                          <Layers class="h-3.5 w-3.5 text-indigo-600" />
                        {:else if row.rowType === 'theme'}
                          {@const themeColor = getThemeColorOption(row.hit.color)}
                          <Folder class="h-3.5 w-3.5 {themeColor.iconClass}" />
                        {:else if row.rowType === 'tag'}
                          <Tag class="h-3.5 w-3.5 text-slate-500" />
                        {:else if row.rowType === 'timetableWeek'}
                          <CalendarDays class="h-3.5 w-3.5 text-emerald-600" />
                        {:else if row.rowType === 'calendarEvent'}
                          {@const eventColor = getThemeColorOption(row.hit.color)}
                          <Calendar class="h-3.5 w-3.5 {eventColor.iconClass}" />
                        {:else if row.rowType === 'calendarTodo'}
                          {#if row.hit.completedAt}
                            <CheckCircle2 class="h-3.5 w-3.5 text-emerald-600" />
                          {:else}
                            <Circle class="h-3.5 w-3.5 text-amber-600" />
                          {/if}
                        {:else if row.rowType === 'inboxItem'}
                          <Inbox class="h-3.5 w-3.5 text-emerald-600" />
                        {:else if row.rowType === 'student'}
                          {@const studentColor = getClassroomColorOption(row.hit.avatarColor)}
                          <User class="h-3.5 w-3.5 {studentColor.avatarTextClass}" />
                        {:else if row.rowType === 'observation'}
                          {#if row.hit.isQuote}
                            <Quote class="h-3.5 w-3.5 text-violet-600" />
                          {:else}
                            <ClipboardList class="h-3.5 w-3.5 text-emerald-600" />
                          {/if}
                        {/if}
                      </span>

                      <div class="min-w-0 flex-1">
                        <div class="flex min-w-0 items-center gap-2">
                          <span
                            class="truncate text-sm font-medium {row.rowType === 'calendarTodo' && row.hit.completedAt
                              ? 'text-slate-400 line-through'
                              : 'text-slate-900'}"
                          >
                            {#each segments as seg}
                              {#if seg.matched}
                                <mark
                                  data-testid="palette-highlight"
                                  class="rounded-xs bg-emerald-100 px-0 font-semibold text-emerald-950"
                                >{seg.text}</mark>
                              {:else}
                                {seg.text}
                              {/if}
                            {/each}
                          </span>

                          {#if matchHint}
                            <span
                              data-testid="palette-match-hint"
                              class="shrink-0 truncate max-w-[14rem] rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-600"
                            >
                              {matchHint}
                            </span>
                          {/if}
                        </div>

                        {#if subtitle}
                          <div class="truncate text-xs text-slate-500">
                            {subtitle}
                          </div>
                        {/if}
                      </div>
                    </div>

                    <!-- Right-aligned badges / keycaps -->
                    <div class="flex shrink-0 items-center gap-1.5">
                      {#if row.rowType === 'command'}
                        {#each formatCommandBadges(row.matched.command, commandContext) as badge}
                          <span class="inline-flex items-center gap-0.5">
                            {#each badge.keys as keycap}
                              <kbd
                                data-testid="palette-keycap"
                                class="inline-flex min-w-[20px] items-center justify-center rounded border px-1.5 py-0.5 font-sans text-[11px] font-medium leading-none {badge.subtle
                                  ? 'border-slate-200/80 bg-slate-50 text-slate-500'
                                  : 'border-slate-200 bg-white text-slate-700 shadow-2xs'}"
                              >
                                {keycap}
                              </kbd>
                            {/each}
                          </span>
                        {/each}
                      {:else if row.rowType === 'asset'}
                        <span
                          class="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-slate-500"
                        >
                          {row.hit.kind}
                        </span>
                      {:else if row.rowType === 'recent'}
                        <span class="text-[11px] text-slate-400">
                          {formatRecentKindBadge(row.item.kind)}
                        </span>
                      {/if}
                    </div>
                  </button>
                {/each}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
    {/if}

    <!-- Compact footer legend -->
    <div
      class="flex items-center justify-between gap-3 border-t border-slate-100 bg-slate-50/80 px-4 py-2 text-[11px] text-slate-500"
    >
      <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
        {#if isQuickCaptureMode}
          <span><kbd class="font-mono text-slate-600">@</kbd> student · <kbd class="font-mono text-slate-600">#</kbd> domain</span>
          <span><kbd class="font-mono text-slate-600">Tab</kbd> autocomplete</span>
          <span><kbd class="font-mono text-slate-600">↵</kbd> log without leaving</span>
        {:else if isCommandMode}
          <span><kbd class="font-mono text-slate-600">⌫</kbd> search Vault</span>
          <span><kbd class="font-mono text-slate-600">⌃J/⌃K</kbd> move</span>
          <span><kbd class="font-mono text-slate-600">↵</kbd> run</span>
        {:else}
          <span><kbd class="font-mono text-slate-600">&gt;</kbd> commands</span>
          <span><kbd class="font-mono text-slate-600">@</kbd> log observation</span>
          <span><kbd class="font-mono text-slate-600">⌃J/⌃K</kbd> move</span>
          <span><kbd class="font-mono text-slate-600">↵</kbd> open</span>
          {#if activeCanQuickLook}
            <span class="font-medium text-emerald-700">
              <kbd class="font-mono">⌘↵</kbd> Quick Look
            </span>
          {:else}
            <span><kbd class="font-mono text-slate-600">⌘↵</kbd> Quick Look</span>
          {/if}
        {/if}
      </div>
      <span class="shrink-0"><kbd class="font-mono text-slate-600">Esc</kbd> close</span>
    </div>
  </div>
</div>
