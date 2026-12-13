import CubbyClient
import Foundation
import SwiftUI

#if canImport(UIKit)
import UIKit
#endif

/// Primary navigation tabs for the 4-tab Cubby iOS Operate UI (`ADR-0016`, Ticket 10).
public nonisolated enum CubbyTab: String, CaseIterable, Identifiable, Hashable, Sendable {
    case timetable
    case gemini
    case library
    case calendar

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .timetable: "Timetable"
        case .gemini: "Gemini"
        case .library: "Library"
        case .calendar: "Calendar"
        }
    }

    public var systemImage: String {
        switch self {
        case .timetable: "calendar.day.timeline.left"
        case .gemini: "sparkles"
        case .library: "books.vertical"
        case .calendar: "calendar"
        }
    }
}

/// Centralized semantic tokens, single Cubby Emerald tint, SF Symbol helpers, and haptic utilities
/// supporting Light Mode, Dark Mode, Dynamic Type, and Reduce Motion (`ADR-0016`).
public enum CubbyTheme {
    /// Single Cubby Emerald accent tint (`#10B981`).
    public static let emerald = Color(red: 0.063, green: 0.725, blue: 0.506)

    public static var primaryBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .systemBackground)
        #else
        Color(nsColor: .windowBackgroundColor)
        #endif
    }

    public static var secondaryBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }

    public static var groupedBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .systemGroupedBackground)
        #else
        Color(nsColor: .windowBackgroundColor)
        #endif
    }

    public static var secondaryGroupedBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemGroupedBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }

    public static var separator: Color {
        #if canImport(UIKit)
        Color(uiColor: .separator)
        #else
        Color.secondary.opacity(0.25)
        #endif
    }

    /// Maps Cubby Theme and Calendar Event color identifiers (named palette or hex string) into
    /// crisp, legible SwiftUI colors in both Light and Dark Mode.
    public static func color(for token: String) -> Color {
        let normalized = token.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        switch normalized {
        case "emerald", "green", "mint":
            return emerald
        case "sky", "blue", "cerulean":
            return .blue
        case "teal", "cyan":
            return .teal
        case "amber", "yellow", "gold", "orange":
            return .orange
        case "rose", "red", "coral", "pink":
            return .pink
        case "violet", "purple", "indigo":
            return .indigo
        case "brown", "earth":
            return .brown
        case "slate", "gray", "grey":
            return .secondary
        default:
            if let hexColor = parseHexColor(normalized) {
                return hexColor
            }
            return emerald
        }
    }

    public static func symbolName(for assetKind: MobileAssetKind) -> String {
        switch assetKind {
        case .pdf: "doc.richtext"
        case .office: "doc.text"
        case .image: "photo"
        case .audio: "waveform"
        case .text: "note.text"
        case .other: "doc"
        }
    }

    public static func kindLabel(for assetKind: MobileAssetKind) -> String {
        switch assetKind {
        case .pdf: "PDF"
        case .office: "Document"
        case .image: "Image"
        case .audio: "Audio"
        case .text: "Text Note"
        case .other: "File"
        }
    }

    public static func symbolName(forThemeIcon icon: String) -> String {
        let normalized = icon.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        switch normalized {
        case "sparkles", "star": return "sparkles"
        case "music", "song", "songs": return "music.note"
        case "book", "books", "reading": return "book.fill"
        case "leaf", "nature", "seasons": return "leaf.fill"
        case "sun", "weather": return "sun.max.fill"
        case "paw", "animals": return "pawprint.fill"
        case "palette", "art", "craft": return "paintpalette.fill"
        case "globe", "world": return "globe.americas.fill"
        case "heart", "senses": return "heart.fill"
        case "flask", "science": return "flask.fill"
        case "snowflake", "winter", "christmas": return "snowflake"
        default: return "folder.fill"
        }
    }

    public static func triggerLightImpactHaptic() {
        #if canImport(UIKit)
        let generator = UIImpactFeedbackGenerator(style: .light)
        generator.impactOccurred()
        #endif
    }

    public static func triggerSelectionHaptic() {
        #if canImport(UIKit)
        let generator = UISelectionFeedbackGenerator()
        generator.selectionChanged()
        #endif
    }

    public static func triggerSuccessHaptic() {
        #if canImport(UIKit)
        let generator = UINotificationFeedbackGenerator()
        generator.notificationOccurred(.success)
        #endif
    }

    private static func parseHexColor(_ raw: String) -> Color? {
        var hex = raw
        if hex.hasPrefix("#") {
            hex.removeFirst()
        }
        guard hex.count == 6, let value = UInt64(hex, radix: 16) else {
            return nil
        }
        let red = Double((value & 0xFF0000) >> 16) / 255.0
        let green = Double((value & 0x00FF00) >> 8) / 255.0
        let blue = Double(value & 0x0000FF) / 255.0
        return Color(red: red, green: green, blue: blue)
    }
}

/// Deterministic Gregorian ISO date (`YYYY-MM-DD`) utilities for **Timetable** and **Calendar**.
public nonisolated enum CubbyISODate: Sendable {
    public static func todayISO(now: Date = Date(), timeZone: TimeZone = .current) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        let components = calendar.dateComponents([.year, .month, .day], from: now)
        let year = components.year ?? 2026
        let month = components.month ?? 1
        let day = components.day ?? 1
        return format(year: year, month: month, day: day)
    }

    public static func parse(_ isoDate: String) -> (year: Int, month: Int, day: Int)? {
        let parts = isoDate.split(separator: "-")
        guard parts.count == 3,
              let year = Int(parts[0]),
              let month = Int(parts[1]),
              let day = Int(parts[2]),
              (1 ... 12).contains(month),
              (1 ... 31).contains(day)
        else {
            return nil
        }
        return (year, month, day)
    }

    public static func date(from isoDate: String) -> Date? {
        guard let parsed = parse(isoDate) else { return nil }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0) ?? .current
        var components = DateComponents()
        components.year = parsed.year
        components.month = parsed.month
        components.day = parsed.day
        components.hour = 12
        return calendar.date(from: components)
    }

    public static func format(year: Int, month: Int, day: Int) -> String {
        let y = String(format: "%04d", year)
        let m = String(format: "%02d", month)
        let d = String(format: "%02d", day)
        return "\(y)-\(m)-\(d)"
    }

    public static func shortDayNumber(from isoDate: String) -> String {
        guard let parsed = parse(isoDate) else { return "" }
        return "\(parsed.day)"
    }

    public static func monthYearTitle(year: Int32, month: UInt32) -> String {
        let monthNames = [
            "January", "February", "March", "April", "May", "June",
            "July", "August", "September", "October", "November", "December",
        ]
        let idx = Int(month) - 1
        guard monthNames.indices.contains(idx) else {
            return "\(year)-\(month)"
        }
        return "\(monthNames[idx]) \(year)"
    }

    public static func readableDateLabel(from isoDate: String) -> String {
        guard let parsed = parse(isoDate) else { return isoDate }
        let shortMonths = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun",
            "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]
        let idx = parsed.month - 1
        guard shortMonths.indices.contains(idx) else { return isoDate }
        return "\(shortMonths[idx]) \(parsed.day)"
    }

    public static func shortWeekdayLabel(for weekday: UInt8) -> String {
        switch weekday {
        case 1: "Mon"
        case 2: "Tue"
        case 3: "Wed"
        case 4: "Thu"
        case 5: "Fri"
        case 6: "Sat"
        case 7: "Sun"
        default: ""
        }
    }

    /// Returns 1 = Monday ... 7 = Sunday for the given Gregorian year/month/day.
    public static func isoWeekday(year: Int, month: Int, day: Int) -> Int {
        guard let date = date(from: format(year: year, month: month, day: day)) else { return 1 }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0) ?? .current
        let foundationWeekday = calendar.component(.weekday, from: date) // 1 = Sun, 2 = Mon ... 7 = Sat
        return foundationWeekday == 1 ? 7 : (foundationWeekday - 1)
    }

    public static func daysInMonth(year: Int, month: Int) -> Int {
        guard let firstDay = date(from: format(year: year, month: month, day: 1)) else { return 30 }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0) ?? .current
        return calendar.range(of: .day, in: .month, for: firstDay)?.count ?? 30
    }

    public static func shiftMonth(year: Int32, month: UInt32, by delta: Int) -> (year: Int32, month: UInt32) {
        let totalMonths = Int(year) * 12 + (Int(month) - 1) + delta
        let newYear = Int32(floor(Double(totalMonths) / 12.0))
        let newMonthZeroBased = ((totalMonths % 12) + 12) % 12
        return (newYear, UInt32(newMonthZeroBased + 1))
    }

    public static func formatByteCount(_ bytes: Int64) -> String {
        let formatter = ByteCountFormatter()
        formatter.countStyle = .file
        return formatter.string(fromByteCount: max(0, bytes))
    }
}
