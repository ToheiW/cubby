import CubbyClient
import Foundation

/// Pure, testable helpers for jumping to and aggregating **Tomorrow preview** data
/// (date calculation, week-boundary rollover, chronological **Slots**, required **Props**,
/// and outstanding **Prep Steps** scoped to tomorrow's scheduled **Assets**).
public nonisolated enum TomorrowPreviewPlanner: Sendable {
    /// Returns the Gregorian ISO date (`YYYY-MM-DD`) immediately after `todayISO`.
    public static func tomorrowISO(from todayISO: String) -> String {
        CubbyISODate.shiftDays(todayISO, by: 1)
    }

    /// Returns the Monday ISO date (`YYYY-MM-DD`) of the Timetable Week containing `isoDate`.
    public static func weekStartISO(for isoDate: String) -> String {
        CubbyISODate.mondayOfWeek(containing: isoDate)
    }

    /// Returns `true` when `targetISO` falls in a different Monday–Sunday Timetable Week than `todayISO`.
    public static func crossesWeekBoundary(todayISO: String, targetISO: String) -> Bool {
        weekStartISO(for: todayISO) != weekStartISO(for: targetISO)
    }

    /// Returns `true` when `activeDateISO` is the calendar day immediately after `todayISO`.
    public static func isViewingTomorrow(activeDateISO: String, todayISO: String) -> Bool {
        activeDateISO == tomorrowISO(from: todayISO)
    }

    /// Returns chronological **Slots** for a day, ordering by parsed start time while
    /// preserving original order for tied or unparseable times.
    public static func orderedSlots(from day: TodayView) -> [MobileTodaySlot] {
        let indexed = day.slots.enumerated().map { index, slot in
            (index: index, slot: slot, start: startMinute(of: slot))
        }
        return indexed.sorted { lhs, rhs in
            switch (lhs.start, rhs.start) {
            case let (l?, r?) where l != r:
                return l < r
            case (_?, nil):
                return true
            case (nil, _?):
                return false
            default:
                return lhs.index < rhs.index
            }
        }
        .map(\.slot)
    }

    private static func startMinute(of slot: MobileTodaySlot) -> Int? {
        let overrideStart = slot.timeOverride?
            .split { $0 == "–" || $0 == "-" }
            .first
            .map { String($0).trimmingCharacters(in: .whitespaces) }
        let startText = overrideStart ?? slot.startTime
        let parts = startText.split(separator: ":")
        guard parts.count == 2,
              let hour = Int(parts[0]),
              let minute = Int(parts[1]),
              (0..<24).contains(hour),
              (0..<60).contains(minute)
        else {
            return nil
        }
        return hour * 60 + minute
    }

    /// Returns required **Props** scoped to the day's scheduled **Slots**, omitting blank labels.
    public static func requiredProps(from day: TodayView) -> [MobileMorningProp] {
        day.morningProps.filter { !$0.label.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }

    /// Returns **Assets** scheduled on `weekday` that still have at least one incomplete
    /// **Prep Step** (excluding `alreadyMade`, `prepNoPrepNeeded`, and already-ready items).
    public static func outstandingPrepItems(
        from checklist: PrepChecklistView?,
        forWeekday weekday: UInt8
    ) -> [MobilePrepChecklistItem] {
        guard let checklist else { return [] }
        return checklist.items
            .filter { item in
                guard item.scheduledWeekdays.contains(weekday) else { return false }
                guard !item.alreadyMade, !item.prepNoPrepNeeded, !item.isReady else { return false }
                return item.steps.contains { !$0.isCompleted && !$0.satisfiedByAlreadyMade }
            }
            .sorted { lhs, rhs in
                let leftTime = lhs.placements.first(where: { $0.weekday == weekday })?.timeLabel ?? ""
                let rightTime = rhs.placements.first(where: { $0.weekday == weekday })?.timeLabel ?? ""
                if leftTime != rightTime {
                    if leftTime.isEmpty { return false }
                    if rightTime.isEmpty { return true }
                    return leftTime < rightTime
                }
                return lhs.title.localizedCaseInsensitiveCompare(rhs.title) == .orderedAscending
            }
    }

    /// Total number of remaining incomplete, non-`satisfiedByAlreadyMade` **Prep Steps** across `items`.
    public static func outstandingPrepStepCount(in items: [MobilePrepChecklistItem]) -> Int {
        items.reduce(into: 0) { total, item in
            guard !item.alreadyMade, !item.prepNoPrepNeeded else { return }
            total += item.steps.filter { !$0.isCompleted && !$0.satisfiedByAlreadyMade }.count
        }
    }

    /// Returns the next teaching day ISO date hint when `day` is a Day Off or non-teaching weekend:
    /// checks `day.weekReadinessStrip` for the next non-day-off teaching day later in the same week
    /// first, then falls back to `day.nextMondayDate` when it differs from `day.date`.
    public static func nextTeachingDayDate(for day: TodayView) -> String? {
        let isNonTeachingWeekend = day.isWeekend && day.slots.isEmpty
        guard day.isDayOff || isNonTeachingWeekend else { return nil }
        if let sameWeekNext = day.weekReadinessStrip
            .filter({ $0.date > day.date && !$0.isDayOff })
            .min(by: { $0.date < $1.date })
        {
            return sameWeekNext.date
        }
        guard !day.nextMondayDate.isEmpty, day.nextMondayDate != day.date else { return nil }
        return day.nextMondayDate
    }

    /// Returns the primary **Lesson** or placement context subtitle for a prep item on `weekday`.
    public static func prepContextLabel(
        for item: MobilePrepChecklistItem,
        weekday: UInt8
    ) -> String? {
        let placement = item.placements.first(where: { $0.weekday == weekday }) ?? item.placements.first
        var parts: [String] = []
        if let time = placement?.timeLabel?.trimmingCharacters(in: .whitespacesAndNewlines),
           !time.isEmpty
        {
            parts.append(time)
        }
        if let source = placement?.sourceTitle.trimmingCharacters(in: .whitespacesAndNewlines),
           !source.isEmpty
        {
            parts.append(source)
        } else if !item.sourceTitles.isEmpty {
            parts.append(item.sourceTitles.joined(separator: " · "))
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}
