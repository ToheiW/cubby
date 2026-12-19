import CubbyClient
import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

// MARK: - Observation Row Card

struct ObservationRowCard: View {
    let observation: MobileObservation
    let onTap: () -> Void
    var onToggleStar: (() -> Void)? = nil
    var onDelete: (() -> Void)? = nil

    var body: some View {
        Button(action: onTap) {
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .top, spacing: 8) {
                    NotesFlowLayout(horizontalSpacing: 6, verticalSpacing: 6) {
                        if observation.studentNames.isEmpty {
                            Text("Whole Class")
                                .font(.caption.weight(.semibold))
                                .padding(.horizontal, 8)
                                .padding(.vertical, 3)
                                .background(Capsule().fill(Color.secondary.opacity(0.14)))
                                .foregroundStyle(.secondary)
                        } else {
                            let studentPairs: [(id: String, name: String)] =
                                observation.studentIds.count == observation.studentNames.count
                                ? Array(zip(observation.studentIds, observation.studentNames)).map {
                                    (id: $0.0, name: $0.1)
                                }
                                : observation.studentNames.enumerated().map {
                                    (id: "\($0.offset)-\($0.element)", name: $0.element)
                                }
                            ForEach(studentPairs, id: \.id) { student in
                                Text(student.name)
                                    .font(.caption.weight(.semibold))
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 3)
                                    .background(Capsule().fill(CubbyTheme.emerald.opacity(0.14)))
                                    .foregroundStyle(CubbyTheme.accentEmphasis)
                            }
                        }
                    }

                    Spacer(minLength: 4)

                    HStack(spacing: 6) {
                        if observation.isQuote {
                            Image(systemName: "quote.opening")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.indigo)
                                .accessibilityLabel("Quote")
                        }
                        if observation.isMilestone {
                            Image(systemName: "flag.fill")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(CubbyTheme.accentEmphasis)
                                .accessibilityLabel("Milestone")
                        }
                        if observation.starred {
                            Image(systemName: "star.fill")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(CubbyTheme.warning)
                                .accessibilityLabel("Starred")
                        }
                        if let timeLabel = formatObservationTime(observation.observedAt) {
                            Text(timeLabel)
                                .font(.caption2)
                                .monospacedDigit()
                                .foregroundStyle(.secondary)
                        }
                    }
                    .fixedSize(horizontal: true, vertical: false)
                }

                Text(observation.rawText)
                    .font(observation.isQuote ? .body.italic() : .body)
                    .foregroundStyle(.primary)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)

                if observation.contextText != nil || !observation.domains.isEmpty {
                    NotesFlowLayout(horizontalSpacing: 6, verticalSpacing: 6) {
                        ForEach(observation.domains, id: \.id) { domain in
                            Text("#\(domain.name)")
                                .font(.caption2.weight(.semibold))
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule()
                                        .fill(CubbyTheme.color(for: domain.color).opacity(0.14))
                                )
                                .foregroundStyle(CubbyTheme.color(for: domain.color))
                        }

                        if let context = observation.contextText, !context.isEmpty {
                            Text(context)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
            .padding(13)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(CubbyTheme.secondaryGroupedBackground)
            )
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button {
                onTap()
            } label: {
                Label("Edit Observation", systemImage: "pencil")
            }

            if let onToggleStar {
                Button {
                    onToggleStar()
                } label: {
                    Label(
                        observation.starred ? "Remove Star" : "Star Observation",
                        systemImage: observation.starred ? "star.slash" : "star"
                    )
                }
            }

            #if canImport(UIKit)
            Button {
                UIPasteboard.general.string = observation.rawText
            } label: {
                Label("Copy Text", systemImage: "doc.on.doc")
            }
            #endif

            if let onDelete {
                Divider()
                Button(role: .destructive) {
                    onDelete()
                } label: {
                    Label("Delete Observation", systemImage: "trash")
                }
            }
        }
        .accessibilityIdentifier("cubby.class.observation.\(observation.id)")
    }
}

// MARK: - Observation Edit & Confirmed Delete Sheet

struct ObservationEditSheet: View {
    let store: ClassStore
    let observation: MobileObservation
    var onSaved: (() -> Void)? = nil
    var onDeleted: (() -> Void)? = nil

    @Environment(\.dismiss) private var dismiss
    @State private var rawText: String
    @State private var selectedStudentIds: Set<String>
    @State private var selectedDomainIds: Set<String>
    @State private var isQuote: Bool
    @State private var isMilestone: Bool
    @State private var starred: Bool
    @State private var contextText: String
    @State private var confirmingDelete = false
    @State private var isSaving = false
    @State private var errorMessage: String?

    init(
        store: ClassStore,
        observation: MobileObservation,
        onSaved: (() -> Void)? = nil,
        onDeleted: (() -> Void)? = nil
    ) {
        self.store = store
        self.observation = observation
        self.onSaved = onSaved
        self.onDeleted = onDeleted
        _rawText = State(initialValue: observation.rawText)
        _selectedStudentIds = State(initialValue: Set(observation.studentIds))
        _selectedDomainIds = State(initialValue: Set(observation.domainIds))
        _isQuote = State(initialValue: observation.isQuote)
        _isMilestone = State(initialValue: observation.isMilestone)
        _starred = State(initialValue: observation.starred)
        _contextText = State(initialValue: observation.contextText ?? "")
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Observation") {
                    TextField("Observation text", text: $rawText, axis: .vertical)
                        .lineLimit(3...8)
                    TextField("Context (optional, e.g. Block corner)", text: $contextText)
                }

                Section("Flags") {
                    Toggle("Quote", isOn: $isQuote)
                    Toggle("Milestone", isOn: $isMilestone)
                    Toggle("Starred", isOn: $starred)
                }

                if !store.students.isEmpty {
                    ObservationStudentSelectionSection(
                        students: store.students,
                        selectedStudentIds: $selectedStudentIds
                    )
                }

                if !store.domains.isEmpty {
                    ObservationDomainSelectionSection(
                        domains: store.domains,
                        selectedDomainIds: $selectedDomainIds
                    )
                }

                Section {
                    Button("Delete Observation", role: .destructive) {
                        confirmingDelete = true
                    }
                    .confirmationDialog(
                        "Delete this Observation?",
                        isPresented: $confirmingDelete,
                        titleVisibility: .visible
                    ) {
                        Button("Delete Observation", role: .destructive) {
                            Task { await performDelete() }
                        }
                    } message: {
                        Text("This removes the Observation from your Daily Log and Coverage Radar.")
                    }
                }
            }
            .navigationTitle("Edit Observation")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task { await performSave() }
                    }
                    .disabled(rawText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isSaving)
                }
            }
            .alert(
                "Couldn’t Update Observation",
                isPresented: Binding(
                    get: { errorMessage != nil },
                    set: { if !$0 { errorMessage = nil } }
                )
            ) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(errorMessage ?? "")
            }
        }
    }

    private func performSave() async {
        isSaving = true
        defer { isSaving = false }
        let trimmedContext = contextText.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            _ = try await store.updateObservation(
                UpdateMobileObservationInput(
                    id: observation.id,
                    rawText: rawText,
                    studentIds: Array(selectedStudentIds),
                    domainIds: Array(selectedDomainIds),
                    isQuote: isQuote,
                    isMilestone: isMilestone,
                    starred: starred,
                    contextText: trimmedContext.isEmpty ? nil : trimmedContext,
                    clearContextText: trimmedContext.isEmpty,
                    observedAt: nil
                )
            )
            CubbyTheme.triggerSuccessHaptic()
            onSaved?()
            dismiss()
        } catch {
            errorMessage = friendlyClassNotesError(
                error,
                fallback: "Couldn’t update this Observation. Please try again."
            )
        }
    }

    private func performDelete() async {
        isSaving = true
        defer { isSaving = false }
        do {
            try await store.deleteObservation(id: observation.id)
            CubbyTheme.triggerLightImpactHaptic()
            onDeleted?()
            dismiss()
        } catch {
            errorMessage = friendlyClassNotesError(
                error,
                fallback: "Couldn’t delete this Observation. Please try again."
            )
        }
    }
}
