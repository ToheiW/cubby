import CubbyClient
import Foundation
import Observation
import os

public nonisolated enum PrepDayFilter: Hashable, Sendable {
    case all
    case weekday(UInt8)
    case unscheduledTray

    public var id: String {
        switch self {
        case .all: "all"
        case .weekday(let day): "weekday-\(day)"
        case .unscheduledTray: "tray"
        }
    }

    public var shortLabel: String {
        switch self {
        case .all: "All"
        case .weekday(let day): CubbyISODate.shortWeekdayLabel(for: day)
        case .unscheduledTray: "Tray"
        }
    }
}

public nonisolated enum PrepDayReadinessState: Hashable, Sendable {
    case empty
    case ready
    case pending
}

public nonisolated struct PrepAssetRowModel: Identifiable, Hashable, Sendable {
    public let sectionKey: String
    public let item: MobilePrepChecklistItem
    public let primaryPlacement: MobilePrepChecklistPlacement?
    public let alsoWeekdays: [UInt8]

    public var id: String { "\(sectionKey)::\(item.assetId)" }

    public var slotTimePrefix: String? {
        guard let placement = primaryPlacement else { return nil }
        var parts: [String] = []
        if let time = placement.timeLabel?.trimmingCharacters(in: .whitespacesAndNewlines),
           !time.isEmpty
        {
            parts.append(time)
        }
        if let slot = placement.slotLabel?.trimmingCharacters(in: .whitespacesAndNewlines),
           !slot.isEmpty
        {
            parts.append(slot)
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    public var sourceTitle: String? {
        if let title = primaryPlacement?.sourceTitle.trimmingCharacters(in: .whitespacesAndNewlines),
           !title.isEmpty
        {
            return title
        }
        if !item.sourceTitles.isEmpty {
            return item.sourceTitles.joined(separator: " · ")
        }
        return nil
    }

    public var primaryLessonId: String? {
        if let primary = primaryPlacement, primary.sourceKind == .lesson {
            return primary.sourceId
        }
        return item.placements.first(where: { $0.sourceKind == .lesson })?.sourceId
    }

    public var alsoDaysLabel: String? {
        guard !alsoWeekdays.isEmpty else { return nil }
        let names = alsoWeekdays.map { CubbyISODate.shortWeekdayLabel(for: $0) }
        return "Also \(names.joined(separator: ", "))"
    }

    public var isPrintable: Bool {
        switch item.kind {
        case .pdf, .office, .image:
            return !item.isMissing
        case .audio, .text, .other:
            return false
        }
    }
}

public nonisolated struct PrepDaySection: Identifiable, Hashable, Sendable {
    public let id: String
    public let filter: PrepDayFilter
    public let title: String
    public let readyCount: Int
    public let totalCount: Int
    public let rows: [PrepAssetRowModel]
}

/// `@Observable` `@MainActor` store powering the dedicated **Prep** tab:
/// week navigation, day filter strip (`All`, `Mon`–`Fri`, `Tray`), day-and-Lesson grouped rows
/// with multi-day deduplication in `All`, `Hide ready` filtering, and 1-tap **Prep Step** &
/// **Already Made** persistence via `CubbyClient`.
@Observable
public final class PrepStore {
    public private(set) var checklist: PrepChecklistView?
    public private(set) var selectedWeekStartISO: String?
    public var selectedFilter: PrepDayFilter = .all
    public var hideReady = false
    public private(set) var isLoading = false
    public private(set) var errorMessage: String?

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
        self.onVaultDidMutate = onVaultDidMutate
    }

    public func attachClient(_ newClient: CubbyClient) {
        self.client = newClient
        loadGeneration &+= 1
        checklist = nil
        selectedWeekStartISO = nil
        selectedFilter = .all
        hideReady = false
        isLoading = false
        errorMessage = nil
    }

    public var effectiveTodayISO: String {
        defaultTodayOverride ?? CubbyISODate.todayISO()
    }

    public var currentWeekStartISO: String {
        CubbyISODate.mondayOfWeek(containing: effectiveTodayISO)
    }

    public var activeWeekStartISO: String {
        checklist?.weekStartDate ?? selectedWeekStartISO ?? currentWeekStartISO
    }

    public var isViewingCurrentWeek: Bool {
        activeWeekStartISO == currentWeekStartISO
    }

    public var weekRangeLabel: String {
        CubbyISODate.weekdayRangeLabel(weekStartISO: activeWeekStartISO)
    }

    public var remainingBadgeCount: Int {
        Int(checklist?.remainingTotalCount ?? 0)
    }

    public var hasUnscheduledTrayItems: Bool {
        checklist?.items.contains(where: { $0.inUnscheduledTray }) ?? false
    }

    public var visibleDayFilters: [PrepDayFilter] {
        var filters: [PrepDayFilter] = [.all]
        let weekdays: [UInt8]
        if let days = checklist?.days, !days.isEmpty {
            weekdays = days.map(\.weekday)
        } else {
            weekdays = [1, 2, 3, 4, 5]
        }
        for weekday in weekdays {
            filters.append(.weekday(weekday))
        }
        if hasUnscheduledTrayItems {
            filters.append(.unscheduledTray)
        }
        return filters
    }

    public func readinessState(for filter: PrepDayFilter) -> PrepDayReadinessState {
        guard let checklist else { return .empty }
        switch filter {
        case .all:
            if checklist.totalAssets == 0 { return .empty }
            return checklist.isWeekReady ? .ready : .pending
        case .weekday(let weekday):
            let dayItems = checklist.items.filter { $0.scheduledWeekdays.contains(weekday) }
            if dayItems.isEmpty { return .empty }
            return dayItems.allSatisfy(\.isReady) ? .ready : .pending
        case .unscheduledTray:
            let trayItems = checklist.items.filter(\.inUnscheduledTray)
            if trayItems.isEmpty { return .empty }
            return trayItems.allSatisfy(\.isReady) ? .ready : .pending
        }
    }

    public func sectionTitle(for filter: PrepDayFilter) -> String {
        switch filter {
        case .all:
            return "All Week"
        case .weekday(let weekday):
            if let day = checklist?.days.first(where: { $0.weekday == weekday }) {
                return "\(day.dayName), \(CubbyISODate.readableDateLabel(from: day.date))"
            }
            let iso = CubbyISODate.shiftDays(activeWeekStartISO, by: Int(weekday) - 1)
            return "\(CubbyISODate.fullWeekdayLabel(for: weekday)), \(CubbyISODate.readableDateLabel(from: iso))"
        case .unscheduledTray:
            return "Unscheduled Tray"
        }
    }

    public var sections: [PrepDaySection] {
        guard let checklist else { return [] }

        let targetFilters: [PrepDayFilter]
        switch selectedFilter {
        case .all:
            var list: [PrepDayFilter] = []
            let weekdays: [UInt8] = checklist.days.isEmpty ? [1, 2, 3, 4, 5, 6, 7] : checklist.days.map(\.weekday)
            for weekday in weekdays {
                list.append(.weekday(weekday))
            }
            // Include any weekday present on items even if not in checklist.days
            let extraWeekdays = Set(checklist.items.flatMap(\.scheduledWeekdays))
                .subtracting(weekdays)
                .sorted()
            for weekday in extraWeekdays {
                list.append(.weekday(weekday))
            }
            list.append(.unscheduledTray)
            targetFilters = list
        case .weekday(let weekday):
            targetFilters = [.weekday(weekday)]
        case .unscheduledTray:
            targetFilters = [.unscheduledTray]
        }

        var result: [PrepDaySection] = []
        for filter in targetFilters {
            let groupItems: [MobilePrepChecklistItem]
            switch (selectedFilter, filter) {
            case (.all, .weekday(let weekday)):
                groupItems = checklist.items.filter { item in
                    item.scheduledWeekdays.min() == weekday
                }
            case (.all, .unscheduledTray):
                groupItems = checklist.items.filter { item in
                    item.scheduledWeekdays.isEmpty && item.inUnscheduledTray
                }
            case (_, .weekday(let weekday)):
                groupItems = checklist.items.filter { item in
                    item.scheduledWeekdays.contains(weekday)
                }
            case (_, .unscheduledTray):
                groupItems = checklist.items.filter(\.inUnscheduledTray)
            case (_, .all):
                groupItems = checklist.items
            }

            if groupItems.isEmpty { continue }

            let totalCount = groupItems.count
            let readyCount = groupItems.filter(\.isReady).count
            let visibleItems = hideReady ? groupItems.filter { !$0.isReady } : groupItems
            if visibleItems.isEmpty { continue }

            let rows = visibleItems.map { item -> PrepAssetRowModel in
                let placement: MobilePrepChecklistPlacement?
                let otherWeekdays: [UInt8]
                switch filter {
                case .weekday(let weekday):
                    placement = item.placements.first(where: { $0.weekday == weekday }) ?? item.placements.first
                    otherWeekdays = item.scheduledWeekdays.filter { $0 != weekday }.sorted()
                case .unscheduledTray:
                    placement = item.placements.first(where: { $0.weekday == nil }) ?? item.placements.first
                    otherWeekdays = item.scheduledWeekdays.sorted()
                case .all:
                    placement = item.placements.first
                    otherWeekdays = []
                }
                return PrepAssetRowModel(
                    sectionKey: filter.id,
                    item: item,
                    primaryPlacement: placement,
                    alsoWeekdays: otherWeekdays
                )
            }

            result.append(
                PrepDaySection(
                    id: filter.id,
                    filter: filter,
                    title: sectionTitle(for: filter),
                    readyCount: readyCount,
                    totalCount: totalCount,
                    rows: rows
                )
            )
        }

        return result
    }

    // MARK: - Loading & Navigation

    public func load(weekDate: String? = nil) async {
        let targetWeek = weekDate ?? selectedWeekStartISO ?? currentWeekStartISO
        loadGeneration &+= 1
        let generation = loadGeneration
        isLoading = true
        errorMessage = nil

        do {
            let loaded = try await client.prepChecklist(
                weekDate: targetWeek,
                todayOverride: defaultTodayOverride
            )
            guard generation == loadGeneration else { return }
            checklist = loaded
            selectedWeekStartISO = loaded.weekStartDate
            if selectedFilter == .unscheduledTray && !hasUnscheduledTrayItems {
                selectedFilter = .all
            }
            isLoading = false
        } catch {
            guard generation == loadGeneration else { return }
            CubbyLog.ui.error(
                "PrepStore failed loading Prep Checklist: \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    public func refresh() async {
        await load(weekDate: selectedWeekStartISO ?? currentWeekStartISO)
    }

    public func shiftWeek(by deltaWeeks: Int) async {
        let shifted = CubbyISODate.shiftDays(activeWeekStartISO, by: deltaWeeks * 7)
        selectedWeekStartISO = shifted
        selectedFilter = .all
        await load(weekDate: shifted)
    }

    public func jumpToCurrentWeek() async {
        let current = currentWeekStartISO
        selectedWeekStartISO = current
        selectedFilter = .all
        await load(weekDate: current)
    }

    // MARK: - Prep Step & Already Made Mutations

    public func togglePrepStep(assetId: String, step: String) async {
        let weekStart = activeWeekStartISO
        do {
            let updated = try await client.togglePrepStep(
                weekStartDate: weekStart,
                assetId: assetId,
                step: step
            )
            checklist = updated
            onVaultDidMutate?()
        } catch {
            CubbyLog.ui.error(
                "PrepStore failed toggling Prep Step assetId=\(assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
        }
    }

    public func setAssetAlreadyMade(assetId: String, alreadyMade: Bool) async {
        do {
            _ = try await client.setAssetAlreadyMade(assetId: assetId, alreadyMade: alreadyMade)
            await load(weekDate: activeWeekStartISO)
            onVaultDidMutate?()
        } catch {
            CubbyLog.ui.error(
                "PrepStore failed setting Already Made assetId=\(assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
        }
    }
}
