import CubbyClient
import Foundation
import Observation
import os

/// Single cell inside the compact Mon–Sun **Calendar** month grid.
public nonisolated struct CalendarGridDay: Identifiable, Equatable, Hashable, Sendable {
    public var id: String { isoDate }
    public let isoDate: String
    public let dayNumber: Int
    public let isInCurrentMonth: Bool
    public let isToday: Bool
    public let marker: MobileCalendarDayMarker?

    public init(
        isoDate: String,
        dayNumber: Int,
        isInCurrentMonth: Bool,
        isToday: Bool,
        marker: MobileCalendarDayMarker?
    ) {
        self.isoDate = isoDate
        self.dayNumber = dayNumber
        self.isInCurrentMonth = isInCurrentMonth
        self.isToday = isToday
        self.marker = marker
    }
}

/// `@Observable` `@MainActor` store powering Tab 4 (**Calendar**): compact Mon–Sun month grid
/// highlighting Today in **Emerald** with **Calendar Event** and **Todo** dots, chronological
/// **Calendar Events**, and checkable **Todos** with overdue highlighting and linked event pills
/// (`ADR-0016`, Ticket 10).
@Observable
public final class CalendarStore {
    public private(set) var displayedYear: Int32
    public private(set) var displayedMonth: UInt32
    public private(set) var monthView: CalendarMonthView?
    public private(set) var isLoading = false
    public private(set) var errorMessage: String?

    public var selectedDateISO: String?
    public var onVaultDidMutate: (@MainActor () -> Void)?

    private var client: CubbyClient
    private let defaultTodayOverride: String?
    private var loadGeneration: UInt64 = 0

    public init(
        client: CubbyClient,
        todayOverride: String? = nil,
        onVaultDidMutate: (@MainActor () -> Void)? = nil
    ) {
        self.client = client
        self.defaultTodayOverride = todayOverride
        self.onVaultDidMutate = onVaultDidMutate

        let seedISO = todayOverride ?? CubbyISODate.todayISO()
        if let parsed = CubbyISODate.parse(seedISO) {
            self.displayedYear = Int32(parsed.year)
            self.displayedMonth = UInt32(parsed.month)
        } else {
            self.displayedYear = 2026
            self.displayedMonth = 1
        }
    }

    public func attachClient(_ newClient: CubbyClient) {
        self.client = newClient
        loadGeneration &+= 1
        monthView = nil
        selectedDateISO = nil
        errorMessage = nil
    }

    // MARK: - Computed Grid & Lists

    public var monthTitle: String {
        CubbyISODate.monthYearTitle(year: displayedYear, month: displayedMonth)
    }

    public var effectiveTodayISO: String {
        monthView?.today ?? defaultTodayOverride ?? CubbyISODate.todayISO()
    }

    /// Builds a complete Mon–Sun aligned grid covering every day of `displayedYear`/`displayedMonth`
    /// plus leading/trailing spillover cells so columns always match `Mon Tue Wed Thu Fri Sat Sun`.
    public var monthGridDays: [CalendarGridDay] {
        let year = Int(displayedYear)
        let month = Int(displayedMonth)
        let daysInCurrent = CubbyISODate.daysInMonth(year: year, month: month)
        let firstWeekday = CubbyISODate.isoWeekday(year: year, month: month, day: 1) // 1 = Mon ... 7 = Sun
        let leadingCount = firstWeekday - 1

        let markerByDate: [String: MobileCalendarDayMarker] = Dictionary(
            uniqueKeysWithValues: (monthView?.dayMarkers ?? []).map { ($0.date, $0) }
        )
        let todayISO = effectiveTodayISO

        var cells: [CalendarGridDay] = []
        cells.reserveCapacity(42)

        if leadingCount > 0 {
            let prev = CubbyISODate.shiftMonth(year: displayedYear, month: displayedMonth, by: -1)
            let prevDays = CubbyISODate.daysInMonth(year: Int(prev.year), month: Int(prev.month))
            for offset in 0 ..< leadingCount {
                let day = prevDays - leadingCount + 1 + offset
                let iso = CubbyISODate.format(year: Int(prev.year), month: Int(prev.month), day: day)
                cells.append(
                    CalendarGridDay(
                        isoDate: iso,
                        dayNumber: day,
                        isInCurrentMonth: false,
                        isToday: iso == todayISO,
                        marker: nil
                    )
                )
            }
        }

        for day in 1 ... daysInCurrent {
            let iso = CubbyISODate.format(year: year, month: month, day: day)
            cells.append(
                CalendarGridDay(
                    isoDate: iso,
                    dayNumber: day,
                    isInCurrentMonth: true,
                    isToday: iso == todayISO,
                    marker: markerByDate[iso]
                )
            )
        }

        let remainder = cells.count % 7
        if remainder != 0 {
            let trailingCount = 7 - remainder
            let next = CubbyISODate.shiftMonth(year: displayedYear, month: displayedMonth, by: 1)
            for day in 1 ... trailingCount {
                let iso = CubbyISODate.format(year: Int(next.year), month: Int(next.month), day: day)
                cells.append(
                    CalendarGridDay(
                        isoDate: iso,
                        dayNumber: day,
                        isInCurrentMonth: false,
                        isToday: iso == todayISO,
                        marker: nil
                    )
                )
            }
        }

        return cells
    }

    public var visibleEvents: [MobileCalendarEvent] {
        let all = monthView?.events ?? []
        let filtered: [MobileCalendarEvent]
        if let selectedDateISO {
            filtered = all.filter { $0.startDate <= selectedDateISO && $0.endDate >= selectedDateISO }
        } else {
            filtered = all
        }
        return filtered.sorted { lhs, rhs in
            if lhs.startDate != rhs.startDate {
                return lhs.startDate < rhs.startDate
            }
            return (lhs.startTime ?? "") < (rhs.startTime ?? "")
        }
    }

    public var overdueTodos: [MobileCalendarTodo] {
        (monthView?.todos ?? []).filter { $0.isOverdue && !$0.isCompleted }
    }

    public var activeTodos: [MobileCalendarTodo] {
        let open = (monthView?.todos ?? []).filter { !$0.isCompleted }
        let filtered: [MobileCalendarTodo]
        if let selectedDateISO {
            filtered = open.filter { $0.dueDate == selectedDateISO }
        } else {
            filtered = open
        }
        return filtered.sorted { lhs, rhs in
            if lhs.isOverdue != rhs.isOverdue {
                return lhs.isOverdue && !rhs.isOverdue
            }
            switch (lhs.dueDate, rhs.dueDate) {
            case let (a?, b?) where a != b:
                return a < b
            case (_?, nil):
                return true
            case (nil, _?):
                return false
            default:
                return lhs.sortOrder < rhs.sortOrder
            }
        }
    }

    public var completedTodos: [MobileCalendarTodo] {
        let done = (monthView?.todos ?? []).filter(\.isCompleted)
        if let selectedDateISO {
            return done.filter { $0.dueDate == selectedDateISO }
        }
        return done
    }

    public var allMonthEvents: [MobileCalendarEvent] {
        monthView?.events ?? []
    }

    // MARK: - Loading & Navigation

    public func load(year: Int32? = nil, month: UInt32? = nil) async {
        if let year { displayedYear = year }
        if let month { displayedMonth = month }
        loadGeneration &+= 1
        let generation = loadGeneration
        isLoading = true
        errorMessage = nil

        do {
            let loaded = try await client.calendarMonth(
                year: displayedYear,
                month: displayedMonth,
                todayOverride: defaultTodayOverride
            )
            guard generation == loadGeneration else { return }
            monthView = loaded
            isLoading = false
        } catch {
            guard generation == loadGeneration else { return }
            CubbyLog.ui.error(
                "CalendarStore failed loading month: \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    public func goToPreviousMonth() async {
        let shifted = CubbyISODate.shiftMonth(year: displayedYear, month: displayedMonth, by: -1)
        selectedDateISO = nil
        await load(year: shifted.year, month: shifted.month)
    }

    public func goToNextMonth() async {
        let shifted = CubbyISODate.shiftMonth(year: displayedYear, month: displayedMonth, by: 1)
        selectedDateISO = nil
        await load(year: shifted.year, month: shifted.month)
    }

    public func jumpToToday() async {
        let todayISO = defaultTodayOverride ?? CubbyISODate.todayISO()
        if let parsed = CubbyISODate.parse(todayISO) {
            selectedDateISO = nil
            await load(year: Int32(parsed.year), month: UInt32(parsed.month))
        } else {
            await load()
        }
    }

    public func toggleDateSelection(_ isoDate: String) {
        if selectedDateISO == isoDate {
            selectedDateISO = nil
        } else {
            selectedDateISO = isoDate
        }
    }

    public func refresh() async {
        await load(year: displayedYear, month: displayedMonth)
    }

    // MARK: - Calendar Events

    var newEventDate: String {
        if let selectedDateISO { return selectedDateISO }
        let today = effectiveTodayISO
        if let date = CubbyISODate.parse(today), date.year == displayedYear, date.month == displayedMonth {
            return today
        }
        return CubbyISODate.format(year: Int(displayedYear), month: Int(displayedMonth), day: 1)
    }

    @discardableResult
    func saveEvent(_ draft: CalendarEventDraft) async throws -> MobileCalendarEvent {
        let input = draft.input
        let saved: MobileCalendarEvent
        if let original = draft.original {
            saved = try await client.updateCalendarEvent(
                UpdateMobileEventInput(
                    id: original.id, title: input.title,
                    startDate: input.startDate, endDate: input.endDate,
                    startTime: input.startTime, clearStartTime: input.startTime == nil,
                    endTime: input.endTime, clearEndTime: input.endTime == nil,
                    color: input.color, notes: input.notes, clearNotes: input.notes == nil
                )
            )
        } else {
            saved = try await client.createCalendarEvent(input)
        }
        if draft.original?.startDate != saved.startDate || draft.original?.endDate != saved.endDate,
           let date = CubbyISODate.parse(saved.startDate) {
            selectedDateISO = saved.startDate
            await load(year: Int32(date.year), month: UInt32(date.month))
        } else {
            await refresh()
        }
        onVaultDidMutate?()
        return saved
    }

    func deleteEvent(_ event: MobileCalendarEvent) async throws {
        try await client.deleteCalendarEvent(eventId: event.id, deleteLinkedTodos: false)
        await refresh()
        onVaultDidMutate?()
    }

    // MARK: - Todo Mutations

    public func toggleTodo(_ todo: MobileCalendarTodo) async {
        do {
            _ = try await client.toggleCalendarTodo(
                todoId: todo.id,
                completed: !todo.isCompleted
            )
            await load(year: displayedYear, month: displayedMonth)
            onVaultDidMutate?()
        } catch {
            CubbyLog.ui.error(
                "Failed toggling Todo id=\(todo.id, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
        }
    }

    @discardableResult
    public func createTodo(
        title: String,
        notes: String? = nil,
        dueDate: String? = nil,
        eventId: String? = nil
    ) async throws -> MobileCalendarTodo {
        let trimmedTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedNotes = notes?.trimmingCharacters(in: .whitespacesAndNewlines)
        let created = try await client.createCalendarTodo(
            CreateMobileTodoInput(
                title: trimmedTitle,
                notes: (trimmedNotes?.isEmpty == false) ? trimmedNotes : nil,
                dueDate: dueDate,
                eventId: eventId
            )
        )
        await load(year: displayedYear, month: displayedMonth)
        onVaultDidMutate?()
        return created
    }

    @discardableResult
    public func updateTodo(
        todoId: String,
        title: String,
        notes: String? = nil,
        dueDate: String? = nil,
        eventId: String? = nil
    ) async throws -> MobileCalendarTodo {
        let trimmedTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedNotes = notes?.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalizedNotes = (trimmedNotes?.isEmpty == false) ? trimmedNotes : nil
        let updated = try await client.updateCalendarTodo(
            UpdateMobileTodoInput(
                id: todoId,
                title: trimmedTitle,
                notes: normalizedNotes,
                clearNotes: normalizedNotes == nil,
                dueDate: dueDate,
                clearDueDate: dueDate == nil,
                eventId: eventId,
                clearEventId: eventId == nil
            )
        )
        await load(year: displayedYear, month: displayedMonth)
        onVaultDidMutate?()
        return updated
    }

    public func deleteTodo(todoId: String) async throws {
        try await client.deleteCalendarTodo(todoId: todoId)
        await load(year: displayedYear, month: displayedMonth)
        onVaultDidMutate?()
    }
}
