import CubbyClient
import SwiftUI

/// Tab 1 — **Plan** (`Timetable` default | `Prep` with remaining count).
///
/// Folds `TimetableTabView` and `PrepTabView` behind a top segmented control inside a single
/// `NavigationStack` while keeping the `Plan` tab badge synced to `PrepStore.remainingBadgeCount`.
/// On the `Timetable` segment, the leading navigation title displays the active day directly
/// (*Wednesday Dec 16* on Today; Muted Plum *Fri · Dec 18* + `Today` pill on other days).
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

    private var isPreviewingOtherDay: Bool {
        environment.selectedPlanSegment == .timetable
            && timetableStore.todayView != nil
            && !timetableStore.isViewingToday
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

            if environment.selectedPlanSegment == .prep || timetableStore.todayView == nil {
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
            trailingTimetableActionItems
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
            if isPreviewingOtherDay {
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
            Text("Prep")
                .font(.title2.weight(.bold))
                .foregroundStyle(.primary)
                .fixedSize()
                .accessibilityAddTraits(.isHeader)
        case .timetable:
            if let today = timetableStore.todayView {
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
                    .minimumScaleFactor(0.85)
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
                    .minimumScaleFactor(0.85)
                    .fixedSize()
                    .accessibilityElement(children: .combine)
                    .accessibilityLabel("Previewing \(today.dayName), \(CubbyISODate.readableDateLabel(from: today.date))")
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("cubby.timetable.navDayTitle")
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

    @ToolbarContentBuilder
    private var trailingTimetableActionItems: some ToolbarContent {
        if environment.selectedPlanSegment == .timetable, let today = timetableStore.todayView {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if !timetableStore.isViewingToday {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        Task { await timetableStore.jumpToToday() }
                    } label: {
                        Text("Today")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(CubbyTheme.previewAccent.opacity(0.14), in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Jump back to Today")
                    .accessibilityIdentifier("cubby.timetable.jumpToTodayPill")
                }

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
