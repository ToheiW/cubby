import CubbyClient
import SwiftUI

enum EventPalette {
    static let swatches = [
        ("amber", "#fbbf24"), ("emerald", "#34d399"), ("sky", "#38bdf8"),
        ("rose", "#fb7185"), ("violet", "#a78bfa"), ("orange", "#fb923c"),
        ("teal", "#2dd4bf"), ("pink", "#f472b6"), ("blue", "#60a5fa"), ("lime", "#a3e635")
    ]

    static func color(_ token: String) -> Color {
        CubbyTheme.color(for: swatches.first { $0.0 == token }?.1 ?? token)
    }
}

struct CalendarEventEditor: View {
    let store: CalendarStore
    @State var draft: CalendarEventDraft
    @Environment(\.dismiss) private var dismiss
    @State private var confirmingDelete = false
    @ScaledMetric(relativeTo: .subheadline) private var colourWidth: CGFloat = 124
    @State private var choosingColour = false
    @State private var saving = false
    @State private var errorMessage: String?

    private var invalidTime: Bool {
        let input = draft.input
        guard let start = input.startTime, let end = input.endTime else { return false }
        return end < start
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Event title", text: $draft.title)
                        .accessibilityIdentifier("cubby.calendar.eventTitle")
                    colourPicker
                }
                Section("Schedule") {
                    DatePicker("Start date", selection: $draft.start, displayedComponents: .date)
                    Toggle("Multiple days", isOn: $draft.multipleDays)
                    if draft.multipleDays {
                        DatePicker("End date", selection: $draft.end, in: draft.start..., displayedComponents: .date)
                    }
                    Toggle("All day", isOn: $draft.allDay)
                    if !draft.allDay {
                        DatePicker("Starts", selection: $draft.startTime, displayedComponents: .hourAndMinute)
                        Toggle("Set end time", isOn: $draft.includeEndTime)
                        if draft.includeEndTime {
                            DatePicker("Ends", selection: $draft.endTime, displayedComponents: .hourAndMinute)
                        }
                        if invalidTime {
                            Text("End time can’t be earlier than start time.")
                                .foregroundStyle(.red)
                        }
                    }
                }
                Section("Notes") {
                    TextField("Notes (optional)", text: $draft.notes, axis: .vertical)
                        .lineLimit(2...6)
                }
                if let event = draft.original {
                    Section {
                        Button("Delete Event", role: .destructive) { confirmingDelete = true }
                            .confirmationDialog("Delete “\(event.title)”?", isPresented: $confirmingDelete,
                                                titleVisibility: .visible) {
                                Button("Delete Event", role: .destructive) {
                                    perform { try await store.deleteEvent(event) }
                                }
                            } message: {
                                Text("Linked Todos will keep their due dates and lose their link to this event.")
                            }
                    }
                }
            }
            .environment(\.timeZone, .gmt)
            .navigationTitle(draft.original == nil ? "New Event" : "Edit Event")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(draft.original == nil ? "Add" : "Save") {
                        perform { try await store.saveEvent(draft) }
                    }
                    .disabled(draft.input.title.isEmpty || invalidTime)
                }
            }
            .alert("Couldn’t update Calendar", isPresented: Binding(
                get: { errorMessage != nil }, set: { if !$0 { errorMessage = nil } }
            )) {
                Button("OK") {}
            } message: {
                Text(errorMessage ?? "")
            }
        }
        .disabled(saving)
        .interactiveDismissDisabled(saving)
        .tint(CubbyTheme.emerald)
    }

    // Menu picker symbols inherit the sheet tint. Draw the swatches directly in the form.
    private var colourPicker: some View {
        DisclosureGroup(isExpanded: $choosingColour) {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: colourWidth), spacing: 12)], spacing: 0) {
                ForEach(EventPalette.swatches, id: \.0) { token, _ in
                    Button {
                        draft.color = token
                        withAnimation { choosingColour = false }
                    } label: {
                        HStack {
                            swatch(token)
                            Spacer()
                            if draft.color == token {
                                Image(systemName: "checkmark")
                                    .foregroundStyle(CubbyTheme.emerald)
                                    .accessibilityHidden(true)
                            }
                        }
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(draft.color == token ? .isSelected : [])
                }
            }
            .font(.subheadline)
        } label: {
            HStack {
                Text("Colour")
                Spacer()
                swatch(draft.color)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func swatch(_ token: String) -> some View {
        HStack(spacing: 8) {
            Circle()
                .fill(EventPalette.color(token))
                .frame(width: 16, height: 16)
                .accessibilityHidden(true)
            Text(token.capitalized)
        }
    }

    private func perform(_ action: @escaping @MainActor () async throws -> Void) {
        guard !saving else { return }
        saving = true
        Task {
            defer { saving = false }
            do {
                try await action()
                CubbyTheme.triggerSuccessHaptic()
                dismiss()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
