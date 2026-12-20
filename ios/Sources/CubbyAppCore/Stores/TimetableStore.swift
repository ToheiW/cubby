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
    public private(set) var dayPrepChecklist: PrepChecklistView?
    public private(set) var selectedDateISO: String?
    public private(set) var isLoading = false
    public private(set) var errorMessage: String?
    public private(set) var pendingPrepAssetIds: Set<String> = []
    public private(set) var prepErrorMessage: String?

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
        dayPrepChecklist = nil
        selectedDateISO = defaultTodayOverride
        errorMessage = nil
        pendingPrepAssetIds = []
        prepErrorMessage = nil
    }

    public var activeDateISO: String {
        todayView?.date ?? selectedDateISO ?? defaultTodayOverride ?? CubbyISODate.todayISO()
    }

    public var effectiveTodayISO: String {
        defaultTodayOverride ?? CubbyISODate.todayISO()
    }

    public var tomorrowISO: String {
        TomorrowPreviewPlanner.tomorrowISO(from: effectiveTodayISO)
    }

    public var tomorrowCrossesWeekBoundary: Bool {
        TomorrowPreviewPlanner.crossesWeekBoundary(todayISO: effectiveTodayISO, targetISO: tomorrowISO)
    }

    public var isViewingToday: Bool {
        guard let todayView else { return true }
        return todayView.date == effectiveTodayISO
    }

    public var isViewingTomorrow: Bool {
        guard let todayView else { return false }
        return TomorrowPreviewPlanner.isViewingTomorrow(
            activeDateISO: todayView.date,
            todayISO: effectiveTodayISO
        )
    }

    public var orderedSlotsForActiveDay: [MobileTodaySlot] {
        guard let todayView else { return [] }
        return TomorrowPreviewPlanner.orderedSlots(from: todayView)
    }

    public var requiredPropsForActiveDay: [MobileMorningProp] {
        guard let todayView else { return [] }
        return TomorrowPreviewPlanner.requiredProps(from: todayView)
    }

    /// Outstanding **Prep Steps** scoped to the active day's scheduled **Assets**, guarded so
    /// stale checklists from a different **Timetable Week** are never displayed.
    public var outstandingPrepItemsForActiveDay: [MobilePrepChecklistItem] {
        guard let todayView,
              let checklist = dayPrepChecklist,
              checklist.weekStartDate == todayView.weekStartDate
        else {
            return []
        }
        return TomorrowPreviewPlanner.outstandingPrepItems(
            from: checklist,
            forWeekday: todayView.weekday
        )
    }

    public var outstandingPrepStepCountForActiveDay: Int {
        TomorrowPreviewPlanner.outstandingPrepStepCount(in: outstandingPrepItemsForActiveDay)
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
            let viewingTomorrow = TomorrowPreviewPlanner.isViewingTomorrow(
                activeDateISO: loaded.date,
                todayISO: effectiveTodayISO
            )
            if todayView?.date != loaded.date {
                morningPropsExpanded = viewingTomorrow
            }
            todayView = loaded
            prepErrorMessage = nil

            if viewingTomorrow {
                do {
                    let loadedChecklist = try await client.prepChecklist(
                        weekDate: loaded.weekStartDate,
                        todayOverride: defaultTodayOverride
                    )
                    guard generation == loadGeneration else { return }
                    dayPrepChecklist = loadedChecklist
                } catch {
                    guard generation == loadGeneration else { return }
                    CubbyLog.ui.error(
                        "TimetableStore failed loading week prep checklist: \(error.localizedDescription, privacy: .public)"
                    )
                    dayPrepChecklist = nil
                    prepErrorMessage = error.localizedDescription
                }
            } else {
                dayPrepChecklist = nil
            }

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

    /// Jumps straight to tomorrow's date, rolling across week boundaries into the next
    /// **Timetable Week** when today is Sunday.
    public func jumpToTomorrowPreview() async {
        let target = tomorrowISO
        CubbyLog.ui.info("Jumping Timetable to Tomorrow preview date=\(target, privacy: .public)")
        await selectDate(target)
    }

    /// Toggles a **Prep Step** for an **Asset** in the active day's **Timetable Week**, updating
    /// both the day's prep checklist and the `TodayView` slot readiness indicators.
    @discardableResult
    public func togglePrepStepForActiveDay(assetId: String, step: String) async -> Bool {
        guard let todayView,
              let checklist = dayPrepChecklist,
              checklist.weekStartDate == todayView.weekStartDate
        else {
            return false
        }
        guard !pendingPrepAssetIds.contains(assetId) else { return false }
        pendingPrepAssetIds.insert(assetId)
        defer { pendingPrepAssetIds.remove(assetId) }
        prepErrorMessage = nil

        let targetDate = todayView.date
        let startGeneration = loadGeneration
        do {
            let updatedChecklist = try await client.togglePrepStep(
                weekStartDate: checklist.weekStartDate,
                assetId: assetId,
                step: step
            )
            if loadGeneration == startGeneration,
               self.todayView?.weekStartDate == updatedChecklist.weekStartDate
            {
                dayPrepChecklist = updatedChecklist
            }
            if let refreshedToday = try? await client.today(dateOverride: targetDate),
               loadGeneration == startGeneration,
               self.todayView?.date == targetDate
            {
                self.todayView = refreshedToday
            }
            onVaultDidMutate?()
            return true
        } catch {
            CubbyLog.ui.error(
                "TimetableStore failed toggling prep step assetId=\(assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            if loadGeneration == startGeneration {
                prepErrorMessage = error.localizedDescription
            }
            return false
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
