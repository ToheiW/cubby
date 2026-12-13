@testable import CubbyAppCore
import CubbyClient
import Foundation
import Testing

struct CalendarEventTests {
    @Test func eventLifecycle() async throws {
        let temp = try OperateTestTempDir(prefix: "calendar-events")
        defer { temp.cleanup() }
        let client = try await CubbyClient.openOrCreate(at: temp.url)
        var mutations = 0
        let store = CalendarStore(client: client, todayOverride: "2026-12-13") { mutations += 1 }
        await store.load()
        #expect(store.newEventDate == "2026-12-13")
        await store.goToNextMonth()
        #expect(store.newEventDate == "2027-01-01")
        await store.goToPreviousMonth()
        store.toggleDateSelection("2026-12-20")
        var draft = CalendarEventDraft(date: store.newEventDate)
        #expect(draft.allDay)
        draft.title = " Staff meeting "
        draft.notes = "Room 1"
        draft.multipleDays = true
        draft.end = try #require(CubbyISODate.date(from: "2026-12-22"))
        draft.allDay = false
        draft.color = "lime"
        let event = try await store.saveEvent(draft)
        #expect(event.title == "Staff meeting")
        #expect(event.startDate == "2026-12-20")
        #expect(event.startTime == "09:00")
        #expect(event.endTime == "10:00")
        #expect(event.notes == "Room 1")
        #expect(event.color == "lime")
        #expect(store.monthGridDays.first { $0.isoDate == "2026-12-22" }?.marker?.eventCount == 1)
        let todo = try await store.createTodo(title: "Prepare", dueDate: "2026-12-18", eventId: event.id)

        var edit = CalendarEventDraft(date: store.newEventDate, event: event)
        #expect(edit.input == draft.input)
        edit.multipleDays = false
        edit.start = try #require(CubbyISODate.date(from: "2027-01-08"))
        edit.title = "New meeting"
        edit.notes = ""
        edit.allDay = true
        let moved = try await store.saveEvent(edit)
        #expect(moved.id == event.id)
        #expect(moved.endDate == "2027-01-08")
        #expect(moved.startTime == nil && moved.endTime == nil && moved.notes == nil)
        #expect(store.selectedDateISO == "2027-01-08")
        #expect(store.displayedMonth == 1 && store.displayedYear == 2027)
        #expect(store.visibleEvents.map(\.title) == ["New meeting"])
        let december = try await client.calendarMonth(year: 2026, month: 12, todayOverride: "2026-12-13")
        #expect(december.todos.first?.dueDate == "2026-12-18")
        #expect(december.todos.first?.eventId == event.id)
        try await store.deleteEvent(moved)
        #expect(store.visibleEvents.isEmpty)
        await store.goToPreviousMonth()
        let kept = try #require(store.activeTodos.first { $0.id == todo.id })
        #expect(kept.eventId == nil && kept.dueDate == "2026-12-18")
        #expect(mutations == 4)
    }
}
