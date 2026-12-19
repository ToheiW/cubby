import {
  COMMAND_REGISTRY,
  type CommandContext,
  type CommandDefinition,
  type MatchedCommand,
  type PaletteMode,
  type RecentPaletteItem,
  type groupMatchedCommands,
} from '$lib/commands';
import type {
  AssetKind,
  CommandPaletteAssetGroupHit,
  CommandPaletteAssetHit,
  CommandPaletteCalendarEventHit,
  CommandPaletteInboxHit,
  CommandPaletteLessonHit,
  CommandPaletteObservationHit,
  CommandPaletteSearchResult,
  CommandPaletteStudentHit,
  CommandPaletteTagHit,
  CommandPaletteThemeHit,
  CommandPaletteTimetableWeekHit,
  CommandPaletteTodoHit,
} from '$lib/types';
import { formatEventDateSpan, formatShortIsoDate } from '$lib/utils/calendarDate';

export type { PaletteMode };

export type PaletteRow =
  | {
      rowType: 'command';
      key: string;
      optionId: string;
      matched: MatchedCommand;
    }
  | {
      rowType: 'recent';
      key: string;
      optionId: string;
      item: RecentPaletteItem;
    }
  | {
      rowType: 'lesson';
      key: string;
      optionId: string;
      hit: CommandPaletteLessonHit;
    }
  | {
      rowType: 'asset';
      key: string;
      optionId: string;
      hit: CommandPaletteAssetHit;
    }
  | {
      rowType: 'assetGroup';
      key: string;
      optionId: string;
      hit: CommandPaletteAssetGroupHit;
    }
  | {
      rowType: 'theme';
      key: string;
      optionId: string;
      hit: CommandPaletteThemeHit;
    }
  | {
      rowType: 'tag';
      key: string;
      optionId: string;
      hit: CommandPaletteTagHit;
    }
  | {
      rowType: 'timetableWeek';
      key: string;
      optionId: string;
      hit: CommandPaletteTimetableWeekHit;
    }
  | {
      rowType: 'calendarEvent';
      key: string;
      optionId: string;
      hit: CommandPaletteCalendarEventHit;
    }
  | {
      rowType: 'calendarTodo';
      key: string;
      optionId: string;
      hit: CommandPaletteTodoHit;
    }
  | {
      rowType: 'inboxItem';
      key: string;
      optionId: string;
      hit: CommandPaletteInboxHit;
    }
  | {
      rowType: 'student';
      key: string;
      optionId: string;
      hit: CommandPaletteStudentHit;
    }
  | {
      rowType: 'observation';
      key: string;
      optionId: string;
      hit: CommandPaletteObservationHit;
    };

export interface PaletteSection {
  id: string;
  label: string;
  rows: Array<{ row: PaletteRow; flatIndex: number }>;
}

export interface BuildPaletteSectionsParams {
  isCommandMode: boolean;
  commandGroups: ReturnType<typeof groupMatchedCommands>;
  searchQuery: string;
  recentItems: readonly RecentPaletteItem[];
  searchResult: CommandPaletteSearchResult | null;
}

export function buildPaletteSections({
  isCommandMode,
  commandGroups,
  searchQuery,
  recentItems,
  searchResult,
}: BuildPaletteSectionsParams): {
  sections: PaletteSection[];
  flatRows: PaletteRow[];
} {
  const sections: PaletteSection[] = [];
  const flatRows: PaletteRow[] = [];

  const pushSection = (id: string, label: string, rows: PaletteRow[]) => {
    if (rows.length === 0) {
      return;
    }
    const indexedRows: Array<{ row: PaletteRow; flatIndex: number }> = [];
    for (const row of rows) {
      const flatIndex = flatRows.length;
      row.optionId = `cp-opt-${flatIndex}`;
      flatRows.push(row);
      indexedRows.push({ row, flatIndex });
    }
    sections.push({ id, label, rows: indexedRows });
  };

  if (isCommandMode) {
    for (const group of commandGroups) {
      pushSection(
        `cmd-${group.category}-${group.label}`,
        group.label,
        group.items.map((matched) => ({
          rowType: 'command',
          key: `cmd:${matched.command.id}`,
          optionId: '',
          matched,
        }))
      );
    }
    return { sections, flatRows };
  }

  // Search Mode — Empty state: session Recently Opened + Rust Recently Updated fallback
  if (searchQuery.length === 0) {
    const seenKeys = new Set<string>();
    const recentRows: PaletteRow[] = [];
    for (const item of recentItems) {
      seenKeys.add(item.key);
      recentRows.push({
        rowType: 'recent',
        key: `recent:${item.key}`,
        optionId: '',
        item,
      });
    }
    pushSection('recents', 'Recently Opened', recentRows);

    if (searchResult) {
      const fallbackLessons = searchResult.lessons
        .filter((hit) => !seenKeys.has(`lesson:${hit.id}`))
        .map<PaletteRow>((hit) => ({
          rowType: 'lesson',
          key: `lesson:${hit.id}`,
          optionId: '',
          hit,
        }));
      const fallbackAssets = searchResult.assets
        .filter((hit) => !seenKeys.has(`asset:${hit.id}`))
        .map<PaletteRow>((hit) => ({
          rowType: 'asset',
          key: `asset:${hit.id}`,
          optionId: '',
          hit,
        }));
      pushSection('recent-lessons', 'Recently Updated Lessons', fallbackLessons);
      pushSection('recent-assets', 'Recently Updated Assets', fallbackAssets);
    }

    return { sections, flatRows };
  }

  // Search Mode — Live Rust results grouped by canonical Vault entity
  // Only render results matching the current trimmed query so stale results
  // from prior queries or the empty-state fallback can never flash or be activated.
  if (!searchResult || searchResult.isEmptyQuery || searchResult.query.trim() !== searchQuery) {
    return { sections, flatRows };
  }

  pushSection(
    'lessons',
    'Lessons',
    searchResult.lessons.map((hit) => ({
      rowType: 'lesson',
      key: `lesson:${hit.id}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'assets',
    'Assets',
    searchResult.assets.map((hit) => ({
      rowType: 'asset',
      key: `asset:${hit.id}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'assetGroups',
    'Asset Groups',
    searchResult.assetGroups.map((hit) => ({
      rowType: 'assetGroup',
      key: `assetGroup:${hit.id}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'themes',
    'Themes',
    searchResult.themes.map((hit) => ({
      rowType: 'theme',
      key: `theme:${hit.id}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'tags',
    'Tags',
    searchResult.tags.map((hit) => ({
      rowType: 'tag',
      key: `tag:${hit.id}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'timetableWeeks',
    'Timetable Weeks',
    searchResult.timetableWeeks.map((hit) => ({
      rowType: 'timetableWeek',
      key: `timetableWeek:${hit.weekStartDate}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'calendarEvents',
    'Calendar Events',
    searchResult.calendarEvents.map((hit) => ({
      rowType: 'calendarEvent',
      key: `calendarEvent:${hit.id}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'calendarTodos',
    'Todos',
    searchResult.calendarTodos.map((hit) => ({
      rowType: 'calendarTodo',
      key: `calendarTodo:${hit.id}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'inboxItems',
    'Inbox',
    searchResult.inboxItems.map((hit) => ({
      rowType: 'inboxItem',
      key: `inboxItem:${hit.relativePath}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'students',
    'Students',
    searchResult.students.map((hit) => ({
      rowType: 'student',
      key: `student:${hit.id}`,
      optionId: '',
      hit,
    }))
  );
  pushSection(
    'observations',
    'Observations',
    searchResult.observations.map((hit) => ({
      rowType: 'observation',
      key: `observation:${hit.id}`,
      optionId: '',
      hit,
    }))
  );

  return { sections, flatRows };
}

export function getCommandDisabledReason(
  cmd: CommandDefinition,
  commandContext: CommandContext
): string | null {
  const reason = cmd.disabledReason?.(commandContext) ?? null;
  if (reason) {
    return reason;
  }
  if (cmd.isEnabled && !cmd.isEnabled(commandContext)) {
    return 'Unavailable in current view';
  }
  return null;
}

export function isShortcutOwnedByEarlierCommand(
  cmd: CommandDefinition,
  commandContext: CommandContext
): boolean {
  if (!cmd.shortcut) {
    return false;
  }
  const target = cmd.shortcut;
  for (const candidate of COMMAND_REGISTRY) {
    if (candidate.id === cmd.id) {
      return false;
    }
    if (!candidate.shortcut) {
      continue;
    }
    const sameBinding =
      candidate.shortcut.key.toLowerCase() === target.key.toLowerCase() &&
      Boolean(candidate.shortcut.mod) === Boolean(target.mod) &&
      Boolean(candidate.shortcut.shift) === Boolean(target.shift) &&
      Boolean(candidate.shortcut.alt) === Boolean(target.alt);
    if (!sameBinding) {
      continue;
    }
    const visible = candidate.isVisible ? candidate.isVisible(commandContext) : true;
    const enabled = candidate.isEnabled ? candidate.isEnabled(commandContext) : true;
    if (visible && enabled) {
      return true;
    }
  }
  return false;
}

export function formatCommandBadges(
  cmd: CommandDefinition,
  commandContext: CommandContext
): Array<{ keys: readonly string[]; subtle?: boolean }> {
  const badges: Array<{ keys: readonly string[]; subtle?: boolean }> = [];
  if (cmd.shortcut && !isShortcutOwnedByEarlierCommand(cmd, commandContext)) {
    badges.push({ keys: cmd.shortcut.display });
  } else if (cmd.hintShortcutDisplay) {
    badges.push({ keys: cmd.hintShortcutDisplay, subtle: true });
  }
  if (cmd.chord) {
    badges.push({ keys: cmd.chord.display, subtle: true });
  } else if (cmd.hintVimDisplay) {
    badges.push({ keys: cmd.hintVimDisplay, subtle: true });
  }
  return badges;
}

export function assetKindColor(kind: AssetKind | null | undefined): string {
  switch (kind) {
    case 'pdf':
      return 'text-rose-500';
    case 'image':
      return 'text-emerald-600';
    case 'audio':
      return 'text-violet-500';
    case 'office':
      return 'text-sky-600';
    case 'text':
      return 'text-amber-600';
    default:
      return 'text-slate-400';
  }
}

export function getRowTitle(row: PaletteRow): string {
  switch (row.rowType) {
    case 'command':
      return row.matched.command.title;
    case 'recent':
      return row.item.title;
    case 'lesson':
    case 'asset':
    case 'assetGroup':
    case 'calendarEvent':
    case 'calendarTodo':
      return row.hit.title;
    case 'theme':
    case 'tag':
      return row.hit.name;
    case 'timetableWeek':
      return row.hit.label;
    case 'inboxItem':
      return row.hit.filename;
    case 'student':
      return row.hit.fullName;
    case 'observation':
      return row.hit.previewText;
  }
}

export function getRowMatchIndices(row: PaletteRow): readonly number[] {
  switch (row.rowType) {
    case 'command':
      return row.matched.titleMatchIndices;
    case 'recent':
      return [];
    default:
      return row.hit.titleMatchIndices;
  }
}

export function getRowSubtitle(row: PaletteRow, commandContext: CommandContext): string | null {
  switch (row.rowType) {
    case 'command': {
      const disabled = getCommandDisabledReason(row.matched.command, commandContext);
      if (disabled) return disabled;
      return row.matched.command.subtitle?.(commandContext) ?? null;
    }
    case 'recent':
      return row.item.subtitle ?? null;
    case 'lesson':
      return row.hit.themeNames.length > 0 ? row.hit.themeNames.join(' · ') : null;
    case 'asset': {
      const parts: string[] = [];
      if (row.hit.alreadyMade) parts.push('Already Made');
      if (row.hit.themeNames.length > 0) parts.push(row.hit.themeNames.join(' · '));
      else if (row.hit.filename && row.hit.filename !== row.hit.title) parts.push(row.hit.filename);
      return parts.length > 0 ? parts.join(' · ') : null;
    }
    case 'assetGroup': {
      const countLabel = `${row.hit.assetCount} ${row.hit.assetCount === 1 ? 'Asset' : 'Assets'}`;
      return row.hit.themeNames.length > 0
        ? `${countLabel} · ${row.hit.themeNames.join(' · ')}`
        : countLabel;
    }
    case 'theme':
      return `${row.hit.lessonCount} Lessons · ${row.hit.assetCount} Assets`;
    case 'tag':
      return 'Filter Library by Tag';
    case 'timetableWeek':
      return row.hit.note ? row.hit.note : row.hit.weekStartDate;
    case 'calendarEvent':
      return formatEventDateSpan(row.hit.startDate, row.hit.endDate);
    case 'calendarTodo': {
      const parts: string[] = [];
      if (row.hit.completedAt) parts.push('Completed');
      if (row.hit.dueDate) parts.push(`Due ${formatShortIsoDate(row.hit.dueDate)}`);
      if (row.hit.eventTitle) parts.push(row.hit.eventTitle);
      return parts.length > 0 ? parts.join(' · ') : null;
    }
    case 'inboxItem':
      return row.hit.subfolder ? `Inbox / ${row.hit.subfolder}` : 'Inbox';
    case 'student': {
      const parts = [`@${row.hit.shortName}`];
      if (row.hit.aliases.length > 0) {
        parts.push(row.hit.aliases.join(', '));
      }
      return parts.join(' · ');
    }
    case 'observation': {
      const parts: string[] = [];
      parts.push(
        row.hit.studentNames.length > 0 ? row.hit.studentNames.join(', ') : 'Whole Class'
      );
      if (row.hit.domainNames.length > 0) {
        parts.push(row.hit.domainNames.map((d) => `#${d}`).join(' '));
      }
      parts.push(row.hit.observedAt.slice(0, 10));
      return parts.join(' · ');
    }
  }
}

export function getRowMatchHint(row: PaletteRow): string | null {
  switch (row.rowType) {
    case 'command':
      return row.matched.matchedAlias ? `Alias: ${row.matched.matchedAlias}` : null;
    case 'lesson':
    case 'asset':
    case 'assetGroup':
    case 'timetableWeek':
    case 'calendarEvent':
    case 'calendarTodo':
    case 'inboxItem':
    case 'student':
    case 'observation':
      return row.hit.matchHint;
    default:
      return null;
  }
}

export function formatRecentKindBadge(kind: RecentPaletteItem['kind']): string {
  switch (kind) {
    case 'lesson':
      return 'Lesson';
    case 'asset':
      return 'Asset';
    case 'assetGroup':
      return 'Asset Group';
    case 'theme':
      return 'Theme';
    case 'tag':
      return 'Tag';
    case 'calendarEvent':
      return 'Calendar Event';
    case 'calendarTodo':
      return 'Todo';
    case 'inboxItem':
      return 'Inbox';
    case 'timetableWeek':
      return 'Timetable Week';
    case 'student':
      return 'Student';
    case 'observation':
      return 'Observation';
  }
}
