import CubbyClient
import Foundation

struct CalendarEventDraft: Identifiable {
    let id = UUID()
    let original: MobileCalendarEvent?
    var title: String
    var start: Date {
        didSet {
            if end < start || !multipleDays { end = start }
        }
    }
    var end: Date
    var multipleDays: Bool
    var allDay: Bool
    var startTime: Date
    var includeEndTime: Bool
    var endTime: Date
    var color: String
    var notes: String

    // Vault dates and clock times have no time zone. Keep the pickers and conversions
    // in GMT so a device time zone or daylight saving change cannot shift them.
    init(date: String, event: MobileCalendarEvent? = nil) {
        original = event
        title = event?.title ?? ""
        start = CubbyISODate.date(from: event?.startDate ?? date) ?? Date()
        end = event.flatMap { CubbyISODate.date(from: $0.endDate) } ?? start
        multipleDays = end != start
        allDay = event?.startTime == nil
        startTime = Self.clock(event?.startTime ?? "09:00")
        includeEndTime = event == nil || event?.endTime != nil
        endTime = Self.clock(event?.endTime ?? "10:00")
        color = event?.color ?? "sky"
        notes = event?.notes ?? ""
    }

    private static func clock(_ time: String) -> Date {
        let parts = time.split(separator: ":").compactMap { Int($0) }
        guard parts.count == 2 else { return Date(timeIntervalSinceReferenceDate: 0) }
        return Date(timeIntervalSinceReferenceDate: Double(parts[0] * 3600 + parts[1] * 60))
    }

    private static func timeString(_ date: Date) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        return String(format: "%02d:%02d", calendar.component(.hour, from: date), calendar.component(.minute, from: date))
    }

    var input: CreateMobileEventInput {
        let trimmedNotes = notes.trimmingCharacters(in: .whitespacesAndNewlines)
        return CreateMobileEventInput(
            title: title.trimmingCharacters(in: .whitespacesAndNewlines),
            startDate: CubbyISODate.todayISO(now: start, timeZone: .gmt),
            endDate: CubbyISODate.todayISO(now: multipleDays ? end : start, timeZone: .gmt),
            startTime: allDay ? nil : Self.timeString(startTime),
            endTime: allDay || !includeEndTime ? nil : Self.timeString(endTime),
            color: color,
            notes: trimmedNotes.isEmpty ? nil : trimmedNotes
        )
    }
}
