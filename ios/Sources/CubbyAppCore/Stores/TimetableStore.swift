import CubbyClient
import Foundation
import Observation
import os

/// `@Observable` `@MainActor` store powering Tab 1 (**Timetable**): Today-first vertical view,
/// Mon–Fri readiness strip, weekend *"Preview Monday"* & Day-Off prompts, collapsible **Morning
/// Props**, chronological **Slots**, and the **Prep Checklist** detent sheet (`ADR-0016`, Ticket 10).
@Observable
public final class TimetableStore {
    public private(set) var todayView: TodayView?
    public private(set) var prepChecklist: PrepChecklistView?
    public private(set) var selectedDateISO: String?
    public private(set) var isLoading = false
    public private(set) var isLoadingPrepChecklist = false
    public private(set) var errorMessage: String?

    var morningPropsExpanded = false
    public var isPrepSheetPresented = false

    public var onVaultDidMutate: (@MainActor () -> Void)?

    private var client: CubbyClient
    private let defaultTodayOverride: String?
    private var loadGeneration: UInt64 = 0
    private var prepGeneration: UInt64 = 0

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
        prepGeneration &+= 1
        morningPropsExpanded = false
        todayView = nil
        prepChecklist = nil
        isPrepSheetPresented = false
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

    public var shouldShowWeekendPreviewPrompt: Bool {
        guard let todayView else { return false }
        return todayView.isWeekend && !todayView.isDayOff
    }

    public var dayOffBannerReason: String? {
        guard let todayView, todayView.isDayOff else { return nil }
        let trimmed = todayView.dayOffReason?.trimmingCharacters(in: .whitespacesAndNewlines)
        if let trimmed, !trimmed.isEmpty {
            return trimmed
        }
        return "No classes scheduled"
    }

    public var prepButtonLabel: String {
        guard let todayView else { return "Prep Checklist" }
        if todayView.prepTotalAssets == 0 {
            return "Prep Checklist"
        }
        if todayView.prepRemainingCount == 0 {
            return "All Ready (\(todayView.prepReadyAssets)/\(todayView.prepTotalAssets))"
        }
        return "Prep · \(todayView.prepRemainingCount) Left"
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
        if isPrepSheetPresented {
            await loadPrepChecklist()
        }
    }

    public func jumpToToday() async {
        selectedDateISO = defaultTodayOverride
        await load(dateOverride: defaultTodayOverride)
        if isPrepSheetPresented {
            await loadPrepChecklist()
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
        if isPrepSheetPresented {
            await loadPrepChecklist()
        }
    }

    // MARK: - Prep Checklist Sheet & Persistence

    public func openPrepChecklist() async {
        isPrepSheetPresented = true
        await loadPrepChecklist()
    }

    public func loadPrepChecklist() async {
        prepGeneration &+= 1
        let generation = prepGeneration
        isLoadingPrepChecklist = true
        let weekDate = todayView?.weekStartDate ?? selectedDateISO ?? defaultTodayOverride

        do {
            let checklist = try await client.prepChecklist(
                weekDate: weekDate,
                todayOverride: defaultTodayOverride
            )
            guard generation == prepGeneration else { return }
            prepChecklist = checklist
            isLoadingPrepChecklist = false
        } catch {
            guard generation == prepGeneration else { return }
            CubbyLog.ui.error(
                "TimetableStore failed loading Prep Checklist: \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            isLoadingPrepChecklist = false
        }
    }

    public func togglePrepStep(assetId: String, step: String) async {
        guard let weekStart = prepChecklist?.weekStartDate ?? todayView?.weekStartDate else {
            return
        }
        do {
            let updatedChecklist = try await client.togglePrepStep(
                weekStartDate: weekStart,
                assetId: assetId,
                step: step
            )
            prepChecklist = updatedChecklist
            await load(dateOverride: selectedDateISO ?? defaultTodayOverride)
            onVaultDidMutate?()
        } catch {
            CubbyLog.ui.error(
                "Failed toggling Prep Step assetId=\(assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
        }
    }

    public func setAssetAlreadyMade(assetId: String, alreadyMade: Bool) async {
        do {
            _ = try await client.setAssetAlreadyMade(assetId: assetId, alreadyMade: alreadyMade)
            await loadPrepChecklist()
            await load(dateOverride: selectedDateISO ?? defaultTodayOverride)
            onVaultDidMutate?()
        } catch {
            CubbyLog.ui.error(
                "Failed toggling Already Made assetId=\(assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
        }
    }
}
