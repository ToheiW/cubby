import CubbyClient
import SwiftUI

/// Dedicated **Prep** tab: week navigation, day filter strip (`All`, `Mon`–`Fri`, `Tray`),
/// day-and-**Lesson** grouped **Asset** cards, wrapping 1-tap **Prep Step** pills, `Hide ready`
/// filter, and `•••` actions for **Already Made**, **Lesson**, **Asset**, Quick Look, and Printing.
public struct PrepTabView: View {
    @Bindable public var store: PrepStore
    public let environment: CubbyAppEnvironment
    public let showsNavigationTitle: Bool

    public init(
        store: PrepStore,
        environment: CubbyAppEnvironment,
        showsNavigationTitle: Bool = true
    ) {
        self.store = store
        self.environment = environment
        self.showsNavigationTitle = showsNavigationTitle
    }

    public var body: some View {
        VStack(spacing: 0) {
            if let checklist = store.checklist {
                pinnedHeader(checklist: checklist)
                Divider()
                contentScrollView(checklist: checklist)
            } else if store.isLoading {
                ProgressView("Loading Prep Checklist…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView(
                    "Prep Checklist Unavailable",
                    systemImage: "checklist",
                    description: Text(store.errorMessage ?? "Unable to load Prep Checklist.")
                )
            }
        }
        .background(CubbyTheme.groupedBackground)
        .modifier(OptionalNavigationTitleModifier(title: showsNavigationTitle ? "Prep" : nil))
        .task {
            if store.checklist == nil {
                await store.load()
            }
        }
    }

    // MARK: - Pinned Header (Week Switcher, Summary + Print, Day Strip, Filter Row)

    private func pinnedHeader(checklist: PrepChecklistView) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            // Week switcher + summary + Print Remaining
            HStack(spacing: 8) {
                weekSwitcher

                if !store.isViewingCurrentWeek {
                    Button("This Week") {
                        CubbyTheme.triggerSelectionHaptic()
                        Task { await store.jumpToCurrentWeek() }
                    }
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(CubbyTheme.accent)
                    .padding(.horizontal, 10)
                    .frame(minHeight: 34)
                    .background(CubbyTheme.accent.opacity(0.12), in: Capsule())
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("cubby.prep.thisWeek")
                }

                Spacer(minLength: 4)

                if checklist.remainingPrintCount > 0 {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        environment.presentPrintBatch(
                            for: .timetableWeekRemaining(weekStartDate: checklist.weekStartDate)
                        )
                    } label: {
                        Label("Print (\(checklist.remainingPrintCount))", systemImage: "printer")
                            .font(.caption.weight(.semibold))
                            .monospacedDigit()
                            .foregroundStyle(Color.white)
                            .padding(.horizontal, 12)
                            .frame(minHeight: 34)
                            .background(CubbyTheme.accent, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("cubby.prep.printRemaining")
                }
            }

            Text(summaryText(for: checklist))
                .font(.footnote.weight(.medium))
                .monospacedDigit()
                .foregroundStyle(.secondary)
                .lineLimit(1)

            // Day Filter Strip
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(store.visibleDayFilters, id: \.id) { filter in
                        dayFilterChip(filter: filter, checklist: checklist)
                    }
                }
            }

            // Quiet Filter Context & Hide Ready Row
            HStack(spacing: 8) {
                Text(filterContextText)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)

                Spacer(minLength: 8)

                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    store.hideReady.toggle()
                } label: {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(store.hideReady ? CubbyTheme.accent : Color.secondary.opacity(0.35))
                            .frame(width: 8, height: 8)
                        Text("Hide ready")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.primary)
                    }
                    .padding(.horizontal, 10)
                    .frame(minHeight: 32)
                    .background(CubbyTheme.secondaryGroupedBackground, in: Capsule())
                    .overlay(
                        Capsule()
                            .strokeBorder(
                                store.hideReady ? CubbyTheme.accent.opacity(0.45) : CubbyTheme.separator.opacity(0.5),
                                lineWidth: 1
                            )
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.prep.hideReady")
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 8)
        .padding(.bottom, 10)
        .background(CubbyTheme.primaryBackground)
    }

    private var weekSwitcher: some View {
        HStack(spacing: 2) {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                Task { await store.shiftWeek(by: -1) }
            } label: {
                Image(systemName: "chevron.left")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 30, height: 34)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Previous Timetable Week")
            .accessibilityIdentifier("cubby.prep.prevWeek")

            Text(store.weekRangeLabel)
                .font(.footnote.weight(.semibold))
                .monospacedDigit()
                .foregroundStyle(.primary)
                .padding(.horizontal, 4)

            Button {
                CubbyTheme.triggerSelectionHaptic()
                Task { await store.shiftWeek(by: 1) }
            } label: {
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 30, height: 34)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Next Timetable Week")
            .accessibilityIdentifier("cubby.prep.nextWeek")
        }
        .background(CubbyTheme.secondaryGroupedBackground, in: Capsule())
    }

    private func dayFilterChip(filter: PrepDayFilter, checklist: PrepChecklistView) -> some View {
        let isSelected = store.selectedFilter == filter
        let state = store.readinessState(for: filter)

        return Button {
            CubbyTheme.triggerSelectionHaptic()
            store.selectedFilter = filter
        } label: {
            VStack(spacing: 3) {
                Text(filter.shortLabel)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(isSelected ? Color.white : .primary)

                if filter == .all {
                    Text("\(checklist.readyAssets)/\(checklist.totalAssets)")
                        .font(.caption2.weight(.medium))
                        .monospacedDigit()
                        .foregroundStyle(isSelected ? Color.white.opacity(0.88) : .secondary)
                } else {
                    dayReadinessDot(state: state, isSelected: isSelected)
                }
            }
            .frame(minWidth: 48, minHeight: 44)
            .padding(.horizontal, 8)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(isSelected ? CubbyTheme.accent : CubbyTheme.secondaryGroupedBackground)
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(dayFilterAccessibilityLabel(filter: filter, state: state, checklist: checklist))
        .accessibilityIdentifier("cubby.prep.dayFilter.\(filter.id)")
    }

    @ViewBuilder
    private func dayReadinessDot(state: PrepDayReadinessState, isSelected: Bool) -> some View {
        switch state {
        case .empty:
            Circle()
                .fill(isSelected ? Color.white.opacity(0.45) : Color.secondary.opacity(0.3))
                .frame(width: 6, height: 6)
        case .ready:
            Image(systemName: "checkmark.circle.fill")
                .font(.caption2)
                .foregroundStyle(isSelected ? Color.white : CubbyTheme.accent)
        case .pending:
            Circle()
                .fill(isSelected ? Color.white : Color.orange)
                .frame(width: 7, height: 7)
        }
    }

    // MARK: - Day-Grouped Prep List

    private func contentScrollView(checklist: PrepChecklistView) -> some View {
        let sections = store.sections

        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                if checklist.items.isEmpty {
                    ContentUnavailableView(
                        "Nothing to Prep",
                        systemImage: "checkmark.seal.fill",
                        description: Text("No Assets with Prep Steps are scheduled for this Timetable Week.")
                    )
                    .padding(.top, 32)
                } else if sections.isEmpty {
                    emptyFilteredState
                        .padding(.top, 28)
                } else {
                    ForEach(sections) { section in
                        daySectionView(section)
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
        }
        .refreshable {
            await store.refresh()
        }
    }

    private var emptyFilteredState: some View {
        VStack(spacing: 12) {
            Image(systemName: store.hideReady ? "checkmark.circle.fill" : "calendar")
                .font(.largeTitle)
                .foregroundStyle(store.hideReady ? CubbyTheme.accent : .secondary)

            Text(store.hideReady ? "Everything shown is ready" : "Nothing to prep")
                .font(.headline)
                .foregroundStyle(.primary)

            Text(
                store.hideReady
                    ? "All scheduled Assets here have completed Prep Steps."
                    : "No Prep Steps are scheduled for \(store.sectionTitle(for: store.selectedFilter))."
            )
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)

            if store.hideReady {
                Button("Show Ready Assets") {
                    CubbyTheme.triggerSelectionHaptic()
                    store.hideReady = false
                }
                .buttonStyle(.bordered)
                .tint(CubbyTheme.accent)
            } else if store.selectedFilter != .all {
                Button("Show All Week") {
                    CubbyTheme.triggerSelectionHaptic()
                    store.selectedFilter = .all
                }
                .buttonStyle(.bordered)
                .tint(CubbyTheme.accent)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 24)
    }

    private func daySectionView(_ section: PrepDaySection) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(section.title)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                Text("\(section.readyCount)/\(section.totalCount) ready")
                    .font(.footnote)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 4)

            VStack(spacing: 0) {
                ForEach(Array(section.rows.enumerated()), id: \.element.id) { index, row in
                    prepAssetRow(row)
                    if index < section.rows.count - 1 {
                        Divider()
                            .padding(.leading, 14)
                    }
                }
            }
            .background(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .fill(CubbyTheme.secondaryGroupedBackground)
            )
        }
    }

    private func prepAssetRow(_ row: PrepAssetRowModel) -> some View {
        let item = row.item

        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 10) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(item.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                        .lineLimit(2)

                    if row.slotTimePrefix != nil || row.sourceTitle != nil || row.alsoDaysLabel != nil {
                        PrepStepFlowLayout(horizontalSpacing: 6, verticalSpacing: 4) {
                            if let contextText = formattedContextLine(for: row) {
                                Text(contextText)
                                    .font(.caption)
                                    .monospacedDigit()
                                    .foregroundStyle(.secondary)
                            }
                            if let alsoDays = row.alsoDaysLabel {
                                Text(alsoDays)
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(CubbyTheme.accentEmphasis)
                                    .padding(.horizontal, 7)
                                    .padding(.vertical, 2)
                                    .background(CubbyTheme.accent.opacity(0.14), in: Capsule())
                            }
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                assetOverflowMenu(row: row)
            }

            if item.alreadyMade {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    Task {
                        await store.setAssetAlreadyMade(assetId: item.assetId, alreadyMade: false)
                    }
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "checkmark.seal.fill")
                            .font(.caption.weight(.semibold))
                        Text("Already Made")
                            .font(.footnote.weight(.semibold))
                        Text("· Clear")
                            .font(.footnote)
                            .opacity(0.7)
                    }
                    .foregroundStyle(CubbyTheme.accentEmphasis)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 40)
                    .background(CubbyTheme.accent.opacity(0.14), in: Capsule())
                    .overlay(
                        Capsule()
                            .strokeBorder(CubbyTheme.accent.opacity(0.35), lineWidth: 1)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Already Made, tap to clear for \(item.title)")
            } else if !item.steps.isEmpty {
                PrepStepFlowLayout(horizontalSpacing: 8, verticalSpacing: 8) {
                    ForEach(item.steps, id: \.step) { stepState in
                        let isDone = stepState.isCompleted || stepState.satisfiedByAlreadyMade
                        Button {
                            CubbyTheme.triggerLightImpactHaptic()
                            Task {
                                await store.togglePrepStep(
                                    assetId: item.assetId,
                                    step: stepState.step
                                )
                            }
                        } label: {
                            HStack(spacing: 6) {
                                Image(systemName: isDone ? "checkmark.circle.fill" : "circle")
                                    .font(.subheadline)
                                Text(stepState.label)
                                    .font(.footnote.weight(.semibold))
                            }
                            .foregroundStyle(isDone ? Color.white : .primary)
                            .padding(.horizontal, 12)
                            .frame(minHeight: 40)
                            .background(
                                Capsule()
                                    .fill(isDone ? CubbyTheme.accent : CubbyTheme.groupedBackground)
                            )
                            .overlay(
                                Capsule()
                                    .strokeBorder(
                                        isDone ? Color.clear : CubbyTheme.separator.opacity(0.6),
                                        lineWidth: 1
                                    )
                            )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("\(stepState.label) for \(item.title), \(isDone ? "completed" : "remaining")")
                    }
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
        .opacity(item.isReady ? 0.72 : 1.0)
    }

    private func assetOverflowMenu(row: PrepAssetRowModel) -> some View {
        let item = row.item
        return Menu {
            Button {
                CubbyTheme.triggerSuccessHaptic()
                Task {
                    await store.setAssetAlreadyMade(
                        assetId: item.assetId,
                        alreadyMade: !item.alreadyMade
                    )
                }
            } label: {
                Label(
                    item.alreadyMade ? "Clear Already Made" : "Mark Already Made",
                    systemImage: item.alreadyMade ? "arrow.uturn.backward" : "checkmark.seal"
                )
            }

            if let lessonId = row.primaryLessonId {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.presentLesson(lessonId: lessonId, slotContext: nil)
                } label: {
                    Label("Open Lesson", systemImage: "book.closed")
                }
            }

            Button {
                CubbyTheme.triggerLightImpactHaptic()
                environment.presentedAssetId = item.assetId
            } label: {
                Label("Open Asset", systemImage: CubbyTheme.symbolName(for: item.kind))
            }

            if item.localFilePath != nil && !item.isMissing {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.previewFileInQuickLook(
                        localFilePath: item.localFilePath,
                        title: item.title,
                        expectedFilename: item.filename
                    )
                } label: {
                    Label("Preview \(CubbyTheme.kindLabel(for: item.kind))", systemImage: "eye")
                }
            }

            if row.isPrintable {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.presentPrintBatch(for: .asset(assetId: item.assetId))
                } label: {
                    Label("Print Asset", systemImage: "printer")
                }
            }
        } label: {
            Image(systemName: "ellipsis")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)
                .frame(width: 36, height: 36)
                .contentShape(Rectangle())
        }
        .accessibilityLabel("More actions for \(item.title)")
    }

    // MARK: - Formatting Helpers

    private func summaryText(for checklist: PrepChecklistView) -> String {
        if checklist.totalAssets == 0 {
            return "No scheduled Prep Steps this week"
        }
        if checklist.remainingTotalCount == 0 {
            return "All \(checklist.totalAssets) Assets ready for this week"
        }
        var parts: [String] = []
        if checklist.remainingPrintCount > 0 {
            parts.append("\(checklist.remainingPrintCount) print")
        }
        if checklist.remainingOtherPrepCount > 0 {
            parts.append("\(checklist.remainingOtherPrepCount) other")
        }
        let breakdown = parts.isEmpty ? "\(checklist.remainingTotalCount) steps" : parts.joined(separator: ", ")
        return "\(checklist.readyAssets)/\(checklist.totalAssets) Assets ready · \(breakdown) left"
    }

    private var filterContextText: String {
        switch store.selectedFilter {
        case .all:
            return "All days · multi-day Assets shown once"
        case .weekday:
            return "Showing \(store.sectionTitle(for: store.selectedFilter))"
        case .unscheduledTray:
            return "Showing Unscheduled Tray"
        }
    }

    private func formattedContextLine(for row: PrepAssetRowModel) -> String? {
        var parts: [String] = []
        if let prefix = row.slotTimePrefix {
            parts.append(prefix)
        }
        if let source = row.sourceTitle {
            parts.append(source)
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private func dayFilterAccessibilityLabel(
        filter: PrepDayFilter,
        state: PrepDayReadinessState,
        checklist: PrepChecklistView
    ) -> String {
        switch filter {
        case .all:
            return "All Week, \(checklist.readyAssets) of \(checklist.totalAssets) Assets ready"
        case .weekday(let weekday):
            let dayName = CubbyISODate.fullWeekdayLabel(for: weekday)
            switch state {
            case .empty: return "\(dayName), no scheduled prep"
            case .ready: return "\(dayName), all Assets ready"
            case .pending: return "\(dayName), prep steps remaining"
            }
        case .unscheduledTray:
            switch state {
            case .empty: return "Unscheduled Tray, empty"
            case .ready: return "Unscheduled Tray, all Assets ready"
            case .pending: return "Unscheduled Tray, prep steps remaining"
            }
        }
    }
}

/// Compact wrapping flow layout for **Prep Step** pills so steps never hide behind horizontal scrolling.
private struct PrepStepFlowLayout: Layout {
    var horizontalSpacing: CGFloat = 8
    var verticalSpacing: CGFloat = 8

    func sizeThatFits(
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var currentX: CGFloat = 0
        var currentY: CGFloat = 0
        var lineHeight: CGFloat = 0
        var measuredWidth: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if currentX > 0 && currentX + size.width > maxWidth {
                currentX = 0
                currentY += lineHeight + verticalSpacing
                lineHeight = 0
            }
            measuredWidth = max(measuredWidth, currentX + size.width)
            currentX += size.width + horizontalSpacing
            lineHeight = max(lineHeight, size.height)
        }

        return CGSize(
            width: maxWidth.isFinite ? maxWidth : measuredWidth,
            height: currentY + lineHeight
        )
    }

    func placeSubviews(
        in bounds: CGRect,
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) {
        var currentX = bounds.minX
        var currentY = bounds.minY
        var lineHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if currentX > bounds.minX && currentX + size.width > bounds.maxX {
                currentX = bounds.minX
                currentY += lineHeight + verticalSpacing
                lineHeight = 0
            }
            subview.place(
                at: CGPoint(x: currentX, y: currentY),
                proposal: ProposedViewSize(width: size.width, height: size.height)
            )
            currentX += size.width + horizontalSpacing
            lineHeight = max(lineHeight, size.height)
        }
    }
}
