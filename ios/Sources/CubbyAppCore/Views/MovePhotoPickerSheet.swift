import CubbyClient
import Foundation
import SwiftUI

struct MovePhotoPickerSheet: View {
    let photoCount: Int
    let activities: [MobilePhotoActivityRef]
    let currentActivityId: String
    let onSelectDestination: (String?) -> Void
    @Environment(\.dismiss) private var dismiss

    init(
        photo: MobileClassroomPhoto,
        activities: [MobilePhotoActivityRef],
        currentActivityId: String,
        onSelectDestination: @escaping (String?) -> Void
    ) {
        self.photoCount = 1
        self.activities = activities
        self.currentActivityId = currentActivityId
        self.onSelectDestination = onSelectDestination
    }

    init(
        photoCount: Int,
        activities: [MobilePhotoActivityRef],
        currentActivityId: String,
        onSelectDestination: @escaping (String?) -> Void
    ) {
        self.photoCount = max(1, photoCount)
        self.activities = activities
        self.currentActivityId = currentActivityId
        self.onSelectDestination = onSelectDestination
    }

    private var destinationActivities: [MobilePhotoActivityRef] {
        activities.filter { $0.id != currentActivityId }
    }

    var body: some View {
        NavigationStack {
            List {
                if !destinationActivities.isEmpty {
                    Section("Move to Activity") {
                        ForEach(destinationActivities) { act in
                            Button {
                                onSelectDestination(act.id)
                                dismiss()
                            } label: {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(act.name)
                                            .foregroundStyle(.primary)
                                        Text(CubbyISODate.readableDateLabel(from: act.activityDate))
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    if let cat = act.category {
                                        Text(cat.label)
                                            .font(.caption2.weight(.semibold))
                                            .foregroundStyle(CubbyTheme.color(for: cat.colorToken))
                                    }
                                }
                                .frame(minHeight: 40)
                            }
                        }
                    }
                }

                Section {
                    Button {
                        onSelectDestination(nil)
                        dismiss()
                    } label: {
                        Label("Move to Unassigned", systemImage: "tray")
                            .foregroundStyle(CubbyTheme.warning)
                            .frame(minHeight: 40)
                    }
                } footer: {
                    if destinationActivities.isEmpty {
                        Text("No other Photo Activities exist in this Semester yet.")
                    }
                }
            }
            .navigationTitle(photoCount == 1 ? "Move Photo" : "Move \(photoCount) Photos")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
    }
}
