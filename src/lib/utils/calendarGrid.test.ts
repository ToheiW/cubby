import { describe, expect, it } from 'vitest';
import type { CalendarEvent, CalendarTodo } from '$lib/types';
import { getMonthCalendarGridWeeks } from './calendarDate';
import { buildMonthGridLayout, groupUpcomingEventsByMonth } from './calendarGrid';

function makeEvent(overrides: Partial<CalendarEvent> & { id: string; title: string; startDate: string }): CalendarEvent {
  return {
    endDate: overrides.startDate,
    startTime: null,
    endTime: null,
    color: 'sky',
    notes: null,
    createdAt: '2026-12-01T00:00:00Z',
    updatedAt: '2026-12-01T00:00:00Z',
    ...overrides,
  };
}

function makeTodo(overrides: Partial<CalendarTodo> & { id: string; title: string }): CalendarTodo {
  return {
    notes: null,
    dueDate: null,
    eventId: null,
    completedAt: null,
    sortOrder: 0,
    createdAt: '2026-12-01T00:00:00Z',
    updatedAt: '2026-12-01T00:00:00Z',
    ...overrides,
  };
}

describe('calendarDate — Monday-start month grid weeks', () => {
  it('builds complete Monday-to-Sunday weeks covering December 2026', () => {
    const weeks = getMonthCalendarGridWeeks('2026-12');
    // Dec 1, 2026 is Tuesday -> Monday start is 2026-11-30; Dec 31 is Thursday -> Sunday end is 2027-01-03
    expect(weeks).toHaveLength(5);
    expect(weeks[0].weekStart).toBe('2026-11-30');
    expect(weeks[0].weekEnd).toBe('2026-12-06');
    expect(weeks[0].days[0]).toMatchObject({
      isoDate: '2026-11-30',
      dayOfMonth: 30,
      inDisplayedMonth: false,
      isWeekend: false,
      weekday: 1,
    });
    expect(weeks[0].days[1]).toMatchObject({
      isoDate: '2026-12-01',
      dayOfMonth: 1,
      inDisplayedMonth: true,
      weekday: 2,
    });
    expect(weeks[0].days[5]).toMatchObject({
      isoDate: '2026-12-05',
      isWeekend: true,
      weekday: 6,
    });
    expect(weeks[0].days[6]).toMatchObject({
      isoDate: '2026-12-06',
      isWeekend: true,
      weekday: 7,
    });
    expect(weeks[4].weekEnd).toBe('2027-01-03');
  });
});

describe('calendarGrid — week-row horizontal band layout and overflow', () => {
  it('allocates continuous horizontal tracks for multi-day ribbons and clips across week boundaries', () => {
    const spiritWeek = makeEvent({
      id: 'ev-spirit',
      title: 'Spirit Week',
      startDate: '2026-12-14',
      endDate: '2026-12-18',
      color: 'violet',
    });
    const crossWeek = makeEvent({
      id: 'ev-cross',
      title: 'Winter Camp',
      startDate: '2026-12-18',
      endDate: '2026-12-22',
      color: 'emerald',
    });
    const singleDay = makeEvent({
      id: 'ev-perf',
      title: 'Christmas Performance',
      startDate: '2026-12-18',
      endDate: '2026-12-18',
      startTime: '17:30',
      color: 'amber',
    });

    const layout = buildMonthGridLayout('2026-12', [singleDay, crossWeek, spiritWeek], [], true);
    // Week 3: 2026-12-14 (Mon) .. 2026-12-20 (Sun)
    const week3 = layout.find((w) => w.weekStart === '2026-12-14')!;
    expect(week3).toBeDefined();

    const spiritSeg = week3.visibleEventSegments.find((s) => s.event.id === 'ev-spirit')!;
    expect(spiritSeg).toMatchObject({
      startCol: 0,
      endCol: 4,
      colSpan: 5,
      track: 0,
      continuesBefore: false,
      continuesAfter: false,
      isMultiDay: true,
    });

    const crossSegW3 = week3.visibleEventSegments.find((s) => s.event.id === 'ev-cross')!;
    expect(crossSegW3).toMatchObject({
      startCol: 4,
      endCol: 6,
      colSpan: 3,
      track: 1,
      continuesBefore: false,
      continuesAfter: true,
      isMultiDay: true,
    });

    const perfSeg = week3.visibleEventSegments.find((s) => s.event.id === 'ev-perf')!;
    expect(perfSeg).toMatchObject({
      startCol: 4,
      endCol: 4,
      colSpan: 1,
      track: 2,
      isMultiDay: false,
    });

    // Week 4: 2026-12-21 (Mon) .. 2026-12-27 (Sun) continues Winter Camp
    const week4 = layout.find((w) => w.weekStart === '2026-12-21')!;
    const crossSegW4 = week4.visibleEventSegments.find((s) => s.event.id === 'ev-cross')!;
    expect(crossSegW4).toMatchObject({
      startCol: 0,
      endCol: 1,
      colSpan: 2,
      track: 0,
      continuesBefore: true,
      continuesAfter: false,
      isMultiDay: true,
    });
  });

  it('places dated open Todos below events, excludes undated/completed Todos, and computes exact +N more overflow', () => {
    const events = [
      makeEvent({ id: 'e1', title: 'Event 1', startDate: '2026-12-10' }),
      makeEvent({ id: 'e2', title: 'Event 2', startDate: '2026-12-10' }),
      makeEvent({ id: 'e3', title: 'Event 3', startDate: '2026-12-10' }),
    ];
    const todos = [
      makeTodo({ id: 't1', title: 'Todo 1', dueDate: '2026-12-10', eventId: 'e1' }),
      makeTodo({ id: 't2', title: 'Todo 2', dueDate: '2026-12-10' }),
      makeTodo({ id: 't-undated', title: 'Undated linked', dueDate: null, eventId: 'e1' }),
      makeTodo({
        id: 't-done',
        title: 'Completed dated',
        dueDate: '2026-12-10',
        completedAt: '2026-12-09T12:00:00Z',
      }),
    ];

    const layoutWithTodos = buildMonthGridLayout('2026-12', events, todos, true);
    const week2 = layoutWithTodos.find((w) => w.weekStart === '2026-12-07')!;
    const dec10 = week2.days.find((d) => d.isoDate === '2026-12-10')!;

    // 3 events + 2 open dated todos = 5 total items (> 4 cap -> 3 visible + "+2 more")
    expect(dec10.events).toHaveLength(3);
    expect(dec10.todos.map((t) => t.id)).toEqual(['t1', 't2']);
    expect(dec10.totalCount).toBe(5);
    expect(dec10.visibleTodos).toHaveLength(0);
    expect(dec10.hiddenCount).toBe(2);

    // When showTodosOnGrid is false, only 3 events remain -> 0 hidden
    const layoutNoTodos = buildMonthGridLayout('2026-12', events, todos, false);
    const dec10NoTodos = layoutNoTodos
      .find((w) => w.weekStart === '2026-12-07')!
      .days.find((d) => d.isoDate === '2026-12-10')!;
    expect(dec10NoTodos.totalCount).toBe(3);
    expect(dec10NoTodos.hiddenCount).toBe(0);
    expect(dec10NoTodos.visibleTodos).toHaveLength(0);
  });

  it('groups upcoming events chronologically by month and excludes strictly past events', () => {
    const events = [
      makeEvent({ id: 'past', title: 'Past Event', startDate: '2026-12-01', endDate: '2026-12-05' }),
      makeEvent({ id: 'ongoing', title: 'Ongoing Event', startDate: '2026-12-08', endDate: '2026-12-10' }),
      makeEvent({ id: 'dec', title: 'Christmas Performance', startDate: '2026-12-18' }),
      makeEvent({ id: 'jan', title: 'New Term Welcome', startDate: '2027-01-05' }),
    ];

    const groups = groupUpcomingEventsByMonth(events, '2026-12-09');
    expect(groups.map((g) => g.monthKey)).toEqual(['2026-12', '2027-01']);
    expect(groups[0].label).toBe('December 2026');
    expect(groups[0].events.map((e) => e.id)).toEqual(['ongoing', 'dec']);
    expect(groups[1].label).toBe('January 2027');
    expect(groups[1].events.map((e) => e.id)).toEqual(['jan']);
  });
});
