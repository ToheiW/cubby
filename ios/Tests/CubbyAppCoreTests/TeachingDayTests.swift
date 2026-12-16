@testable import CubbyAppCore
import CubbyClient
import Testing

struct TeachingDayTests {
    private func slot(_ id: String, _ start: String, _ end: String?, override: String? = nil,
                      note: String? = "Read aloud") -> MobileTodaySlot {
        MobileTodaySlot(weekRowId: id, startTime: start, endTime: end, timeOverride: override,
                        effectiveLabel: nil, effectiveNoPlanNeeded: false, freeformNote: note, items: [])
    }

    @Test func lessonBoundariesAndBreaks() {
        let rows = [slot("b", "09:40", "10:10"), slot("a", "09:00", "09:30")]
        func day(_ minute: Int) -> TeachingDay { TeachingDay(slots: rows, minute: 540 + minute) }
        #expect(day(-1).current.isEmpty)
        #expect(day(-1).next?.id == "a")
        #expect(day(-1).later == [rows[0]])
        #expect(day(0).current.map(\.id) == ["a"])
        #expect(day(29).next?.id == "b")
        #expect(day(30).current.isEmpty)
        #expect(day(34).earlier == [rows[1]])
        #expect(day(34).next?.id == "b")
        #expect(day(40).current.map(\.id) == ["b"])
        #expect(day(70).current.isEmpty)
        #expect(day(70).next == nil)
        #expect(day(70).earlier == Array(rows.reversed()))
    }

    @Test func overridesReorderLessonsAndRespectOverlaps() {
        let rows = [slot("a", "08:00", "08:30", override: "10:00–10:45"),
                    slot("b", "09:40", "10:10"), slot("c", "10:30", "11:00", override: "11:10-11:30")]
        let day = TeachingDay(slots: rows, minute: 605)
        #expect(day.current.map(\.id) == ["b", "a"])
        #expect(day.current.map(\.end) == [610, 645])
        #expect(day.next?.start == 670)
        #expect(day.next?.end == 690)
    }

    @Test func startOnlyAndUnplannedRows() {
        let rows = [slot("a", "08:00", "08:30", override: "09:00"),
                    slot("break", "09:30", nil, note: nil), slot("b", "09:40", nil)]
        let active = TeachingDay(slots: rows, minute: 550)
        #expect(active.current.map(\.id) == ["a"])
        #expect(active.current.first?.end == nil)
        #expect(active.next?.id == "b")
        #expect(active.other == [rows[1]])
        #expect(TeachingDay(slots: rows, minute: 570).current.isEmpty)
        #expect(TeachingDay(slots: rows, minute: 580).current.map(\.id) == ["b"])
    }

    @Test func dayOrientationFormattingAndWeekdayLetters() {
        #expect(
            TimetableDayOrientation.compactPreviewTitle(
                isoDate: "2026-12-18",
                fallbackDayName: "Friday"
            ) == "Fri · Dec 18"
        )
        #expect(
            TimetableDayOrientation.compactPreviewTitle(
                isoDate: "invalid",
                fallbackDayName: "Monday"
            ) == "Monday · invalid"
        )
        #expect(
            TimetableDayOrientation.sectionTitle("Slots", dayName: "Friday", isViewingToday: true)
                == "Slots"
        )
        #expect(
            TimetableDayOrientation.sectionTitle("Slots", dayName: "Friday", isViewingToday: false)
                == "Friday Slots"
        )
        #expect(
            TimetableDayOrientation.sectionTitle(
                "Calendar Events",
                dayName: "Thursday",
                isViewingToday: false
            ) == "Thursday Calendar Events"
        )
        #expect((1 ... 5).map { CubbyISODate.shortWeekdayLetter(for: UInt8($0)) } == ["M", "T", "W", "T", "F"])
        #expect(CubbyISODate.shortWeekdayLabel(from: "2026-12-16") == "Wed")
    }
}
