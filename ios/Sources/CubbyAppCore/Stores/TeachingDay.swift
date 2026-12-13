import CubbyClient
import Foundation

/// Local wall-clock minutes match the Vault's HH:mm timetable, including per-day overrides.
struct TeachingDay {
    struct Period: Identifiable {
        let slot: MobileTodaySlot
        let start: Int
        let end: Int?
        var id: String { slot.weekRowId }

        init?(_ slot: MobileTodaySlot) {
            self.slot = slot
            let override = slot.timeOverride?.split { $0 == "–" || $0 == "-" }
            let startText = override?.first.map(String.init) ?? slot.startTime
            let endText = override.map { $0.dropFirst().first.map(String.init) } ?? slot.endTime
            guard let start = Self.minutes(startText) else { return nil }
            self.start = start
            self.end = endText.flatMap(Self.minutes).flatMap { $0 > start ? $0 : nil }
        }

        private static func minutes(_ text: String) -> Int? {
            let parts = text.split(separator: ":")
            guard parts.count == 2, let h = Int(parts[0]), let m = Int(parts[1]),
                  (0..<24).contains(h), (0..<60).contains(m) else { return nil }
            return h * 60 + m
        }
    }

    let minute: Int
    var current: [Period] = []
    var next: Period?
    var later: [MobileTodaySlot] = []
    var earlier: [MobileTodaySlot] = []
    var other: [MobileTodaySlot] = []

    init(slots: [MobileTodaySlot], minute: Int) {
        self.minute = minute
        let periods = slots.compactMap(Period.init).sorted { $0.start < $1.start }
        other = slots.filter { Period($0) == nil }
        for (index, period) in periods.enumerated() {
            let slot = period.slot
            guard !slot.items.isEmpty || slot.freeformNote?.isEmpty == false else {
                other.append(slot)
                continue
            }
            // A start-only Slot stays current until the next row. Never invent a countdown.
            let end = period.end ?? periods.dropFirst(index + 1).first { $0.start > period.start }?.start
            if period.start > minute {
                if next == nil { next = period } else { later.append(slot) }
            } else if let end, minute >= end {
                earlier.append(slot)
            } else {
                current.append(period)
            }
        }
    }
}

extension MobileTodaySlot {
    var displayTime: String {
        if let timeOverride { return timeOverride }
        if let endTime, !endTime.isEmpty { return "\(startTime)–\(endTime)" }
        return startTime
    }
}
