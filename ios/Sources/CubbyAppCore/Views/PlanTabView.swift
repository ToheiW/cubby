import CubbyClient
import SwiftUI

/// Tab 1 — **Plan** (`Timetable` default | `Prep` with remaining count).
///
/// Folds `TimetableTabView` and `PrepTabView` behind a top segmented control inside a single
/// `NavigationStack` while keeping the `Plan` tab badge synced to `PrepStore.remainingBadgeCount`.
/// On the `Timetable` segment, the leading navigation title displays the active day directly
/// (*Wednesday Dec 16* on Today; Muted Plum *Fri · Dec 18* on other days).
public struct PlanTabView: View {
    @Bindable public var environment: CubbyAppEnvironment
    @Bindable public var timetableStore: TimetableStore
    @Bindable public var prepStore: PrepStore

    public init(
        environment: CubbyAppEnvironment,
        timetableStore: TimetableStore,
        prepStore: PrepStore
    ) {
        self.environment = environment
        self.timetableStore = timetableStore
        self.prepStore = prepStore
    }

    private var isPreviewingOtherPeriod: Bool {
        switch environment.selectedPlanSegment {
        case .timetable:
            timetableStore.todayView != nil && !timetableStore.isViewingToday
        case .prep:
            prepStore.checklist != nil && !prepStore.isViewingCurrentWeek
        }
    }

    public var body: some View {
        VStack(spacing: 0) {
            Picker("Plan Section", selection: $environment.selectedPlanSegment) {
                ForEach(PlanSegment.allCases) { segment in
                    Text(segment.segmentTitle(remainingPrepCount: prepStore.remainingBadgeCount))
                        .tag(segment)
                }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(pinnedHeaderBackground)
            .accessibilityIdentifier("cubby.plan.segmentPicker")

            if (environment.selectedPlanSegment == .timetable && timetableStore.todayView == nil)
                || (environment.selectedPlanSegment == .prep && prepStore.checklist == nil)
            {
                Divider()
            }

            switch environment.selectedPlanSegment {
            case .timetable:
                TimetableTabView(
                    store: timetableStore,
                    environment: environment,
                    showsNavigationTitle: false
                )
            case .prep:
                PrepTabView(
                    store: prepStore,
                    environment: environment,
                    showsNavigationTitle: false
                )
            }
        }
        .background(CubbyTheme.groupedBackground)
        .navigationTitle("Plan")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                Color.clear
                    .frame(width: 1, height: 1)
                    .accessibilityHidden(true)
            }
            leadingPlanTitleItem
            trailingPlanActionItems
        }
        #endif
        .task {
            if prepStore.checklist == nil {
                await prepStore.load()
            }
        }
    }

    private var pinnedHeaderBackground: some View {
        ZStack {
            CubbyTheme.groupedBackground
            if isPreviewingOtherPeriod {
                CubbyTheme.previewHeaderTint
            }
        }
    }

    #if os(iOS)
    @ToolbarContentBuilder
    private var leadingPlanTitleItem: some ToolbarContent {
        if #available(iOS 26.0, *) {
            ToolbarItem(placement: .topBarLeading) {
                leadingTitleView
            }
            .sharedBackgroundVisibility(.hidden)
        } else {
            ToolbarItem(placement: .topBarLeading) {
                leadingTitleView
            }
        }
    }

    @ViewBuilder
    private var leadingTitleView: some View {
        switch environment.selectedPlanSegment {
        case .prep:
            if prepStore.checklist != nil {
                if prepStore.isViewingCurrentWeek {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text("Prep")
                            .font(.title2.weight(.bold))
                            .foregroundStyle(.primary)
                        Text(prepStore.weekRangeLabel)
                            .font(.subheadline.weight(.medium))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    }
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                    .fixedSize()
                    .accessibilityElement(children: .combine)
                    .accessibilityLabel("Prep, \(prepStore.weekRangeLabel)")
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("cubby.prep.navWeekTitle")
                } else {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(CubbyTheme.previewAccent)
                            .frame(width: 7, height: 7)
                            .accessibilityHidden(true)
                        Text(prepStore.weekRangeLabel)
                            .font(.title3.weight(.bold))
                            .monospacedDigit()
                            .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                    }
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                    .fixedSize()
                    .accessibilityElement(children: .combine)
                    .accessibilityLabel("Previewing Prep week, \(prepStore.weekRangeLabel)")
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("cubby.prep.navWeekTitle")
                }
            } else {
                Text("Prep")
                    .font(.title2.weight(.bold))
                    .foregroundStyle(.primary)
                    .fixedSize()
                    .accessibilityAddTraits(.isHeader)
            }
        case .timetable:
            if let today = timetableStore.todayView {
                HStack(spacing: 8) {
                    if timetableStore.isViewingToday {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(today.dayName)
                                .font(.title2.weight(.bold))
                                .foregroundStyle(.primary)
                            Text(CubbyISODate.readableDateLabel(from: today.date))
                                .font(.subheadline.weight(.medium))
                                .monospacedDigit()
                                .foregroundStyle(.secondary)
                        }
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                        .fixedSize()
                        .accessibilityElement(children: .combine)
                        .accessibilityLabel("\(today.dayName), \(CubbyISODate.readableDateLabel(from: today.date))")
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("cubby.timetable.navDayTitle")
                    } else {
                        let compactLabel = TimetableDayOrientation.compactPreviewTitle(
                            isoDate: today.date,
                            fallbackDayName: today.dayName
                        )
                        HStack(spacing: 6) {
                            Circle()
                                .fill(CubbyTheme.previewAccent)
                                .frame(width: 7, height: 7)
                                .accessibilityHidden(true)
                            Text(compactLabel)
                                .font(.title3.weight(.bold))
                                .monospacedDigit()
                                .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                        }
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                        .fixedSize()
                        .accessibilityElement(children: .combine)
                        .accessibilityLabel("Previewing \(today.dayName), \(CubbyISODate.readableDateLabel(from: today.date))")
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("cubby.timetable.navDayTitle")
                    }

                    timetableWeekSwitcher
                }
            } else {
                Text("Plan")
                    .font(.title2.weight(.bold))
                    .foregroundStyle(.primary)
                    .fixedSize()
                    .accessibilityAddTraits(.isHeader)
            }
        }
    }

    private var timetableWeekSwitcher: some View {
        HStack(spacing: 0) {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                Task { await timetableStore.shiftWeek(by: -1) }
            } label: {
                Image(systemName: "chevron.left")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 28, height: 28)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Previous Timetable Week")
            .accessibilityIdentifier("cubby.timetable.prevWeek")

            Divider()
                .frame(height: 14)

            Button {
                CubbyTheme.triggerSelectionHaptic()
                Task { await timetableStore.shiftWeek(by: 1) }
            } label: {
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 28, height: 28)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Next Timetable Week")
            .accessibilityIdentifier("cubby.timetable.nextWeek")
        }
        .background(CubbyTheme.secondaryGroupedBackground, in: Capsule())
        .fixedSize()
    }

    @ToolbarContentBuilder
    private var trailingPlanActionItems: some ToolbarContent {
        if environment.selectedPlanSegment == .timetable, let today = timetableStore.todayView {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.presentPrintBatch(for: .timetableDay(isoDate: today.date))
                } label: {
                    Image(systemName: "printer")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                }
                .accessibilityLabel("Print \(today.dayName)")
                .accessibilityIdentifier("cubby.timetable.printDayPill")
            }
        } else if environment.selectedPlanSegment == .prep, let checklist = prepStore.checklist {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if !prepStore.isViewingCurrentWeek {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        Task { await prepStore.jumpToCurrentWeek() }
                    } label: {
                        Text("This Week")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(CubbyTheme.previewAccent.opacity(0.14), in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Jump back to This Week")
                    .accessibilityIdentifier("cubby.prep.thisWeek")
                }

                let activePrintCount = prepStore.remainingPrintCount(for: prepStore.selectedFilter)
                if activePrintCount > 0 || checklist.remainingPrintCount > 0 {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        switch prepStore.selectedFilter {
                        case .weekday(let weekday):
                            let iso = prepStore.isoDate(for: weekday)
                            environment.presentPrintBatch(for: .timetableDay(isoDate: iso))
                        case .all, .unscheduledTray:
                            environment.presentPrintBatch(
                                for: .timetableWeekRemaining(weekStartDate: checklist.weekStartDate)
                            )
                        }
                    } label: {
                        HStack(spacing: 4) {
                            Image(systemName: "printer")
                                .font(.subheadline.weight(.semibold))
                            if activePrintCount > 0 {
                                Text("\(activePrintCount)")
                                    .font(.caption.weight(.semibold))
                                    .monospacedDigit()
                            }
                        }
                        .foregroundStyle(activePrintCount > 0 ? CubbyTheme.accentEmphasis : .primary)
                    }
                    .accessibilityLabel(prepPrintAccessibilityLabel(activeCount: activePrintCount))
                    .accessibilityIdentifier("cubby.prep.printRemaining")
                }
            }
        }
    }

    private func prepPrintAccessibilityLabel(activeCount: Int) -> String {
        switch prepStore.selectedFilter {
        case .weekday(let weekday):
            let dayName = CubbyISODate.fullWeekdayLabel(for: weekday)
            return activeCount > 0
                ? "Print \(dayName), \(activeCount) remaining"
                : "Print \(dayName)"
        case .all, .unscheduledTray:
            return activeCount > 0
                ? "Print Week Remaining, \(activeCount) Assets"
                : "Print Week Remaining"
        }
    }
    #endif
}

/// Pure formatting helpers for day-first navigation titles and weekday-prefixed section headers
/// when previewing a non-today day in **Timetable**.
public nonisolated enum TimetableDayOrientation: Sendable {
    public static func compactPreviewTitle(isoDate: String, fallbackDayName: String) -> String {
        let shortDay = CubbyISODate.shortWeekdayLabel(from: isoDate)
        let dayLabel = shortDay.isEmpty ? fallbackDayName : shortDay
        let dateLabel = CubbyISODate.readableDateLabel(from: isoDate)
        return "\(dayLabel) · \(dateLabel)"
    }

    public static func sectionTitle(_ base: String, dayName: String, isViewingToday: Bool) -> String {
        isViewingToday ? base : "\(dayName) \(base)"
    }
}

struct OptionalNavigationTitleModifier: ViewModifier {
    let title: String?

    @ViewBuilder
    func body(content: Content) -> some View {
        if let title {
            content.navigationTitle(title)
        } else {
            content
        }
    }
}

/// Shared scroll-collapse modifier used by both **Timetable** and **Prep** pinned readiness strips
/// so switching segments inside **Plan** keeps identical header geometry and collapse behavior.
struct PlanStripScrollCollapseModifier: ViewModifier {
    @Binding var isCollapsed: Bool
    let reduceMotion: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(iOS 18.0, macOS 15.0, *) {
            content.onScrollGeometryChange(for: CGFloat.self) { geometry in
                geometry.contentOffset.y + geometry.contentInsets.top
            } action: { _, offsetY in
                let nextCollapsed: Bool
                if isCollapsed {
                    nextCollapsed = offsetY > 16
                } else {
                    nextCollapsed = offsetY > 44
                }
                guard nextCollapsed != isCollapsed else { return }
                if reduceMotion {
                    isCollapsed = nextCollapsed
                } else {
                    withAnimation(.easeOut(duration: 0.2)) {
                        isCollapsed = nextCollapsed
                    }
                }
            }
        } else {
            content
        }
    }
}
