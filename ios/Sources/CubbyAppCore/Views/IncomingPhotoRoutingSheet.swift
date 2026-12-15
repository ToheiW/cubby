import CubbyClient
import Foundation
import SwiftUI

/// Compact in-app routing sheet presented when images arrive via `CFBundleDocumentTypes` +
/// `.onOpenURL` (e.g. "Open in Cubby" from WeChat, Files, or Mail on Free Personal Teams).
///
/// Defaults to **`Classroom Photos`** (offering tappable chips for **`Unassigned`** and recent
/// **Photo Activities**, pre-selecting today's sticky Activity) alongside a 1-tap switch to
/// **`Cubby Inbox`**.
struct IncomingPhotoRoutingSheet: View {
    @Bindable var environment: CubbyAppEnvironment
    let batch: IncomingPhotoRoutingBatch

    @State private var isImporting = false
    @State private var errorMessage: String?

    private var isClassroomPhotosSelected: Bool {
        if case .classroomPhotos = batch.destination {
            return true
        }
        return false
    }

    private var selectedActivityId: String? {
        if case .classroomPhotos(let activityId) = batch.destination {
            return activityId
        }
        return batch.stickyTodayActivityId
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 12) {
                        ZStack {
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(CubbyTheme.emerald.opacity(0.14))
                                .frame(width: 44, height: 44)
                            Image(systemName: batch.files.count == 1 ? "photo" : "photo.stack")
                                .font(.title3)
                                .foregroundStyle(CubbyTheme.emerald)
                        }

                        VStack(alignment: .leading, spacing: 2) {
                            Text(
                                batch.files.count == 1
                                    ? batch.files[0].originalFilename
                                    : "\(batch.files.count) Photos Received"
                            )
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                            Text("Choose where to save locally in Cubby.")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .padding(.vertical, 2)
                }

                Section("Destination") {
                    Picker(
                        "Destination",
                        selection: Binding(
                            get: { isClassroomPhotosSelected },
                            set: { useClassroom in
                                CubbyTheme.triggerSelectionHaptic()
                                if useClassroom {
                                    environment.selectIncomingPhotoDestination(
                                        .classroomPhotos(activityId: batch.stickyTodayActivityId)
                                    )
                                } else {
                                    environment.selectIncomingPhotoDestination(.inbox)
                                }
                            }
                        )
                    ) {
                        Text("Classroom Photos").tag(true)
                        Text("Cubby Inbox").tag(false)
                    }
                    .pickerStyle(.segmented)
                    .accessibilityIdentifier("cubby.openURL.destinationPicker")
                }

                if isClassroomPhotosSelected {
                    Section("Photo Activity") {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 8) {
                                activityChip(
                                    title: "Unassigned",
                                    subtitle: nil,
                                    isSelected: selectedActivityId == nil,
                                    isStickyToday: false
                                ) {
                                    CubbyTheme.triggerSelectionHaptic()
                                    environment.selectIncomingPhotoDestination(
                                        .classroomPhotos(activityId: nil)
                                    )
                                }
                                .accessibilityIdentifier("cubby.openURL.chip.unassigned")

                                ForEach(batch.recentActivities) { activity in
                                    activityChip(
                                        title: activity.name,
                                        subtitle: activity.category?.label
                                            ?? CubbyISODate.readableDateLabel(from: activity.activityDate),
                                        isSelected: selectedActivityId == activity.id,
                                        isStickyToday: batch.stickyTodayActivityId == activity.id
                                    ) {
                                        CubbyTheme.triggerSelectionHaptic()
                                        environment.selectIncomingPhotoDestination(
                                            .classroomPhotos(activityId: activity.id)
                                        )
                                    }
                                    .accessibilityIdentifier("cubby.openURL.chip.\(activity.id)")
                                }
                            }
                            .padding(.vertical, 4)
                        }
                    }
                } else {
                    Section {
                        Label(
                            "Saves into Library → Inbox so you can file it as a teaching Asset later.",
                            systemImage: "tray.and.arrow.down"
                        )
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                    }
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }
            }
            .navigationTitle("Import Photo\(batch.files.count == 1 ? "" : "s")")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        environment.cancelIncomingPhotoRouting()
                    }
                    .disabled(isImporting)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isClassroomPhotosSelected ? "Import" : "Save to Inbox") {
                        Task { await submit() }
                    }
                    .fontWeight(.semibold)
                    .disabled(isImporting)
                    .accessibilityIdentifier("cubby.openURL.confirmButton")
                }
            }
            .interactiveDismissDisabled(isImporting)
        }
        .presentationDetents([.medium, .large])
    }

    private func activityChip(
        title: String,
        subtitle: String?,
        isSelected: Bool,
        isStickyToday: Bool,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    Text(title)
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                    if isStickyToday {
                        Text("Recent")
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(
                                Capsule().fill(
                                    isSelected
                                        ? Color.white.opacity(0.22)
                                        : CubbyTheme.emerald.opacity(0.14)
                                )
                            )
                    }
                }
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.caption2)
                        .opacity(isSelected ? 0.85 : 0.7)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(isSelected ? CubbyTheme.emerald : CubbyTheme.secondaryGroupedBackground)
            )
            .foregroundStyle(isSelected ? .white : .primary)
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(
                        isSelected ? CubbyTheme.emerald : CubbyTheme.separator.opacity(0.5),
                        lineWidth: 1
                    )
            )
        }
        .buttonStyle(.plain)
    }

    private func submit() async {
        isImporting = true
        errorMessage = nil
        defer { isImporting = false }
        do {
            try await environment.confirmIncomingPhotoRouting()
            CubbyTheme.triggerSuccessHaptic()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
