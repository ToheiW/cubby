import SwiftUI

/// Tab 2 — **Class** (`Notes | Roster`, with no Class name in the navigation header).
///
/// Hosts the clean top segmented control ready for ticket `07` to bind live `ClassStore` data.
public struct ClassTabView: View {
    @Bindable public var environment: CubbyAppEnvironment

    public init(environment: CubbyAppEnvironment) {
        self.environment = environment
    }

    public var body: some View {
        VStack(spacing: 0) {
            Picker("Class Section", selection: $environment.selectedClassSegment) {
                ForEach(ClassSegment.allCases) { segment in
                    Text(segment.title)
                        .tag(segment)
                }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(CubbyTheme.groupedBackground)
            .accessibilityIdentifier("cubby.class.segmentPicker")

            Divider()

            switch environment.selectedClassSegment {
            case .notes:
                ContentUnavailableView(
                    "Class Notes",
                    systemImage: "note.text",
                    description: Text("Coverage Radar, Quick Capture, and Daily Log will appear here.")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .accessibilityIdentifier("cubby.class.notesPlaceholder")

            case .roster:
                ContentUnavailableView(
                    "Class Roster",
                    systemImage: "person.2",
                    description: Text("Students and read-only Monthly Reports will appear here.")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .accessibilityIdentifier("cubby.class.rosterPlaceholder")
            }
        }
        .background(CubbyTheme.groupedBackground)
        .navigationTitle("Class")
    }
}
