import type { CalendarEvent, CalendarTodo } from '$lib/types';
import {
  type CalendarGridDay,
  diffDaysIso,
  eventOverlapsRange,
  formatMonthYearLabel,
  getMonthCalendarGridWeeks,
  monthKeyFromIsoDate,
} from './calendarDate';

/**
 * Maximum total tracks displayed directly inside a Month grid day cell before
 * collapsing excess items behind a `+N more` pill (when > 4 items exist on a day,
 * up to 3 tracks remain visible + `+N more` in the 4th track).
 */
export const MAX_VISIBLE_DAY_TRACKS = 4;
const MAX_TRACKS_WHEN_OVERFLOWING = MAX_VISIBLE_DAY_TRACKS - 1;

export interface CalendarEventSegment {
  event: CalendarEvent;
  startCol: number;
  endCol: number;
  colSpan: number;
  track: number;
  continuesBefore: boolean;
  continuesAfter: boolean;
  isMultiDay: boolean;
}

export interface CalendarGridDayLayout extends CalendarGridDay {
  events: CalendarEvent[];
  todos: CalendarTodo[];
  visibleTodos: CalendarTodo[];
  /**
   * Number of event tracks visibly occupying this column (determines vertical offset
   * before rendering inline dated open Todos cleanly beneath event ribbons).
   */
  visibleEventTrackSlots: number;
  totalCount: number;
  hiddenCount: number;
}

export interface CalendarGridWeekLayout {
  weekStart: string;
  weekEnd: string;
  days: CalendarGridDayLayout[];
  visibleEventSegments: CalendarEventSegment[];
  visibleBandTrackCount: number;
}

export interface UpcomingEventMonthGroup {
  monthKey: string;
  label: string;
  events: CalendarEvent[];
}

export function compareCalendarEvents(a: CalendarEvent, b: CalendarEvent): number {
  if (a.startDate !== b.startDate) {
    return a.startDate.localeCompare(b.startDate);
  }
  const spanA = diffDaysIso(a.startDate, a.endDate);
  const spanB = diffDaysIso(b.startDate, b.endDate);
  if (spanA !== spanB) {
    return spanB - spanA;
  }
  const timeA = a.startTime ?? '';
  const timeB = b.startTime ?? '';
  if (timeA !== timeB) {
    return timeA.localeCompare(timeB);
  }
  const titleCmp = a.title.localeCompare(b.title);
  if (titleCmp !== 0) {
    return titleCmp;
  }
  return a.id.localeCompare(b.id);
}

/**
 * Allocates week-level horizontal bands for multi-day & single-day Calendar Events,
 * places dated open Todos beneath event ribbons in each day cell, and computes exact
 * `+N more` overflow counts for crowded days.
 */
export function buildMonthGridLayout(
  monthKey: string,
  events: CalendarEvent[],
  todos: CalendarTodo[],
  showTodosOnGrid: boolean
): CalendarGridWeekLayout[] {
  const weeks = getMonthCalendarGridWeeks(monthKey);
  const sortedEvents = [...events].sort(compareCalendarEvents);

  // Index only open Todos that have an explicit dueDate (undated Todos never appear on the grid)
  const openTodosByDate = new Map<string, CalendarTodo[]>();
  if (showTodosOnGrid) {
    for (const todo of todos) {
      if (todo.completedAt !== null || !todo.dueDate) {
        continue;
      }
      const list = openTodosByDate.get(todo.dueDate);
      if (list) {
        list.push(todo);
      } else {
        openTodosByDate.set(todo.dueDate, [todo]);
      }
    }
    for (const list of openTodosByDate.values()) {
      list.sort((a, b) => {
        if (a.sortOrder !== b.sortOrder) {
          return a.sortOrder - b.sortOrder;
        }
        return a.createdAt.localeCompare(b.createdAt);
      });
    }
  }

  return weeks.map((week) => {
    const overlapping = sortedEvents.filter((event) =>
      eventOverlapsRange(event, week.weekStart, week.weekEnd)
    );

    // Multi-day segments allocate tracks first so horizontal ribbons stack cleanly above single-day pills
    const rawSegments = overlapping
      .map((event) => {
        const clampedStart = event.startDate < week.weekStart ? week.weekStart : event.startDate;
        const clampedEnd = event.endDate > week.weekEnd ? week.weekEnd : event.endDate;
        const startCol = Math.max(0, Math.min(6, diffDaysIso(week.weekStart, clampedStart)));
        const endCol = Math.max(startCol, Math.min(6, diffDaysIso(week.weekStart, clampedEnd)));
        return {
          event,
          startCol,
          endCol,
          colSpan: endCol - startCol + 1,
          continuesBefore: event.startDate < week.weekStart,
          continuesAfter: event.endDate > week.weekEnd,
          isMultiDay: event.startDate !== event.endDate,
        };
      })
      .sort((a, b) => {
        if (a.isMultiDay !== b.isMultiDay) {
          return a.isMultiDay ? -1 : 1;
        }
        if (a.startCol !== b.startCol) {
          return a.startCol - b.startCol;
        }
        if (a.colSpan !== b.colSpan) {
          return b.colSpan - a.colSpan;
        }
        return compareCalendarEvents(a.event, b.event);
      });

    // Greedy track assignment per week row
    const trackOccupied: boolean[][] = [];
    const allocatedSegments: CalendarEventSegment[] = rawSegments.map((seg) => {
      let chosenTrack = -1;
      for (let t = 0; t < trackOccupied.length; t += 1) {
        let free = true;
        for (let c = seg.startCol; c <= seg.endCol; c += 1) {
          if (trackOccupied[t][c]) {
            free = false;
            break;
          }
        }
        if (free) {
          chosenTrack = t;
          break;
        }
      }
      if (chosenTrack === -1) {
        chosenTrack = trackOccupied.length;
        trackOccupied.push([false, false, false, false, false, false, false]);
      }
      for (let c = seg.startCol; c <= seg.endCol; c += 1) {
        trackOccupied[chosenTrack][c] = true;
      }
      return {
        ...seg,
        track: chosenTrack,
      };
    });

    // Compute per-day totals to determine overflow cap (4 items if <=4 total, else 3 + "+N more")
    const dayEventsByCol: CalendarEvent[][] = Array.from({ length: 7 }, () => []);
    const daySegmentsByCol: CalendarEventSegment[][] = Array.from({ length: 7 }, () => []);
    for (const seg of allocatedSegments) {
      for (let c = seg.startCol; c <= seg.endCol; c += 1) {
        dayEventsByCol[c].push(seg.event);
        daySegmentsByCol[c].push(seg);
      }
    }

    const dayTodosByCol: CalendarTodo[][] = week.days.map(
      (day) => openTodosByDate.get(day.isoDate) ?? []
    );

    const dayVisibleLimit = week.days.map((_, col) => {
      const total = dayEventsByCol[col].length + dayTodosByCol[col].length;
      return total > MAX_VISIBLE_DAY_TRACKS ? MAX_TRACKS_WHEN_OVERFLOWING : MAX_VISIBLE_DAY_TRACKS;
    });

    // Keep an event segment visible across its span if its track fits within the visible limit
    // of every column it spans (ensures continuous unbroken ribbons and prevents visual collisions
    // with `+N more` pills in crowded columns).
    const visibleEventSegments = allocatedSegments.filter((seg) => {
      for (let c = seg.startCol; c <= seg.endCol; c += 1) {
        if (seg.track >= dayVisibleLimit[c]) {
          return false;
        }
      }
      return true;
    });

    const visibleBandTrackCount = visibleEventSegments.reduce(
      (max, seg) => Math.max(max, seg.track + 1),
      0
    );

    const days: CalendarGridDayLayout[] = week.days.map((day, col) => {
      const eventsOnDay = dayEventsByCol[col];
      const todosOnDay = dayTodosByCol[col];
      const totalCount = eventsOnDay.length + todosOnDay.length;
      const limit = dayVisibleLimit[col];

      const visibleEventsOnCol = visibleEventSegments.filter(
        (seg) => seg.startCol <= col && seg.endCol >= col
      );
      const highestEventTrackPlusOne = visibleEventsOnCol.reduce(
        (max, seg) => Math.max(max, seg.track + 1),
        0
      );

      const remainingForTodos = Math.max(0, limit - highestEventTrackPlusOne);
      const visibleTodos = todosOnDay.slice(0, remainingForTodos);
      const visibleItemCount = visibleEventsOnCol.length + visibleTodos.length;
      const hiddenCount = Math.max(0, totalCount - visibleItemCount);

      return {
        ...day,
        events: eventsOnDay,
        todos: todosOnDay,
        visibleTodos,
        visibleEventTrackSlots: highestEventTrackPlusOne,
        totalCount,
        hiddenCount,
      };
    });

    return {
      weekStart: week.weekStart,
      weekEnd: week.weekEnd,
      days,
      visibleEventSegments,
      visibleBandTrackCount,
    };
  });
}

/**
 * Groups upcoming Calendar Events (`endDate >= todayIso`) chronologically by month.
 */
export function groupUpcomingEventsByMonth(
  events: CalendarEvent[],
  todayIso: string
): UpcomingEventMonthGroup[] {
  const upcoming = events
    .filter((event) => event.endDate >= todayIso)
    .sort(compareCalendarEvents);

  const groups: UpcomingEventMonthGroup[] = [];
  const byMonth = new Map<string, UpcomingEventMonthGroup>();

  for (const event of upcoming) {
    // Anchor ongoing events that started in an earlier month under the current month so they stay in order
    const anchorIso = event.startDate < todayIso ? todayIso : event.startDate;
    const monthKey = monthKeyFromIsoDate(anchorIso) ?? anchorIso.slice(0, 7);
    let group = byMonth.get(monthKey);
    if (!group) {
      group = {
        monthKey,
        label: formatMonthYearLabel(monthKey),
        events: [],
      };
      byMonth.set(monthKey, group);
      groups.push(group);
    }
    group.events.push(event);
  }

  return groups;
}
