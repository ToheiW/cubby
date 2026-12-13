import SwiftUI

/// Single Cubby Emerald accent tint (`ADR-0016`).
private enum PlanningCardTheme {
    static let emerald = Color(red: 0.063, green: 0.725, blue: 0.506)
}

/// Expandable, removable **Planning Context** card displayed above the Gemini composer.
///
/// Shows:
/// - Lesson summary (title, aims/instructions/notes, Themes)
/// - Explicit originating Timetable **Slot** timing, label, and notes (when opened from Timetable)
/// - Required **Props** listed separately from resources
/// - Linked standalone **Assets** with individual file selection toggles
/// - Collapsible **Asset Groups** (ADR-0006 group-owned tags + individual member toggles)
/// - Local update notice (`"Lesson updated since you started this draft"`) and unavailable-source notice
public struct PlanningContextCardView: View {
    @Bindable var store: GeminiStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isExpanded = false
    @State private var expandedGroupIds: Set<String> = []

    public init(store: GeminiStore) {
        self.store = store
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let notice = store.contextUpdateNotice, !notice.isEmpty {
                noticeBanner(
                    text: notice,
                    systemImage: "arrow.triangle.2.circlepath.circle.fill",
                    tint: PlanningCardTheme.emerald,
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
                contextCard(snapshot: snapshot)
            }
        }
    }

    // MARK: - Expandable Context Card

    private func contextCard(snapshot: PlanningContextSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Button {
                    toggleCardExpansion()
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: "book.closed.fill")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(PlanningCardTheme.emerald)
                            .accessibilityHidden(true)

                        VStack(alignment: .leading, spacing: 2) {
                            Text(collapsedTitle(for: snapshot))
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.primary)
                                .lineLimit(1)

                            Text(collapsedSubtitle(for: snapshot))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }

                        Spacer(minLength: 4)

                        Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isExpanded ? "Collapse planning context" : "Expand planning context")
                .accessibilityIdentifier("cubby.gemini.contextCard.toggle")

                Button {
                    store.removePlanningContext()
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.body)
                        .foregroundStyle(.secondary)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Remove planning context")
                .accessibilityIdentifier("cubby.gemini.contextCard.remove")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 4)

            if isExpanded {
                Divider()
                    .padding(.horizontal, 12)

                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        if let slot = snapshot.slot {
                            slotTimingBlock(slot)
                        }

                        lessonSummaryBlock(snapshot)

                        if !snapshot.requiredProps.isEmpty {
                            requiredPropsBlock(snapshot.requiredProps)
                        }

                        if !snapshot.standaloneAssets.isEmpty || !snapshot.assetGroups.isEmpty {
                            resourcesSelectionBlock(snapshot)
                        }

                        Button(role: .destructive) {
                            store.removePlanningContext()
                        } label: {
                            Label("Remove context", systemImage: "xmark.circle")
                                .font(.footnote.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 38)
                        }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("cubby.gemini.contextCard.removeButton")
                    }
                    .padding(12)
                }
                .frame(minHeight: 160, maxHeight: 240)
            }
        }
        .background(cardBackgroundColor, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .stroke(PlanningCardTheme.emerald.opacity(0.22), lineWidth: 1)
        )
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("cubby.gemini.contextCard")
    }

    // MARK: - Expanded Sections

    private func slotTimingBlock(_ slot: PlanningSlotOrigin) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Label("Scheduled Slot", systemImage: "clock")
                .font(.caption.weight(.semibold))
                .foregroundStyle(PlanningCardTheme.emerald)

            HStack(spacing: 6) {
                Text("\(slot.dayName) · \(slot.date)")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.primary)
                Text("·")
                    .foregroundStyle(.secondary)
                Text(slot.displayTime)
                    .font(.footnote.weight(.medium))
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
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
            }

            if let note = slot.freeformNote?.trimmingCharacters(in: .whitespacesAndNewlines),
               !note.isEmpty
            {
                Text(note)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func lessonSummaryBlock(_ snapshot: PlanningContextSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Lesson Summary")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)

            let aims = snapshot.aimsMarkdown.trimmingCharacters(in: .whitespacesAndNewlines)
            if aims.isEmpty {
                Text("No aims or notes recorded yet.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else {
                Text(aims)
                    .font(.caption)
                    .foregroundStyle(.primary)
                    .lineLimit(6)
            }

            if !snapshot.themeNames.isEmpty {
                Text("Themes: \(snapshot.themeNames.joined(separator: ", "))")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func requiredPropsBlock(_ props: [String]) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Label("Required Props (not assumed on hand)", systemImage: "shippingbox")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)

            ForEach(props, id: \.self) { prop in
                HStack(spacing: 6) {
                    Circle()
                        .fill(PlanningCardTheme.emerald)
                        .frame(width: 5, height: 5)
                    Text(prop)
                        .font(.caption)
                        .foregroundStyle(.primary)
                }
            }
        }
    }

    private func resourcesSelectionBlock(_ snapshot: PlanningContextSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Include files with request")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                Text("Asset details are listed automatically. Select files to attach their contents.")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }

            ForEach(snapshot.standaloneAssets) { asset in
                selectableAssetRow(asset)
            }

            ForEach(snapshot.assetGroups) { group in
                assetGroupDisclosure(group)
            }
        }
    }

    private func assetGroupDisclosure(_ group: PlanningAssetGroupItem) -> some View {
        let isGroupExpanded = expandedGroupIds.contains(group.id)
        let selectedInGroup = group.members.filter { store.selectedContextAssetIds.contains($0.id) }.count

        return VStack(alignment: .leading, spacing: 6) {
            Button {
                toggleGroupExpansion(group.id)
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: "square.stack.3d.up.fill")
                        .font(.caption)
                        .foregroundStyle(PlanningCardTheme.emerald)

                    VStack(alignment: .leading, spacing: 2) {
                        Text(group.title)
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.primary)
                            .lineLimit(1)
                        HStack(spacing: 6) {
                            Text("\(group.members.count) \(group.members.count == 1 ? "file" : "files")")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            if selectedInGroup > 0 {
                                Text("· \(selectedInGroup) selected")
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(PlanningCardTheme.emerald)
                            }
                            if !group.tags.isEmpty {
                                Text("· \(group.tags.joined(separator: ", "))")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                        }
                    }

                    Spacer(minLength: 4)

                    Image(systemName: isGroupExpanded ? "chevron.up" : "chevron.down")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .frame(minHeight: 38)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("cubby.gemini.contextGroup.\(group.id)")

            if isGroupExpanded {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(group.members) { member in
                        selectableAssetRow(member)
                            .padding(.leading, 14)
                    }
                }
            }
        }
        .padding(8)
        .background(groupSurfaceColor, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }

    private func selectableAssetRow(_ asset: PlanningAssetItem) -> some View {
        let isSelected = store.selectedContextAssetIds.contains(asset.id)
        let isSelectable = asset.supportsInlineContent && !asset.isMissing

        return Button {
            guard isSelectable else { return }
            store.toggleContextAssetSelection(asset.id)
        } label: {
            HStack(alignment: .top, spacing: 8) {
                Image(systemName: isSelected ? "checkmark.square.fill" : "square")
                    .font(.body)
                    .foregroundStyle(
                        isSelectable
                            ? (isSelected ? PlanningCardTheme.emerald : Color.secondary)
                            : Color.secondary.opacity(0.4)
                    )
                    .frame(width: 24, height: 24)

                VStack(alignment: .leading, spacing: 2) {
                    Text(asset.title)
                        .font(.caption.weight(.medium))
                        .foregroundStyle(isSelectable ? .primary : .secondary)
                        .multilineTextAlignment(.leading)

                    HStack(spacing: 6) {
                        Text(asset.kind.uppercased())
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                        if asset.isMissing {
                            Text("Missing locally")
                                .font(.caption2)
                                .foregroundStyle(.orange)
                        } else if !asset.supportsInlineContent {
                            Text("Metadata only")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                        }
                        if !asset.tags.isEmpty {
                            Text("· \(asset.tags.joined(separator: ", "))")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }

                    if !asset.description.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text(asset.description)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(.vertical, 4)
            .frame(minHeight: 36, alignment: .leading)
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

    private func collapsedTitle(for snapshot: PlanningContextSnapshot) -> String {
        let totalAssets = snapshot.standaloneAssets.count
            + snapshot.assetGroups.reduce(0) { $0 + $1.members.count }
        if totalAssets > 0 {
            return "\(snapshot.lessonTitle) · \(totalAssets) \(totalAssets == 1 ? "Asset" : "Assets")"
        }
        return snapshot.lessonTitle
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
        if !snapshot.requiredProps.isEmpty {
            parts.append("\(snapshot.requiredProps.count) \(snapshot.requiredProps.count == 1 ? "Prop" : "Props")")
        }
        if !store.selectedContextAssetIds.isEmpty {
            let count = store.selectedContextAssetIds.count
            parts.append("\(count) \(count == 1 ? "file" : "files") included")
        }
        if parts.isEmpty {
            return "Tap to review what Gemini receives"
        }
        return parts.joined(separator: " · ")
    }

    private func toggleCardExpansion() {
        if reduceMotion {
            isExpanded.toggle()
        } else {
            withAnimation(.easeInOut(duration: 0.18)) {
                isExpanded.toggle()
            }
        }
    }

    private func toggleGroupExpansion(_ groupId: String) {
        let mutate = {
            if expandedGroupIds.contains(groupId) {
                expandedGroupIds.remove(groupId)
            } else {
                expandedGroupIds.insert(groupId)
            }
        }
        if reduceMotion {
            mutate()
        } else {
            withAnimation(.easeInOut(duration: 0.18), mutate)
        }
    }

    private var cardBackgroundColor: Color {
        PlanningCardTheme.emerald.opacity(0.10)
    }

    private var groupSurfaceColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}

/// Editable shortcut chips that populate the Gemini composer without auto-sending.
public struct PlanningShortcutsStripView: View {
    let onSelect: (PlanningShortcut) -> Void

    public init(onSelect: @escaping (PlanningShortcut) -> Void) {
        self.onSelect = onSelect
    }

    public var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(PlanningShortcut.allCases) { shortcut in
                    Button {
                        onSelect(shortcut)
                    } label: {
                        Label(shortcut.title, systemImage: shortcut.systemImage)
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.primary)
                            .padding(.horizontal, 12)
                            .frame(minHeight: 36)
                            .background(chipBackgroundColor, in: Capsule())
                            .overlay(
                                Capsule()
                                    .stroke(Color.secondary.opacity(0.22), lineWidth: 1)
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Fill \(shortcut.title) prompt")
                    .accessibilityIdentifier("cubby.gemini.shortcut.\(shortcut.rawValue)")
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 2)
        }
    }

    private var chipBackgroundColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}
