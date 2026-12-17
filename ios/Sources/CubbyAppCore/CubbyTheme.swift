import CubbyClient
import Foundation
import SwiftUI

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Primary navigation tabs for the 5-tab Cubby iOS Operate UI (`ADR-0016`, Phase 2).
public nonisolated enum CubbyTab: String, CaseIterable, Identifiable, Hashable, Sendable {
    case plan
    case classroom
    case gemini
    case library
    case calendar

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .plan: "Plan"
        case .classroom: "Class"
        case .gemini: "Gemini"
        case .library: "Library"
        case .calendar: "Calendar"
        }
    }

    public var systemImage: String {
        switch self {
        case .plan: "calendar.day.timeline.left"
        case .classroom: "person.2"
        case .gemini: "sparkles"
        case .library: "books.vertical"
        case .calendar: "calendar"
        }
    }
}

/// Top segmented control options inside the **Plan** tab (`Timetable` default | `Prep`).
public nonisolated enum PlanSegment: String, CaseIterable, Identifiable, Hashable, Sendable {
    case timetable
    case prep

    public var id: String { rawValue }

    public func segmentTitle(remainingPrepCount: Int) -> String {
        switch self {
        case .timetable:
            return "Timetable"
        case .prep:
            return remainingPrepCount > 0 ? "Prep · \(remainingPrepCount)" : "Prep"
        }
    }
}

/// Top segmented control options inside the **Class** tab (`Notes` | `Photos` | `Roster`).
public nonisolated enum ClassSegment: String, CaseIterable, Identifiable, Hashable, Sendable {
    case notes
    case photos
    case roster

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .notes: "Notes"
        case .photos: "Photos"
        case .roster: "Roster"
        }
    }
}

public extension MobileActivityCategory {
    nonisolated static var allOrdered: [MobileActivityCategory] {
        [.english, .ib, .art]
    }

    nonisolated var label: String {
        switch self {
        case .english: "English"
        case .ib: "IB"
        case .art: "Art"
        }
    }

    nonisolated var colorToken: String {
        switch self {
        case .english: "blue"
        case .ib: "violet"
        case .art: "amber"
        }
    }
}

/// Centralized semantic tokens, adaptive Mist Steel accent tint, SF Symbol helpers, and haptic utilities
/// supporting Light Mode, Dark Mode, Dynamic Type, and Reduce Motion (`ADR-0016`).
public enum CubbyTheme {
    /// Adaptive Mist Steel accent tint (`#4B728A` light / `#85AFC8` dark).
    public static var accent: Color {
        adaptiveColor(
            light: (0.294, 0.447, 0.541),
            dark: (0.522, 0.686, 0.784)
        )
    }

    /// Deeper Mist Steel emphasis tint (`#385A70` light / `#9BC0D6` dark) for high-contrast section headers.
    public static var accentEmphasis: Color {
        adaptiveColor(
            light: (0.220, 0.353, 0.439),
            dark: (0.608, 0.753, 0.839)
        )
    }

    /// High-contrast foreground on `CubbyTheme.accent` fills (`#FFFFFF` light / `#0F1C24` dark, >= 5:1 in both modes).
    public static var onAccent: Color {
        adaptiveColor(
            light: (1.0, 1.0, 1.0),
            dark: (0.059, 0.110, 0.141)
        )
    }

    /// Deep slate card surface (`#2B4657`) and icy mist foreground (`#B8D4E6`) for the active live-slot card.
    public static let accentDeepCard = Color(red: 0.169, green: 0.275, blue: 0.341)
    public static let accentSoftHighlight = Color(red: 0.722, green: 0.831, blue: 0.902)

    /// Primary app accent alias (now Mist Steel; kept so existing view references stay uniform).
    public static var emerald: Color { accent }

    /// High-contrast semantic amber/warning tint (`#B45309` light, >= 5:1 on white / `#F59E0B` dark)
    /// for missing-photo counts, uncovered parent-pick badges, and attention states.
    public static var warning: Color {
        adaptiveColor(
            light: (0.706, 0.325, 0.035),
            dark: (0.961, 0.620, 0.043)
        )
    }

    /// Subtle semantic warning capsule background.
    public static var warningTint: Color {
        warning.opacity(0.14)
    }

    /// High-contrast dark scrim used behind photo tile pills, selection rings, and report stars.
    public static let photoOverlayScrim = Color.black.opacity(0.72)

    /// Adaptive Muted Plum accent (`#6F5B7B` light / `#B19CC2` dark) used when previewing a
    /// non-today day in the **Timetable** so Today stays unmistakably Mist Steel.
    public static var previewAccent: Color {
        adaptiveColor(
            light: (0.435, 0.357, 0.482),
            dark: (0.694, 0.612, 0.761)
        )
    }

    /// Deeper Muted Plum emphasis tint (`#584664` light / `#C4B2D3` dark) for high-contrast
    /// non-today nav titles, buttons, and weekday section headers.
    public static var previewAccentEmphasis: Color {
        adaptiveColor(
            light: (0.345, 0.275, 0.392),
            dark: (0.769, 0.698, 0.827)
        )
    }

    /// Subtle Muted Plum wash applied to the pinned **Timetable** header when previewing another day.
    public static var previewHeaderTint: Color {
        previewAccent.opacity(0.08)
    }

    /// Literal emerald swatch used only for user-selected `"emerald"` / `"green"` / `"mint"` themes & events.
    private static let literalEmerald = Color(red: 0.063, green: 0.725, blue: 0.506)

    /// Marked `nonisolated` so the dynamic `UIColor`/`NSColor` provider closure does not inherit
    /// `@MainActor` isolation and trap when SwiftUI's `AsyncRenderer` resolves colors off-main.
    private nonisolated static func adaptiveColor(
        light: (Double, Double, Double),
        dark: (Double, Double, Double)
    ) -> Color {
        #if canImport(UIKit)
        Color(uiColor: UIColor { traits in
            if traits.userInterfaceStyle == .dark {
                return UIColor(red: dark.0, green: dark.1, blue: dark.2, alpha: 1.0)
            }
            return UIColor(red: light.0, green: light.1, blue: light.2, alpha: 1.0)
        })
        #elseif canImport(AppKit)
        Color(nsColor: NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            if isDark {
                return NSColor(srgbRed: dark.0, green: dark.1, blue: dark.2, alpha: 1.0)
            }
            return NSColor(srgbRed: light.0, green: light.1, blue: light.2, alpha: 1.0)
        })
        #else
        Color(red: light.0, green: light.1, blue: light.2)
        #endif
    }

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

    public static var tertiaryGroupedBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .tertiarySystemGroupedBackground)
        #else
        Color.secondary.opacity(0.12)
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
            return literalEmerald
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

    public static func triggerErrorHaptic() {
        #if canImport(UIKit)
        let generator = UINotificationFeedbackGenerator()
        generator.notificationOccurred(.error)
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

    public static func shortWeekdayLetter(for weekday: UInt8) -> String {
        switch weekday {
        case 1: "M"
        case 2: "T"
        case 3: "W"
        case 4: "T"
        case 5: "F"
        case 6: "S"
        case 7: "S"
        default: ""
        }
    }

    public static func shortWeekdayLabel(from isoDate: String) -> String {
        guard let parsed = parse(isoDate) else { return "" }
        let weekday = isoWeekday(year: parsed.year, month: parsed.month, day: parsed.day)
        return shortWeekdayLabel(for: UInt8(weekday))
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

    public static func shiftDays(_ isoDate: String, by days: Int) -> String {
        guard let base = date(from: isoDate) else { return isoDate }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0) ?? .current
        guard let shifted = calendar.date(byAdding: .day, value: days, to: base) else {
            return isoDate
        }
        let components = calendar.dateComponents([.year, .month, .day], from: shifted)
        return format(
            year: components.year ?? 2026,
            month: components.month ?? 1,
            day: components.day ?? 1
        )
    }

    public static func mondayOfWeek(containing isoDate: String) -> String {
        guard let parsed = parse(isoDate) else { return isoDate }
        let weekday = isoWeekday(year: parsed.year, month: parsed.month, day: parsed.day)
        return shiftDays(isoDate, by: -(weekday - 1))
    }

    public static func fullWeekdayLabel(for weekday: UInt8) -> String {
        switch weekday {
        case 1: "Monday"
        case 2: "Tuesday"
        case 3: "Wednesday"
        case 4: "Thursday"
        case 5: "Friday"
        case 6: "Saturday"
        case 7: "Sunday"
        default: ""
        }
    }

    public static func weekdayRangeLabel(weekStartISO: String, lastWeekday: UInt8 = 5) -> String {
        let clampedOffset = max(0, min(6, Int(lastWeekday) - 1))
        let endISO = shiftDays(weekStartISO, by: clampedOffset)
        guard let start = parse(weekStartISO), let end = parse(endISO) else {
            return weekStartISO
        }
        let startReadable = readableDateLabel(from: weekStartISO)
        if start.month == end.month {
            return "\(startReadable) – \(end.day)"
        }
        return "\(startReadable) – \(readableDateLabel(from: endISO))"
    }

    public static func formatByteCount(_ bytes: Int64) -> String {
        let formatter = ByteCountFormatter()
        formatter.countStyle = .file
        return formatter.string(fromByteCount: max(0, bytes))
    }
}

extension View {
    /// Renders a top-level tab title left-aligned on the same row as the trailing toolbar pill,
    /// eliminating the large-title vertical gap while preserving `.navigationTitle` for back
    /// buttons and UI accessibility queries.
    func compactTabNavigationTitle(_ title: String) -> some View {
        self
            .navigationTitle(title)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Color.clear
                        .frame(width: 1, height: 1)
                        .accessibilityHidden(true)
                }
                compactLeadingTabTitleItem(title)
            }
            #endif
    }

    #if os(iOS)
    @ToolbarContentBuilder
    private func compactLeadingTabTitleItem(_ title: String) -> some ToolbarContent {
        if #available(iOS 26.0, *) {
            ToolbarItem(placement: .topBarLeading) {
                Text(title)
                    .font(.title2.weight(.bold))
                    .foregroundStyle(.primary)
                    .fixedSize()
                    .accessibilityAddTraits(.isHeader)
            }
            .sharedBackgroundVisibility(.hidden)
        } else {
            ToolbarItem(placement: .topBarLeading) {
                Text(title)
                    .font(.title2.weight(.bold))
                    .foregroundStyle(.primary)
                    .fixedSize()
                    .accessibilityAddTraits(.isHeader)
            }
        }
    }
    #endif
}
