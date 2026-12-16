import SwiftUI

/// Tab 1 — **Plan** (`Timetable` default | `Prep` with remaining count).
///
/// Folds `TimetableTabView` and `PrepTabView` behind a top segmented control inside a single
/// `NavigationStack` while keeping the `Plan` tab badge synced to `PrepStore.remainingBadgeCount`.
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
            .background(CubbyTheme.groupedBackground)
            .accessibilityIdentifier("cubby.plan.segmentPicker")

            Divider()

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
        .compactTabNavigationTitle("Plan")
        .task {
            if prepStore.checklist == nil {
                await prepStore.load()
            }
        }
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
