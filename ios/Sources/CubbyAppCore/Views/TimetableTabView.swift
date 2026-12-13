import CubbyClient
import CubbySync
import SwiftUI

/// Tab 1 — **Timetable** (default launch tab, `ADR-0016`, Ticket 10).
///
/// Opens focused on **Today** in one clean vertical scroll:
/// - Compact Mon–Fri readiness strip (tap any weekday to jump)
/// - Single-tap **Prep Checklist** pill opening a `.presentationDetents([.medium, .large])` sheet
/// - Weekend *"Weekend — Preview Monday"* prompt or Day-Off reason banner
/// - Today's **Calendar Events**
/// - Collapsible **Morning Props** grab-list
/// - Now & Next on teaching days, otherwise chronological **Slots** with 1-tap audio Play, Quick Look, or **Lesson Detail**
public struct TimetableTabView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Bindable public var store: TimetableStore
    public let environment: CubbyAppEnvironment
    @State private var pendingPrintTargetAfterPrepDismiss: MobilePrintBatchTarget?

    public init(store: TimetableStore, environment: CubbyAppEnvironment) {
        self.store = store
        self.environment = environment
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                if let banner = environment.syncStore?.oversizedInboxBanner {
                    OversizedInboxWarningBannerView(banner: banner) {
                        environment.syncStore?.dismissOversizedInboxBanner()
                    }
                }

                if let today = store.todayView {
                    dayHeaderRow(today: today)
                    weekdayReadinessStrip(days: today.weekReadinessStrip, activeDate: today.date)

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
        .background(CubbyTheme.groupedBackground)
        .navigationTitle("Timetable")
        .refreshable {
            await store.refresh()
        }
        .sheet(
            isPresented: $store.isPrepSheetPresented,
            onDismiss: {
                if let pendingTarget = pendingPrintTargetAfterPrepDismiss {
                    pendingPrintTargetAfterPrepDismiss = nil
                    environment.presentPrintBatch(for: pendingTarget)
                }
            }
        ) {
            PrepChecklistSheetView(
                store: store,
                environment: environment,
                onRequestPrintRemaining: { weekStartDate in
                    pendingPrintTargetAfterPrepDismiss = .timetableWeekRemaining(
                        weekStartDate: weekStartDate
                    )
                }
            )
            .presentationDetents([.medium, .large])
            .audioMiniPlayer(environment.audioPlayerStore)
            .presentationDragIndicator(.visible)
        }
        .task {
            if store.todayView == nil {
                await store.load()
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
            }

            Button {
                CubbyTheme.triggerLightImpactHaptic()
                environment.presentPrintBatch(for: .timetableDay(isoDate: today.date))
            } label: {
                Image(systemName: "printer")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(CubbyTheme.emerald)
                    .frame(minWidth: 44, minHeight: 44)
                    .background(CubbyTheme.secondaryGroupedBackground, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Print \(today.dayName)")
            .accessibilityIdentifier("cubby.timetable.printDayPill")

            Button {
                CubbyTheme.triggerLightImpactHaptic()
                Task { await store.openPrepChecklist() }
            } label: {
                HStack(spacing: 6) {
                    Image(
                        systemName: today.prepRemainingCount == 0 && today.prepTotalAssets > 0
                            ? "checkmark.circle.fill"
                            : "checklist"
                    )
                    .font(.subheadline.weight(.semibold))
                    Text(store.prepButtonLabel)
                        .font(.subheadline.weight(.semibold))
                        .monospacedDigit()
                        .lineLimit(1)
                }
                .foregroundStyle(
                    today.prepRemainingCount == 0 && today.prepTotalAssets > 0
                        ? CubbyTheme.emerald
                        : .primary
                )
                .padding(.horizontal, 14)
                .frame(minHeight: 44)
                .background(CubbyTheme.secondaryGroupedBackground, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Open Prep Checklist, \(store.prepButtonLabel)")
            .accessibilityIdentifier("cubby.timetable.prepPill")
        }
    }

    // MARK: - Mon–Fri Readiness Strip

    private func weekdayReadinessStrip(
        days: [MobileDayReadiness],
        activeDate: String
    ) -> some View {
        let stripDays = days.filter { (1 ... 5).contains($0.weekday) }
        return HStack(spacing: 8) {
            ForEach(stripDays, id: \.date) { day in
                let isSelected = day.date == activeDate
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    Task { await store.selectDate(day.date) }
                } label: {
                    VStack(spacing: 4) {
                        Text(CubbyISODate.shortWeekdayLabel(for: day.weekday))
                            .font(.caption.weight(.medium))
                            .foregroundStyle(isSelected ? Color.white : .secondary)

                        Text(CubbyISODate.shortDayNumber(from: day.date))
                            .font(.subheadline.weight(.semibold))
                            .monospacedDigit()
                            .foregroundStyle(isSelected ? Color.white : .primary)

                        readinessDot(for: day, isSelected: isSelected)
                    }
                    .frame(maxWidth: .infinity, minHeight: 58)
                    .padding(.vertical, 4)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(isSelected ? CubbyTheme.emerald : CubbyTheme.secondaryGroupedBackground)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityLabel(readinessAccessibilityLabel(for: day))
            }
        }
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

            Button {
                CubbyTheme.triggerLightImpactHaptic()
                Task { await store.jumpToMondayPreview() }
            } label: {
                Label("Preview Monday", systemImage: "arrow.right.circle")
                    .font(.subheadline.weight(.semibold))
                    .frame(maxWidth: .infinity, minHeight: 44)
            }
            .buttonStyle(.bordered)
            .tint(CubbyTheme.emerald)
        }
        .padding(16)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    // MARK: - Today's Calendar Events

    private func todayEventsSection(events: [MobileCalendarEvent]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Calendar Events")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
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
                todayEventsSection(events: today.calendarEvents)
            }
            if !today.morningProps.isEmpty {
                morningPropsSection(props: today.morningProps, expanded: store.morningPropsExpanded)
            }
            if live {
                compactSlots("Later today", slots: day.later, today: today)
                compactSlots("Earlier", slots: day.earlier, today: today, past: true)
                compactSlots("Other slots", slots: day.other, today: today)
            } else {
                slotsSection(today: today)
            }
        }
    }

    private func nextSlot(_ slot: MobileTodaySlot, today: TodayView, startsIn: Int?) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("UP NEXT").accessibilityAddTraits(.isHeader)
                Spacer()
                Text(slot.displayTime).monospacedDigit()
            }
            .font(.subheadline.bold())
            .foregroundStyle(Color(red: 0.04, green: 0.48, blue: 0.36))
            if let startsIn {
                Text("Starts in \(Duration.seconds(startsIn * 60).formatted(.units(allowed: [.hours, .minutes], width: .abbreviated)))")
                    .font(.subheadline)
            }
            if let note = slot.freeformNote, !note.isEmpty { Text(note) }
            ForEach(slot.items, id: \.id) { item in
                Button { handlePlacedItemPrimaryTap(item, slot: slot, today: today) } label: {
                    HStack {
                        Text(item.title).font(.headline).multilineTextAlignment(.leading)
                        Spacer()
                        Image(systemName: "chevron.right").foregroundStyle(.secondary)
                    }
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                if let subtitle = placedItemSubtitle(item) {
                    Text(subtitle).font(.subheadline).foregroundStyle(.secondary)
                }
                if let group = item.assetGroup {
                    ForEach(group.assets, id: \.id) { asset in
                        Button(asset.title) { environment.openAssetQuickAction(asset) }
                    }
                }
            }
            if let label = slot.effectiveLabel { Text(label).font(.subheadline).foregroundStyle(.secondary) }
        }
        .padding(14)
        .background(CubbyTheme.secondaryGroupedBackground, in: RoundedRectangle(cornerRadius: 16))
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
                            slotRow(slot: slot, today: today)
                        } label: {
                            HStack(alignment: .firstTextBaseline, spacing: 12) {
                                Text(slot.displayTime.prefix(5)).monospacedDigit().foregroundStyle(.secondary)
                                Text(slot.items.first?.title ?? slot.effectiveLabel ?? slot.freeformNote ?? "Open Slot")
                                    .fontWeight(.medium)
                                    .foregroundStyle(past ? Color.secondary : Color.primary)
                                if slot.items.count > 1 { Text("+\(slot.items.count - 1)") }
                            }
                            .frame(minHeight: 48)
                        }
                    }
                }
                .padding(.horizontal, 14)
                .background(CubbyTheme.secondaryGroupedBackground, in: RoundedRectangle(cornerRadius: 14))
            }
        }
    }

    private func morningPropsSection(props: [MobileMorningProp], expanded: Bool) -> some View {
        VStack(alignment: .leading, spacing: 0) {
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
                        .foregroundStyle(CubbyTheme.emerald)
                    Text("Morning Props")
                        .font(.headline)
                        .foregroundStyle(.primary)
                    Text("\(props.count)")
                        .font(.caption.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(CubbyTheme.emerald)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 2)
                        .background(CubbyTheme.emerald.opacity(0.14), in: Capsule())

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
            .accessibilityLabel("Morning Props, \(props.count) items")

            if expanded {
                Divider()
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(props.enumerated()), id: \.element.label) { index, prop in
                        HStack(alignment: .top, spacing: 10) {
                            Image(systemName: "circle")
                                .font(.caption)
                                .foregroundStyle(CubbyTheme.emerald)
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

    // MARK: - Chronological Slots

    private func slotsSection(today: TodayView) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Slots")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)

            if today.slots.isEmpty {
                ContentUnavailableView(
                    "No Slots Scheduled",
                    systemImage: "calendar.day.timeline.left",
                    description: Text(
                        today.isWeekend || today.isDayOff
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
                ForEach(today.slots, id: \.weekRowId) { slot in
                    slotRow(slot: slot, today: today)
                }
            }
        }
    }

    private func slotRow(slot: MobileTodaySlot, today: TodayView) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(slot.displayTime)
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(CubbyTheme.emerald)

                if let label = slot.effectiveLabel, !label.isEmpty {
                    Text(label)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                }

                Spacer()

                if slot.effectiveNoPlanNeeded && slot.items.isEmpty {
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
                VStack(spacing: 0) {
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
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    @ViewBuilder
    private func placedItemRow(
        item: MobileTimetablePlacedItem,
        slot: MobileTodaySlot,
        today: TodayView
    ) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .center, spacing: 10) {
                Button {
                    handlePlacedItemPrimaryTap(item, slot: slot, today: today)
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: iconName(for: item))
                            .font(.body.weight(.semibold))
                            .foregroundStyle(CubbyTheme.emerald)
                            .frame(width: 24)

                        VStack(alignment: .leading, spacing: 2) {
                            Text(item.title)
                                .font(.body.weight(.medium))
                                .foregroundStyle(.primary)
                                .multilineTextAlignment(.leading)

                            if let subtitle = placedItemSubtitle(item) {
                                Text(subtitle)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(2)
                            }
                        }
                        Spacer(minLength: 4)
                    }
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)

                if item.itemKind == .asset {
                    placedAssetQuickActionButton(item: item)
                } else if item.itemKind == .lesson {
                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tertiary)
                        .accessibilityHidden(true)
                }
            }

            // 1-tap classroom Audio & Quick Look chips for Lessons
            if item.itemKind == .lesson
                && (!item.lessonAudioAssets.isEmpty || !item.lessonPreviewAssets.isEmpty)
            {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(item.lessonAudioAssets, id: \.id) { audioAsset in
                            let isPlaying = environment.audioPlayerStore.isPlaying(assetId: audioAsset.id)
                            Button {
                                CubbyTheme.triggerLightImpactHaptic()
                                environment.openAssetQuickAction(audioAsset)
                            } label: {
                                Label(
                                    audioAsset.title,
                                    systemImage: isPlaying ? "pause.fill" : "play.fill"
                                )
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(isPlaying ? Color.white : CubbyTheme.emerald)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(
                                    Capsule()
                                        .fill(isPlaying ? CubbyTheme.emerald : CubbyTheme.emerald.opacity(0.14))
                                )
                            }
                            .buttonStyle(.plain)
                        }

                        ForEach(item.lessonPreviewAssets, id: \.id) { previewAsset in
                            Button {
                                environment.openAssetQuickAction(previewAsset)
                            } label: {
                                Label(
                                    previewAsset.title,
                                    systemImage: CubbyTheme.symbolName(for: previewAsset.kind)
                                )
                                .font(.caption.weight(.medium))
                                .foregroundStyle(.primary)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(CubbyTheme.groupedBackground, in: Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }

            // 1-tap child Asset chips for scheduled Asset Groups
            if item.itemKind == .assetGroup, let group = item.assetGroup, !group.assets.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(group.assets, id: \.id) { childAsset in
                            Button {
                                environment.openAssetQuickAction(childAsset)
                            } label: {
                                Label(
                                    childAsset.title,
                                    systemImage: childAsset.kind == .audio
                                        ? (environment.audioPlayerStore.isPlaying(assetId: childAsset.id)
                                            ? "pause.fill" : "play.fill")
                                        : CubbyTheme.symbolName(for: childAsset.kind)
                                )
                                .font(.caption.weight(.medium))
                                .foregroundStyle(.primary)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(CubbyTheme.groupedBackground, in: Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
        }
        .padding(.vertical, 6)
    }

    @ViewBuilder
    private func placedAssetQuickActionButton(item: MobileTimetablePlacedItem) -> some View {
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

    private func iconName(for item: MobileTimetablePlacedItem) -> String {
        switch item.itemKind {
        case .lesson: "book.closed.fill"
        case .asset: CubbyTheme.symbolName(for: item.assetKind ?? .other)
        case .assetGroup: "square.stack.3d.up.fill"
        }
    }

    private func placedItemSubtitle(_ item: MobileTimetablePlacedItem) -> String? {
        var parts: [String] = []
        if !item.propLabels.isEmpty {
            parts.append("Props: \(item.propLabels.joined(separator: ", "))")
        }
        if item.remainingPrepCount > 0 {
            parts.append("\(item.remainingPrepCount) prep left")
        }
        if item.isMissing {
            parts.append("File missing locally")
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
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

// MARK: - Prep Checklist Detent Sheet

/// Detent sheet (`.medium`, `.large`) allowing the teacher to check off *Print*, *Laminate*,
/// *Cut*, or custom **Prep Steps** and toggle **Already Made** with haptic feedback, persisted
/// directly via `CubbyClient` (`ADR-0016`, Ticket 10).
public struct PrepChecklistSheetView: View {
    @Environment(\.dismiss) private var dismiss
    public let store: TimetableStore
    public let environment: CubbyAppEnvironment
    public let onRequestPrintRemaining: ((String) -> Void)?

    public init(
        store: TimetableStore,
        environment: CubbyAppEnvironment,
        onRequestPrintRemaining: ((String) -> Void)? = nil
    ) {
        self.store = store
        self.environment = environment
        self.onRequestPrintRemaining = onRequestPrintRemaining
    }

    public var body: some View {
        NavigationStack {
            Group {
                if let checklist = store.prepChecklist {
                    if checklist.items.isEmpty {
                        ContentUnavailableView(
                            "Nothing to Prep",
                            systemImage: "checkmark.seal.fill",
                            description: Text("All scheduled Assets for this Timetable Week are ready.")
                        )
                    } else {
                        List {
                            Section {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text("\(checklist.readyAssets) of \(checklist.totalAssets) Assets Ready")
                                            .font(.headline)
                                            .monospacedDigit()
                                        Text(
                                            checklist.remainingTotalCount == 0
                                                ? "Week is classroom-ready."
                                                : "\(checklist.remainingPrintCount) print · \(checklist.remainingOtherPrepCount) other steps left"
                                        )
                                        .font(.footnote)
                                        .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Image(
                                        systemName: checklist.isWeekReady
                                            ? "checkmark.circle.fill"
                                            : "checklist"
                                    )
                                    .font(.title2)
                                    .foregroundStyle(
                                        checklist.isWeekReady ? CubbyTheme.emerald : .secondary
                                    )
                                }
                                .padding(.vertical, 4)

                                if checklist.remainingPrintCount > 0 {
                                    Button {
                                        CubbyTheme.triggerLightImpactHaptic()
                                        let weekStart = checklist.weekStartDate
                                        if let onRequestPrintRemaining {
                                            onRequestPrintRemaining(weekStart)
                                            dismiss()
                                        } else {
                                            dismiss()
                                            environment.presentPrintBatch(
                                                for: .timetableWeekRemaining(weekStartDate: weekStart)
                                            )
                                        }
                                    } label: {
                                        Label(
                                            "Print Remaining (\(checklist.remainingPrintCount))",
                                            systemImage: "printer"
                                        )
                                        .font(.subheadline.weight(.semibold))
                                        .monospacedDigit()
                                        .frame(maxWidth: .infinity, minHeight: 44)
                                    }
                                    .buttonStyle(.borderedProminent)
                                    .tint(CubbyTheme.emerald)
                                    .accessibilityIdentifier("cubby.prepSheet.printRemaining")
                                }
                            }

                            Section("Scheduled Assets") {
                                ForEach(checklist.items, id: \.assetId) { item in
                                    prepItemRow(item: item)
                                }
                            }
                        }
                    }
                } else if store.isLoadingPrepChecklist {
                    ProgressView("Loading Prep Checklist…")
                } else {
                    ContentUnavailableView(
                        "Prep Checklist Unavailable",
                        systemImage: "checklist",
                        description: Text(store.errorMessage ?? "Unable to load Prep Checklist.")
                    )
                }
            }
            .navigationTitle("Prep Checklist")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                        .accessibilityIdentifier("cubby.prepSheet.done")
                }
            }
        }
        .tint(CubbyTheme.emerald)
        .task {
            if store.prepChecklist == nil {
                await store.loadPrepChecklist()
            }
        }
    }

    private func prepItemRow(item: MobilePrepChecklistItem) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Image(systemName: CubbyTheme.symbolName(for: item.kind))
                    .foregroundStyle(item.isReady ? CubbyTheme.emerald : .secondary)

                VStack(alignment: .leading, spacing: 2) {
                    Text(item.title)
                        .font(.body.weight(.medium))
                        .foregroundStyle(.primary)
                    if !item.sourceTitles.isEmpty {
                        Text(item.sourceTitles.joined(separator: " · "))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Spacer()

                if item.localFilePath != nil && !item.isMissing {
                    Button {
                        environment.previewFileInQuickLook(
                            localFilePath: item.localFilePath,
                            title: item.title,
                            expectedFilename: item.filename
                        )
                    } label: {
                        Image(systemName: "eye")
                            .foregroundStyle(CubbyTheme.emerald)
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Preview \(item.title)")
                }
            }

            if !item.steps.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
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
                                        .font(.subheadline.weight(.medium))
                                }
                                .foregroundStyle(isDone ? Color.white : .primary)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(
                                    Capsule()
                                        .fill(isDone ? CubbyTheme.emerald : CubbyTheme.secondaryBackground)
                                )
                            }
                            .buttonStyle(.plain)
                            .disabled(item.alreadyMade)
                            .accessibilityLabel("\(stepState.label), \(isDone ? "completed" : "remaining")")
                        }
                    }
                }
            }

            Toggle(
                isOn: Binding(
                    get: { item.alreadyMade },
                    set: { newValue in
                        CubbyTheme.triggerSuccessHaptic()
                        Task {
                            await store.setAssetAlreadyMade(
                                assetId: item.assetId,
                                alreadyMade: newValue
                            )
                        }
                    }
                )
            ) {
                Text("Already Made")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            .tint(CubbyTheme.emerald)
            .frame(minHeight: 44)
        }
        .padding(.vertical, 4)
    }
}
