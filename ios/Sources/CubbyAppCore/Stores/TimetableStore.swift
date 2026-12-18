import CubbyClient
import Foundation
import Observation
import os

/// `@Observable` `@MainActor` store powering Tab 1 (**Timetable**): Today-first vertical view,
/// active-day readiness strip, weekend *"Preview Monday"* & Day-Off prompts, collapsible **Morning
/// Props**, chronological **Slots**, and the **Prep Checklist** detent sheet (`ADR-0016`, Ticket 10).
@Observable
public final class TimetableStore {
    public private(set) var todayView: TodayView?
    public private(set) var selectedDateISO: String?
    public private(set) var isLoading = false
    public private(set) var errorMessage: String?

    var morningPropsExpanded = false

    public var onVaultDidMutate: (@MainActor () -> Void)?

    private var client: CubbyClient
    private let defaultTodayOverride: String?
    private var loadGeneration: UInt64 = 0

    public init(
        client: CubbyClient,
        defaultTodayOverride: String? = nil,
        onVaultDidMutate: (@MainActor () -> Void)? = nil
    ) {
        self.client = client
        self.defaultTodayOverride = defaultTodayOverride
        self.selectedDateISO = defaultTodayOverride
        self.onVaultDidMutate = onVaultDidMutate
    }

    public func attachClient(_ newClient: CubbyClient) {
        self.client = newClient
        loadGeneration &+= 1
        morningPropsExpanded = false
        todayView = nil
        selectedDateISO = defaultTodayOverride
        errorMessage = nil
    }

    public var activeDateISO: String {
        todayView?.date ?? selectedDateISO ?? defaultTodayOverride ?? CubbyISODate.todayISO()
    }

    public var effectiveTodayISO: String {
        defaultTodayOverride ?? CubbyISODate.todayISO()
    }

    public var isViewingToday: Bool {
        guard let todayView else { return true }
        return todayView.date == effectiveTodayISO
    }

    public var isScheduledTeachingDay: Bool {
        guard let todayView else { return false }
        if todayView.isDayOff { return false }
        if !todayView.isWeekend { return true }
        return !todayView.slots.isEmpty
            || todayView.weekReadinessStrip.contains { $0.weekday == todayView.weekday }
    }

    public var shouldShowWeekendPreviewPrompt: Bool {
        guard let todayView else { return false }
        return todayView.isWeekend && !todayView.isDayOff && !isScheduledTeachingDay
    }

    public var dayOffBannerReason: String? {
        guard let todayView, todayView.isDayOff else { return nil }
        let trimmed = todayView.dayOffReason?.trimmingCharacters(in: .whitespacesAndNewlines)
        if let trimmed, !trimmed.isEmpty {
            return trimmed
        }
        return "No classes scheduled"
    }

    // MARK: - Loading & Navigation

    public func load(dateOverride: String? = nil) async {
        let targetDate = dateOverride ?? selectedDateISO ?? defaultTodayOverride
        selectedDateISO = targetDate
        loadGeneration &+= 1
        let generation = loadGeneration
        isLoading = true
        errorMessage = nil

        do {
            let loaded = try await client.today(dateOverride: targetDate)
            guard generation == loadGeneration else { return }
            if todayView?.date != loaded.date { morningPropsExpanded = false }
            todayView = loaded
            isLoading = false
        } catch {
            guard generation == loadGeneration else { return }
            CubbyLog.ui.error(
                "TimetableStore failed loading today view: \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    public func selectDate(_ isoDate: String) async {
        selectedDateISO = isoDate
        await load(dateOverride: isoDate)
    }

    public func jumpToToday() async {
        selectedDateISO = defaultTodayOverride
        await load(dateOverride: defaultTodayOverride)
    }

    public func shiftWeek(by deltaWeeks: Int) async {
        let shifted = CubbyISODate.shiftDays(activeDateISO, by: deltaWeeks * 7)
        if shifted == effectiveTodayISO {
            await jumpToToday()
        } else {
            await selectDate(shifted)
        }
    }

    /// Jumps straight to `nextMondayDate` from a weekend or Day-Off banner.
    public func jumpToMondayPreview() async {
        guard let nextMonday = todayView?.nextMondayDate, !nextMonday.isEmpty else {
            return
        }
        CubbyLog.ui.info("Jumping Timetable to Monday preview date=\(nextMonday, privacy: .public)")
        await selectDate(nextMonday)
    }

    public func refresh() async {
        await load(dateOverride: selectedDateISO ?? defaultTodayOverride)
    }
}
