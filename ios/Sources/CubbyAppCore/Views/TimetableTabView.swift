import CubbyClient
import CubbySync
import SwiftUI

/// Tab 1 — **Timetable** (default launch tab, `ADR-0016`, Ticket 10).
///
/// Opens focused on **Today** in one clean vertical scroll:
/// - Compact active-day readiness strip (tap any scheduled day to jump, including extra Sat/Sun days)
/// - Single-tap **Prep Checklist** pill opening a `.presentationDetents([.medium, .large])` sheet
/// - Weekend *"Weekend — Preview Monday"* prompt or Day-Off reason banner
/// - Today's **Calendar Events**
/// - Collapsible **Morning Props** grab-list
/// - Now & Next on teaching days, otherwise chronological **Slots** with 1-tap audio Play, Quick Look, or **Lesson Detail**
public struct TimetableTabView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Bindable public var store: TimetableStore
    public let environment: CubbyAppEnvironment
    public let showsNavigationTitle: Bool
    @State private var isStripCollapsed = false

    private var isPreviewingOtherDay: Bool {
        !store.isViewingToday
    }

    private var dayAccent: Color {
        isPreviewingOtherDay ? CubbyTheme.previewAccent : CubbyTheme.accent
    }

    private var dayAccentEmphasis: Color {
        isPreviewingOtherDay ? CubbyTheme.previewAccentEmphasis : CubbyTheme.accentEmphasis
    }

    public init(
        store: TimetableStore,
        environment: CubbyAppEnvironment,
        showsNavigationTitle: Bool = true
    ) {
        self.store = store
        self.environment = environment
        self.showsNavigationTitle = showsNavigationTitle
    }

    public var body: some View {
        VStack(spacing: 0) {
            if let today = store.todayView {
                pinnedWeekdayHeader(today: today)
            }

            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    if let banner = environment.syncStore?.oversizedInboxBanner {
                        OversizedInboxWarningBannerView(banner: banner) {
                            environment.syncStore?.dismissOversizedInboxBanner()
                        }
                    }

                    if let today = store.todayView {
                        if showsNavigationTitle {
                            dayHeaderRow(today: today)
                        }

                        if let dayOffReason = store.dayOffBannerReason {
                            dayOffBanner(today: today, reason: dayOffReason)
                        } else if store.shouldShowWeekendPreviewPrompt {
                            weekendPreviewBanner(today: today)
                        }

                        TimelineView(.everyMinute) { context in
                            schedule(today, at: context.date)
                                .onChange(of: CubbyISODate.todayISO(now: context.date), initial: true) { _, date in
                                    if store.selectedDateISO == nil, today.date != date, !store.isLoading {
                                        Task { await store.refresh() }
                                    }
                                }
                        }
                    } else if store.isLoading {
                        ProgressView("Loading Timetable…")
                            .frame(maxWidth: .infinity, minHeight: 220)
                    } else if let errorMessage = store.errorMessage {
                        ContentUnavailableView(
                            "Timetable Unavailable",
                            systemImage: "exclamationmark.triangle",
                            description: Text(errorMessage)
                        )
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
            }
            .modifier(PlanStripScrollCollapseModifier(isCollapsed: $isStripCollapsed, reduceMotion: reduceMotion))
            .thumbnailViewport()
            .refreshable {
                await store.refresh()
            }
        }
        .background(CubbyTheme.groupedBackground)
        .modifier(OptionalNavigationTitleModifier(title: showsNavigationTitle ? "Timetable" : nil))
        .task {
            if store.todayView == nil {
                await store.load()
            }
        }
    }

    // MARK: - Pinned Collapsible Weekday Strip

    private func pinnedWeekdayHeader(today: TodayView) -> some View {
        VStack(spacing: 0) {
            weekdayReadinessStrip(
                days: today.weekReadinessStrip,
                activeDate: today.date,
                compact: isStripCollapsed
            )
            .padding(.horizontal, 16)
            .padding(.top, isStripCollapsed ? 2 : 4)
            .padding(.bottom, showsNavigationTitle ? (isStripCollapsed ? 8 : 10) : 4)

            if !showsNavigationTitle {
                HStack(spacing: 8) {
                    if store.isViewingTomorrow {
                        Label("Previewing Tomorrow", systemImage: "sunrise.fill")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                    } else if !store.isViewingToday {
                        Text("Previewing \(today.dayName)")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                    } else {
                        Text("Up next: \(CubbyISODate.readableDateLabel(from: store.tomorrowISO))")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }

                    Spacer(minLength: 8)

                    if store.isViewingToday {
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.jumpToTomorrowPreview() }
                        } label: {
                            HStack(spacing: 4) {
                                Text("Tomorrow")
                                Image(systemName: "arrow.right")
                                    .font(.caption2.weight(.bold))
                            }
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(CubbyTheme.previewAccent.opacity(0.14), in: Capsule())
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Preview Tomorrow")
                        .accessibilityIdentifier("cubby.timetable.tomorrowButton")
                    } else {
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            Task { await store.jumpToToday() }
                        } label: {
                            HStack(spacing: 4) {
                                Image(systemName: "arrow.uturn.backward")
                                    .font(.caption2.weight(.bold))
                                Text("Today")
                            }
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(CubbyTheme.emerald)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(CubbyTheme.emerald.opacity(0.12), in: Capsule())
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Back to Today")
                        .accessibilityIdentifier("cubby.timetable.todayButton")
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 4)
            }

            Divider()
        }
        .background {
            ZStack {
                CubbyTheme.groupedBackground
                if isPreviewingOtherDay {
                    CubbyTheme.previewHeaderTint
                }
            }
        }
    }

    // MARK: - Day Header & Single-Tap Prep Checklist Pill

    private func dayHeaderRow(today: TodayView) -> some View {
        HStack(alignment: .center, spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(today.dayName)
                    .font(.title2.weight(.bold))
                    .foregroundStyle(.primary)
                Text(CubbyISODate.readableDateLabel(from: today.date))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }

            Spacer(minLength: 8)

            if !store.isViewingToday {
                Button("Today") {
                    CubbyTheme.triggerSelectionHaptic()
                    Task { await store.jumpToToday() }
                }
                .font(.subheadline.weight(.medium))
                .foregroundStyle(CubbyTheme.emerald)
                .padding(.horizontal, 12)
                .frame(minHeight: 44)
                .background(CubbyTheme.emerald.opacity(0.12), in: Capsule())
                .buttonStyle(.plain)
                .accessibilityLabel("Back to Today")
                .accessibilityIdentifier("cubby.timetable.todayButton")
            } else {
                Button("Tomorrow") {
                    CubbyTheme.triggerSelectionHaptic()
                    Task { await store.jumpToTomorrowPreview() }
                }
                .font(.subheadline.weight(.medium))
                .foregroundStyle(CubbyTheme.previewAccentEmphasis)
                .padding(.horizontal, 12)
                .frame(minHeight: 44)
                .background(CubbyTheme.previewAccent.opacity(0.14), in: Capsule())
                .buttonStyle(.plain)
                .accessibilityLabel("Preview Tomorrow")
                .accessibilityIdentifier("cubby.timetable.tomorrowButton")
            }

            Button {
                CubbyTheme.triggerLightImpactHaptic()
                environment.presentPrintBatch(for: .timetableDay(isoDate: today.date))
            } label: {
                Image(systemName: "printer")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)
                    .frame(minWidth: 44, minHeight: 44)
                    .background(CubbyTheme.secondaryGroupedBackground, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Print \(today.dayName)")
            .accessibilityIdentifier("cubby.timetable.printDayPill")
        }
    }

    // MARK: - Active-Day Readiness Strip

    private func weekdayReadinessStrip(
        days: [MobileDayReadiness],
        activeDate: String,
        compact: Bool
    ) -> some View {
        let todayISO = store.effectiveTodayISO
        let isDense = days.count > 5
        return HStack(spacing: compact ? (isDense ? 4 : 6) : (isDense ? 6 : 8)) {
            ForEach(days, id: \.date) { day in
                let isSelected = day.date == activeDate
                let isActualToday = day.date == todayISO
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    Task { await store.selectDate(day.date) }
                } label: {
                    Group {
                        if compact {
                            HStack(spacing: isDense ? 2 : 4) {
                                Text(CubbyISODate.shortWeekdayLetter(for: day.weekday))
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(isSelected ? Color.white.opacity(0.88) : .secondary)
                                Text(CubbyISODate.shortDayNumber(from: day.date))
                                    .font(.caption.weight(.semibold))
                                    .monospacedDigit()
                                    .foregroundStyle(isSelected ? Color.white : .primary)
                            }
                            .lineLimit(1)
                            .minimumScaleFactor(0.85)
                            .frame(maxWidth: .infinity, minHeight: 34)
                        } else {
                            VStack(spacing: 4) {
                                Text(CubbyISODate.shortWeekdayLabel(for: day.weekday))
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(isSelected ? Color.white : .secondary)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.85)

                                Text(CubbyISODate.shortDayNumber(from: day.date))
                                    .font(.subheadline.weight(.semibold))
                                    .monospacedDigit()
                                    .foregroundStyle(isSelected ? Color.white : .primary)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.85)

                                readinessDot(for: day, isSelected: isSelected)
                            }
                            .frame(maxWidth: .infinity, minHeight: 58)
                            .padding(.vertical, 4)
                        }
                    }
                    .background(
                        RoundedRectangle(cornerRadius: compact ? 10 : 12, style: .continuous)
                            .fill(isSelected ? dayAccent : CubbyTheme.secondaryGroupedBackground)
                    )
                    .overlay {
                        if !isSelected && isActualToday {
                            RoundedRectangle(cornerRadius: compact ? 10 : 12, style: .continuous)
                                .strokeBorder(CubbyTheme.accent, lineWidth: 1.5)
                        }
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel(readinessAccessibilityLabel(for: day))
                .accessibilityAddTraits(isSelected ? [.isSelected] : [])
            }
        }
        .accessibilityIdentifier("cubby.timetable.weekdayStrip")
    }

    @ViewBuilder
    private func readinessDot(for day: MobileDayReadiness, isSelected: Bool) -> some View {
        if day.isDayOff {
            Image(systemName: "moon.zzz.fill")
                .font(.caption2)
                .foregroundStyle(isSelected ? Color.white.opacity(0.9) : .secondary)
        } else if day.totalAssets == 0 {
            Circle()
                .fill(isSelected ? Color.white.opacity(0.5) : Color.secondary.opacity(0.3))
                .frame(width: 6, height: 6)
        } else if day.isReady {
            Image(systemName: "checkmark.circle.fill")
                .font(.caption2)
                .foregroundStyle(isSelected ? Color.white : CubbyTheme.emerald)
        } else {
            Circle()
                .fill(isSelected ? Color.white : Color.orange)
                .frame(width: 7, height: 7)
        }
    }

    private func readinessAccessibilityLabel(for day: MobileDayReadiness) -> String {
        if day.isDayOff {
            return "\(day.dayName), day off"
        }
        if day.totalAssets == 0 {
            return "\(day.dayName), no scheduled prep"
        }
        if day.isReady {
            return "\(day.dayName), all \(day.totalAssets) assets ready"
        }
        return "\(day.dayName), \(day.remainingTotalCount) prep steps remaining"
    }

    // MARK: - Weekend & Day-Off Prompts

    private func weekendPreviewBanner(today: TodayView) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: "sun.max.fill")
                    .font(.title3)
                    .foregroundStyle(CubbyTheme.emerald)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Weekend — Preview Monday")
                        .font(.headline)
                        .foregroundStyle(.primary)
                    Text("Jump straight to Monday (\(CubbyISODate.readableDateLabel(from: today.nextMondayDate))) to check Slots and Prep Steps.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
            }

            Button {
                CubbyTheme.triggerLightImpactHaptic()
                Task { await store.jumpToMondayPreview() }
            } label: {
                Label("Preview Monday", systemImage: "arrow.right.circle.fill")
                    .font(.subheadline.weight(.semibold))
                    .frame(maxWidth: .infinity, minHeight: 44)
            }
            .buttonStyle(.borderedProminent)
            .tint(CubbyTheme.emerald)
        }
        .padding(16)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    private func dayOffBanner(today: TodayView, reason: String) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: "calendar.badge.minus")
                    .font(.title3)
                    .foregroundStyle(CubbyTheme.emerald)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Day Off")
                        .font(.headline)
                        .foregroundStyle(.primary)
                    Text(reason)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
            }

            if let nextTeachingDate = TomorrowPreviewPlanner.nextTeachingDayDate(for: today) {
                let nextDayName = today.weekReadinessStrip
                    .first(where: { $0.date == nextTeachingDate })?.dayName
                    ?? CubbyISODate.parse(nextTeachingDate).map {
                        CubbyISODate.fullWeekdayLabel(
                            for: UInt8(CubbyISODate.isoWeekday(year: $0.year, month: $0.month, day: $0.day))
                        )
                    }
                    ?? "Monday"
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    Task { await store.selectDate(nextTeachingDate) }
                } label: {
                    Label(
                        "Preview \(nextDayName) (\(CubbyISODate.readableDateLabel(from: nextTeachingDate)))",
                        systemImage: "arrow.right.circle"
                    )
                    .font(.subheadline.weight(.semibold))
                    .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .tint(CubbyTheme.emerald)
            }
        }
        .padding(16)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    // MARK: - Today's Calendar Events

    private func todayEventsSection(events: [MobileCalendarEvent], today: TodayView) -> some View {
        let title = TimetableDayOrientation.sectionTitle(
            "Calendar Events",
            dayName: today.dayName,
            isViewingToday: store.isViewingToday
        )
        return VStack(alignment: .leading, spacing: 8) {
            Text(title)
                .font(.footnote.weight(.semibold))
                .foregroundStyle(isPreviewingOtherDay ? dayAccentEmphasis : .secondary)
                .textCase(.uppercase)

            VStack(spacing: 0) {
                ForEach(Array(events.enumerated()), id: \.element.id) { index, event in
                    HStack(spacing: 10) {
                        Circle()
                            .fill(CubbyTheme.color(for: event.color))
                            .frame(width: 10, height: 10)
                            .accessibilityHidden(true)

                        VStack(alignment: .leading, spacing: 2) {
                            Text(event.title)
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(.primary)
                            if let timeText = formatEventTime(event) {
                                Text(timeText)
                                    .font(.caption)
                                    .monospacedDigit()
                                    .foregroundStyle(.secondary)
                            }
                        }

                        Spacer()
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .frame(minHeight: 44)

                    if index < events.count - 1 {
                        Divider()
                            .padding(.leading, 34)
                    }
                }
            }
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(CubbyTheme.secondaryGroupedBackground)
            )
        }
    }

    // MARK: - Collapsible Morning Props Grab-List

    @ViewBuilder
    private func schedule(_ today: TodayView, at date: Date) -> some View {
        let time = Calendar.current.dateComponents([.hour, .minute], from: date)
        let minute = (time.hour ?? 0) * 60 + (time.minute ?? 0)
        let day = TeachingDay(slots: today.slots, minute: minute)
        let live = store.isViewingToday && !today.isDayOff &&
            (!day.current.isEmpty || day.next != nil || !day.earlier.isEmpty)
        VStack(alignment: .leading, spacing: 16) {
            if live {
                ForEach(day.current) { period in
                    CurrentSlotCard(
                        period: period,
                        minute: minute,
                        environment: environment,
                        open: { item in
                            handlePlacedItemPrimaryTap(item, slot: period.slot, today: today)
                        },
                        onReflect: { item in
                            environment.presentReflectionComposer(
                                lessonId: item.targetId,
                                lessonTitle: item.title,
                                taughtOn: today.date
                            )
                        }
                    )
                }
                if let next = day.next {
                    nextSlot(
                        next.slot,
                        today: today,
                        startsIn: day.current.isEmpty ? next.start - minute : nil
                    )
                } else if day.current.isEmpty {
                    Label("Teaching finished for today", systemImage: "checkmark.circle.fill")
                        .font(.headline)
                        .foregroundStyle(CubbyTheme.emerald)
                }
            }
            if !today.calendarEvents.isEmpty {
                todayEventsSection(events: today.calendarEvents, today: today)
            }
            let requiredProps = store.requiredPropsForActiveDay
            if !requiredProps.isEmpty {
                morningPropsSection(props: requiredProps, expanded: store.morningPropsExpanded, today: today)
            }
            if store.isViewingTomorrow {
                tomorrowPrepSection(
                    items: store.outstandingPrepItemsForActiveDay,
                    today: today
                )
            }
            if live {
                fullSlotsSection("Later today", slots: day.later, today: today)
                compactSlots("Earlier", slots: day.earlier, today: today, past: true)
                compactSlots("Other slots", slots: day.other, today: today)
            } else {
                slotsSection(today: today)
            }
        }
    }

    private func nextSlot(_ slot: MobileTodaySlot, today: TodayView, startsIn: Int?) -> some View {
        let startsInText = startsIn.map {
            "Starts in \(Duration.seconds($0 * 60).formatted(.units(allowed: [.hours, .minutes], width: .abbreviated)))"
        }
        return slotRow(
            slot: slot,
            today: today,
            badgeText: "UP NEXT",
            rightMeta: startsInText
        )
    }

    @ViewBuilder
    private func fullSlotsSection(
        _ title: String,
        slots: [MobileTodaySlot],
        today: TodayView
    ) -> some View {
        if !slots.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                Text(title.uppercased())
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .accessibilityAddTraits(.isHeader)

                ForEach(slots, id: \.weekRowId) { slot in
                    slotRow(slot: slot, today: today)
                }
            }
        }
    }

    @ViewBuilder
    private func compactSlots(
        _ title: String,
        slots: [MobileTodaySlot],
        today: TodayView,
        past: Bool = false
    ) -> some View {
        if !slots.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Text(title.uppercased())
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .accessibilityAddTraits(.isHeader)
                VStack(spacing: 0) {
                    ForEach(slots, id: \.weekRowId) { slot in
                        if slot.weekRowId != slots.first?.weekRowId { Divider() }
                        DisclosureGroup {
                            slotRow(slot: slot, today: today, showsCardContainer: false)
                        } label: {
                            HStack(alignment: .center, spacing: 10) {
                                if let firstItem = slot.items.first {
                                    TimetableCoverThumbnail(
                                        environment: environment,
                                        path: firstItem.coverThumbnailPath,
                                        symbol: firstItem.fallbackSymbolName,
                                        size: CGSize(width: 32, height: 40),
                                        accent: dayAccent,
                                        dimmed: past
                                    )
                                }

                                VStack(alignment: .leading, spacing: 2) {
                                    HStack(spacing: 6) {
                                        Text(slot.displayTime.prefix(5))
                                            .font(.caption.weight(.semibold))
                                            .monospacedDigit()
                                            .foregroundStyle(past ? Color.secondary : dayAccent)
                                        if let label = slot.effectiveLabel, !label.isEmpty {
                                            Text("· \(label)")
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                                .lineLimit(1)
                                        }
                                    }

                                    HStack(spacing: 6) {
                                        Text(slot.items.first?.title ?? slot.effectiveLabel ?? slot.freeformNote ?? "Open Slot")
                                            .font(.subheadline.weight(.medium))
                                            .foregroundStyle(past ? Color.secondary : Color.primary)
                                            .lineLimit(1)
                                        if slot.items.count > 1 {
                                            Text("+\(slot.items.count - 1)")
                                                .font(.caption.weight(.semibold))
                                                .foregroundStyle(.secondary)
                                        }
                                    }
                                }
                            }
                            .frame(minHeight: 48)
                        }
                    }
                }
                .padding(.horizontal, 14)
                .background(
                    CubbyTheme.secondaryGroupedBackground,
                    in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                )
            }
        }
    }

    private func morningPropsSection(props: [MobileMorningProp], expanded: Bool, today: TodayView) -> some View {
        let heading = TimetableDayOrientation.sectionTitle(
            "Morning Props",
            dayName: today.dayName,
            isViewingToday: store.isViewingToday
        )
        return VStack(alignment: .leading, spacing: 0) {
            Button {
                if reduceMotion {
                    store.morningPropsExpanded = !expanded
                } else {
                    withAnimation(.easeInOut(duration: 0.2)) {
                        store.morningPropsExpanded = !expanded
                    }
                }
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: "shippingbox")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(dayAccent)
                    Text(heading)
                        .font(.headline)
                        .foregroundStyle(.primary)
                    Text("\(props.count)")
                        .font(.caption.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(dayAccent)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 2)
                        .background(dayAccent.opacity(0.14), in: Capsule())

                    Spacer()

                    Image(systemName: expanded ? "chevron.up" : "chevron.down")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .padding(.horizontal, 14)
                .frame(minHeight: 48)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(heading), \(props.count) items")

            if expanded {
                Divider()
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(props.enumerated()), id: \.element.label) { index, prop in
                        HStack(alignment: .top, spacing: 10) {
                            Image(systemName: "circle")
                                .font(.caption)
                                .foregroundStyle(dayAccent)
                                .padding(.top, 3)
                                .accessibilityHidden(true)

                            VStack(alignment: .leading, spacing: 2) {
                                Text(prop.label)
                                    .font(.body)
                                    .foregroundStyle(.primary)
                                if !prop.lessonTitles.isEmpty {
                                    Text(prop.lessonTitles.joined(separator: " · "))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)

                        if index < props.count - 1 {
                            Divider()
                                .padding(.leading, 34)
                        }
                    }
                }
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    // MARK: - Tomorrow Outstanding Prep Steps

    @ViewBuilder
    private func tomorrowPrepSection(
        items: [MobilePrepChecklistItem],
        today: TodayView
    ) -> some View {
        let stepCount = TomorrowPreviewPlanner.outstandingPrepStepCount(in: items)
        if !items.isEmpty || store.prepErrorMessage != nil {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    Text("\(today.dayName) Prep Steps")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(dayAccentEmphasis)
                        .textCase(.uppercase)
                        .accessibilityAddTraits(.isHeader)

                    if stepCount > 0 {
                        Text("\(stepCount) left")
                            .font(.caption.weight(.semibold))
                            .monospacedDigit()
                            .foregroundStyle(dayAccentEmphasis)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 2)
                            .background(dayAccent.opacity(0.14), in: Capsule())
                    }

                    Spacer()
                }

                if let prepError = store.prepErrorMessage {
                    Text(prepError)
                        .font(.footnote)
                        .foregroundStyle(CubbyTheme.warning)
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(CubbyTheme.warningTint)
                        )
                }

                if !items.isEmpty {
                    VStack(spacing: 0) {
                        ForEach(Array(items.enumerated()), id: \.element.assetId) { index, item in
                            tomorrowPrepRow(item: item, weekday: today.weekday)
                            if index < items.count - 1 {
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
            .accessibilityIdentifier("cubby.timetable.tomorrowPrepSection")
        }
    }

    private func tomorrowPrepRow(
        item: MobilePrepChecklistItem,
        weekday: UInt8
    ) -> some View {
        let isMutating = store.pendingPrepAssetIds.contains(item.assetId)
        let pendingSteps = item.steps.filter { !$0.isCompleted && !$0.satisfiedByAlreadyMade }

        return VStack(alignment: .leading, spacing: 10) {
            Button {
                CubbyTheme.triggerLightImpactHaptic()
                environment.presentedAssetId = item.assetId
            } label: {
                VStack(alignment: .leading, spacing: 3) {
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

                        Spacer(minLength: 4)
                    }

                    if let context = TomorrowPreviewPlanner.prepContextLabel(for: item, weekday: weekday) {
                        Text(context)
                            .font(.caption)
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            PrepStepFlowLayout(horizontalSpacing: 8, verticalSpacing: 8) {
                ForEach(pendingSteps, id: \.step) { stepState in
                    Button {
                        Task {
                            let succeeded = await store.togglePrepStepForActiveDay(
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
                            Image(systemName: "circle")
                                .font(.subheadline)
                            Text(stepState.label)
                                .font(.footnote.weight(.semibold))
                                .lineLimit(1)
                        }
                        .foregroundStyle(.primary)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 40)
                        .background(Capsule().fill(CubbyTheme.groupedBackground))
                        .overlay(
                            Capsule()
                                .strokeBorder(CubbyTheme.separator.opacity(0.6), lineWidth: 1)
                        )
                    }
                    .buttonStyle(.plain)
                    .disabled(isMutating)
                    .accessibilityLabel("Mark \(stepState.label) complete for \(item.title)")
                    .accessibilityIdentifier("cubby.timetable.tomorrowPrep.\(item.assetId).\(stepState.step)")
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
    }

    // MARK: - Chronological Slots

    private func slotsSection(today: TodayView) -> some View {
        let heading = TimetableDayOrientation.sectionTitle(
            "Slots",
            dayName: today.dayName,
            isViewingToday: store.isViewingToday
        )
        let orderedSlots = store.orderedSlotsForActiveDay
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Text(heading)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(isPreviewingOtherDay ? dayAccentEmphasis : .secondary)
                    .textCase(.uppercase)

                if isPreviewingOtherDay {
                    Spacer()
                    Text(CubbyISODate.readableDateLabel(from: today.date))
                        .font(.caption.weight(.medium))
                        .monospacedDigit()
                        .foregroundStyle(dayAccentEmphasis)
                }
            }

            if orderedSlots.isEmpty {
                ContentUnavailableView(
                    "No Slots Scheduled",
                    systemImage: "calendar.day.timeline.left",
                    description: Text(
                        store.shouldShowWeekendPreviewPrompt || today.isDayOff
                            ? "Enjoy the break, or preview Monday's timetable above."
                            : "No teaching Slots are scheduled for \(today.dayName)."
                    )
                )
                .frame(maxWidth: .infinity)
                .padding(.vertical, 20)
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(CubbyTheme.secondaryGroupedBackground)
                )
            } else {
                ForEach(orderedSlots, id: \.weekRowId) { slot in
                    slotRow(slot: slot, today: today)
                }
            }
        }
    }

    private func slotRow(
        slot: MobileTodaySlot,
        today: TodayView,
        badgeText: String? = nil,
        rightMeta: String? = nil,
        showsCardContainer: Bool = true
    ) -> some View {
        let content = VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                if let badgeText {
                    Text(badgeText)
                        .font(.caption.weight(.bold))
                        .foregroundStyle(dayAccentEmphasis)
                        .accessibilityAddTraits(.isHeader)
                    Text("·")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                        .accessibilityHidden(true)
                }

                Text(slot.displayTime)
                    .font(.caption.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(dayAccent)

                if let label = slot.effectiveLabel, !label.isEmpty {
                    Text("· \(label)")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer(minLength: 6)

                if let rightMeta {
                    Text(rightMeta)
                        .font(.caption.weight(.medium))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                } else if slot.effectiveNoPlanNeeded && slot.items.isEmpty {
                    Text("No plan needed")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            if let note = slot.freeformNote?.trimmingCharacters(in: .whitespacesAndNewlines),
               !note.isEmpty
            {
                Text(note)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }

            if !slot.items.isEmpty {
                VStack(spacing: 12) {
                    ForEach(Array(slot.items.enumerated()), id: \.element.id) { index, item in
                        placedItemRow(item: item, slot: slot, today: today)
                        if index < slot.items.count - 1 {
                            Divider()
                        }
                    }
                }
            } else if !slot.effectiveNoPlanNeeded {
                Text("Open Slot")
                    .font(.footnote)
                    .foregroundStyle(.tertiary)
            }
        }

        return Group {
            if showsCardContainer {
                content
                    .padding(14)
                    .background(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .fill(CubbyTheme.secondaryGroupedBackground)
                    )
            } else {
                content
                    .padding(.vertical, 8)
            }
        }
    }

    @ViewBuilder
    private func placedItemRow(
        item: MobileTimetablePlacedItem,
        slot: MobileTodaySlot,
        today: TodayView
    ) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 12) {
                Button {
                    handlePlacedItemPrimaryTap(item, slot: slot, today: today)
                } label: {
                    HStack(alignment: .top, spacing: 12) {
                        TimetableCoverThumbnail(
                            environment: environment,
                            path: item.coverThumbnailPath,
                            symbol: item.fallbackSymbolName,
                            size: CGSize(width: 48, height: 60),
                            accent: dayAccent
                        )

                        VStack(alignment: .leading, spacing: 4) {
                            Text(item.title)
                                .font(.headline)
                                .foregroundStyle(.primary)
                                .multilineTextAlignment(.leading)

                            if let preview = item.contentPreviewMarkdown {
                                Text(timetableMarkdownSnippet(preview))
                                    .font(.subheadline)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(2)
                                    .multilineTextAlignment(.leading)
                            }
                        }

                        Spacer(minLength: 4)
                    }
                    .frame(minHeight: 44, alignment: .top)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)

                if item.itemKind == .asset {
                    placedAssetQuickActionButton(item: item)
                } else if item.itemKind == .lesson {
                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tertiary)
                        .padding(.top, 4)
                        .accessibilityHidden(true)
                }
            }

            if !item.propLabels.isEmpty || item.remainingPrepCount > 0 || item.isMissing {
                HStack(alignment: .center, spacing: 8) {
                    TimetablePropsLine(labels: item.propLabels)
                    Spacer(minLength: 0)
                    if item.isMissing {
                        Label("Missing", systemImage: "exclamationmark.triangle.fill")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.orange)
                    }
                    if item.remainingPrepCount > 0 {
                        Text("\(item.remainingPrepCount) prep left")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.orange)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(Color.orange.opacity(0.14), in: Capsule())
                    }
                }
            }

            if item.itemKind != .asset {
                TimetableAssetRail(
                    item: item,
                    environment: environment,
                    accent: dayAccent,
                    accentEmphasis: dayAccentEmphasis
                )
            }

            if item.itemKind == .lesson {
                HStack {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        environment.presentReflectionComposer(
                            lessonId: item.targetId,
                            lessonTitle: item.title,
                            taughtOn: today.date
                        )
                    } label: {
                        Label("Reflect", systemImage: "square.and.pencil")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 10)
                            .frame(minHeight: 32)
                            .background(
                                CubbyTheme.tertiaryGroupedBackground,
                                in: Capsule()
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Reflect on \(item.title)")
                    .accessibilityIdentifier("cubby.timetable.reflect.\(item.targetId)")

                    Spacer(minLength: 0)
                }
            }
        }
        .contextMenu {
            if item.itemKind == .asset, let asset = item.asset, AssetSharePreparation.isShareable(asset) {
                Button {
                    environment.shareAsset(asset)
                } label: {
                    Label("Share", systemImage: "square.and.arrow.up")
                }
            } else if item.itemKind == .assetGroup,
                      let group = item.assetGroup,
                      group.assets.contains(where: AssetSharePreparation.isShareable)
            {
                Button {
                    environment.shareAssets(group.assets)
                } label: {
                    Label("Share All (\(group.assets.count))", systemImage: "square.and.arrow.up")
                }
            }
        }
    }

    @ViewBuilder
    private func placedAssetQuickActionButton(item: MobileTimetablePlacedItem) -> some View {
        HStack(spacing: 2) {
            if let asset = item.asset, AssetSharePreparation.isShareable(asset) {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.shareAsset(asset)
                } label: {
                    Image(systemName: "square.and.arrow.up")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minWidth: 44, minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Share \(item.title)")
                .accessibilityIdentifier("cubby.timetable.shareAsset.\(item.targetId)")
            }

            if item.assetKind == .audio {
                let isPlaying = environment.audioPlayerStore.isPlaying(assetId: item.targetId)
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.playAudioFile(
                        assetId: item.targetId,
                        title: item.title,
                        localFilePath: item.localFilePath
                    )
                } label: {
                    Image(systemName: isPlaying ? "pause.circle.fill" : "play.circle.fill")
                        .font(.title2)
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minWidth: 44, minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isPlaying ? "Pause \(item.title)" : "Play \(item.title)")
            } else if item.localFilePath != nil && !item.isMissing {
                Button {
                    environment.previewFileInQuickLook(
                        localFilePath: item.localFilePath,
                        title: item.title,
                        expectedFilename: item.asset?.filename
                    )
                } label: {
                    Image(systemName: "eye")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minWidth: 44, minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Preview \(item.title) in Quick Look")
            }
        }
    }

    private func handlePlacedItemPrimaryTap(
        _ item: MobileTimetablePlacedItem,
        slot: MobileTodaySlot,
        today: TodayView
    ) {
        switch item.itemKind {
        case .lesson:
            environment.presentLesson(
                lessonId: item.targetId,
                slotContext: LessonSlotContext(today: today, slot: slot)
            )
        case .asset:
            if let asset = item.asset {
                environment.openAssetQuickAction(asset)
            } else if item.assetKind == .audio {
                environment.playAudioFile(
                    assetId: item.targetId,
                    title: item.title,
                    localFilePath: item.localFilePath
                )
            } else if item.localFilePath != nil && !item.isMissing {
                environment.previewFileInQuickLook(
                    localFilePath: item.localFilePath,
                    title: item.title
                )
            } else {
                environment.presentedAssetId = item.targetId
            }
        case .assetGroup:
            if let firstAsset = item.assetGroup?.assets.first {
                environment.openAssetQuickAction(firstAsset)
            }
        }
    }

    private func formatEventTime(_ event: MobileCalendarEvent) -> String? {
        switch (event.startTime, event.endTime) {
        case let (start?, end?) where !start.isEmpty && !end.isEmpty:
            return "\(start) – \(end)"
        case let (start?, _) where !start.isEmpty:
            return start
        default:
            return nil
        }
    }
}

