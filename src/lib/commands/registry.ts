import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { ShellModals } from '$lib/context/shellModals';
import type { VaultStore } from '$lib/store/vaultStore.svelte';
import {
  getCurrentWeekStartDate,
  getTodayIsoDate,
  shiftWeekStartDate,
} from '$lib/utils/timetableDate';

export type CommandCategory = 'context' | 'navigate' | 'create' | 'prep' | 'settings';

export const COMMAND_CATEGORY_ORDER: readonly CommandCategory[] = [
  'context',
  'navigate',
  'create',
  'prep',
  'settings',
];

export const COMMAND_CATEGORY_LABELS: Record<CommandCategory, string> = {
  context: 'Context',
  navigate: 'Navigate',
  create: 'Create & Import',
  prep: 'Weekly Prep & Printing',
  settings: 'Settings & Vault',
};

export interface KeyBindingSpec {
  /** Normalized lowercase key (e.g. 'k', 'p', '1', ',', 'n', 'i', 't', 'b'). */
  key: string;
  /** Matches Cmd on macOS (metaKey) or Ctrl on non-macOS (ctrlKey). */
  mod?: boolean;
  shift?: boolean;
  alt?: boolean;
  /** Human-readable macOS keycap sequence rendered in Command Mode. */
  display: readonly string[];
}

export interface ChordBindingSpec {
  prefix: 'g';
  /** Second lowercase key pressed within chord window. */
  key: string;
  /** Human-readable Vim chord keycap sequence rendered in Command Mode. */
  display: readonly string[];
}

export interface CommandContext {
  vaultStore: VaultStore;
  shellModals: ShellModals;
  shell: DesktopShellAdapter;
  openPalette?: (mode: 'search' | 'command') => void;
  closePalette?: () => void;
}

export interface CommandDefinition {
  id: string;
  title: string;
  category: CommandCategory;
  aliases: readonly string[];
  subtitle?: (ctx: CommandContext) => string | null;
  /** Live global keyboard shortcut handled by `shortcuts.ts`. */
  shortcut?: KeyBindingSpec;
  /** Live global Vim `g`-chord handled by `shortcuts.ts`. */
  chord?: ChordBindingSpec;
  /**
   * Display-only keycap badge for workspace-local shortcuts already handled
   * by workspace components (surfaced in `>` mode for discoverability).
   */
  hintShortcutDisplay?: readonly string[];
  /** Optional display-only secondary Vim hint (e.g. `h` / `l`). */
  hintVimDisplay?: readonly string[];
  isVisible?: (ctx: CommandContext) => boolean;
  isEnabled?: (ctx: CommandContext) => boolean;
  disabledReason?: (ctx: CommandContext) => string | null;
  isContextBoosted?: (ctx: CommandContext) => boolean;
  execute: (ctx: CommandContext) => void | Promise<void>;
}

function getTodayIsoWeekday(now: Date = new Date()): number {
  const jsDay = now.getDay();
  return jsDay === 0 ? 7 : jsDay;
}

function isPrintableAssetKind(kind: string): boolean {
  return kind === 'pdf' || kind === 'image' || kind === 'office';
}

function isLibraryView(ctx: CommandContext): boolean {
  const { vaultStore } = ctx;
  return (
    !vaultStore.lessonEditor.activeLesson &&
    (vaultStore.navSelection.kind === 'all' ||
      vaultStore.navSelection.kind === 'unassigned' ||
      vaultStore.navSelection.kind === 'theme')
  );
}

function isTimetableView(ctx: CommandContext): boolean {
  return !ctx.vaultStore.lessonEditor.activeLesson && ctx.vaultStore.navSelection.kind === 'timetable';
}

function isCalendarView(ctx: CommandContext): boolean {
  return !ctx.vaultStore.lessonEditor.activeLesson && ctx.vaultStore.navSelection.kind === 'calendar';
}

function isClassroomView(ctx: CommandContext): boolean {
  return !ctx.vaultStore.lessonEditor.activeLesson && ctx.vaultStore.navSelection.kind === 'classroom';
}

function buildNewTextAssetContext(ctx: CommandContext) {
  const { vaultStore } = ctx;
  const activeLesson = vaultStore.lessonEditor.activeLesson;
  const activeGroup = vaultStore.inspector.group;

  if (activeLesson) {
    return {
      themeIds: [...activeLesson.themeIds],
      tagNames: activeLesson.tags.map((t) => t.name),
      lessonId: activeLesson.id,
      lessonTitle: activeLesson.title,
      groupId: null,
      groupTitle: null,
    };
  }

  if (activeGroup) {
    return {
      themeIds: [...activeGroup.themeIds],
      tagNames: activeGroup.tags.map((t) => t.name),
      lessonId: null,
      lessonTitle: null,
      groupId: activeGroup.id,
      groupTitle: activeGroup.title,
    };
  }

  const activeThemeId =
    vaultStore.navSelection.kind === 'theme' ? vaultStore.navSelection.themeId : null;
  const activeTagNames = vaultStore.activeTag ? [vaultStore.activeTag.name] : [];

  return {
    themeIds: activeThemeId ? [activeThemeId] : [],
    tagNames: activeTagNames,
    lessonId: null,
    lessonTitle: null,
    groupId: null,
    groupTitle: null,
  };
}

/**
 * Single source of truth for all Command Mode (`>`) actions and global / Vim shortcuts.
 * Every command is strictly non-destructive (no delete or trash actions).
 */
export const COMMAND_REGISTRY: readonly CommandDefinition[] = [
  // ── Context-Aware Commands (only visible when applicable, boosted to top) ──
  {
    id: 'context.print-asset',
    title: 'Print Inspected Asset',
    category: 'context',
    aliases: ['printer', 'cups', 'batch print', 'copies'],
    subtitle: (ctx) => ctx.vaultStore.inspector.asset?.title ?? null,
    shortcut: { key: 'p', mod: true, display: ['⌘', 'P'] },
    isVisible: (ctx) => {
      const asset = ctx.vaultStore.inspector.asset;
      return Boolean(asset && isPrintableAssetKind(asset.kind) && !asset.isMissing);
    },
    isContextBoosted: () => true,
    execute: (ctx) => {
      const asset = ctx.vaultStore.inspector.asset;
      if (asset) {
        ctx.shellModals.openPrintBatch({ kind: 'asset', assetId: asset.id });
      }
    },
  },
  {
    id: 'context.quicklook-asset',
    title: 'Quick Look Inspected Asset',
    category: 'context',
    aliases: ['preview', 'inspect', 'open preview'],
    subtitle: (ctx) => ctx.vaultStore.inspector.asset?.title ?? null,
    hintShortcutDisplay: ['Space'],
    isVisible: (ctx) => {
      const asset = ctx.vaultStore.inspector.asset;
      return Boolean(asset && asset.relativePath && !asset.isMissing);
    },
    isContextBoosted: () => true,
    execute: async (ctx) => {
      const asset = ctx.vaultStore.inspector.asset;
      if (asset) {
        await ctx.vaultStore.openAssetQuickLook(asset.id, 'open');
      }
    },
  },
  {
    id: 'context.reveal-asset',
    title: 'Reveal Inspected Asset in Finder',
    category: 'context',
    aliases: ['show in finder', 'folder', 'disk'],
    subtitle: (ctx) => ctx.vaultStore.inspector.asset?.filename ?? null,
    isVisible: (ctx) => {
      const asset = ctx.vaultStore.inspector.asset;
      return Boolean(asset && asset.relativePath && !asset.isMissing);
    },
    isContextBoosted: () => true,
    execute: async (ctx) => {
      const asset = ctx.vaultStore.inspector.asset;
      if (asset) {
        await ctx.vaultStore.revealAssetInFinder(asset.id);
      }
    },
  },
  {
    id: 'context.print-asset-group',
    title: 'Print Inspected Asset Group',
    category: 'context',
    aliases: ['printer', 'batch print', 'group'],
    subtitle: (ctx) => ctx.vaultStore.inspector.group?.title ?? null,
    shortcut: { key: 'p', mod: true, display: ['⌘', 'P'] },
    isVisible: (ctx) => Boolean(ctx.vaultStore.inspector.group && !ctx.vaultStore.inspector.asset),
    isContextBoosted: () => true,
    execute: (ctx) => {
      const group = ctx.vaultStore.inspector.group;
      if (group) {
        ctx.shellModals.openPrintBatch({ kind: 'assetGroup', groupId: group.id });
      }
    },
  },
  {
    id: 'context.print-lesson',
    title: 'Print Active Lesson',
    category: 'context',
    aliases: ['printer', 'batch print', 'lesson'],
    subtitle: (ctx) => ctx.vaultStore.lessonEditor.activeLesson?.title ?? null,
    shortcut: { key: 'p', mod: true, display: ['⌘', 'P'] },
    isVisible: (ctx) => Boolean(ctx.vaultStore.lessonEditor.activeLesson && !ctx.vaultStore.inspector.asset && !ctx.vaultStore.inspector.group),
    isContextBoosted: () => true,
    execute: (ctx) => {
      const lesson = ctx.vaultStore.lessonEditor.activeLesson;
      if (lesson) {
        ctx.shellModals.openPrintBatch({ kind: 'lesson', lessonId: lesson.id });
      }
    },
  },
  {
    id: 'context.toggle-lesson-bundle',
    title: 'Add or Remove Active Lesson in Bundle',
    category: 'context',
    aliases: ['bundle', 'queue', 'export', 'zip'],
    subtitle: (ctx) => {
      const lesson = ctx.vaultStore.lessonEditor.activeLesson;
      if (!lesson) return null;
      const inBundle = ctx.vaultStore.bundle.items.some((item) => item.id === lesson.id);
      return inBundle ? `Remove “${lesson.title}” from Bundle` : `Add “${lesson.title}” to Bundle`;
    },
    isVisible: (ctx) => Boolean(ctx.vaultStore.lessonEditor.activeLesson),
    isContextBoosted: () => true,
    execute: async (ctx) => {
      const lesson = ctx.vaultStore.lessonEditor.activeLesson;
      if (!lesson) return;
      await ctx.vaultStore.bundle.toggleLesson({
        id: lesson.id,
        title: lesson.title,
        aimsMarkdown: lesson.aimsMarkdown,
        coverAssetId: lesson.coverAssetId,
        coverAsset: lesson.coverAsset,
        themeIds: [...lesson.themeIds],
        tags: lesson.tags,
        reflectionCount: lesson.reflectionCount,
        createdAt: lesson.createdAt,
        updatedAt: lesson.updatedAt,
      });
    },
  },
  {
    id: 'context.back-to-library',
    title: 'Back to Library',
    category: 'context',
    aliases: ['close lesson', 'return', 'exit lesson'],
    isVisible: (ctx) => Boolean(ctx.vaultStore.lessonEditor.activeLesson),
    isContextBoosted: () => true,
    execute: (ctx) => {
      ctx.vaultStore.lessonEditor.close();
    },
  },
  {
    id: 'context.print-timetable-day',
    title: 'Print Focused Timetable Day',
    category: 'context',
    aliases: ['printer', 'batch print', 'print day', 'timetable day'],
    subtitle: (ctx) => ctx.vaultStore.timetable.selectedDateLabel,
    shortcut: { key: 'p', mod: true, display: ['⌘', 'P'] },
    isVisible: (ctx) =>
      isTimetableView(ctx) &&
      ctx.vaultStore.timetable.viewMode === 'day' &&
      Boolean(ctx.vaultStore.timetable.week) &&
      !ctx.vaultStore.inspector.asset &&
      !ctx.vaultStore.inspector.group,
    isEnabled: (ctx) => {
      const day = ctx.vaultStore.timetable.selectedDay;
      return Boolean(day && !day.isDayOff);
    },
    disabledReason: (ctx) => {
      const day = ctx.vaultStore.timetable.selectedDay;
      if (!day) {
        return 'No teaching Slots on this day';
      }
      if (day.isDayOff) {
        return 'Focused day is marked as Day Off';
      }
      return null;
    },
    isContextBoosted: () => true,
    execute: (ctx) => {
      const tt = ctx.vaultStore.timetable;
      if (!tt.selectedDay || tt.selectedDay.isDayOff) {
        return;
      }
      ctx.shellModals.openPrintBatch({
        kind: 'timetableDay',
        weekStartDate: tt.displayedWeekStart,
        weekday: tt.selectedDay.weekday,
      });
    },
  },
  {
    id: 'context.toggle-timetable-library',
    title: 'Toggle Timetable Library Drawer',
    category: 'context',
    aliases: ['drawer', 'schedule items', 'picker', 'timetable'],
    hintShortcutDisplay: ['⌘', 'L'],
    isVisible: (ctx) => isTimetableView(ctx) && Boolean(ctx.vaultStore.timetable.week),
    isContextBoosted: () => true,
    execute: (ctx) => {
      ctx.vaultStore.timetable.toggleLibraryDrawer();
    },
  },
  {
    id: 'context.copy-previous-week',
    title: 'Copy Previous Timetable Week',
    category: 'context',
    aliases: ['duplicate week', 'clone week', 'repeat last week'],
    isVisible: (ctx) => isTimetableView(ctx) && Boolean(ctx.vaultStore.timetable.week),
    isContextBoosted: () => true,
    execute: async (ctx) => {
      await ctx.vaultStore.timetable.copyFromPreviousWeek();
    },
  },

  // ── Navigate ──
  {
    id: 'nav.inbox',
    title: 'Go to Inbox',
    category: 'navigate',
    aliases: ['triage', 'incoming', 'dropped files'],
    subtitle: (ctx) => {
      const count = ctx.vaultStore.activeVault?.inboxCount ?? 0;
      return count > 0 ? `${count} awaiting triage` : null;
    },
    shortcut: { key: '1', mod: true, display: ['⌘', '1'] },
    chord: { prefix: 'g', key: 'i', display: ['g', 'i'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.selectNav({ kind: 'inbox' });
    },
  },
  {
    id: 'nav.timetable',
    title: 'Go to Timetable',
    category: 'navigate',
    aliases: ['weekly', 'schedule', 'slots', 'plan week'],
    shortcut: { key: '2', mod: true, display: ['⌘', '2'] },
    chord: { prefix: 'g', key: 't', display: ['g', 't'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.selectNav({ kind: 'timetable' });
    },
  },
  {
    id: 'nav.timetable-day-view',
    title: 'Timetable: Day View',
    category: 'navigate',
    aliases: ['day view', 'today view', 'daily timetable', 'single day'],
    hintShortcutDisplay: ['D'],
    isContextBoosted: (ctx) => isTimetableView(ctx),
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.timetable.setViewMode('day');
      if (!isTimetableView(ctx)) {
        await ctx.vaultStore.selectNav({ kind: 'timetable' });
      }
    },
  },
  {
    id: 'nav.timetable-week-view',
    title: 'Timetable: Week View',
    category: 'navigate',
    aliases: ['week view', 'weekly grid', 'timetable grid', 'full week'],
    hintShortcutDisplay: ['W'],
    isContextBoosted: (ctx) => isTimetableView(ctx),
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.timetable.setViewMode('week');
      if (!isTimetableView(ctx)) {
        await ctx.vaultStore.selectNav({ kind: 'timetable' });
      }
    },
  },
  {
    id: 'nav.timetable-this-week',
    title: 'Go to Timetable: This Week',
    category: 'navigate',
    aliases: ['today', 'current week', 'timetable today'],
    hintShortcutDisplay: ['T'],
    isContextBoosted: (ctx) => isTimetableView(ctx),
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      if (!isTimetableView(ctx)) {
        await ctx.vaultStore.selectNav({ kind: 'timetable' });
      }
      await ctx.vaultStore.timetable.goToToday();
    },
  },
  {
    id: 'nav.timetable-next-week',
    title: 'Go to Timetable: Next Week',
    category: 'navigate',
    aliases: ['forward week', 'upcoming week'],
    hintShortcutDisplay: [']'],
    hintVimDisplay: ['l'],
    isContextBoosted: (ctx) => isTimetableView(ctx),
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      if (!isTimetableView(ctx)) {
        const nextWeek = shiftWeekStartDate(getCurrentWeekStartDate(), 1);
        await ctx.vaultStore.openTimetableForDate(nextWeek);
      } else {
        await ctx.vaultStore.timetable.goToNextWeek();
      }
    },
  },
  {
    id: 'nav.timetable-prev-week',
    title: 'Go to Timetable: Previous Week',
    category: 'navigate',
    aliases: ['last week', 'back week'],
    hintShortcutDisplay: ['['],
    hintVimDisplay: ['h'],
    isContextBoosted: (ctx) => isTimetableView(ctx),
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      if (!isTimetableView(ctx)) {
        const prevWeek = shiftWeekStartDate(getCurrentWeekStartDate(), -1);
        await ctx.vaultStore.openTimetableForDate(prevWeek);
      } else {
        await ctx.vaultStore.timetable.goToPreviousWeek();
      }
    },
  },
  {
    id: 'nav.calendar',
    title: 'Go to Calendar (Month)',
    category: 'navigate',
    aliases: ['events', 'todos', 'month view', 'school calendar'],
    subtitle: (ctx) => {
      const urgent = ctx.vaultStore.calendar.urgentTodoCount;
      return urgent > 0 ? `${urgent} urgent Todo${urgent === 1 ? '' : 's'}` : null;
    },
    shortcut: { key: '3', mod: true, display: ['⌘', '3'] },
    chord: { prefix: 'g', key: 'c', display: ['g', 'c'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.calendar.setViewMode('month');
      await ctx.vaultStore.selectNav({ kind: 'calendar' });
    },
  },
  {
    id: 'nav.calendar-upcoming',
    title: 'Go to Calendar (Upcoming)',
    category: 'navigate',
    aliases: ['upcoming events', 'agenda', 'schedule list'],
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.calendar.setViewMode('upcoming');
      await ctx.vaultStore.selectNav({ kind: 'calendar' });
    },
  },
  {
    id: 'nav.calendar-today',
    title: 'Calendar: Jump to Current Month',
    category: 'navigate',
    aliases: ['this month', 'calendar today'],
    hintShortcutDisplay: ['T'],
    isVisible: (ctx) => isCalendarView(ctx),
    isContextBoosted: (ctx) => isCalendarView(ctx),
    execute: (ctx) => {
      ctx.vaultStore.calendar.goToToday();
    },
  },
  {
    id: 'nav.calendar-prev-month',
    title: 'Calendar: Previous Month',
    category: 'navigate',
    aliases: ['last month', 'back month', 'calendar previous'],
    hintShortcutDisplay: ['['],
    hintVimDisplay: ['h'],
    isVisible: (ctx) => isCalendarView(ctx),
    isContextBoosted: (ctx) => isCalendarView(ctx),
    execute: (ctx) => {
      ctx.vaultStore.calendar.goToPreviousMonth();
    },
  },
  {
    id: 'nav.calendar-next-month',
    title: 'Calendar: Next Month',
    category: 'navigate',
    aliases: ['forward month', 'following month', 'calendar next'],
    hintShortcutDisplay: [']'],
    hintVimDisplay: ['l'],
    isVisible: (ctx) => isCalendarView(ctx),
    isContextBoosted: (ctx) => isCalendarView(ctx),
    execute: (ctx) => {
      ctx.vaultStore.calendar.goToNextMonth();
    },
  },
  {
    id: 'nav.all',
    title: 'Go to All Assets & Lessons',
    category: 'navigate',
    aliases: ['library', 'home', 'everything', 'all items'],
    shortcut: { key: '4', mod: true, display: ['⌘', '4'] },
    chord: { prefix: 'g', key: 'a', display: ['g', 'a'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.selectNav({ kind: 'all' });
    },
  },
  {
    id: 'nav.all-lessons',
    title: 'Go to All Lessons',
    category: 'navigate',
    aliases: ['lessons tab', 'teaching plans'],
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.selectNav({ kind: 'all' });
      await ctx.vaultStore.setActiveTab('lessons');
    },
  },
  {
    id: 'nav.all-assets',
    title: 'Go to All Assets',
    category: 'navigate',
    aliases: ['assets tab', 'files', 'materials'],
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.selectNav({ kind: 'all' });
      await ctx.vaultStore.setActiveTab('assets');
    },
  },
  {
    id: 'nav.no-theme',
    title: 'Go to No Theme',
    category: 'navigate',
    aliases: ['unthemed', 'unassigned', 'without theme'],
    shortcut: { key: '5', mod: true, display: ['⌘', '5'] },
    chord: { prefix: 'g', key: 'n', display: ['g', 'n'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.selectNav({ kind: 'unassigned' });
    },
  },
  {
    id: 'nav.classroom-daily-log',
    title: 'Go to Classroom: Daily Log',
    category: 'navigate',
    aliases: ['classroom', 'daily log', 'observations', 'fieldnotes', 'coverage radar', 'radar'],
    subtitle: (ctx) => {
      const count = ctx.vaultStore.classroom.sidebarUnsortedNotesCount;
      return count > 0 ? `${count} Unsorted Note${count === 1 ? '' : 's'}` : null;
    },
    chord: { prefix: 'g', key: 'l', display: ['g', 'l'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.classroom.setActiveTab('dailyLog');
      await ctx.vaultStore.selectNav({ kind: 'classroom' });
    },
  },
  {
    id: 'nav.classroom-photo-activities',
    title: 'Go to Classroom: Photo Activities',
    category: 'navigate',
    aliases: ['classroom', 'photo activities', 'photos', 'unassigned', 'parent album', 'semesters'],
    subtitle: (ctx) => {
      const unassigned = ctx.vaultStore.classroom.photos.unassignedCount;
      return unassigned > 0 ? `${unassigned} Unassigned photo${unassigned === 1 ? '' : 's'}` : null;
    },
    chord: { prefix: 'g', key: 'p', display: ['g', 'p'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.classroom.setActiveTab('photoActivities');
      await ctx.vaultStore.selectNav({ kind: 'classroom' });
    },
  },
  {
    id: 'nav.classroom-students',
    title: 'Go to Classroom: Students',
    category: 'navigate',
    aliases: ['classroom', 'roster', 'students', 'class list'],
    chord: { prefix: 'g', key: 's', display: ['g', 's'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.classroom.setActiveTab('students');
      await ctx.vaultStore.selectNav({ kind: 'classroom' });
    },
  },
  {
    id: 'nav.classroom-reports',
    title: 'Go to Classroom: Reports',
    category: 'navigate',
    aliases: ['classroom', 'monthly reports', 'report studio', 'narratives', 'semester photo'],
    chord: { prefix: 'g', key: 'r', display: ['g', 'r'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.classroom.setActiveTab('reports');
      await ctx.vaultStore.selectNav({ kind: 'classroom' });
    },
  },
  {
    id: 'nav.classroom-semester-photo-reports',
    title: 'Go to Classroom: Semester Photo Reports',
    category: 'navigate',
    aliases: ['classroom', 'semester photo', 'photo reports', 'export reports'],
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.classroom.setReportsSubTab('semesterPhoto');
      ctx.vaultStore.classroom.setActiveTab('reports');
      await ctx.vaultStore.selectNav({ kind: 'classroom' });
    },
  },
  {
    id: 'nav.open-inbox-finder',
    title: 'Open Inbox Folder in Finder',
    category: 'navigate',
    aliases: ['reveal inbox', 'disk folder'],
    execute: async (ctx) => {
      await ctx.vaultStore.inbox.openFolderInFinder();
    },
  },

  // ── Create & Import ──
  {
    id: 'create.observation',
    title: 'Quick Capture Observation',
    category: 'create',
    aliases: [
      'log observation',
      'quick capture',
      'field note',
      'classroom note',
      'quote',
      'milestone',
      'unsorted note',
    ],
    shortcut: { key: 'j', mod: true, display: ['⌘', 'J'] },
    execute: (ctx) => {
      ctx.shellModals.openQuickCapture({ initialMode: 'observation' });
    },
  },
  {
    id: 'create.lesson',
    title: 'New Lesson',
    category: 'create',
    aliases: ['add lesson', 'create lesson', 'plan'],
    shortcut: { key: 'n', mod: true, display: ['⌘', 'N'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.lessonEditor.create();
    },
  },
  {
    id: 'create.text-asset',
    title: 'New Text Asset',
    category: 'create',
    aliases: ['note', 'activity idea', 'create text asset', 'add note'],
    shortcut: { key: 'n', mod: true, shift: true, display: ['⌘', '⇧', 'N'] },
    execute: (ctx) => {
      ctx.shellModals.openNewTextAsset(buildNewTextAssetContext(ctx));
    },
  },
  {
    id: 'create.import-files',
    title: 'Import Files to Vault',
    category: 'create',
    aliases: ['add files', 'upload', 'copy files', 'pdf', 'worksheets'],
    shortcut: { key: 'i', mod: true, shift: true, display: ['⌘', '⇧', 'I'] },
    execute: async (ctx) => {
      const lessonId = ctx.vaultStore.lessonEditor.activeLesson?.id ?? null;
      const groupId = !lessonId ? (ctx.vaultStore.inspector.group?.id ?? null) : null;
      await ctx.vaultStore.import.pickAndImport({ lessonId, groupId });
    },
  },
  {
    id: 'create.add-inbox-files',
    title: 'Add Files to Inbox',
    category: 'create',
    aliases: ['stage files', 'inbox intake', 'drop files'],
    execute: async (ctx) => {
      await ctx.vaultStore.inbox.pickAndAddFiles();
    },
  },
  {
    id: 'create.theme',
    title: 'New Theme',
    category: 'create',
    aliases: ['add theme', 'create theme', 'curriculum topic'],
    execute: (ctx) => {
      ctx.shellModals.openCreateTheme();
    },
  },
  {
    id: 'create.todo',
    title: 'New Todo',
    category: 'create',
    aliases: ['add todo', 'task', 'reminder', 'checklist'],
    shortcut: { key: 't', mod: true, shift: true, display: ['⌘', '⇧', 'T'] },
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.selectNav({ kind: 'calendar' });
      ctx.vaultStore.calendar.focusNewTodoComposer();
    },
  },
  {
    id: 'create.calendar-event',
    title: 'New Calendar Event',
    category: 'create',
    aliases: ['add event', 'school event', 'holiday', 'assembly'],
    execute: async (ctx) => {
      const today = getTodayIsoDate();
      ctx.vaultStore.inspector.close();
      ctx.vaultStore.calendar.setViewMode('month');
      ctx.vaultStore.calendar.goToToday();
      await ctx.vaultStore.selectNav({ kind: 'calendar' });
      ctx.vaultStore.calendar.openDraftEvent({
        title: '',
        startDate: today,
        endDate: today,
        startTime: '',
        endTime: '',
        color: 'sky',
        notes: '',
      });
    },
  },

  // ── Weekly Prep, Printing & Bundles ──
  {
    id: 'prep.print-today',
    title: "Print Today's Slots",
    category: 'prep',
    aliases: ['print', 'printer', 'batch print', 'copies', 'today'],
    shortcut: { key: 'p', mod: true, display: ['⌘', 'P'] },
    isEnabled: (ctx) =>
      !(
        isTimetableView(ctx) &&
        ctx.vaultStore.timetable.viewMode === 'day' &&
        Boolean(ctx.vaultStore.timetable.week) &&
        (!ctx.vaultStore.timetable.selectedDay || ctx.vaultStore.timetable.selectedDay.isDayOff)
      ),
    disabledReason: (ctx) => {
      if (
        isTimetableView(ctx) &&
        ctx.vaultStore.timetable.viewMode === 'day' &&
        Boolean(ctx.vaultStore.timetable.week)
      ) {
        const day = ctx.vaultStore.timetable.selectedDay;
        if (!day) return 'No teaching Slots on this day';
        if (day.isDayOff) return 'Focused day is marked as Day Off';
      }
      return null;
    },
    execute: (ctx) => {
      ctx.shellModals.openPrintBatch({
        kind: 'timetableDay',
        weekStartDate: getCurrentWeekStartDate(),
        weekday: getTodayIsoWeekday(),
      });
    },
  },
  {
    id: 'prep.print-week',
    title: 'Print Timetable Week',
    category: 'prep',
    aliases: ['batch print week', 'print all', 'weekly print'],
    execute: (ctx) => {
      const weekStartDate =
        ctx.vaultStore.navSelection.kind === 'timetable'
          ? ctx.vaultStore.timetable.displayedWeekStart
          : getCurrentWeekStartDate();
      ctx.shellModals.openPrintBatch({
        kind: 'timetableWeek',
        weekStartDate,
      });
    },
  },
  {
    id: 'prep.checklist',
    title: 'Open Prep Checklist',
    category: 'prep',
    aliases: ['prep', 'laminate', 'cut', 'readiness', 'prep steps'],
    hintShortcutDisplay: ['P'],
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      if (!isTimetableView(ctx)) {
        await ctx.vaultStore.selectNav({ kind: 'timetable' });
      }
      ctx.vaultStore.timetable.openPrepDrawer();
    },
  },
  {
    id: 'prep.export-week-bundle',
    title: 'Export Week Bundle',
    category: 'prep',
    aliases: ['zip', 'wechat', 'export', 'weekly bundle', 'package'],
    hintShortcutDisplay: ['⌘', 'E'],
    disabledReason: (ctx) =>
      isTimetableView(ctx) &&
      Boolean(ctx.vaultStore.timetable.week) &&
      !ctx.vaultStore.timetable.hasExportableItems
        ? 'No scheduled items in this Timetable Week'
        : null,
    isEnabled: (ctx) =>
      !(
        isTimetableView(ctx) &&
        Boolean(ctx.vaultStore.timetable.week) &&
        !ctx.vaultStore.timetable.hasExportableItems
      ),
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      if (!isTimetableView(ctx)) {
        await ctx.vaultStore.selectNav({ kind: 'timetable' });
      }
      await ctx.vaultStore.timetable.exportWeekBundle();
    },
  },
  {
    id: 'prep.toggle-bundle-drawer',
    title: 'Toggle Bundle Drawer',
    category: 'prep',
    aliases: ['bundle', 'zip queue', 'export drawer'],
    subtitle: (ctx) => {
      const count = ctx.vaultStore.bundle.items.length;
      return count > 0 ? `${count} Lesson${count === 1 ? '' : 's'} queued` : null;
    },
    shortcut: { key: 'b', mod: true, shift: true, display: ['⌘', '⇧', 'B'] },
    execute: async (ctx) => {
      if (
        ctx.vaultStore.navSelection.kind === 'timetable' ||
        ctx.vaultStore.navSelection.kind === 'calendar'
      ) {
        await ctx.vaultStore.selectNav({ kind: 'all' });
        ctx.vaultStore.bundle.setDrawerOpen(true);
        return;
      }
      ctx.vaultStore.bundle.toggleDrawer();
    },
  },
  {
    id: 'prep.schedule-template',
    title: 'Edit Schedule Template',
    category: 'prep',
    aliases: ['template', 'default schedule', 'time rows', 'slots'],
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      if (!isTimetableView(ctx)) {
        await ctx.vaultStore.selectNav({ kind: 'timetable' });
      }
      ctx.vaultStore.timetable.openScheduleModal();
    },
  },

  // ── Settings & Vault ──
  {
    id: 'settings.manage-class',
    title: 'Classroom: Manage Class Settings',
    category: 'settings',
    aliases: ['manage class', 'report sections', 'learning domains', 'coverage radar target'],
    isContextBoosted: (ctx) => isClassroomView(ctx),
    execute: async (ctx) => {
      ctx.vaultStore.inspector.close();
      await ctx.vaultStore.selectNav({ kind: 'classroom' });
      ctx.vaultStore.classroom.openManageClass('classSettings');
    },
  },
  {
    id: 'settings.print-profiles',
    title: 'Open Settings: Print Profiles',
    category: 'settings',
    aliases: ['preferences', 'settings', 'duplex', 'paper size', 'copies'],
    shortcut: { key: ',', mod: true, display: ['⌘', ','] },
    execute: (ctx) => {
      ctx.shellModals.openSettings('printProfiles');
    },
  },
  {
    id: 'settings.printers',
    title: 'Open Settings: Printers',
    category: 'settings',
    aliases: ['cups', 'konica', 'printer setup', 'presets', 'settings'],
    execute: (ctx) => {
      ctx.shellModals.openSettings('printers');
    },
  },
  {
    id: 'settings.iphone-sync',
    title: 'Open Settings: iPhone Sync',
    category: 'settings',
    aliases: ['iphone', 'sync', 'qr', 'pair', 'companion', 'tailscale', 'lan'],
    execute: (ctx) => {
      ctx.shellModals.openSettings('iphoneSync');
    },
  },
  {
    id: 'settings.classroom-storage',
    title: 'Open Settings: Classroom Storage',
    category: 'settings',
    aliases: ['storage', 'archive', 'prune', 'disk', 'face cache', 'semester', 'backup'],
    execute: (ctx) => {
      ctx.shellModals.openSettings('classroomStorage');
    },
  },
  {
    id: 'settings.toggle-view-mode',
    title: 'Toggle Grid / List View',
    category: 'settings',
    aliases: ['layout', 'grid view', 'list view', 'density'],
    subtitle: (ctx) =>
      ctx.vaultStore.viewMode === 'grid' ? 'Switch to List view' : 'Switch to Grid view',
    isVisible: (ctx) => isLibraryView(ctx),
    execute: (ctx) => {
      ctx.vaultStore.setViewMode(ctx.vaultStore.viewMode === 'grid' ? 'list' : 'grid');
    },
  },
  {
    id: 'vault.switch',
    title: 'Switch Vault',
    category: 'settings',
    aliases: ['open vault', 'change vault', 'vault folder'],
    execute: async (ctx) => {
      await ctx.vaultStore.openExistingVault();
    },
  },
  {
    id: 'vault.create',
    title: 'Create New Vault',
    category: 'settings',
    aliases: ['new vault', 'initialize vault'],
    execute: async (ctx) => {
      await ctx.vaultStore.createNewVault();
    },
  },
];

export function getVisibleCommands(
  ctx: CommandContext,
  registry: readonly CommandDefinition[] = COMMAND_REGISTRY
): CommandDefinition[] {
  return registry.filter((cmd) => (cmd.isVisible ? cmd.isVisible(ctx) : true));
}
