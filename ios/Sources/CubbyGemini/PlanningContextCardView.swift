import SwiftUI

/// Compact, removable **Planning Context** pill displayed above the composer with a dedicated
/// native **Lesson Context** sheet for inspecting Slot timing, Props, and selectable Assets.
///
/// Removing context shows a reversible `"Lesson context removed · Undo"` bar so accidental taps
/// never strand the draft without its Lesson.
public struct PlanningContextCardView: View {
    @Bindable var store: GeminiStore
    @State private var isInspectorPresented = false
    @State private var isClassPulseSheetPresented = false
    @State private var expandedGroupIds: Set<String> = []

    public init(store: GeminiStore) {
        self.store = store
    }

    private var showsRemovedUndoBar: Bool {
        if case .lesson = store.currentScope, store.isContextRemoved {
            return true
        }
        return false
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let notice = store.contextUpdateNotice, !notice.isEmpty {
                noticeBanner(
                    text: notice,
                    systemImage: "arrow.triangle.2.circlepath.circle.fill",
                    tint: CubbyGeminiTheme.accent,
                    identifier: "cubby.gemini.contextUpdatedNotice"
                )
            }

            if let unavailable = store.unavailableSourceNotice, !unavailable.isEmpty {
                noticeBanner(
                    text: unavailable,
                    systemImage: "exclamationmark.triangle.fill",
                    tint: .orange,
                    identifier: "cubby.gemini.unavailableSourceNotice"
                )
            }

            if let snapshot = store.planningContext, !store.isContextRemoved {
                compactContextPill(snapshot: snapshot)
                    .sheet(isPresented: $isInspectorPresented) {
                        lessonContextInspectorSheet(snapshot: snapshot)
                    }
            } else if showsRemovedUndoBar {
                HStack(spacing: 10) {
                    Text("Lesson context removed")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                    Spacer(minLength: 8)
                    Button("Undo") {
                        CubbyGeminiTheme.triggerSelectionHaptic()
                        Task { await store.restorePlanningContext() }
                    }
                    .font(.subheadline.weight(.semibold))
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("cubby.gemini.contextCard.undo")
                }
                .padding(.horizontal, 14)
                .background(
                    CubbyGeminiTheme.secondaryBackground,
                    in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                )
                .accessibilityIdentifier("cubby.gemini.contextCard.removedBar")
            }

            if store.activeThreadId == nil, let pulse = store.availableClassPulse {
                classPulseTogglePill(pulse: pulse)
                    .sheet(isPresented: $isClassPulseSheetPresented) {
                        classPulseQuickViewSheet(pulse: pulse)
                    }
            }
        }
    }

    // MARK: - 1-Tap Class Pulse Toggle Pill (`ADR-0021`)

    private func classPulseTogglePill(pulse: PlanningClassPulseSnapshot) -> some View {
        let isOn = store.includeClassPulse
        return HStack(spacing: 8) {
            Button {
                CubbyGeminiTheme.triggerSelectionHaptic()
                store.toggleIncludeClassPulse()
            } label: {
                Image(systemName: isOn ? "checkmark.circle.fill" : "circle")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(isOn ? CubbyGeminiTheme.accent : Color.secondary)
                    .frame(minWidth: 32, minHeight: 36)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isOn ? "Exclude Class Pulse" : "Include Class Pulse")
            .accessibilityIdentifier("cubby.gemini.classPulse.toggle")

            Button {
                CubbyGeminiTheme.triggerSelectionHaptic()
                isClassPulseSheetPresented = true
            } label: {
                HStack(spacing: 6) {
                    Text("Class Pulse")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(isOn ? .primary : .secondary)

                    if let themeName = pulse.activeThemeName, !themeName.isEmpty {
                        Text("· \(themeName)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    } else if pulse.isStale {
                        Text("· Stale")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.orange)
                    }

                    Spacer(minLength: 4)

                    Text(isOn ? "On" : "Off")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(isOn ? CubbyGeminiTheme.accent : .secondary)
                }
                .frame(minHeight: 36)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Inspect Class Pulse")
            .accessibilityIdentifier("cubby.gemini.classPulse.inspect")
        }
        .padding(.horizontal, 10)
        .background(
            isOn ? CubbyGeminiTheme.accent.opacity(0.08) : CubbyGeminiTheme.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 10, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .stroke(
                    isOn ? CubbyGeminiTheme.accent.opacity(0.24) : Color.secondary.opacity(0.18),
                    lineWidth: 1
                )
        )
        .accessibilityIdentifier("cubby.gemini.classPulse.pill")
    }

    private func classPulseQuickViewSheet(pulse: PlanningClassPulseSnapshot) -> some View {
        NavigationStack {
            Form {
                Section {
                    Toggle(
                        "Include in this Planning Chat",
                        isOn: Binding(
                            get: { store.includeClassPulse },
                            set: { store.setIncludeClassPulse($0) }
                        )
                    )
                    .tint(CubbyGeminiTheme.accent)
                } footer: {
                    Text("Attached as soft planning hints. Turn off for unrelated chats.")
                }

                if (pulse.activeThemeName?.isEmpty == false) || (pulse.themeFocusNote?.isEmpty == false) {
                    Section("Active Theme") {
                        if let themeName = pulse.activeThemeName, !themeName.isEmpty {
                            Text(themeName)
                                .font(.subheadline.weight(.semibold))
                        }
                        if let focus = pulse.themeFocusNote, !focus.isEmpty {
                            Text(focus)
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        }
                    }
                }

                Section {
                    let body = pulse.bodyMarkdown.trimmingCharacters(in: .whitespacesAndNewlines)
                    if body.isEmpty {
                        Text("No Class Pulse notes yet.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    } else {
                        Text(body)
                            .font(.subheadline)
                            .textSelection(.enabled)
                    }
                } header: {
                    HStack {
                        Text("Class Pulse")
                        Spacer()
                        Text(pulse.ageLabel)
                            .font(.caption)
                            .textCase(nil)
                            .foregroundStyle(pulse.isStale ? .orange : .secondary)
                    }
                }

                if let onEditClassPulse = store.onEditClassPulse {
                    Section {
                        Button {
                            isClassPulseSheetPresented = false
                            onEditClassPulse()
                        } label: {
                            Label("Edit Class Pulse", systemImage: "square.and.pencil")
                                .frame(maxWidth: .infinity, alignment: .center)
                        }
                        .accessibilityIdentifier("cubby.gemini.classPulse.editButton")
                    }
                }
            }
            .navigationTitle("Class Pulse")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { isClassPulseSheetPresented = false }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .tint(CubbyGeminiTheme.accent)
    }

    // MARK: - Compact Pill (Single Row Above Composer)

    private func compactContextPill(snapshot: PlanningContextSnapshot) -> some View {
        Button {
            CubbyGeminiTheme.triggerSelectionHaptic()
            isInspectorPresented = true
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "book.closed.fill")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(CubbyGeminiTheme.accent)
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 2) {
                    Text(snapshot.lessonTitle)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                        .lineLimit(1)

                    Text(collapsedSubtitle(for: snapshot))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer(minLength: 4)

                Text("Inspect")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(CubbyGeminiTheme.accent)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(minHeight: 48)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .background(
            CubbyGeminiTheme.accent.opacity(0.10),
            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .stroke(CubbyGeminiTheme.accent.opacity(0.24), lineWidth: 1)
        )
        .accessibilityLabel("Inspect planning context for \(snapshot.lessonTitle)")
        .accessibilityIdentifier("cubby.gemini.contextCard.toggle")
    }

    // MARK: - Dedicated Lesson Context Inspector Sheet

    private func lessonContextInspectorSheet(snapshot: PlanningContextSnapshot) -> some View {
        NavigationStack {
            Form {
                if let slot = snapshot.slot {
                    Section("Scheduled Slot") {
                        VStack(alignment: .leading, spacing: 4) {
                            HStack(spacing: 6) {
                                Text("\(slot.dayName) · \(slot.date)")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.primary)
                                Text("·")
                                    .foregroundStyle(.secondary)
                                Text(slot.displayTime)
                                    .font(.subheadline.weight(.medium))
                                    .monospacedDigit()
                                    .foregroundStyle(.primary)
                                if let duration = slot.durationMinutes {
                                    Text("(\(duration) min)")
                                        .font(.caption)
                                        .monospacedDigit()
                                        .foregroundStyle(.secondary)
                                }
                            }

                            if let label = slot.effectiveLabel, !label.isEmpty {
                                Text(label)
                                    .font(.footnote.weight(.medium))
                                    .foregroundStyle(.secondary)
                            }

                            if let note = slot.freeformNote?.trimmingCharacters(in: .whitespacesAndNewlines),
                               !note.isEmpty
                            {
                                Text(note)
                                    .font(.footnote)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .padding(.vertical, 2)
                    }
                }

                Section("Lesson Summary") {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(snapshot.lessonTitle)
                            .font(.headline)
                            .foregroundStyle(.primary)

                        let aims = snapshot.aimsMarkdown.trimmingCharacters(in: .whitespacesAndNewlines)
                        if aims.isEmpty {
                            Text("No aims or notes recorded yet.")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        } else {
                            Text(aims)
                                .font(.subheadline)
                                .foregroundStyle(.primary)
                        }

                        if !snapshot.themeNames.isEmpty {
                            Text("Themes: \(snapshot.themeNames.joined(separator: ", "))")
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .padding(.vertical, 2)
                }

                if !snapshot.requiredProps.isEmpty {
                    Section("Props for this Lesson") {
                        ForEach(snapshot.requiredProps, id: \.self) { prop in
                            Label(prop, systemImage: "shippingbox")
                                .font(.subheadline)
                                .foregroundStyle(.primary)
                        }
                    }
                }

                if !snapshot.lessonRecentReflections.isEmpty {
                    Section {
                        ForEach(snapshot.lessonRecentReflections) { reflection in
                            VStack(alignment: .leading, spacing: 4) {
                                HStack(spacing: 6) {
                                    Text(reflection.relativeAge)
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.primary)
                                    Text("· \(reflection.cohortBadge)")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                if !reflection.signals.isEmpty {
                                    Text(reflection.signals.joined(separator: " · "))
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(CubbyGeminiTheme.accent)
                                }
                                if !reflection.notes.isEmpty {
                                    Text(reflection.notes)
                                        .font(.subheadline)
                                        .foregroundStyle(.primary)
                                }
                            }
                            .padding(.vertical, 2)
                        }
                    } header: {
                        Text("Recent Reflections")
                    } footer: {
                        Text("Included as lightweight soft hints.")
                    }
                }

                if !snapshot.standaloneAssets.isEmpty || !snapshot.assetGroups.isEmpty {
                    Section {
                        ForEach(snapshot.standaloneAssets) { asset in
                            selectableAssetRow(asset)
                        }

                        ForEach(snapshot.assetGroups) { group in
                            assetGroupDisclosure(group)
                        }
                    } header: {
                        Text("Linked Assets")
                    } footer: {
                        Text(
                            "Lesson title, aims, and Asset notes are shared automatically. Select PDFs or images above if you want Cubby to read their contents."
                        )
                    }
                }

                Section {
                    Button("Remove Lesson Context", role: .destructive) {
                        CubbyGeminiTheme.triggerLightImpactHaptic()
                        isInspectorPresented = false
                        store.removePlanningContext()
                    }
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .accessibilityIdentifier("cubby.gemini.contextCard.removeButton")
                }
            }
            .navigationTitle("Lesson Context")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") {
                        isInspectorPresented = false
                    }
                    .accessibilityIdentifier("cubby.gemini.contextCard.done")
                }
            }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .tint(CubbyGeminiTheme.accent)
        .accessibilityIdentifier("cubby.gemini.contextCard")
    }

    private func assetGroupDisclosure(_ group: PlanningAssetGroupItem) -> some View {
        let isGroupExpanded = expandedGroupIds.contains(group.id)
        let selectedInGroup = group.members.filter { store.selectedContextAssetIds.contains($0.id) }.count

        return DisclosureGroup(
            isExpanded: Binding(
                get: { isGroupExpanded },
                set: { expanded in
                    if expanded {
                        expandedGroupIds.insert(group.id)
                    } else {
                        expandedGroupIds.remove(group.id)
                    }
                }
            )
        ) {
            ForEach(group.members) { member in
                selectableAssetRow(member)
            }
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "square.stack.3d.up.fill")
                    .font(.subheadline)
                    .foregroundStyle(CubbyGeminiTheme.accent)

                VStack(alignment: .leading, spacing: 2) {
                    Text(group.title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                        .lineLimit(1)
                    HStack(spacing: 6) {
                        Text("\(group.members.count) \(group.members.count == 1 ? "Asset" : "Assets")")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        if selectedInGroup > 0 {
                            Text("· \(selectedInGroup) attached")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(CubbyGeminiTheme.accent)
                        }
                        if !group.tags.isEmpty {
                            Text("· \(group.tags.joined(separator: ", "))")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }
            }
            .frame(minHeight: 44)
        }
        .accessibilityIdentifier("cubby.gemini.contextGroup.\(group.id)")
    }

    private func selectableAssetRow(_ asset: PlanningAssetItem) -> some View {
        let isSelected = store.selectedContextAssetIds.contains(asset.id)
        let isSelectable = asset.supportsInlineContent && !asset.isMissing

        return Button {
            guard isSelectable else { return }
            CubbyGeminiTheme.triggerSelectionHaptic()
            store.toggleContextAssetSelection(asset.id)
        } label: {
            HStack(alignment: .center, spacing: 10) {
                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .font(.title3)
                    .foregroundStyle(
                        isSelectable
                            ? (isSelected ? CubbyGeminiTheme.accent : Color.secondary)
                            : Color.secondary.opacity(0.35)
                    )
                    .frame(width: 26, height: 26)

                VStack(alignment: .leading, spacing: 2) {
                    Text(asset.title)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(isSelectable ? .primary : .secondary)
                        .multilineTextAlignment(.leading)

                    HStack(spacing: 6) {
                        Text(asset.kind)
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.secondary)
                        if asset.isMissing {
                            Text("· Missing on this iPhone")
                                .font(.caption)
                                .foregroundStyle(.orange)
                        } else if !asset.supportsInlineContent {
                            Text("· Name and notes included")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        } else if isSelected {
                            Text("· Full file attached")
                                .font(.caption.weight(.medium))
                                .foregroundStyle(CubbyGeminiTheme.accent)
                        }
                    }

                    if !asset.description.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text(asset.description)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                }
                Spacer(minLength: 0)
            }
            .frame(minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!isSelectable)
        .accessibilityLabel(
            isSelected
                ? "Exclude \(asset.title) file contents"
                : "Include \(asset.title) file contents"
        )
        .accessibilityIdentifier("cubby.gemini.contextAsset.\(asset.id)")
    }

    // MARK: - Helpers

    private func noticeBanner(
        text: String,
        systemImage: String,
        tint: Color,
        identifier: String
    ) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: systemImage)
                .font(.footnote)
                .foregroundStyle(tint)
                .accessibilityHidden(true)
            Text(text)
                .font(.caption.weight(.medium))
                .foregroundStyle(.primary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(tint.opacity(0.12), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .accessibilityIdentifier(identifier)
    }

    private func collapsedSubtitle(for snapshot: PlanningContextSnapshot) -> String {
        var parts: [String] = []
        if let slot = snapshot.slot {
            var timing = "\(slot.dayName) · \(slot.displayTime)"
            if let duration = slot.durationMinutes {
                timing += " (\(duration) min)"
            }
            parts.append(timing)
        }
        let totalAssets = snapshot.standaloneAssets.count
            + snapshot.assetGroups.reduce(0) { $0 + $1.members.count }
        if !store.selectedContextAssetIds.isEmpty {
            let count = store.selectedContextAssetIds.count
            parts.append("\(count) of \(totalAssets) \(totalAssets == 1 ? "Asset" : "Assets") attached")
        } else if totalAssets > 0 {
            parts.append("\(totalAssets) \(totalAssets == 1 ? "Asset" : "Assets")")
        }
        if !snapshot.requiredProps.isEmpty {
            parts.append("\(snapshot.requiredProps.count) \(snapshot.requiredProps.count == 1 ? "Prop" : "Props")")
        }
        if parts.isEmpty {
            return "Tap to inspect what Cubby receives"
        }
        return parts.joined(separator: " · ")
    }
}

/// General Vault-scoped starter prompts shown on an empty general Planning Chat (when no Lesson is attached).
public struct GeneralPlanningStarter: Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let systemImage: String
    public let prompt: String

    public static let defaults: [GeneralPlanningStarter] = [
        GeneralPlanningStarter(
            id: "prep",
            title: "Check this week's Prep",
            systemImage: "checklist",
            prompt: "Check my Prep Checklist for this Timetable Week and list what still needs printing or cutting."
        ),
        GeneralPlanningStarter(
            id: "tomorrow",
            title: "Review tomorrow's Timetable",
            systemImage: "calendar.day.timeline.left",
            prompt: "Summarize my Lessons and required Props for tomorrow's Timetable Slots."
        ),
        GeneralPlanningStarter(
            id: "worksheet",
            title: "Draft a printable A4 worksheet",
            systemImage: "doc.richtext",
            prompt: "Create a printable A4 worksheet for my class. Ask me for the Theme and age group if needed."
        ),
        GeneralPlanningStarter(
            id: "library",
            title: "Find Lessons in my Vault",
            systemImage: "books.vertical",
            prompt: "Search my Vault for Lessons and Assets I can reuse this week."
        ),
    ]
}

/// Editable shortcut prompts rendered inside the empty conversation canvas with >= 44 pt touch targets.
public struct PlanningShortcutsStripView: View {
    let onSelect: (PlanningShortcut) -> Void

    public init(onSelect: @escaping (PlanningShortcut) -> Void) {
        self.onSelect = onSelect
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(PlanningShortcut.allCases) { shortcut in
                Button {
                    CubbyGeminiTheme.triggerSelectionHaptic()
                    onSelect(shortcut)
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: shortcut.systemImage)
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(CubbyGeminiTheme.accent)
                            .frame(width: 22)
                        Text(shortcut.title)
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(.primary)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 14)
                    .frame(minHeight: 44)
                    .background(
                        CubbyGeminiTheme.secondaryBackground,
                        in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .stroke(Color.secondary.opacity(0.18), lineWidth: 1)
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Fill \(shortcut.title) prompt")
                .accessibilityIdentifier("cubby.gemini.shortcut.\(shortcut.rawValue)")
            }
        }
    }
}
