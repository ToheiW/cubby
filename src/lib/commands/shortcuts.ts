import {
  COMMAND_REGISTRY,
  type CommandContext,
  type CommandDefinition,
  type KeyBindingSpec,
} from './registry';

export type PaletteMode = 'search' | 'command';
export type PendingChord = 'g' | null;

export const CHORD_TIMEOUT_MS = 800;

const INSPECTOR_DRAWER_TESTIDS = new Set([
  'asset-inspector-drawer',
  'asset-group-inspector-drawer',
  'student-inspector-drawer',
  'student-peek-drawer',
]);

export function isTextInputElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  const tag = target.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') {
    return true;
  }
  if (target.isContentEditable) {
    return true;
  }
  return Boolean(target.closest('[contenteditable="true"], .ProseMirror'));
}

/**
 * Returns true when a blocking modal or alertdialog is open (e.g. SettingsModal,
 * PrintBatchModal, ThemeModal, NewTextAssetModal, ScheduleTemplateModal, Delete*Dialog).
 * Inspector drawers (`AssetInspectorDrawer`, `AssetGroupInspectorDrawer`) and the
 * Command Palette itself are intentionally NOT blocking so `⌘K` / `⌘⇧P` stay usable.
 */
export function hasBlockingModalOpen(root: Document | null = typeof document !== 'undefined' ? document : null): boolean {
  if (!root) {
    return false;
  }
  if (root.querySelector('[role="alertdialog"]') !== null) {
    return true;
  }
  const dialogs = root.querySelectorAll<HTMLElement>('[role="dialog"][aria-modal="true"]');
  for (const dialog of dialogs) {
    if (dialog.dataset.commandPalette === 'true') {
      continue;
    }
    const testId = dialog.dataset.testid ?? '';
    if (INSPECTOR_DRAWER_TESTIDS.has(testId)) {
      continue;
    }
    return true;
  }
  return false;
}

export function matchesKeyBinding(
  event: KeyboardEvent,
  spec: KeyBindingSpec,
  options: { allowCtrlAsMod?: boolean } = {}
): boolean {
  const allowCtrl = options.allowCtrlAsMod ?? true;
  const hasMod = allowCtrl ? event.metaKey || event.ctrlKey : event.metaKey;
  if (Boolean(spec.mod) !== hasMod) {
    return false;
  }
  if (!allowCtrl && spec.mod && event.ctrlKey) {
    return false;
  }
  if (Boolean(spec.shift) !== event.shiftKey) {
    return false;
  }
  if (Boolean(spec.alt) !== event.altKey) {
    return false;
  }
  return event.key.toLowerCase() === spec.key.toLowerCase();
}

export interface GlobalShortcutControllerOptions {
  getContext: () => CommandContext;
  isPaletteOpen: () => boolean;
  getPaletteMode: () => PaletteMode;
  onOpenPalette: (mode: PaletteMode) => void;
  onClosePalette: () => void;
  onPendingChordChange?: (chord: PendingChord) => void;
  hasBlockingModal?: () => boolean;
  registry?: readonly CommandDefinition[];
  chordTimeoutMs?: number;
}

export interface GlobalShortcutController {
  handleKeydown(event: KeyboardEvent): boolean;
  cancelChord(): void;
  getPendingChord(): PendingChord;
  destroy(): void;
}

/**
 * Global keyboard and Vim `g`-chord router driven directly by `COMMAND_REGISTRY`.
 */
export function createGlobalShortcutController(
  options: GlobalShortcutControllerOptions
): GlobalShortcutController {
  const registry = options.registry ?? COMMAND_REGISTRY;
  const chordTimeoutMs = options.chordTimeoutMs ?? CHORD_TIMEOUT_MS;
  const checkBlockingModal = options.hasBlockingModal ?? (() => hasBlockingModalOpen());

  let pendingChord: PendingChord = null;
  let chordTimer: ReturnType<typeof setTimeout> | null = null;

  function setPendingChord(next: PendingChord): void {
    if (chordTimer !== null) {
      clearTimeout(chordTimer);
      chordTimer = null;
    }
    if (pendingChord !== next) {
      pendingChord = next;
      options.onPendingChordChange?.(next);
    }
    if (next !== null) {
      chordTimer = setTimeout(() => {
        chordTimer = null;
        if (pendingChord !== null) {
          pendingChord = null;
          options.onPendingChordChange?.(null);
        }
      }, chordTimeoutMs);
    }
  }

  function cancelChord(): void {
    setPendingChord(null);
  }

  function blurActiveEditorIfNeeded(): void {
    if (typeof document === 'undefined') {
      return;
    }
    const active = document.activeElement;
    if (active instanceof HTMLElement && isTextInputElement(active)) {
      active.blur();
    }
  }

  function executeCommand(command: CommandDefinition, ctx: CommandContext): void {
    blurActiveEditorIfNeeded();
    void command.execute(ctx);
  }

  function handleKeydown(event: KeyboardEvent): boolean {
    if (event.defaultPrevented || event.isComposing) {
      return false;
    }

    // Never fire any global shortcuts when a blocking modal/dialog is open.
    if (checkBlockingModal()) {
      cancelChord();
      return false;
    }

    const keyLower = event.key.toLowerCase();
    const inTextInput = isTextInputElement(event.target);
    // Inside text inputs / NotesEditor, never treat bare Ctrl as Cmd so macOS Cocoa
    // readline bindings (⌃N, ⌃P, ⌃K, ⌃A, ⌃E, ⌃B, ⌃F) stay intact.
    const hasMod = inTextInput ? event.metaKey && !event.ctrlKey : event.metaKey || event.ctrlKey;
    const paletteOpen = options.isPaletteOpen();

    // 1. Palette summon/toggle shortcuts: ⌘K (Search) and ⌘⇧P (Command mode)
    //    Allowed from inspector drawers and NotesEditor/text inputs!
    //    Do NOT manually blur before opening so focusTrap captures the active element
    //    and restores focus cleanly on Escape (focusTrap's autofocus naturally blurs/flushes).
    if (hasMod && !event.altKey && !event.shiftKey && keyLower === 'k') {
      event.preventDefault();
      cancelChord();
      if (paletteOpen && options.getPaletteMode() === 'search') {
        options.onClosePalette();
      } else {
        options.onOpenPalette('search');
      }
      return true;
    }

    if (hasMod && !event.altKey && event.shiftKey && keyLower === 'p') {
      event.preventDefault();
      cancelChord();
      if (paletteOpen && options.getPaletteMode() === 'command') {
        options.onClosePalette();
      } else {
        options.onOpenPalette('command');
      }
      return true;
    }

    // While palette is open, palette handles all remaining keys itself.
    if (paletteOpen) {
      cancelChord();
      return false;
    }

    // 2. Pending Vim `g`-chord resolution
    if (pendingChord === 'g') {
      if (event.key === 'Escape') {
        event.preventDefault();
        cancelChord();
        return true;
      }

      if (!hasMod && !event.ctrlKey && !event.altKey && !event.shiftKey && !inTextInput) {
        const ctx = options.getContext();
        const match = registry.find(
          (cmd) =>
            cmd.chord &&
            cmd.chord.prefix === 'g' &&
            cmd.chord.key === keyLower &&
            (cmd.isVisible ? cmd.isVisible(ctx) : true) &&
            (cmd.isEnabled ? cmd.isEnabled(ctx) : true)
        );
        cancelChord();
        if (match) {
          event.preventDefault();
          executeCommand(match, ctx);
          return true;
        }
        return false;
      }

      // Unrelated modifier press cancels the chord and falls through to normal handling.
      cancelChord();
    }

    // 3. Single-key Vim palette triggers & `g`-chord arming (suppressed inside text inputs and open popovers/menus)
    const hasOpenPopoverOrMenu =
      typeof document !== 'undefined' &&
      document.querySelector('[role="dialog"], [role="alertdialog"], [role="menu"]') !== null;

    if (!inTextInput && !hasOpenPopoverOrMenu && !event.metaKey && !event.ctrlKey && !event.altKey) {
      if (event.key === '/' && !event.shiftKey) {
        event.preventDefault();
        options.onOpenPalette('search');
        return true;
      }
      if (event.key === ':') {
        event.preventDefault();
        options.onOpenPalette('command');
        return true;
      }
      if (event.key === 'g' && !event.shiftKey) {
        event.preventDefault();
        setPendingChord('g');
        return true;
      }
    }

    // 4. Modifier shortcuts registered in COMMAND_REGISTRY (⌘1-⌘5, ⌘N, ⌘⇧N, ⌘⇧I, ⌘⇧T, ⌘P, ⌘⇧B, ⌘,)
    if (hasMod) {
      const ctx = options.getContext();
      for (const cmd of registry) {
        if (!cmd.shortcut) {
          continue;
        }
        if (!matchesKeyBinding(event, cmd.shortcut, { allowCtrlAsMod: !inTextInput })) {
          continue;
        }
        if (cmd.isVisible && !cmd.isVisible(ctx)) {
          continue;
        }
        if (cmd.isEnabled && !cmd.isEnabled(ctx)) {
          continue;
        }
        event.preventDefault();
        executeCommand(cmd, ctx);
        return true;
      }
    }

    return false;
  }

  return {
    handleKeydown,
    cancelChord,
    getPendingChord: () => pendingChord,
    destroy: () => {
      cancelChord();
    },
  };
}
