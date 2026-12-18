import CubbyClient
import SwiftUI

/// Dedicated **Prep** tab: week navigation, day filter strip (`All`, `Mon`–`Fri`, `Tray`),
/// day-and-**Lesson** grouped **Asset** cards, wrapping 1-tap **Prep Step** pills, `Hide ready`
/// filter, and `•••` actions for **Already Made**, **Lesson**, **Asset**, Quick Look, and Printing.
public struct PrepTabView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Bindable public var store: PrepStore
    public let environment: CubbyAppEnvironment
    public let showsNavigationTitle: Bool
    @State private var isStripCollapsed = false
    @State private var pendingClearAlreadyMadeItem: MobilePrepChecklistItem?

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
                contentScrollView(checklist: checklist)
            } else if store.isLoading {
                ProgressView("Loading Prep Checklist…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView {
                    Label("Prep Checklist Unavailable", systemImage: "checklist")
                } description: {
                    Text(store.errorMessage ?? "Unable to load Prep Checklist.")
                } actions: {
                    Button("Try Again") {
                        CubbyTheme.triggerSelectionHaptic()
                        Task { await store.refresh() }
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CubbyTheme.accent)
                    .accessibilityIdentifier("cubby.prep.retryLoad")
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(CubbyTheme.groupedBackground)
        .modifier(OptionalNavigationTitleModifier(title: showsNavigationTitle ? "Prep" : nil))
        .confirmationDialog(
            "Clear Already Made?",
            isPresented: Binding(
                get: { pendingClearAlreadyMadeItem != nil },
                set: { isPresented in
                    if !isPresented {
                        pendingClearAlreadyMadeItem = nil
                    }
                }
            ),
            titleVisibility: .visible,
            presenting: pendingClearAlreadyMadeItem
        ) { item in
            Button("Clear Already Made", role: .destructive) {
                Task {
                    let succeeded = await store.setAssetAlreadyMade(
                        assetId: item.assetId,
                        alreadyMade: false
                    )
                    if succeeded {
                        CubbyTheme.triggerLightImpactHaptic()
                    } else {
                        CubbyTheme.triggerErrorHaptic()
                    }
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: { item in
            Text("This clears Already Made for “\(item.title)” across future Timetable Weeks and restores its Prep Steps.")
        }
        .task {
            if store.checklist == nil {
                await store.load()
            }
        }
    }

    // MARK: - Pinned Collapsible Day Readiness Strip (Matches TimetableTabView)

    private var headerBackground: some View {
        ZStack {
            CubbyTheme.groupedBackground
            if !store.isViewingCurrentWeek {
                CubbyTheme.previewHeaderTint
            }
        }
    }

    private func pinnedHeader(checklist: PrepChecklistView) -> some View {
        VStack(spacing: 0) {
            dayReadinessStrip(checklist: checklist, compact: isStripCollapsed)
                .padding(.horizontal, 16)
                .padding(.top, isStripCollapsed ? 2 : 4)
                .padding(.bottom, isStripCollapsed ? 8 : 10)

            Divider()
        }
        .background { headerBackground }
    }

    @ViewBuilder
    private func dayReadinessStrip(checklist: PrepChecklistView, compact: Bool) -> some View {
        let filters = store.visibleDayFilters
        if filters.count <= 7 {
            HStack(spacing: compact ? 6 : 8) {
                ForEach(filters, id: \.id) { filter in
                    dayFilterChip(
                        filter: filter,
                        checklist: checklist,
                        compact: compact,
                        fillsWidth: true
                    )
                }
            }
        } else {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: compact ? 6 : 8) {
                    ForEach(filters, id: \.id) { filter in
                        dayFilterChip(
                            filter: filter,
                            checklist: checklist,
                            compact: compact,
                            fillsWidth: false
                        )
                    }
                }
            }
        }
    }

    private var weekControlsRow: some View {
        HStack(spacing: 8) {
            weekSwitcher

            Spacer(minLength: 8)

            if showsNavigationTitle, !store.isViewingCurrentWeek {
                Button("This Week") {
                    CubbyTheme.triggerSelectionHaptic()
                    Task { await store.jumpToCurrentWeek() }
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                .padding(.horizontal, 10)
                .frame(minHeight: 44)
                .background(CubbyTheme.previewAccent.opacity(0.14), in: Capsule())
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.prep.thisWeek")
            }

            hideReadyToggleButton
        }
    }

    private var hideReadyToggleButton: some View {
        Button {
            CubbyTheme.triggerSelectionHaptic()
            store.hideReady.toggle()
        } label: {
            HStack(spacing: 6) {
                Image(systemName: store.hideReady ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
                    .font(.subheadline)
                    .foregroundStyle(store.hideReady ? CubbyTheme.accentEmphasis : .secondary)
                Text("Hide ready")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(store.hideReady ? CubbyTheme.accentEmphasis : .primary)
            }
            .padding(.horizontal, 12)
            .frame(minHeight: 44)
            .background(
                store.hideReady
                    ? CubbyTheme.accent.opacity(0.14)
                    : CubbyTheme.secondaryGroupedBackground,
                in: Capsule()
            )
            .overlay(
                Capsule()
                    .strokeBorder(
                        store.hideReady ? CubbyTheme.accent.opacity(0.45) : CubbyTheme.separator.opacity(0.5),
                        lineWidth: 1
                    )
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Hide ready Assets")
        .accessibilityValue(store.hideReady ? "On" : "Off")
        .accessibilityAddTraits(store.hideReady ? [.isSelected] : [])
        .accessibilityIdentifier("cubby.prep.hideReady")
    }

    private var weekSwitcher: some View {
        HStack(spacing: 0) {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                Task { await store.shiftWeek(by: -1) }
            } label: {
                Image(systemName: "chevron.left")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Previous Timetable Week")
            .accessibilityIdentifier("cubby.prep.prevWeek")

            HStack(spacing: 4) {
                Text(store.weekRangeLabel)
                    .font(.footnote.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(.primary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                if store.isSwitchingWeek {
                    ProgressView()
                        .controlSize(.mini)
                        .accessibilityLabel("Loading Timetable Week")
                }
            }
            .padding(.horizontal, 2)

            Button {
                CubbyTheme.triggerSelectionHaptic()
                Task { await store.shiftWeek(by: 1) }
            } label: {
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Next Timetable Week")
            .accessibilityIdentifier("cubby.prep.nextWeek")
        }
        .background(CubbyTheme.secondaryGroupedBackground, in: Capsule())
    }

    private func dayFilterChip(
        filter: PrepDayFilter,
        checklist: PrepChecklistView,
        compact: Bool,
        fillsWidth: Bool
    ) -> some View {
        let isSelected = store.selectedFilter == filter
        let state = store.readinessState(for: filter)
        let isToday: Bool = {
            if case .weekday(let weekday) = filter {
                return store.isoDate(for: weekday) == store.effectiveTodayISO
            }
            return false
        }()
        let chipAccent = store.isViewingCurrentWeek ? CubbyTheme.accent : CubbyTheme.previewAccent

        return Button {
            CubbyTheme.triggerSelectionHaptic()
            store.selectedFilter = filter
        } label: {
            Group {
                if compact {
                    compactChipLabel(filter: filter, isSelected: isSelected)
                        .frame(
                            minWidth: fillsWidth ? nil : 44,
                            maxWidth: fillsWidth ? .infinity : nil,
                            minHeight: 34
                        )
                        .padding(.horizontal, fillsWidth ? 2 : 8)
                } else {
                    expandedChipLabel(
                        filter: filter,
                        checklist: checklist,
                        state: state,
                        isSelected: isSelected
                    )
                    .frame(
                        minWidth: fillsWidth ? nil : 48,
                        maxWidth: fillsWidth ? .infinity : nil,
                        minHeight: 58
                    )
                    .padding(.vertical, 4)
                    .padding(.horizontal, fillsWidth ? 2 : 8)
                }
            }
            .background(
                RoundedRectangle(cornerRadius: compact ? 10 : 12, style: .continuous)
                    .fill(isSelected ? chipAccent : CubbyTheme.secondaryGroupedBackground)
            )
            .overlay {
                if !isSelected && isToday {
                    RoundedRectangle(cornerRadius: compact ? 10 : 12, style: .continuous)
                        .strokeBorder(CubbyTheme.accent, lineWidth: 1.5)
                }
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(dayFilterAccessibilityLabel(filter: filter, state: state, checklist: checklist))
        .accessibilityAddTraits(isSelected ? [.isSelected] : [])
        .accessibilityIdentifier("cubby.prep.dayFilter.\(filter.id)")
    }

    @ViewBuilder
    private func compactChipLabel(filter: PrepDayFilter, isSelected: Bool) -> some View {
        switch filter {
        case .all:
            Text("All")
                .font(.caption.weight(.semibold))
                .foregroundStyle(isSelected ? CubbyTheme.onAccent : .primary)
                .lineLimit(1)
        case .weekday(let weekday):
            HStack(spacing: 3) {
                Text(CubbyISODate.shortWeekdayLetter(for: weekday))
                    .font(.caption.weight(.medium))
                    .foregroundStyle(isSelected ? CubbyTheme.onAccent.opacity(0.88) : .secondary)
                Text(CubbyISODate.shortDayNumber(from: store.isoDate(for: weekday)))
                    .font(.caption.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(isSelected ? CubbyTheme.onAccent : .primary)
            }
            .lineLimit(1)
            .minimumScaleFactor(0.8)
        case .unscheduledTray:
            Image(systemName: "tray")
                .font(.caption.weight(.semibold))
                .foregroundStyle(isSelected ? CubbyTheme.onAccent : .primary)
        }
    }

    @ViewBuilder
    private func expandedChipLabel(
        filter: PrepDayFilter,
        checklist: PrepChecklistView,
        state: PrepDayReadinessState,
        isSelected: Bool
    ) -> some View {
        VStack(spacing: 4) {
            Text(filter.shortLabel)
                .font(.caption.weight(.medium))
                .foregroundStyle(isSelected ? CubbyTheme.onAccent : .secondary)
                .lineLimit(1)
                .minimumScaleFactor(0.85)

            switch filter {
            case .all:
                Text("\(checklist.readyAssets)/\(checklist.totalAssets)")
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(isSelected ? CubbyTheme.onAccent : .primary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
            case .weekday(let weekday):
                Text(CubbyISODate.shortDayNumber(from: store.isoDate(for: weekday)))
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(isSelected ? CubbyTheme.onAccent : .primary)
                    .lineLimit(1)
            case .unscheduledTray:
                Image(systemName: "tray")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(isSelected ? CubbyTheme.onAccent : .primary)
            }

            dayReadinessDot(state: state, isSelected: isSelected)
        }
    }

    @ViewBuilder
    private func dayReadinessDot(state: PrepDayReadinessState, isSelected: Bool) -> some View {
        switch state {
        case .empty:
            Circle()
                .strokeBorder(
                    isSelected ? CubbyTheme.onAccent.opacity(0.6) : Color.secondary.opacity(0.45),
                    lineWidth: 1.25
                )
                .frame(width: 6, height: 6)
        case .ready:
            Image(systemName: "checkmark.circle.fill")
                .font(.caption2)
                .foregroundStyle(isSelected ? CubbyTheme.onAccent : CubbyTheme.accentEmphasis)
        case .pending:
            Circle()
                .fill(isSelected ? CubbyTheme.onAccent : CubbyTheme.warning)
                .frame(width: 7, height: 7)
        }
    }

    // MARK: - Day-Grouped Prep List

    private func contentScrollView(checklist: PrepChecklistView) -> some View {
        let sections = store.sections

        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                if let errorMessage = store.errorMessage {
                    prepErrorBanner(message: errorMessage)
                }

                VStack(alignment: .leading, spacing: 6) {
                    weekControlsRow

                    if checklist.totalAssets > 0 {
                        Text(summaryText(for: checklist))
                            .font(.footnote.weight(.medium))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 4)
                    }
                }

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
                    .opacity(store.isSwitchingWeek ? 0.5 : 1.0)
                    .disabled(store.isSwitchingWeek)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .modifier(PlanStripScrollCollapseModifier(isCollapsed: $isStripCollapsed, reduceMotion: reduceMotion))
        .refreshable {
            await store.refresh()
        }
    }

    private func prepErrorBanner(message: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.subheadline)
                .foregroundStyle(CubbyTheme.warning)
                .padding(.top, 2)
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 6) {
                Text(message)
                    .font(.footnote)
                    .foregroundStyle(.primary)
                    .fixedSize(horizontal: false, vertical: true)

                HStack(spacing: 12) {
                    Button("Retry") {
                        CubbyTheme.triggerSelectionHaptic()
                        Task { await store.refresh() }
                    }
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(CubbyTheme.accentEmphasis)
                    .buttonStyle(.plain)

                    Button("Dismiss") {
                        store.clearError()
                    }
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .buttonStyle(.plain)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(CubbyTheme.warningTint)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(CubbyTheme.warning.opacity(0.35), lineWidth: 1)
        )
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("cubby.prep.errorBanner")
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
        let remainingCount = section.totalCount - section.readyCount
        let isBatchMutating = section.rows.contains { store.pendingAssetIds.contains($0.item.assetId) }

        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(section.title)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                if remainingCount >= 2 {
                    Button {
                        Task {
                            let succeeded = await store.markSectionReady(section)
                            if succeeded {
                                CubbyTheme.triggerSuccessHaptic()
                            } else {
                                CubbyTheme.triggerErrorHaptic()
                            }
                        }
                    } label: {
                        Text("Mark all ready")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(CubbyTheme.accentEmphasis)
                            .padding(.horizontal, 6)
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(isBatchMutating)
                    .accessibilityLabel("Mark all \(remainingCount) remaining Assets ready for \(section.title)")
                    .accessibilityIdentifier("cubby.prep.markAllReady.\(section.id)")
                }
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
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(CubbyTheme.secondaryGroupedBackground)
            )
        }
    }

    private func prepAssetRow(_ row: PrepAssetRowModel) -> some View {
        let item = row.item
        let isMutating = store.pendingAssetIds.contains(item.assetId)

        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 8) {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.presentedAssetId = item.assetId
                } label: {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Image(systemName: CubbyTheme.symbolName(for: item.kind))
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.secondary)
                                .accessibilityHidden(true)

                            Text(item.title)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.primary)
                                .lineLimit(2)
                                .multilineTextAlignment(.leading)
                        }

                        if row.slotTimePrefix != nil || row.sourceTitle != nil || row.alsoDaysLabel != nil || item.isMissing {
                            PrepStepFlowLayout(horizontalSpacing: 6, verticalSpacing: 4) {
                                if let contextText = formattedContextLine(for: row) {
                                    Text(contextText)
                                        .font(.caption)
                                        .monospacedDigit()
                                        .foregroundStyle(.secondary)
                                        .lineLimit(2)
                                        .multilineTextAlignment(.leading)
                                }
                                if let alsoDays = row.alsoDaysLabel {
                                    Text(alsoDays)
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(CubbyTheme.accentEmphasis)
                                        .padding(.horizontal, 7)
                                        .padding(.vertical, 2)
                                        .background(CubbyTheme.accent.opacity(0.14), in: Capsule())
                                }
                                if item.isMissing {
                                    Label("File missing", systemImage: "exclamationmark.triangle.fill")
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(CubbyTheme.warning)
                                        .padding(.horizontal, 7)
                                        .padding(.vertical, 2)
                                        .background(CubbyTheme.warningTint, in: Capsule())
                                }
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .contentShape(Rectangle())
                    .opacity(item.isReady ? 0.72 : 1.0)
                }
                .buttonStyle(.plain)
                .accessibilityHint("Opens Asset details")

                assetOverflowMenu(row: row)
            }

            if item.alreadyMade {
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    pendingClearAlreadyMadeItem = item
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
                    .frame(minHeight: 44)
                    .background(CubbyTheme.accent.opacity(0.14), in: Capsule())
                    .overlay(
                        Capsule()
                            .strokeBorder(CubbyTheme.accent.opacity(0.35), lineWidth: 1)
                    )
                }
                .buttonStyle(.plain)
                .disabled(isMutating)
                .accessibilityLabel("Already Made, tap to clear for \(item.title)")
            } else if !item.steps.isEmpty {
                PrepStepFlowLayout(horizontalSpacing: 8, verticalSpacing: 8) {
                    ForEach(item.steps, id: \.step) { stepState in
                        let isDone = stepState.isCompleted || stepState.satisfiedByAlreadyMade
                        Button {
                            Task {
                                let succeeded = await store.togglePrepStep(
                                    assetId: item.assetId,
                                    step: stepState.step
                                )
                                if succeeded {
                                    CubbyTheme.triggerLightImpactHaptic()
                                } else {
                                    CubbyTheme.triggerErrorHaptic()
                                }
                            }
                        } label: {
                            HStack(spacing: 6) {
                                Image(systemName: isDone ? "checkmark.circle.fill" : "circle")
                                    .font(.subheadline)
                                Text(stepState.label)
                                    .font(.footnote.weight(.semibold))
                                    .lineLimit(1)
                            }
                            .foregroundStyle(isDone ? CubbyTheme.onAccent : .primary)
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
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
                        .disabled(isMutating)
                        .accessibilityLabel("\(stepState.label) for \(item.title), \(isDone ? "completed" : "remaining")")
                    }
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
    }

    private func assetOverflowMenu(row: PrepAssetRowModel) -> some View {
        let item = row.item
        return Menu {
            Button {
                if item.alreadyMade {
                    CubbyTheme.triggerSelectionHaptic()
                    pendingClearAlreadyMadeItem = item
                } else {
                    Task {
                        let succeeded = await store.setAssetAlreadyMade(
                            assetId: item.assetId,
                            alreadyMade: true
                        )
                        if succeeded {
                            CubbyTheme.triggerSuccessHaptic()
                        } else {
                            CubbyTheme.triggerErrorHaptic()
                        }
                    }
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

            if item.isMissing {
                Label("File Missing — Sync from Mac", systemImage: "exclamationmark.triangle")
            } else {
                if item.localFilePath != nil {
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
            }
        } label: {
            Image(systemName: "ellipsis")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)
                .frame(width: 44, height: 44)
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
            return "All \(checklist.totalAssets) Assets ready"
        }
        let stepCount = checklist.remainingTotalCount
        let stepUnit = stepCount == 1 ? "step" : "steps"
        if checklist.remainingPrintCount > 0 {
            return "\(checklist.readyAssets)/\(checklist.totalAssets) ready · \(stepCount) \(stepUnit) left (\(checklist.remainingPrintCount) print)"
        }
        return "\(checklist.readyAssets)/\(checklist.totalAssets) ready · \(stepCount) \(stepUnit) left"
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
        let itemProposal = ProposedViewSize(width: maxWidth.isFinite ? maxWidth : nil, height: nil)
        var currentX: CGFloat = 0
        var currentY: CGFloat = 0
        var lineHeight: CGFloat = 0
        var measuredWidth: CGFloat = 0

        for subview in subviews {
            let rawSize = subview.sizeThatFits(itemProposal)
            let width = maxWidth.isFinite ? min(rawSize.width, maxWidth) : rawSize.width
            if currentX > 0 && currentX + width > maxWidth {
                currentX = 0
                currentY += lineHeight + verticalSpacing
                lineHeight = 0
            }
            measuredWidth = max(measuredWidth, currentX + width)
            currentX += width + horizontalSpacing
            lineHeight = max(lineHeight, rawSize.height)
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
        let maxWidth = bounds.width
        let itemProposal = ProposedViewSize(width: maxWidth, height: nil)
        var currentX = bounds.minX
        var currentY = bounds.minY
        var lineHeight: CGFloat = 0

        for subview in subviews {
            let rawSize = subview.sizeThatFits(itemProposal)
            let width = min(rawSize.width, maxWidth)
            if currentX > bounds.minX && currentX + width > bounds.maxX {
                currentX = bounds.minX
                currentY += lineHeight + verticalSpacing
                lineHeight = 0
            }
            subview.place(
                at: CGPoint(x: currentX, y: currentY),
                proposal: ProposedViewSize(width: width, height: rawSize.height)
            )
            currentX += width + horizontalSpacing
            lineHeight = max(lineHeight, rawSize.height)
        }
    }
}
